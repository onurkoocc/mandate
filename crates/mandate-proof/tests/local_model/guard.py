"""Starts a program that reaches this computer and nothing else.

    guard.py LOG PROGRAM [ARGUMENT...]

The kernel holds every `socket` and `connect` of the program, and of what it
starts, until this script has said yes. It says yes to a stream to a loopback
address. It refuses each other address and each datagram, so that no name can
be asked for either. LOG gets one line for each: `here`, `away` or `datagram`.
"""

import ctypes
import errno
import fcntl
import ipaddress
import os
import platform
import select
import socket
import struct
import sys

SECCOMP, SOCKET, CONNECT = {
    "x86_64": (317, 41, 42),
    "aarch64": (277, 198, 203),
}[platform.machine()]
LOAD, JUMP, RETURN = 0x20, 0x15, 0x06
ALLOW, ASK = 0x7FFF0000, 0x7FC00000
RECEIVE, SEND = 0xC0502100, 0xC0182101
GO_ON = 1
KIND = 0xF


class Program(ctypes.Structure):
    _fields_ = [("length", ctypes.c_ushort), ("filter", ctypes.c_void_p)]


def held(channel):
    """Puts the filter on this process and hands on where its calls are told."""
    rules = b"".join(
        struct.pack("HBBI", *rule)
        for rule in [
            (LOAD, 0, 0, 0),
            (JUMP, 2, 0, SOCKET),
            (JUMP, 1, 0, CONNECT),
            (RETURN, 0, 0, ALLOW),
            (RETURN, 0, 0, ASK),
        ]
    )
    memory = ctypes.create_string_buffer(rules)
    program = Program(5, ctypes.addressof(memory))
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(38, 1, 0, 0, 0) != 0:
        sys.exit("no new privileges: " + os.strerror(ctypes.get_errno()))
    listener = libc.syscall(SECCOMP, 1, 8, ctypes.byref(program))
    if listener < 0:
        sys.exit("no filter: " + os.strerror(ctypes.get_errno()))
    socket.send_fds(channel, [b"1"], [listener])
    os.close(listener)


def judged(pid, number, given):
    """Whether a call may go on, and the line of the log."""
    if number == SOCKET:
        family, kind = given[0], given[1] & KIND
        if family in (socket.AF_UNIX, socket.AF_NETLINK):
            return True, None
        if family in (socket.AF_INET, socket.AF_INET6) and kind == socket.SOCK_STREAM:
            return True, None
        return False, "datagram"
    with open(f"/proc/{pid}/mem", "rb", buffering=0) as memory:
        memory.seek(given[1])
        address = memory.read(min(given[2], 28))
    family = struct.unpack_from("H", address)[0]
    if family == socket.AF_INET:
        place = ipaddress.ip_address(address[4:8])
    elif family == socket.AF_INET6:
        place = ipaddress.ip_address(address[8:24])
        place = place.ipv4_mapped or place
    else:
        return True, None
    port = struct.unpack_from(">H", address, 2)[0]
    word = "here" if place.is_loopback else "away"
    return place.is_loopback, f"{word} {place} {port}"


def answer(listener, log):
    call = bytearray(80)
    try:
        fcntl.ioctl(listener, RECEIVE, call)
    except OSError as error:
        if error.errno in (errno.ENOENT, errno.EINTR):
            return
        raise
    number, pid = struct.unpack_from("QI", call)
    name = struct.unpack_from("i", call, 16)[0]
    given = struct.unpack_from("6Q", call, 32)
    try:
        is_good, line = judged(pid, name, given)
    except OSError:
        is_good, line = False, "away unread"
    if line:
        os.write(log, f"{line}\n".encode())
    said = (0, GO_ON) if is_good else (-errno.EACCES, 0)
    try:
        fcntl.ioctl(listener, SEND, bytearray(struct.pack("QqiI", number, 0, *said)))
    except FileNotFoundError:
        pass


def main():
    log = os.open(sys.argv[1], os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    here, there = socket.socketpair()
    child = os.fork()
    if child == 0:
        here.close()
        held(there)
        there.close()
        os.execvp(sys.argv[2], sys.argv[2:])
    there.close()
    _, listeners, _, _ = socket.recv_fds(here, 1, 1)
    if listeners:
        listener = listeners[0]
        poll = select.poll()
        poll.register(listener, select.POLLIN)
        while True:
            _, event = poll.poll()[0]
            if event & select.POLLIN:
                answer(listener, log)
            elif event:
                break
    _, status = os.waitpid(child, 0)
    sys.exit(os.waitstatus_to_exitcode(status) & 0xFF)


main()
