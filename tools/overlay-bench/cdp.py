"""Runs JavaScript in the pages of the app, through the debugging port of WebView2.

The port only exists when the app is started with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`, and only on this PC.
"""

import base64
import http.client
import json
import os
import socket
import struct
from urllib.parse import urlsplit

HOST = "127.0.0.1"


class PageError(Exception):
    """The page answered with an error, or not at all."""


def free_port():
    with socket.socket() as one:
        one.bind((HOST, 0))
        return one.getsockname()[1]


def path_of(url):
    """`http://tauri.localhost/` shows `index.html`, without saying so."""
    path = urlsplit(url).path.lstrip("/")
    return path or "index.html"


def list_pages(port, timeout=2):
    """`{path: address of its debugger}` of the pages open now."""
    connection = http.client.HTTPConnection(HOST, port, timeout=timeout)
    try:
        connection.request("GET", "/json")
        targets = json.loads(connection.getresponse().read())
    finally:
        connection.close()
    return {path_of(one["url"]): one["webSocketDebuggerUrl"] for one in targets if one.get("type") == "page"}


class Page:
    """One page: `index.html` (item card), `prices.html`, `guide.html` or `main/index.html`."""

    def __init__(self, port, path, timeout=20):
        try:
            address = list_pages(port).get(path)
        except (OSError, ValueError, http.client.HTTPException) as error:
            raise PageError(f"no answer on port {port}: {error}") from error
        if not address:
            raise PageError(f"the page {path} is not open")
        self._socket = WebSocket(address, timeout)
        self._number = 0

    def close(self):
        self._socket.close()

    def evaluate(self, expression):
        """The value of `expression`, awaited when it is a promise."""
        return value_of(self._ask("Runtime.evaluate", expression=expression, awaitPromise=True, returnByValue=True))

    def picture(self):
        """A PNG of what the page draws, for a window that no picture of the screen shows."""
        answer = self._ask("Page.captureScreenshot", format="png")
        if "error" in answer:
            raise PageError(answer["error"].get("message", "refused"))
        return base64.b64decode(answer["result"]["data"])

    def _ask(self, method, **asked):
        self._number += 1
        try:
            self._socket.send(json.dumps({"id": self._number, "method": method, "params": asked}))
            return self._answer(self._number)
        except (OSError, ValueError) as error:
            raise PageError(f"the page stopped answering: {error}") from error

    def invoke(self, command, **arguments):
        """Calls a command of the app. A page only has those of its own capability file."""
        return self.evaluate(f"window.__TAURI__.core.invoke({json.dumps(command)}, {json.dumps(arguments)})")

    def _answer(self, number):
        while True:  # events come in between
            message = json.loads(self._socket.receive())
            if message.get("id") == number:
                return message


def value_of(answer):
    if "error" in answer:
        raise PageError(answer["error"].get("message", "refused"))
    result = answer["result"]
    if failure := result.get("exceptionDetails"):
        thrown = failure.get("exception", {})
        raise PageError(str(thrown.get("value") or thrown.get("description") or failure.get("text")))
    return result["result"].get("value")


class WebSocket:
    """The little of RFC 6455 a debugger needs: text messages, one connection, no extension."""

    def __init__(self, address, timeout):
        parts = urlsplit(address)
        self._socket = socket.create_connection((parts.hostname, parts.port), timeout)
        self._received = b""
        key = base64.b64encode(os.urandom(16)).decode()
        self._socket.sendall(
            f"GET {parts.path} HTTP/1.1\r\nHost: {parts.netloc}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode()
        )
        while b"\r\n\r\n" not in self._received:
            self._more()
        head, self._received = self._received.split(b"\r\n\r\n", 1)
        if b" 101 " not in head.split(b"\r\n")[0] + b" ":
            self.close()
            raise PageError("the debugger refused the connection")

    def close(self):
        self._socket.close()

    def send(self, text):
        self._send(0x1, text.encode())

    def receive(self):
        """The next whole text message."""
        message = b""
        while True:
            last, kind, data = self._frame()
            if kind == 0x8:
                raise ConnectionError("closed by the page")
            if kind == 0x9:
                self._send(0xA, data)
            elif kind in (0x0, 0x1):
                message += data
                if last:
                    return message.decode()

    def _send(self, kind, data):
        size = len(data)
        if size < 126:
            head = struct.pack("!BB", 0x80 | kind, 0x80 | size)
        elif size < 65536:
            head = struct.pack("!BBH", 0x80 | kind, 0x80 | 126, size)
        else:
            head = struct.pack("!BBQ", 0x80 | kind, 0x80 | 127, size)
        mask = os.urandom(4)
        masked = bytes(byte ^ mask[at % 4] for at, byte in enumerate(data))
        self._socket.sendall(head + mask + masked)

    def _frame(self):
        first, second = self._take(2)
        size = second & 0x7F
        if size == 126:
            (size,) = struct.unpack("!H", self._take(2))
        elif size == 127:
            (size,) = struct.unpack("!Q", self._take(8))
        return bool(first & 0x80), first & 0x0F, self._take(size)

    def _take(self, size):
        while len(self._received) < size:
            self._more()
        taken, self._received = self._received[:size], self._received[size:]
        return taken

    def _more(self):
        piece = self._socket.recv(65536)
        if not piece:
            raise ConnectionError("closed by the page")
        self._received += piece
