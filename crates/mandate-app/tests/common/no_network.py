"""Starts a program that can make no socket, by a filter on its system calls."""

import ctypes
import os
import platform
import struct
import sys

SOCKET = {"x86_64": 41, "aarch64": 198}[platform.machine()]
LOAD, JUMP, RETURN = 0x20, 0x15, 0x06
ALLOW, REFUSE = 0x7FFF0000, 0x00050000 | 1


class Program(ctypes.Structure):
    _fields_ = [("length", ctypes.c_ushort), ("filter", ctypes.c_void_p)]


rules = b"".join(
    struct.pack("HBBI", *rule)
    for rule in [
        (LOAD, 0, 0, 0),
        (JUMP, 0, 1, SOCKET),
        (RETURN, 0, 0, REFUSE),
        (RETURN, 0, 0, ALLOW),
    ]
)
memory = ctypes.create_string_buffer(rules)
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(38, 1, 0, 0, 0) != 0:
    sys.exit("no new privileges: " + os.strerror(ctypes.get_errno()))
program = Program(4, ctypes.addressof(memory))
if libc.prctl(22, 2, ctypes.byref(program), 0, 0) != 0:
    sys.exit("no filter: " + os.strerror(ctypes.get_errno()))
os.execvp(sys.argv[1], sys.argv[1:])
