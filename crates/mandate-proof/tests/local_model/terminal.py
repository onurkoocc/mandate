"""A person at a terminal, who types the given words in their order.

    terminal.py WORDS PROGRAM [ARGUMENT...]

WORDS stand between commas. A word that the screen shows with a number is
typed with it. What stood on the screen goes to the standard output, and the
exit code is that of the program.
"""

import os
import pty
import sys


def typed(new, words):
    if new.endswith("q to leave -- "):
        return ""
    if not new.endswith("\n> ") and not (new.endswith(": ") and "our answer" in new):
        return None
    said = words.pop(0) if words else ""
    for part in new.split("type: ")[1:]:
        line = part.splitlines()[0].rstrip()
        if line.split(" ")[0] == said:
            return line
    return said


def main():
    words = [word for word in sys.argv[1].split(",") if word]
    child, screen = pty.fork()
    if child == 0:
        os.execvp(sys.argv[2], sys.argv[2:])
    shown, seen = b"", 0
    while True:
        try:
            part = os.read(screen, 4096)
        except OSError:
            break
        if not part:
            break
        shown += part
        new = shown[seen:].decode("utf-8", "ignore").replace("\r\n", "\n")
        line = typed(new, words)
        if line is not None:
            os.write(screen, f"{line}\n".encode())
            seen = len(shown)
    _, status = os.waitpid(child, 0)
    sys.stdout.buffer.write(shown.replace(b"\r\n", b"\n"))
    sys.stdout.flush()
    sys.exit(os.waitstatus_to_exitcode(status) & 0xFF)


main()
