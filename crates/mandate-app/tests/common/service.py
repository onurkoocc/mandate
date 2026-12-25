"""A made-up service behind a made-up proxy, with TLS: service.py FOLDER HOST ANSWER.

It writes its port, the digest of its root and what it was asked into FOLDER."""

import hashlib
import os
import re
import socket
import ssl
import subprocess
import sys

folder, host, answer = sys.argv[1:]
os.chdir(folder)


def openssl(*args):
    subprocess.run(["openssl", *args], check=True, capture_output=True)


CURVE = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
with open("root.cnf", "w") as out:
    out.write(
        "[req]\ndistinguished_name=n\nx509_extensions=e\nprompt=no\n[n]\nCN=Made Up Root\n"
        "[e]\nbasicConstraints=critical,CA:true\nkeyUsage=critical,keyCertSign\nsubjectKeyIdentifier=hash\n"
    )
with open("own.cnf", "w") as out:
    out.write(
        f"subjectAltName=DNS:{host}\nextendedKeyUsage=serverAuth\nbasicConstraints=critical,CA:false\n"
        "keyUsage=critical,digitalSignature\nauthorityKeyIdentifier=keyid\n"
    )
openssl("req", "-x509", *CURVE, "-days", "30", "-config", "root.cnf", "-keyout", "root.key", "-out", "root.pem")
openssl("req", *CURVE, "-subj", f"/CN={host}", "-keyout", "own.key", "-out", "own.csr")
openssl("x509", "-req", "-in", "own.csr", "-CA", "root.pem", "-CAkey", "root.key", "-CAcreateserial",
        "-days", "30", "-extfile", "own.cnf", "-out", "own.pem")
with open("root.pem") as root, open("own.pem", "a") as own:
    text = root.read()
    own.write(text)
with open("root", "w") as out:
    out.write("sha256:" + hashlib.sha256(ssl.PEM_cert_to_DER_cert(text)).hexdigest())
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("own.pem", "own.key")
listener = socket.create_server(("127.0.0.1", 0))
with open("port.new", "w") as out:
    out.write(str(listener.getsockname()[1]))
os.rename("port.new", "port")


def head_of(line):
    got = b""
    while b"\r\n\r\n" not in got:
        more = line.recv(1)
        if not more:
            return None
        got += more
    return got.decode()


while True:
    line, _ = listener.accept()
    with line, open("asked", "a") as asked:
        head = head_of(line)
        asked.write((head or "nothing\r\n").split("\r\n")[0] + "\n")
        asked.flush()
        if not head:
            continue
        line.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
        try:
            with context.wrap_socket(line, server_side=True) as inner:
                head = head_of(inner)
                if not head:
                    continue
                size = int(re.search(r"(?i)content-length: *(\d+)", head)[1])
                body = b""
                while len(body) < size:
                    body += inner.recv(size - len(body))
                asked.write(head + body.decode() + "\n")
                asked.flush()
                key = re.search(r"(?i)x-api-key: *(\S+)", head)[1]
                said = answer.replace("KEY", key)
                if b"B-1" in body:
                    said = said.replace("A-1", "B-1")
                said = said.encode()
                inner.sendall(
                    f"HTTP/1.1 200 OK\r\nrequest-id: {key}\r\nContent-Length: {len(said)}\r\n\r\n".encode() + said
                )
        except (OSError, ssl.SSLError):
            pass
