"""One outgoing WebSocket over TLS (RFC 6455), so that voice needs nothing installed."""
import base64
import hashlib
import os
import socket
import ssl
import struct
import time
from urllib.parse import urlsplit


class ConnectionClosed(Exception):
    """The connection ended. Whatever was not answered stays unanswered."""


class InvalidStatus(Exception):
    def __init__(self, status):
        super().__init__(f"HTTP {status}")
        self.status = status


class Connection:
    def __init__(self, stream, most):
        self.stream, self.most = stream, most
        self.held, self.parts, self.closed = b"", [], False

    def _need(self, count, deadline):
        while len(self.held) < count:
            left = deadline - time.monotonic()
            if left <= 0:
                raise TimeoutError
            # Windows does not wake a wait when another thread ends the connection, so it is a short one.
            self.stream.settimeout(max(min(left, .1), .001))
            try:
                more = self.stream.recv(65536)
            except (TimeoutError, ssl.SSLWantReadError):
                if self.closed:
                    raise ConnectionClosed from None
                continue
            except OSError:
                more = b""
            if not more:
                self.closed = True
                raise ConnectionClosed
            self.held += more

    def _frame(self, deadline):
        """One whole frame. Nothing is taken before all of it has arrived, so a pause loses nothing."""
        self._need(2, deadline)
        first, second = self.held[0], self.held[1]
        size, start = second & 127, 2
        if size == 126:
            self._need(4, deadline)
            size, start = struct.unpack(">H", self.held[2:4])[0], 4
        elif size == 127:
            self._need(10, deadline)
            size, start = struct.unpack(">Q", self.held[2:10])[0], 10
        if first & 0x70 or second & 0x80 or size + sum(map(len, self.parts)) > self.most:
            self.close()
            raise ConnectionClosed
        self._need(start + size, deadline)
        body, self.held = self.held[start:start + size], self.held[start + size:]
        return first >> 7, first & 15, body

    def recv(self, timeout):
        if self.closed:
            raise ConnectionClosed
        deadline = time.monotonic() + timeout
        while True:
            last, kind, body = self._frame(deadline)
            if kind == 8:
                self.close()
                raise ConnectionClosed
            if kind == 9:
                self._send(10, body)
            elif kind in (0, 1, 2):
                if (kind == 0) != bool(self.parts):
                    self.close()
                    raise ConnectionClosed
                self.parts.append(body)
                if last:
                    whole, self.parts = b"".join(self.parts), []
                    return whole

    def _send(self, kind, body):
        size = len(body)
        head = bytes([0x80 | kind]) + (bytes([0x80 | size]) if size < 126 else b"\xfe" + struct.pack(">H", size) if size < 65536 else b"\xff" + struct.pack(">Q", size))
        mask = os.urandom(4)
        hidden = (int.from_bytes(body, "big") ^ int.from_bytes((mask * (size // 4 + 1))[:size], "big")).to_bytes(size, "big") if size else b""
        try:
            self.stream.settimeout(5)
            self.stream.sendall(head + mask + hidden)
        except OSError:
            self.closed = True
            raise ConnectionClosed from None

    def send(self, text):
        if self.closed:
            raise ConnectionClosed
        self._send(1, text.encode())

    def abort(self):
        """End at once and say nothing more. Another thread may be waiting on this connection."""
        self.closed = True
        try:
            # The plain call also works in the middle of a TLS read or write.
            socket.socket.shutdown(self.stream, socket.SHUT_RDWR)
        except OSError:
            pass

    def close(self):
        if not self.closed:
            self.closed = True
            try:
                self._send(8, b"\x03\xe8")
            except ConnectionClosed:
                pass
        try:
            self.stream.close()
        except OSError:
            pass


def connect(url, headers, open_timeout=8, max_size=1 << 20, context=None, stopped=lambda: False):
    """No proxy, no redirect and no log. The server must prove its name and speak the protocol."""
    parts = urlsplit(url)
    if parts.scheme != "wss" and not (parts.scheme == "ws" and parts.hostname == "127.0.0.1"):
        raise ValueError("a secure address is required")
    if any("\r" in text or "\n" in text for pair in headers.items() for text in pair):
        raise ValueError("invalid header")
    deadline = time.monotonic() + open_timeout
    stream = socket.create_connection((parts.hostname, parts.port or (443 if parts.scheme == "wss" else 80)), timeout=open_timeout)
    try:
        if stopped():
            raise ConnectionClosed
        stream.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        if parts.scheme == "wss":
            stream = (context or ssl.create_default_context()).wrap_socket(stream, server_hostname=parts.hostname)
        if stopped():
            raise ConnectionClosed
        key = base64.b64encode(os.urandom(16)).decode()
        lines = [f"GET {parts.path or '/'} HTTP/1.1", f"Host: {parts.netloc}", "Upgrade: websocket", "Connection: Upgrade", f"Sec-WebSocket-Key: {key}",
                 "Sec-WebSocket-Version: 13", *(f"{name}: {value}" for name, value in headers.items())]
        stream.sendall(("\r\n".join(lines) + "\r\n\r\n").encode("ascii"))
        made = Connection(stream, max_size)
        while b"\r\n\r\n" not in made.held:
            if len(made.held) > 65536:
                raise ConnectionClosed
            made._need(len(made.held) + 1, deadline)
        head, _, made.held = made.held.partition(b"\r\n\r\n")
        status, *rest = head.decode("latin-1").split("\r\n")
        code = status.split(" ")[1] if status.startswith("HTTP/1.1 ") else "0"
        if code != "101":
            raise InvalidStatus(int(code) if code.isdigit() else 0)
        given = {name.strip().lower(): value.strip() for name, _, value in (line.partition(":") for line in rest)}
        proof = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        if given.get("sec-websocket-accept") != proof or "sec-websocket-extensions" in given:
            raise ConnectionClosed
        return made
    except BaseException:
        stream.close()
        raise
