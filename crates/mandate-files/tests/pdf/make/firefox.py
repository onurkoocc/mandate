"""Prints a page with Firefox through its Marionette port."""
import base64, json, socket, subprocess, sys, time

browser = subprocess.Popen(["firefox-esr", "--headless", "--marionette", "--no-remote"])
for _ in range(100):
    try:
        link = socket.create_connection(("127.0.0.1", 2828), 1)
        break
    except OSError:
        time.sleep(0.3)
link.settimeout(60)


def take():
    size = b""
    while not size.endswith(b":"):
        size += link.recv(1)
    left, out = int(size[:-1]), b""
    while len(out) < left:
        out += link.recv(left - len(out))
    return json.loads(out)


def ask(number, name, given):
    text = json.dumps([0, number, name, given]).encode()
    link.sendall(str(len(text)).encode() + b":" + text)
    _, _, fault, answer = take()
    if fault:
        sys.exit(str(fault))
    return answer


take()
ask(1, "WebDriver:NewSession", {})
ask(2, "WebDriver:Navigate", {"url": sys.argv[1]})
with open(sys.argv[2], "wb") as file:
    file.write(base64.b64decode(ask(3, "WebDriver:Print", {"background": True})["value"]))
browser.terminate()
browser.wait()
