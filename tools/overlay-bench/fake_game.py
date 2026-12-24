"""A window that behaves like the game where the overlay looks at it: title, copy of an item, chat.

    python fake_game.py --rect 100,100,800,600 --colour grey --items items.json --log game.jsonl

It runs until it is closed or until its standard input ends, and changes nothing else than the
clipboard, on Ctrl+C over an item. Everything it receives goes to the log, one JSON object a line.
"""

import argparse
import ctypes
import json
import os
import sys
import threading
import time
from ctypes import wintypes as w
from pathlib import Path

from PIL import Image

import desktop
from desktop import LRESULT, gdi32, kernel32, user32

TITLE = "Path of Exile 2"
COLOURS = {"black": (0, 0, 0), "white": (255, 255, 255), "grey": (96, 96, 96)}
# Asks the clipboard history of Windows to leave the items of the bench out.
NOT_IN_HISTORY = "ExcludeClipboardContentFromMonitorProcessing"

WS_POPUP, WS_OVERLAPPEDWINDOW = 0x80000000, 0x00CF0000
SHIFT, CTRL, ALT = 0x10, 0x11, 0x12
BACKSPACE, ENTER, ESCAPE = 0x08, 0x0D, 0x1B
WM_DESTROY, WM_SETFOCUS, WM_KILLFOCUS, WM_PAINT, WM_CLOSE, WM_ERASEBKGND = 0x02, 0x07, 0x08, 0x0F, 0x10, 0x14
WM_SIZE, WM_GETMINMAXINFO, WM_CHAR, WM_TIMER, WM_MOUSEMOVE = 0x05, 0x24, 0x102, 0x113, 0x200
KEYS = {0x100: True, 0x101: False, 0x104: True, 0x105: False}  # with Alt or not: down or up
BUTTONS = {
    0x201: ("left", True),
    0x202: ("left", False),
    0x204: ("right", True),
    0x205: ("right", False),
    0x207: ("middle", True),
    0x208: ("middle", False),
    0x20B: ("side", True),
    0x20C: ("side", False),
}

WNDPROC = ctypes.WINFUNCTYPE(LRESULT, w.HWND, w.UINT, w.WPARAM, w.LPARAM)


class WNDCLASSW(ctypes.Structure):
    _fields_ = [
        ("style", w.UINT),
        ("lpfnWndProc", WNDPROC),
        ("cbClsExtra", ctypes.c_int),
        ("cbWndExtra", ctypes.c_int),
        ("hInstance", w.HINSTANCE),
        ("hIcon", w.HANDLE),
        ("hCursor", w.HANDLE),
        ("hbrBackground", w.HANDLE),
        ("lpszMenuName", w.LPCWSTR),
        ("lpszClassName", w.LPCWSTR),
    ]


class PAINTSTRUCT(ctypes.Structure):
    _fields_ = [("hdc", w.HDC), ("fErase", w.BOOL), ("rcPaint", w.RECT), ("fRestore", w.BOOL), ("fIncUpdate", w.BOOL), ("rgbReserved", ctypes.c_byte * 32)]


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", w.DWORD),
        ("biWidth", w.LONG),
        ("biHeight", w.LONG),
        ("biPlanes", w.WORD),
        ("biBitCount", w.WORD),
        ("biCompression", w.DWORD),
        ("biSizeImage", w.DWORD),
        ("biXPelsPerMeter", w.LONG),
        ("biYPelsPerMeter", w.LONG),
        ("biClrUsed", w.DWORD),
        ("biClrImportant", w.DWORD),
    ]


class PRESENT_PARAMETERS(ctypes.Structure):
    """D3DPRESENT_PARAMETERS of Direct3D 9."""

    _fields_ = [
        ("BackBufferWidth", w.UINT),
        ("BackBufferHeight", w.UINT),
        ("BackBufferFormat", w.UINT),
        ("BackBufferCount", w.UINT),
        ("MultiSampleType", w.UINT),
        ("MultiSampleQuality", w.DWORD),
        ("SwapEffect", w.UINT),
        ("hDeviceWindow", w.HWND),
        ("Windowed", w.BOOL),
        ("EnableAutoDepthStencil", w.BOOL),
        ("AutoDepthStencilFormat", w.UINT),
        ("Flags", w.DWORD),
        ("RefreshRateInHz", w.UINT),
        ("PresentationInterval", w.UINT),
    ]


class MINMAXINFO(ctypes.Structure):
    _fields_ = [("ptReserved", w.POINT), ("ptMaxSize", w.POINT), ("ptMaxPosition", w.POINT), ("ptMinTrackSize", w.POINT), ("ptMaxTrackSize", w.POINT)]


desktop.declare(
    user32,
    ("RegisterClassW", w.ATOM, ctypes.POINTER(WNDCLASSW)),
    ("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, *[ctypes.c_int] * 4, w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID),
    ("DefWindowProcW", LRESULT, w.HWND, w.UINT, w.WPARAM, w.LPARAM),
    ("DestroyWindow", w.BOOL, w.HWND),
    ("PostQuitMessage", None, ctypes.c_int),
    ("LoadCursorW", w.HANDLE, w.HINSTANCE, ctypes.c_void_p),
    ("GetClientRect", w.BOOL, w.HWND, ctypes.POINTER(w.RECT)),
    ("ClientToScreen", w.BOOL, w.HWND, ctypes.POINTER(w.POINT)),
    ("AdjustWindowRectExForDpi", w.BOOL, ctypes.POINTER(w.RECT), w.DWORD, w.BOOL, w.DWORD, w.UINT),
    ("GetDpiForSystem", w.UINT),
    ("InvalidateRect", w.BOOL, w.HWND, ctypes.c_void_p, w.BOOL),
    ("UpdateWindow", w.BOOL, w.HWND),
    ("SetTimer", ctypes.c_size_t, w.HWND, ctypes.c_size_t, w.UINT, ctypes.c_void_p),
    ("BeginPaint", w.HDC, w.HWND, ctypes.POINTER(PAINTSTRUCT)),
    ("EndPaint", w.BOOL, w.HWND, ctypes.POINTER(PAINTSTRUCT)),
    ("GetDC", w.HDC, w.HWND),
    ("ReleaseDC", ctypes.c_int, w.HWND, w.HDC),
    ("GetKeyState", ctypes.c_short, ctypes.c_int),
    ("TranslateMessage", w.BOOL, ctypes.POINTER(w.MSG)),
    ("DispatchMessageW", LRESULT, ctypes.POINTER(w.MSG)),
)
desktop.declare(
    gdi32,
    ("SetDIBitsToDevice", ctypes.c_int, w.HDC, *[ctypes.c_int] * 2, w.DWORD, w.DWORD, *[ctypes.c_int] * 2, w.UINT, w.UINT, ctypes.c_char_p, ctypes.POINTER(BITMAPINFOHEADER), w.UINT),
    ("TextOutW", w.BOOL, w.HDC, ctypes.c_int, ctypes.c_int, w.LPCWSTR, ctypes.c_int),
)


def held(key):
    return user32.GetKeyState(key) < 0


def call(thing, place, *arguments):
    """Calls the method at this place in the table of a COM object: `(type, value)` for each argument."""
    table = ctypes.cast(thing, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
    method = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *(kind for kind, _ in arguments))(table[place])
    return method(thing, *(value for _, value in arguments))


NOT_RESET = 0x88760869  # the screen was lost and can be had again


class ExclusiveScreen:
    """The whole screen for one window, by Direct3D 9: nothing else is drawn over it."""

    def __init__(self, hwnd):
        screen = desktop.primary_screen()
        create = ctypes.windll.d3d9.Direct3DCreate9
        create.restype = ctypes.c_void_p
        self.direct3d, self.device = create(32), ctypes.c_void_p()
        # The size it has already: the screen does not change its mode. 22: X8R8G8B8, 1: discard.
        self.wanted = PRESENT_PARAMETERS(screen.width, screen.height, 22, 1, 0, 0, 1, hwnd, False)
        pointers = [(ctypes.c_void_p, ctypes.addressof(one)) for one in (self.wanted, self.device)]
        failed = call(self.direct3d, 16, (w.UINT, 0), (w.UINT, 1), (w.HWND, hwnd), (w.DWORD, 0x40), *pointers)
        if failed:
            raise OSError(f"no exclusive full screen: {failed & 0xFFFFFFFF:#x}")
        self.draw()

    def draw(self):
        state = call(self.device, 3) & 0xFFFFFFFF
        if state == NOT_RESET:  # another window had the front: a game takes the screen back
            state = call(self.device, 16, (ctypes.c_void_p, ctypes.addressof(self.wanted)))
        if state:
            return
        nothing = (ctypes.c_void_p, None)
        call(self.device, 43, (w.DWORD, 0), nothing, (w.DWORD, 1), (w.DWORD, 0xFF405060), (ctypes.c_float, 1.0), (w.DWORD, 0))
        call(self.device, 17, nothing, nothing, (w.HWND, None), nothing)

    def leave(self):
        call(self.device, 2)
        call(self.direct3d, 2)


class Stash:
    """The pictures of a stash that answers the mouse: see README.md."""

    def __init__(self, file):
        about = json.loads(file.read_text("utf-8"))
        self.tabs, self.next_at = about["tabs"], about["next"]
        for one in self.tabs + [item for tab in self.tabs for item in tab["hovered"]]:
            one["shown"] = Image.open(file.parent / one["picture"]).convert("RGB")
        self.open = 0
        self.under = self.tabs[0]

    def picture(self):
        return self.under["shown"]

    def move(self, x, y):
        """The mouse is there; answers whether something else is shown."""
        tab, before = self.tabs[self.open], self.under
        over = [item for item in tab["hovered"] if is_in(item["rect"], x, y)]
        self.under = over[0] if over else tab
        return self.under is not before

    def click(self, x, y):
        if is_in(self.next_at, x, y):
            self.open = (self.open + 1) % len(self.tabs)
        return self.move(x, y)


def is_in(rect, x, y):
    left, top, width, height = rect
    return 0 <= x - left < width and 0 <= y - top < height


class FakeGame:
    def __init__(self, options):
        self.options = options
        self.items = json.loads(options.items.read_text("utf-8")) if options.items else []
        self.stash = Stash(options.stash) if options.stash else None
        self.picture = Image.open(options.picture).convert("RGB") if options.picture else self.stash and self.stash.picture()
        self.log_file = options.log.open("a", encoding="utf-8", buffering=1) if options.log else sys.stdout
        self.chat = None  # the line being typed; None: closed
        self.drawn = (None, b"")  # size and pixels of the last drawing
        self.hwnd = self.exclusive = None
        self.window_procedure = WNDPROC(self.receive)  # kept: Windows calls it as long as it lives

    def log(self, event, **about):
        print(json.dumps({"t": round(time.time(), 3), "event": event, **about}, ensure_ascii=False), file=self.log_file, flush=True)

    def run(self):
        module = kernel32.GetModuleHandleW(None)
        kind = WNDCLASSW(lpfnWndProc=self.window_procedure, hInstance=module, lpszClassName="OverlayBenchWindow")
        kind.hCursor = user32.LoadCursorW(None, 32512)
        user32.RegisterClassW(ctypes.byref(kind))
        style = WS_OVERLAPPEDWINDOW if self.options.mode == "windowed" else WS_POPUP
        left, top, right, bottom = self.outside(style)
        self.hwnd = user32.CreateWindowExW(0, kind.lpszClassName, self.options.title, style, left, top, right - left, bottom - top, None, None, module, None)
        if not self.hwnd:
            raise desktop.windows_error()
        user32.ShowWindow(self.hwnd, 5)
        user32.UpdateWindow(self.hwnd)
        if self.options.mode == "exclusive":
            user32.SetForegroundWindow(self.hwnd)
            self.exclusive = ExclusiveScreen(self.hwnd)
            user32.SetTimer(self.hwnd, 1, 50, None)
        if self.stash:
            user32.SetTimer(self.hwnd, 1, 33, None)
        self.log("ready", hwnd=self.hwnd, client=self.client(), dpi=user32.GetDpiForWindow(self.hwnd))
        threading.Thread(target=self.close_with_input, daemon=True).start()
        message = w.MSG()
        while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(message))
            user32.DispatchMessageW(ctypes.byref(message))

    def outside(self, style):
        """Edges of the window; `--rect` is about what is inside its frame."""
        if self.options.rect:
            left, top, width, height = self.options.rect
        elif style == WS_POPUP:
            return desktop.primary_screen()
        else:
            screen = desktop.primary_screen()  # room for the frame and the task bar
            left, top, width, height = 40, 80, screen.width - 80, screen.height - 200
        edges = w.RECT(left, top, left + width, top + height)
        if style != WS_POPUP:
            user32.AdjustWindowRectExForDpi(ctypes.byref(edges), style, False, 0, user32.GetDpiForSystem())
        return edges.left, edges.top, edges.right, edges.bottom

    def client(self):
        """Left, top, width and height of what it draws, on the screen."""
        edges, corner = w.RECT(), w.POINT()
        user32.GetClientRect(self.hwnd, ctypes.byref(edges))
        user32.ClientToScreen(self.hwnd, ctypes.byref(corner))
        return [corner.x, corner.y, edges.right, edges.bottom]

    def close_with_input(self):
        """The bench holds the other end: without it, nobody would close this window."""
        try:
            while os.read(0, 1024):
                pass
        except OSError:
            return  # started without a standard input
        user32.PostMessageW(self.hwnd, WM_CLOSE, 0, 0)

    def receive(self, hwnd, message, first, second):
        """Answers Windows; `first` and `second` depend on the message."""
        if message in KEYS:
            self.key(first, KEYS[message], repeated=KEYS[message] and bool(second >> 30 & 1))
            if first == 0x79:
                return 0  # F10 would open the menu
        elif message in BUTTONS:
            button, down = BUTTONS[message]
            x, y = (ctypes.c_short(second >> shift & 0xFFFF).value for shift in (0, 16))
            self.log("button", button=button, down=down, x=x, y=y)
            if self.stash and button == "left" and down and self.stash.click(x, y):
                self.show_stash()
            return 0
        elif message == WM_MOUSEMOVE and self.stash:
            x, y = (ctypes.c_short(second >> shift & 0xFFFF).value for shift in (0, 16))
            if self.stash.move(x, y):
                self.show_stash()
            return 0
        elif message == WM_CHAR:
            self.character(chr(first))
            return 0
        elif message in (WM_SETFOCUS, WM_KILLFOCUS):
            self.log("focus", gained=message == WM_SETFOCUS)
            return 0
        elif message == WM_PAINT:
            self.paint(hwnd)
            return 0
        elif message == WM_TIMER:
            if self.exclusive:
                self.exclusive.draw()  # a game never stops drawing
            else:
                self.flicker(hwnd)
            return 0
        elif message == WM_ERASEBKGND:
            return 1  # everything is painted at once
        elif message == WM_SIZE:
            user32.InvalidateRect(hwnd, None, False)
            return 0
        elif message == WM_GETMINMAXINFO:
            # Larger than the screen: a scene in 4K on a smaller screen.
            MINMAXINFO.from_address(second).ptMaxTrackSize = w.POINT(32000, 32000)
            return 0
        elif message == WM_DESTROY:
            if self.exclusive:
                self.exclusive.leave()
            self.log("closed")
            user32.PostQuitMessage(0)
            return 0
        return user32.DefWindowProcW(hwnd, message, first, second)

    def flicker(self, hwnd):
        """Something always moves at the bottom left, as the globe of life does under the stash."""
        surface = user32.GetDC(hwnd)
        size, height = 40, self.client()[3]
        shade = int(time.time() * 30) % 200 + 20
        head = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), size, -size, 1, 32)
        gdi32.SetDIBitsToDevice(surface, 60, height - 120, size, size, 0, 0, 0, size, bytes((shade, 0, shade, 0)) * size * size, ctypes.byref(head), 0)
        user32.ReleaseDC(hwnd, surface)

    def show_stash(self):
        self.log("stash", tab=self.stash.open, item=self.stash.under.get("title"))
        self.picture, self.drawn = self.stash.picture(), (None, b"")
        user32.InvalidateRect(self.hwnd, None, False)

    def key(self, key, down, repeated):
        ctrl, shift, alt = held(CTRL), held(SHIFT), held(ALT)
        self.log("key", down=down, vk=key, ctrl=ctrl, shift=shift, alt=alt, repeated=repeated)
        if not down or repeated:
            return
        if key == ord("C") and ctrl and not shift and not alt:
            self.copy()
        elif key == ENTER and not alt:
            if self.chat is None:
                self.write("", "opened")
            else:
                self.log("chat", what="sent", text=self.chat)
                self.write(None)
        elif key == ESCAPE and self.chat is not None:
            self.write(None, "closed")

    def character(self, typed):
        if self.chat is None:
            return
        if typed == chr(BACKSPACE):
            self.write(self.chat[:-1])
        elif typed >= " ":
            self.write(self.chat + typed)

    def write(self, line, what=None):
        self.chat = line
        if what:
            self.log("chat", what=what)
        user32.InvalidateRect(self.hwnd, None, False)

    def copy(self):
        """Copies the item under the cursor, a little later, as the game does."""
        x, y = desktop.cursor()
        left, top, _, _ = self.client()
        items = [item for item in self.stash.tabs[self.stash.open]["hovered"] if "text" in item] if self.stash else self.items
        for number, item in enumerate(items):
            if is_in(item["rect"], x - left, y - top):
                break
        else:
            self.log("copy", item=None)
            return
        time.sleep(self.options.copy_delay / 1000)
        # The game ends its lines as Windows does.
        text = "\r\n".join(item["text"].splitlines()) + "\r\n"
        try:
            with desktop.open_clipboard(self.hwnd):
                user32.EmptyClipboard()
                desktop.put_on_clipboard(user32.RegisterClipboardFormatW(NOT_IN_HISTORY), b"\0\0\0\0")
                desktop.put_on_clipboard(desktop.CF_UNICODETEXT, (text + "\0").encode("utf-16-le"))
        except OSError as error:
            self.log("copy", item=number, failed=str(error))
        else:
            self.log("copy", item=number)

    def pixels(self, size):
        """What the window shows, as Windows wants it. The picture is not touched at its own size."""
        if self.drawn[0] != size:
            if self.picture is None:
                picture = Image.new("RGB", size, COLOURS[self.options.colour])
            elif self.picture.size == size:
                picture = self.picture
            else:
                picture = self.picture.resize(size, Image.Resampling.LANCZOS)
            self.drawn = (size, picture.tobytes("raw", "BGRX"))
        return self.drawn[1]

    def paint(self, hwnd):
        about = PAINTSTRUCT()
        surface = user32.BeginPaint(hwnd, ctypes.byref(about))
        edges = w.RECT()
        user32.GetClientRect(hwnd, ctypes.byref(edges))
        width, height = edges.right, edges.bottom
        if width and height:
            head = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), width, -height, 1, 32)
            gdi32.SetDIBitsToDevice(surface, 0, 0, width, height, 0, 0, 0, height, self.pixels((width, height)), ctypes.byref(head), 0)
            if self.chat is not None:
                line = f"Chat: {self.chat}_"
                gdi32.TextOutW(surface, 20, height - 60, line, len(line))
        user32.EndPaint(hwnd, ctypes.byref(about))
        if self.exclusive:
            self.exclusive.draw()


def rectangle(text):
    left, top, width, height = (int(part) for part in text.split(","))
    return left, top, width, height


def read_options():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--mode", choices=("borderless", "windowed", "exclusive"), default="borderless")
    parser.add_argument("--rect", type=rectangle, help="left,top,width,height of what is drawn, in pixels (the whole main screen)")
    parser.add_argument("--picture", type=Path, help="what the window shows")
    parser.add_argument("--colour", choices=COLOURS, default="black", help="without a picture")
    parser.add_argument("--items", type=Path, help='JSON: [{"rect": [x, y, width, height], "text": "..."}], in pixels of the window')
    parser.add_argument("--stash", type=Path, help="JSON: pictures of a stash that answers the mouse, see README.md")
    parser.add_argument("--copy-delay", type=float, default=30, help="milliseconds between Ctrl+C and the copy")
    parser.add_argument("--log", type=Path, help="where to write what happens (standard output)")
    parser.add_argument("--title", default=TITLE, help="another one makes a window that is not the game")
    return parser.parse_args()


if __name__ == "__main__":
    chosen = read_options()
    desktop.be_dpi_aware()
    FakeGame(chosen).run()
