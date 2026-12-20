#!/usr/bin/env python3
"""A stand-in for mochid that shows any view with any payload, for
comparing the two renderers on views no module can be made to show in a
headless session (a Caps Lock notice, a keyboard layout).

    fake-daemon.py SOCKET FIFO THEME_JSON

It listens on SOCKET for one UI at a time. When the UI says hello it answers
hello, modules and the theme in THEME_JSON (a `theme` message), then
forwards every line written to FIFO to the UI. tools/ui/fake.sh runs it and
writes the lines; see there.
"""

import json
import os
import socket
import sys
import threading

sock_path, fifo_path, theme_path = sys.argv[1:4]
clients = []
lock = threading.Lock()


def send(line):
    with lock:
        for conn in list(clients):
            try:
                conn.sendall(line.encode() + b"\n")
            except OSError:
                clients.remove(conn)


def serve(conn):
    hello = {"type": "hello", "api": 1, "version": "0.4.8"}
    modules = {"type": "modules", "modules": ["idle", "osd", "demo", "audio"]}
    with open(theme_path) as f:
        theme = f.read().strip()
    buf = b""
    while True:
        try:
            data = conn.recv(65536)
        except OSError:
            break
        if not data:
            break
        buf += data
        while b"\n" in buf:
            line, buf = buf.split(b"\n", 1)
            try:
                message = json.loads(line)
            except ValueError:
                continue
            sys.stderr.write(line.decode(errors="replace") + "\n")
            if message.get("type") == "hello":
                for out in (json.dumps(hello), json.dumps(modules), theme):
                    conn.sendall(out.encode() + b"\n")
                with lock:
                    clients.append(conn)
    with lock:
        if conn in clients:
            clients.remove(conn)
    conn.close()


def accept():
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    if os.path.exists(sock_path):
        os.unlink(sock_path)
    server.bind(sock_path)
    server.listen(4)
    while True:
        conn, _ = server.accept()
        threading.Thread(target=serve, args=(conn,), daemon=True).start()


threading.Thread(target=accept, daemon=True).start()
while True:
    with open(fifo_path) as fifo:
        for line in fifo:
            line = line.strip()
            if line:
                send(line)
