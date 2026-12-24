"""Keyboard, mouse, windows, screen and clipboard of this PC, through ctypes.

Importing this module changes nothing. Places are pixels of the screen, whatever its scale, once
`be_dpi_aware` was called.
"""

import ctypes
import re
import threading
import time
from contextlib import contextmanager
from ctypes import wintypes as w
from typing import NamedTuple

from PIL import ImageGrab

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

LRESULT = ctypes.c_ssize_t
HOOKPROC = ctypes.WINFUNCTYPE(LRESULT, ctypes.c_int, w.WPARAM, w.LPARAM)
ENUMPROC = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)

CF_UNICODETEXT = 13
GMEM_MOVEABLE = 2


class Rect(NamedTuple):
    """Edges on the screen; `right` and `bottom` are just outside."""

    left: int
    top: int
    right: int
    bottom: int

    @property
    def width(self):
        return self.right - self.left

    @property
    def height(self):
        return self.bottom - self.top

    def clipped(self, other):
        """The part that is inside `other`."""
        left, top = max(self.left, other.left), max(self.top, other.top)
        return Rect(left, top, max(left, min(self.right, other.right)), max(top, min(self.bottom, other.bottom)))

    def contains(self, other):
        return self.clipped(other) == other

    def grown(self, by):
        return Rect(self.left - by, self.top - by, self.right + by, self.bottom + by)


class Window(NamedTuple):
    hwnd: int
    title: str
    kind: str  # name of its class
    rect: Rect
    visible: bool
    topmost: bool
    transparent: bool  # clicks go through it
    noactivate: bool
    scale: float  # 1.25 on a screen at 125 %


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", w.WORD), ("wScan", w.WORD), ("dwFlags", w.DWORD), ("time", w.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", w.LONG), ("dy", w.LONG), ("mouseData", w.DWORD), ("dwFlags", w.DWORD), ("time", w.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _Either(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", w.DWORD), ("u", _Either)]


class LASTINPUTINFO(ctypes.Structure):
    _fields_ = [("cbSize", w.UINT), ("dwTime", w.DWORD)]


class JOBLIMITS(ctypes.Structure):
    """JOBOBJECT_EXTENDED_LIMIT_INFORMATION: only its flags are used."""

    _fields_ = [("times", ctypes.c_int64 * 2), ("LimitFlags", w.DWORD), ("sizes", ctypes.c_size_t * 2), ("processes", w.DWORD), ("affinity", ctypes.c_size_t), ("classes", w.DWORD * 2), ("traffic", ctypes.c_uint64 * 6), ("memory", ctypes.c_size_t * 4)]


class JOBCOUNTS(ctypes.Structure):
    """JOBOBJECT_BASIC_ACCOUNTING_INFORMATION."""

    _fields_ = [("times", ctypes.c_int64 * 4), ("faults", w.DWORD), ("total", w.DWORD), ("active", w.DWORD), ("terminated", w.DWORD)]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", w.DWORD),
        ("cntUsage", w.DWORD),
        ("th32ProcessID", w.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", w.DWORD),
        ("cntThreads", w.DWORD),
        ("th32ParentProcessID", w.DWORD),
        ("pcPriClassBase", w.LONG),
        ("dwFlags", w.DWORD),
        ("szExeFile", w.WCHAR * 260),
    ]


class MONITORINFO(ctypes.Structure):
    _fields_ = [("cbSize", w.DWORD), ("rcMonitor", w.RECT), ("rcWork", w.RECT), ("dwFlags", w.DWORD)]


def declare(library, *functions):
    """Says what each function takes: without it, ctypes cuts handles to 32 bits."""
    for name, result, *arguments in functions:
        function = getattr(library, name)
        function.restype, function.argtypes = result, arguments


declare(
    user32,
    ("SendInput", w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_int),
    ("MapVirtualKeyW", w.UINT, w.UINT, w.UINT),
    ("RegisterHotKey", w.BOOL, w.HWND, ctypes.c_int, w.UINT, w.UINT),
    ("UnregisterHotKey", w.BOOL, w.HWND, ctypes.c_int),
    ("GetAsyncKeyState", ctypes.c_short, ctypes.c_int),
    ("OpenInputDesktop", w.HANDLE, w.DWORD, w.BOOL, w.DWORD),
    ("CloseDesktop", w.BOOL, w.HANDLE),
    ("GetCursorPos", w.BOOL, ctypes.POINTER(w.POINT)),
    ("GetSystemMetrics", ctypes.c_int, ctypes.c_int),
    ("GetLastInputInfo", w.BOOL, ctypes.POINTER(LASTINPUTINFO)),
    ("SetProcessDpiAwarenessContext", w.BOOL, ctypes.c_void_p),
    ("GetDpiForWindow", w.UINT, w.HWND),
    ("GetForegroundWindow", w.HWND),
    ("SetForegroundWindow", w.BOOL, w.HWND),
    ("BringWindowToTop", w.BOOL, w.HWND),
    ("AttachThreadInput", w.BOOL, w.DWORD, w.DWORD, w.BOOL),
    ("GetWindowThreadProcessId", w.DWORD, w.HWND, ctypes.POINTER(w.DWORD)),
    ("GetWindowTextW", ctypes.c_int, w.HWND, w.LPWSTR, ctypes.c_int),
    ("GetClassNameW", ctypes.c_int, w.HWND, w.LPWSTR, ctypes.c_int),
    ("GetWindowRect", w.BOOL, w.HWND, ctypes.POINTER(w.RECT)),
    ("GetWindowLongPtrW", LRESULT, w.HWND, ctypes.c_int),
    ("IsWindow", w.BOOL, w.HWND),
    ("IsWindowVisible", w.BOOL, w.HWND),
    ("ShowWindow", w.BOOL, w.HWND, ctypes.c_int),
    ("FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR),
    ("EnumWindows", w.BOOL, ENUMPROC, w.LPARAM),
    ("MonitorFromPoint", w.HMONITOR, w.POINT, w.DWORD),
    ("GetMonitorInfoW", w.BOOL, w.HMONITOR, ctypes.POINTER(MONITORINFO)),
    ("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, *[ctypes.c_int] * 4, w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID),
    ("DestroyWindow", w.BOOL, w.HWND),
    ("OpenClipboard", w.BOOL, w.HWND),
    ("CloseClipboard", w.BOOL),
    ("EmptyClipboard", w.BOOL),
    ("EnumClipboardFormats", w.UINT, w.UINT),
    ("GetClipboardFormatNameW", ctypes.c_int, w.UINT, w.LPWSTR, ctypes.c_int),
    ("RegisterClipboardFormatW", w.UINT, w.LPCWSTR),
    ("GetClipboardData", w.HANDLE, w.UINT),
    ("SetClipboardData", w.HANDLE, w.UINT, w.HANDLE),
    ("GetClipboardSequenceNumber", w.DWORD),
    ("SetWindowsHookExW", w.HANDLE, ctypes.c_int, HOOKPROC, w.HINSTANCE, w.DWORD),
    ("UnhookWindowsHookEx", w.BOOL, w.HANDLE),
    ("CallNextHookEx", LRESULT, w.HANDLE, ctypes.c_int, w.WPARAM, w.LPARAM),
    ("GetMessageW", ctypes.c_int, ctypes.POINTER(w.MSG), w.HWND, w.UINT, w.UINT),
    ("PostThreadMessageW", w.BOOL, w.DWORD, w.UINT, w.WPARAM, w.LPARAM),
    ("PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM),
)
declare(
    kernel32,
    ("GetTickCount", w.DWORD),
    ("GetCurrentThreadId", w.DWORD),
    ("GetModuleHandleW", w.HMODULE, w.LPCWSTR),
    ("GlobalAlloc", w.HGLOBAL, w.UINT, ctypes.c_size_t),
    ("GlobalFree", w.HGLOBAL, w.HGLOBAL),
    ("GlobalSize", ctypes.c_size_t, w.HGLOBAL),
    ("GlobalLock", ctypes.c_void_p, w.HGLOBAL),
    ("GlobalUnlock", w.BOOL, w.HGLOBAL),
    ("CreateJobObjectW", w.HANDLE, w.LPVOID, w.LPCWSTR),
    ("SetInformationJobObject", w.BOOL, w.HANDLE, ctypes.c_int, w.LPVOID, w.DWORD),
    ("QueryInformationJobObject", w.BOOL, w.HANDLE, ctypes.c_int, w.LPVOID, w.DWORD, w.LPVOID),
    ("AssignProcessToJobObject", w.BOOL, w.HANDLE, w.HANDLE),
    ("TerminateJobObject", w.BOOL, w.HANDLE, w.UINT),
    ("CloseHandle", w.BOOL, w.HANDLE),
    ("CreateToolhelp32Snapshot", w.HANDLE, w.DWORD, w.DWORD),
    ("Process32FirstW", w.BOOL, w.HANDLE, ctypes.POINTER(PROCESSENTRY32W)),
    ("Process32NextW", w.BOOL, w.HANDLE, ctypes.POINTER(PROCESSENTRY32W)),
)


def windows_error():
    return ctypes.WinError(ctypes.get_last_error())


def be_dpi_aware():
    """Each screen in its own pixels (per monitor, version 2). To call before any window is made."""
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


# --- Keyboard and mouse ------------------------------------------------------------------------

NAMED_KEYS = {"ctrl": 0xA2, "shift": 0xA0, "alt": 0xA4, "enter": 0x0D, "escape": 0x1B, "space": 0x20}
PLACE_LEFT_OF_ONE = 0x29  # scan code: the same place on every keyboard
MODIFIERS = {"alt": 1, "ctrl": 2, "shift": 4}
MOUSE_FLAGS = {"left": (0x02, 0x04), "right": (0x08, 0x10), "middle": (0x20, 0x40)}

_keys_down = []
_buttons_down = []


def virtual_key(name):
    """Windows' number of a key: `ctrl`, `f7`, `h`, `left_of_one`…"""
    if name == "left_of_one":
        return user32.MapVirtualKeyW(PLACE_LEFT_OF_ONE, 1)
    if name in NAMED_KEYS:
        return NAMED_KEYS[name]
    if re.fullmatch(r"f([1-9]|1[0-2])", name):
        return 0x6F + int(name[1:])
    if re.fullmatch(r"[a-z0-9]", name):
        return ord(name.upper())
    raise ValueError(f"unknown key: {name}")


def _send(one):
    if user32.SendInput(1, ctypes.byref(one), ctypes.sizeof(INPUT)) != 1:
        raise windows_error()


def _send_key(name, up):
    key = virtual_key(name)
    scan = user32.MapVirtualKeyW(key, 4)
    extended = 1 if scan >> 8 == 0xE0 else 0
    one = INPUT(type=1)
    one.u.ki = KEYBDINPUT(key, scan & 0xFF, extended | (2 if up else 0), 0, 0)
    _send(one)


def key_down(name):
    _keys_down.append(name)
    _send_key(name, up=False)


def key_up(name):
    _send_key(name, up=True)
    if name in _keys_down:
        _keys_down.remove(name)


def repeat(name):
    """What the keyboard sends again and again while a key is held."""
    _send_key(name, up=False)


def press(combination, hold=0.1, pause=time.sleep):
    """`press("shift+left_of_one")`: down in order, held, up in the other order.

    Answers when the last key went down.
    """
    names = combination.split("+")
    try:
        for name in names:
            pause(0.01)
            key_down(name)
        down_at = time.time()
        pause(hold)
    finally:
        for name in reversed(names):
            key_up(name)
    return down_at


def is_held(name):
    """Whether Windows takes this key for held, whoever pressed it."""
    return user32.GetAsyncKeyState(virtual_key(name)) < 0


def _send_mouse(flags, x=0, y=0):
    one = INPUT(type=0)
    one.u.mi = MOUSEINPUT(x, y, 0, flags, 0, 0)
    _send(one)


def move_to(x, y):
    """Moves the cursor to a pixel of the screen, as a mouse does."""
    left, top, width, height = (user32.GetSystemMetrics(index) for index in (76, 77, 78, 79))
    # Windows counts 65,536 steps across all the screens, and rounds down.
    steps = [-(-(at - start) * 65536 // length) for at, start, length in ((x, left, width), (y, top, height))]
    _send_mouse(0x0001 | 0x8000 | 0x4000, *steps)


def mouse_down(button="left"):
    _buttons_down.append(button)
    _send_mouse(MOUSE_FLAGS[button][0])


def mouse_up(button="left"):
    _send_mouse(MOUSE_FLAGS[button][1])
    if button in _buttons_down:
        _buttons_down.remove(button)


def click(button="left", hold=0.03, pause=time.sleep):
    mouse_down(button)
    try:
        pause(hold)
    finally:
        mouse_up(button)


def release_all():
    """Releases what this program still holds, and what the app left down: no key may stay stuck."""
    for name in ("shift", "ctrl", "alt"):
        if name not in _keys_down and is_held(name):
            _send_key(name, up=True)
    for name in reversed(_keys_down[:]):
        key_up(name)
    for button in _buttons_down[:]:
        mouse_up(button)


def cursor():
    at = w.POINT()
    user32.GetCursorPos(ctypes.byref(at))
    return at.x, at.y


def _key_numbers(combination):
    *modifiers, key = combination.split("+")
    return sum(MODIFIERS[name] for name in modifiers) | 0x4000, virtual_key(key)


@contextmanager
def another_program_has(combination):
    """Takes this key, as another program would."""
    if not user32.RegisterHotKey(None, 2, *_key_numbers(combination)):
        raise windows_error()
    try:
        yield
    finally:
        user32.UnregisterHotKey(None, 2)


def hotkey_is_free(combination):
    """Whether Windows gives this key to another program than the one that may hold it now."""
    if user32.RegisterHotKey(None, 1, *_key_numbers(combination)):
        user32.UnregisterHotKey(None, 1)
        return True
    if ctypes.get_last_error() == 1409:  # ERROR_HOTKEY_ALREADY_REGISTERED
        return False
    raise windows_error()


# --- Windows and screens -----------------------------------------------------------------------


def title_of(hwnd):
    text = ctypes.create_unicode_buffer(256)
    user32.GetWindowTextW(hwnd, text, len(text))
    return text.value


def class_of(hwnd):
    text = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(hwnd, text, len(text))
    return text.value


def rect_of(hwnd):
    edges = w.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(edges))
    return Rect(edges.left, edges.top, edges.right, edges.bottom)


def is_visible(hwnd):
    return bool(user32.IsWindowVisible(hwnd))


def describe(hwnd):
    style = user32.GetWindowLongPtrW(hwnd, -20)
    return Window(
        hwnd,
        title_of(hwnd),
        class_of(hwnd),
        rect_of(hwnd),
        is_visible(hwnd),
        topmost=bool(style & 0x8),
        transparent=bool(style & 0x20),
        noactivate=bool(style & 0x08000000),
        scale=(user32.GetDpiForWindow(hwnd) or 96) / 96,
    )


def windows_of(pid):
    """The top-level windows of a program, shown or not."""
    found = []

    @ENUMPROC
    def look(hwnd, _):
        owner = w.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid:
            found.append(hwnd)
        return True

    user32.EnumWindows(look, 0)
    return [describe(hwnd) for hwnd in found]


def foreground():
    return user32.GetForegroundWindow() or 0


def force_foreground(hwnd, tries=5):
    """Puts a window in front although another program has the keyboard; says whether it worked."""
    mine = kernel32.GetCurrentThreadId()
    for attempt in range(tries):
        if foreground() == hwnd:
            return True
        theirs = user32.GetWindowThreadProcessId(foreground(), None)
        joined = theirs not in (0, mine) and user32.AttachThreadInput(mine, theirs, True)
        try:
            if attempt:  # Windows lets a program take the front while Alt is held
                key_down("alt")
            user32.BringWindowToTop(hwnd)
            user32.SetForegroundWindow(hwnd)
        finally:
            if attempt:
                key_up("alt")
            if joined:
                user32.AttachThreadInput(mine, theirs, False)
        time.sleep(0.05)
    return foreground() == hwnd


def primary_screen():
    return Rect(0, 0, user32.GetSystemMetrics(0), user32.GetSystemMetrics(1))


def screen_at(x, y):
    """The whole screen this pixel is on."""
    about = MONITORINFO(cbSize=ctypes.sizeof(MONITORINFO))
    user32.GetMonitorInfoW(user32.MonitorFromPoint(w.POINT(x, y), 2), ctypes.byref(about))
    edges = about.rcMonitor
    return Rect(edges.left, edges.top, edges.right, edges.bottom)


def screenshot(rect, path=None):
    """What the screen shows inside `rect`, transparent windows included."""
    picture = ImageGrab.grab(tuple(rect), include_layered_windows=True, all_screens=True)
    if path:
        picture.save(path)
    return picture


# --- Clipboard ---------------------------------------------------------------------------------

# Formats that are not a block of memory (bitmaps, metafiles, palettes, what a program draws itself).
NOT_MEMORY = {2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E}
# They point to a program that may be gone: nothing could be read through them.
NOT_KEPT = {"DataObject", "Ole Private Data"}
# Parent of the windows that only receive messages.
ONLY_FOR_MESSAGES = w.HWND(-3)


@contextmanager
def open_clipboard(owner=None, tries=20):
    for _ in range(tries):
        if user32.OpenClipboard(owner):
            break
        time.sleep(0.01)
    else:
        raise OSError("the clipboard is busy in another program")
    try:
        yield
    finally:
        user32.CloseClipboard()


@contextmanager
def own_clipboard():
    """The clipboard, opened for a window of ours that nobody sees.

    Opened for no window, Windows lets another program open it meanwhile, and nothing can be put on it.
    """
    window = user32.CreateWindowExW(0, "STATIC", None, 0, 0, 0, 0, 0, ONLY_FOR_MESSAGES, None, None, None)
    if not window:
        raise windows_error()
    try:
        with open_clipboard(window, tries=100):
            yield
    finally:
        user32.DestroyWindow(window)  # what it put on the clipboard stays


def put_on_clipboard(kind, data):
    """Adds one format to the clipboard, opened and emptied by the caller."""
    block = kernel32.GlobalAlloc(GMEM_MOVEABLE, len(data))
    if not block:
        raise windows_error()
    ctypes.memmove(kernel32.GlobalLock(block), data, len(data))
    kernel32.GlobalUnlock(block)
    if not user32.SetClipboardData(kind, block):  # Windows owns the block once it took it
        kernel32.GlobalFree(block)
        raise windows_error()


def clipboard_sequence():
    """Changes each time something is copied."""
    return user32.GetClipboardSequenceNumber()


class ClipboardCopy:
    """What the clipboard held. In memory only: never write or print it."""

    def __init__(self):
        self._formats = []
        with own_clipboard():
            kind = user32.EnumClipboardFormats(0)
            while kind:
                self._keep(kind)
                kind = user32.EnumClipboardFormats(kind)
        self._sequence = clipboard_sequence()

    def _keep(self, kind):
        name = ctypes.create_unicode_buffer(80)
        user32.GetClipboardFormatNameW(kind, name, len(name))
        if kind in NOT_MEMORY or 0x200 <= kind <= 0x3FF or name.value in NOT_KEPT:
            return
        block = user32.GetClipboardData(kind)
        size = kernel32.GlobalSize(block) if block else 0
        start = kernel32.GlobalLock(block) if size else None
        if start:
            self._formats.append((kind, ctypes.string_at(start, size)))
            kernel32.GlobalUnlock(block)

    def restore(self):
        if clipboard_sequence() == self._sequence:
            return
        with own_clipboard():
            user32.EmptyClipboard()
            for kind, data in self._formats:
                put_on_clipboard(kind, data)


# --- Programs ----------------------------------------------------------------------------------


def programs_named(names):
    """The numbers of the running programs whose file has one of these names, in small letters."""
    found = []
    one = PROCESSENTRY32W(dwSize=ctypes.sizeof(PROCESSENTRY32W))
    every = kernel32.CreateToolhelp32Snapshot(0x2, 0)
    more = kernel32.Process32FirstW(every, ctypes.byref(one))
    while more:
        if one.szExeFile.lower() in names:
            found.append(one.th32ProcessID)
        more = kernel32.Process32NextW(every, ctypes.byref(one))
    kernel32.CloseHandle(every)
    return found


class ProgramTree:
    """A program and those it starts: they end together, even when this bench is killed."""

    def __init__(self, process):
        self._job = kernel32.CreateJobObjectW(None, None)
        limits = JOBLIMITS(LimitFlags=0x2000)  # closed with the last handle on it: this one
        if not (
            kernel32.SetInformationJobObject(self._job, 9, ctypes.byref(limits), ctypes.sizeof(limits))
            and kernel32.AssignProcessToJobObject(self._job, int(process._handle))
        ):
            error = windows_error()
            process.kill()
            raise error

    def alive(self):
        counts = JOBCOUNTS()
        kernel32.QueryInformationJobObject(self._job, 1, ctypes.byref(counts), ctypes.sizeof(counts), None)
        return counts.active

    def busy(self):
        """Seconds of processor they used together since they started."""
        counts = JOBCOUNTS()
        kernel32.QueryInformationJobObject(self._job, 1, ctypes.byref(counts), ctypes.sizeof(counts), None)
        return (counts.times[0] + counts.times[1]) / 1e7

    def end(self, wait=5):
        kernel32.TerminateJobObject(self._job, 1)
        end = time.monotonic() + wait
        while self.alive() and time.monotonic() < end:
            time.sleep(0.05)
        kernel32.CloseHandle(self._job)


# --- The person at the PC ----------------------------------------------------------------------


def seconds_since_input():
    """Since the last input of any kind, the ones of this bench included."""
    last = LASTINPUTINFO(cbSize=ctypes.sizeof(LASTINPUTINFO))
    user32.GetLastInputInfo(ctypes.byref(last))
    return ((kernel32.GetTickCount() - last.dwTime) & 0xFFFFFFFF) / 1000


def is_locked():
    """Whether Windows shows its lock screen: no key would reach a program."""
    shown = user32.OpenInputDesktop(0, False, 0x0100)
    if shown:
        user32.CloseDesktop(shown)
    return not shown


class Guard:
    """Notes when a real key, button or mouse moved. Only when: never which one, nor where."""

    # Hook, place of its flags, flags of an input sent by a program.
    HOOKS = ((13, 8, 0x12), (14, 12, 0x03))

    def __init__(self):
        self.touched_at = time.monotonic() - seconds_since_input()
        self._ready = threading.Event()
        self._thread_id = 0
        self._works = False
        self._thread = threading.Thread(target=self._run, daemon=True)

    def start(self):
        self._thread.start()
        self._ready.wait(5)
        if not self._works:
            raise OSError("the guard could not start: the bench would not see you use the PC")
        return self

    def stop(self):
        user32.PostThreadMessageW(self._thread_id, 0x0012, 0, 0)  # WM_QUIT
        self._thread.join(2)

    def idle(self):
        """Seconds since the last real input."""
        return time.monotonic() - self.touched_at

    def _hook(self, flags_at, injected):
        @HOOKPROC
        def note(code, message, about):
            if code == 0 and not w.DWORD.from_address(about + flags_at).value & injected:
                self.touched_at = time.monotonic()
            return user32.CallNextHookEx(None, code, message, about)

        return note

    def _run(self):
        self._thread_id = kernel32.GetCurrentThreadId()
        notes = [(kind, self._hook(flags_at, injected)) for kind, flags_at, injected in self.HOOKS]
        module = kernel32.GetModuleHandleW(None)
        hooks = [user32.SetWindowsHookExW(kind, note, module, 0) for kind, note in notes]
        self._works = all(hooks)
        self._ready.set()
        message = w.MSG()
        while self._works and user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            pass
        for hook in filter(None, hooks):
            user32.UnhookWindowsHookEx(hook)
