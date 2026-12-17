"""Windows-only helpers for dictate.py, ctypes only (works on x64 and ARM64 Python):
a low-level keyboard hook, key-state and focus queries, clipboard transactions, SendInput, a single-instance lock."""
import ctypes
import threading
import time
from ctypes import wintypes as W

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

LRESULT = ctypes.c_ssize_t
ULONG_PTR = ctypes.c_size_t
WH_KEYBOARD_LL = 13
WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_QUIT = 0x100, 0x101, 0x104, 0x105, 0x12
LLKHF_INJECTED = 0x10
# dwExtraInfo on every key we send ourselves, so the hook can skip exactly those. Other injected keys are kept:
# remote desktop (Chrome Remote Desktop, AnyDesk ...) and keyboard-sharing tools deliver real typing as injected.
OWN_INPUT = 0x534F5249  # 'SORI'
VK_RCONTROL, VK_CONTROL, VK_V, VK_RETURN = 0xA3, 0x11, 0x56, 0x0D
# every modifier, left and right: Shift, Ctrl, Alt, Win
MODIFIERS = (0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C)


class KBDLLHOOKSTRUCT(ctypes.Structure):
    _fields_ = [("vkCode", W.DWORD), ("scanCode", W.DWORD), ("flags", W.DWORD), ("time", W.DWORD),
                ("dwExtraInfo", ULONG_PTR)]


def _sig(dll, name, args, res):
    f = getattr(dll, name)
    f.argtypes, f.restype = args, res


HOOKPROC = ctypes.WINFUNCTYPE(LRESULT, ctypes.c_int, W.WPARAM, W.LPARAM)
_sig(user32, "SetWindowsHookExW", [ctypes.c_int, HOOKPROC, W.HINSTANCE, W.DWORD], W.HHOOK)
_sig(user32, "CallNextHookEx", [W.HHOOK, ctypes.c_int, W.WPARAM, W.LPARAM], LRESULT)
_sig(user32, "UnhookWindowsHookEx", [W.HHOOK], W.BOOL)
_sig(user32, "GetMessageW", [ctypes.POINTER(W.MSG), W.HWND, W.UINT, W.UINT], W.BOOL)
_sig(user32, "PostThreadMessageW", [W.DWORD, W.UINT, W.WPARAM, W.LPARAM], W.BOOL)
_sig(user32, "GetAsyncKeyState", [ctypes.c_int], ctypes.c_short)
_sig(user32, "GetForegroundWindow", [], W.HWND)
_sig(user32, "GetWindowTextW", [W.HWND, W.LPWSTR, ctypes.c_int], ctypes.c_int)
_sig(user32, "GetWindowThreadProcessId", [W.HWND, ctypes.POINTER(W.DWORD)], W.DWORD)
_sig(kernel32, "GetModuleHandleW", [W.LPCWSTR], W.HMODULE)
_sig(kernel32, "GetCurrentThread", [], W.HANDLE)
_sig(kernel32, "SetThreadPriority", [W.HANDLE, ctypes.c_int], W.BOOL)
_sig(kernel32, "CloseHandle", [W.HANDLE], W.BOOL)


class KeyHook:
    """Calls on_event(kind, vk, t) with kind 'down' / 'up' for every key, except the ones we send ourselves
    (marked OWN_INPUT; so our own Ctrl+V never re-triggers anything). ignore_injected=False keeps those too. Keys are
    passed on to Windows unchanged, unless on_event returns True: then Windows never sees that key event.
    scan=True: on_event(kind, vk, t, scan_code).
    The callback runs on the hook thread and must return fast (Windows silently removes hooks that take longer
    than LowLevelHooksTimeout): just queue the event. The hook thread runs at high priority for the same reason."""

    def __init__(self, on_event, ignore_injected=True, scan=False):
        self.on_event, self.ignore_injected, self.scan = on_event, ignore_injected, scan
        self._proc = HOOKPROC(self._hook)  # keep a reference: the C side only holds a raw pointer
        self._tid = None
        self._thread = None
        self._ready = threading.Event()
        self.error = None

    def _hook(self, code, wparam, lparam):
        if code == 0:
            k = ctypes.cast(lparam, ctypes.POINTER(KBDLLHOOKSTRUCT))[0]
            if not (self.ignore_injected and k.flags & LLKHF_INJECTED and k.dwExtraInfo == OWN_INPUT):
                kind = "down" if wparam in (WM_KEYDOWN, WM_SYSKEYDOWN) else "up"
                try:
                    if self.on_event(kind, k.vkCode, time.perf_counter(), *((k.scanCode,) if self.scan else ())):
                        return 1  # kept from Windows
                except Exception:
                    pass
        return user32.CallNextHookEx(None, code, wparam, lparam)

    def _run(self):
        self._tid = kernel32.GetCurrentThreadId()
        kernel32.SetThreadPriority(kernel32.GetCurrentThread(), 2)  # THREAD_PRIORITY_HIGHEST
        h = user32.SetWindowsHookExW(WH_KEYBOARD_LL, self._proc, kernel32.GetModuleHandleW(None), 0)
        if not h:
            self.error = ctypes.WinError(ctypes.get_last_error())
            self._ready.set()
            return
        self._ready.set()
        msg = W.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:  # 0 = WM_QUIT, -1 = error
            pass
        user32.UnhookWindowsHookEx(h)

    def start(self):
        self._thread = threading.Thread(target=self._run, daemon=True, name="keyhook")
        self._thread.start()
        if not self._ready.wait(5):
            raise RuntimeError("keyboard hook did not start")
        if self.error:
            raise self.error
        return self

    def stop(self):
        if self._tid:
            user32.PostThreadMessageW(self._tid, WM_QUIT, 0, 0)
            if self._thread:
                self._thread.join(1)


_psapi = ctypes.WinDLL("psapi", use_last_error=True)
_sig(_psapi, "EmptyWorkingSet", [W.HANDLE], W.BOOL)
_sig(kernel32, "GetCurrentProcess", [], W.HANDLE)


class _PowerStatus(ctypes.Structure):
    _fields_ = [("ACLineStatus", ctypes.c_ubyte), ("BatteryFlag", ctypes.c_ubyte), ("BatteryLifePercent", ctypes.c_ubyte),
                ("SystemStatusFlag", ctypes.c_ubyte), ("BatteryLifeTime", W.DWORD), ("BatteryFullLifeTime", W.DWORD)]


_sig(kernel32, "GetSystemPowerStatus", [ctypes.c_void_p], W.BOOL)


def on_ac_power():
    """False only when Windows says the PC runs on battery (desktops report AC or unknown)."""
    s = _PowerStatus()
    return not kernel32.GetSystemPowerStatus(ctypes.byref(s)) or s.ACLineStatus != 0


def trim_memory():
    """Let Windows take back the RAM pages this process is not using right now (they are paged back in on use).
    Used in GPU mode: the CUDA libraries leave large start-up pages in RAM that inference never reads again."""
    return bool(_psapi.EmptyWorkingSet(kernel32.GetCurrentProcess()))


def key_down(vk):
    """Physical state of a key right now. Reads as up while another desktop (lock screen, UAC) has the input."""
    return bool(user32.GetAsyncKeyState(vk) & 0x8000)


def modifiers_down(exclude=()):
    return [vk for vk in MODIFIERS if vk not in exclude and key_down(vk)]


VK_HANGUL, VK_HANJA = 0x15, 0x19
# On Korean 103/106-key keyboards the keys of their own for these two (scan codes 0xF2 / 0xF1) send no key-up at all:
# only downs, auto-repeating while held, and the async key state stays "down" for good.
NO_UP_KEYS = (VK_HANGUL, VK_HANJA)
NO_UP_SCANS = (0xF2, 0xF1)


def key_repeat():
    """Keyboard auto-repeat from the Windows settings: (delay before the first repeat, time between repeats), s."""
    d, s = W.UINT(1), W.DWORD(31)
    user32.SystemParametersInfoW(0x0016, 0, ctypes.byref(d), 0)  # SPI_GETKEYBOARDDELAY: 0..3 = 250..1000 ms
    user32.SystemParametersInfoW(0x000A, 0, ctypes.byref(s), 0)  # SPI_GETKEYBOARDSPEED: 0..31 = ~2.5..30 per s
    return 0.25 * (min(d.value, 3) + 1), 1.0 / (2.5 + min(s.value, 31) * 27.5 / 31)

# keys whose lone press+release does something (menu bar, Start menu): mask the release when we used them
MENU_KEYS = (0x12, 0xA4, 0xA5, 0x5B, 0x5C)
_NAMES = {0xA3: "오른쪽 Ctrl", 0xA2: "왼쪽 Ctrl", 0xA5: "오른쪽 Alt", 0xA4: "왼쪽 Alt", 0xA1: "오른쪽 Shift",
          0xA0: "왼쪽 Shift", 0x5B: "왼쪽 Win", 0x5C: "오른쪽 Win", 0x14: "Caps Lock", 0x91: "Scroll Lock",
          0x13: "Pause", 0x2D: "Insert", 0x24: "Home", 0x23: "End", 0x21: "Page Up", 0x22: "Page Down",
          VK_HANGUL: "한/영", VK_HANJA: "한자", 0x5D: "메뉴 키", 0x2C: "Print Screen"}
_NAMES.update({0x70 + i: f"F{i + 1}" for i in range(24)})


def key_name(vk):
    return _NAMES.get(vk, f"키 0x{vk:02X}")


def hotkey_ok(vk):
    """Keys that may serve as the hold-to-talk key: not ones that type something while held."""
    typing = (0x08, 0x09, 0x0D, 0x1B, 0x20, 0x2E) + tuple(range(0x25, 0x29))  # BS Tab Enter Esc Space Del arrows
    printable = range(0x30, 0x5B), range(0x60, 0x70), range(0xBA, 0xE3)  # digits, letters, numpad, OEM
    return not (vk in typing or any(vk in r for r in printable) or vk in (0x01, 0x02, 0x04, 0x05, 0x06))


# ---------------------------------------------------------------- focus
class GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", W.DWORD), ("flags", W.DWORD), ("hwndActive", W.HWND), ("hwndFocus", W.HWND),
                ("hwndCapture", W.HWND), ("hwndMenuOwner", W.HWND), ("hwndMoveSize", W.HWND),
                ("hwndCaret", W.HWND), ("rcCaret", W.RECT)]


_sig(user32, "GetGUIThreadInfo", [W.DWORD, ctypes.POINTER(GUITHREADINFO)], W.BOOL)


def focus_target():
    """(foreground window, focused control) — the place SendInput will type into. Browsers and Electron apps use one
    window for the whole page, so a different text field inside the same page cannot be told apart."""
    fg = user32.GetForegroundWindow()
    if not fg:
        return None
    gti = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
    tid = user32.GetWindowThreadProcessId(fg, None)
    focus = gti.hwndFocus if tid and user32.GetGUIThreadInfo(tid, ctypes.byref(gti)) else None
    return (fg or 0, focus or 0)


def window_title(hwnd=None):
    hwnd = hwnd or user32.GetForegroundWindow()
    buf = ctypes.create_unicode_buffer(256)
    user32.GetWindowTextW(hwnd, buf, 256)
    return buf.value


def foreground_title():
    return window_title()


# ---------------------------------------------------------------- SendInput
INPUT_KEYBOARD, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE = 1, 0x2, 0x4


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", W.WORD), ("wScan", W.WORD), ("dwFlags", W.DWORD), ("time", W.DWORD),
                ("dwExtraInfo", ULONG_PTR)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", W.LONG), ("dy", W.LONG), ("mouseData", W.DWORD), ("dwFlags", W.DWORD), ("time", W.DWORD),
                ("dwExtraInfo", ULONG_PTR)]


class _INPUTUNION(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]  # MOUSEINPUT sets the size: INPUT is 40 bytes on 64-bit


class INPUT(ctypes.Structure):
    _fields_ = [("type", W.DWORD), ("u", _INPUTUNION)]


_sig(user32, "SendInput", [W.UINT, ctypes.POINTER(INPUT), ctypes.c_int], W.UINT)


class InputBlocked(Exception):
    """SendInput was refused, e.g. the target runs as administrator (UIPI) or the screen is locked."""


def _key(vk=0, scan=0, flags=0):
    i = INPUT(type=INPUT_KEYBOARD)
    i.u.ki = KEYBDINPUT(vk, scan, flags, 0, OWN_INPUT)
    return i


def _send(events):
    arr = (INPUT * len(events))(*events)
    n = user32.SendInput(len(events), arr, ctypes.sizeof(INPUT))
    if n != len(events):
        raise InputBlocked(f"SendInput {n}/{len(events)}")


def tap_key(vk):
    _send([_key(vk), _key(vk, flags=KEYEVENTF_KEYUP)])


def mask_menu_key():
    """Sent while Alt / Win is held for dictation, so releasing it opens no menu bar / Start menu (the same
    trick AutoHotkey uses: an unassigned key in between makes Windows treat the release as part of a combination)."""
    tap_key(0xE8)


def send_ctrl_v():
    _send([_key(VK_CONTROL), _key(VK_V), _key(VK_V, flags=KEYEVENTF_KEYUP), _key(VK_CONTROL, flags=KEYEVENTF_KEYUP)])


def type_unicode(text, still_ok=None, batch=100):
    """Type text as Unicode key events (no clipboard). Characters outside the BMP go as UTF-16 surrogate pairs.
    still_ok() is called before every batch of `batch` characters; typing stops (returns False) when it says no."""
    units = text.encode("utf-16-le")
    codes = [int.from_bytes(units[i:i + 2], "little") for i in range(0, len(units), 2)]
    for i in range(0, len(codes), batch):
        if still_ok and not still_ok():
            return False
        ev = []
        for c in codes[i:i + batch]:
            if c == 0x0A:  # newline -> Enter
                ev += [_key(VK_RETURN), _key(VK_RETURN, flags=KEYEVENTF_KEYUP)]
            else:
                ev += [_key(0, c, KEYEVENTF_UNICODE), _key(0, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
        _send(ev)
    return True


# ---------------------------------------------------------------- clipboard
CF_TEXT, CF_BITMAP, CF_OEMTEXT, CF_DIB, CF_UNICODETEXT, CF_HDROP, CF_LOCALE, CF_DIBV5 = 1, 2, 7, 8, 13, 15, 16, 17
GMEM_MOVEABLE = 0x2
for f, a, r in [("OpenClipboard", [W.HWND], W.BOOL), ("CloseClipboard", [], W.BOOL), ("EmptyClipboard", [], W.BOOL),
                ("EnumClipboardFormats", [W.UINT], W.UINT), ("GetClipboardData", [W.UINT], W.HANDLE),
                ("SetClipboardData", [W.UINT, W.HANDLE], W.HANDLE), ("RegisterClipboardFormatW", [W.LPCWSTR], W.UINT),
                ("GetClipboardFormatNameW", [W.UINT, W.LPWSTR, ctypes.c_int], ctypes.c_int),
                ("GetClipboardSequenceNumber", [], W.DWORD), ("GetClipboardOwner", [], W.HWND)]:
    _sig(user32, f, a, r)
for f, a, r in [("GlobalAlloc", [W.UINT, ctypes.c_size_t], W.HGLOBAL), ("GlobalLock", [W.HGLOBAL], W.LPVOID),
                ("GlobalUnlock", [W.HGLOBAL], W.BOOL), ("GlobalSize", [W.HGLOBAL], ctypes.c_size_t),
                ("GlobalFree", [W.HGLOBAL], W.HGLOBAL)]:
    _sig(kernel32, f, a, r)
_sig(user32, "CreateWindowExW", [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                 ctypes.c_int, W.HWND, W.HMENU, W.HINSTANCE, W.LPVOID], W.HWND)

# Formats we can copy as plain memory and put back faithfully. CF_TEXT/CF_OEMTEXT/CF_BITMAP are synthesised by
# Windows from CF_UNICODETEXT/CF_DIB, so they are allowed on the clipboard but not copied. Anything else
# (Office/OLE objects, private or GDI formats, delayed rendering of exotic formats) -> we do not touch the clipboard.
_COPY_STD = {CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT, CF_LOCALE, CF_DIB, CF_DIBV5, CF_HDROP}
_SYNTH_STD = {CF_BITMAP}  # fine only when CF_DIB / CF_DIBV5 is there too (Windows makes one from the other)
_COPY_NAMED = {"HTML Format", "Rich Text Format", "PNG", "image/png", "text/html", "text/_moz_htmlcontext",
               "text/x-moz-url-priv", "Chromium internal source URL", "Chromium internal source RFH token",
               "FileName", "FileNameW", "Preferred DropEffect", "ExcludeClipboardContentFromMonitorProcessing",
               "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "msvcp_text_conversion"}
MAX_SNAPSHOT = 32 << 20
HWND_MESSAGE = W.HWND(-3)
_owner = {"hwnd": None}


def _owner_hwnd():
    """A message-only window to own the clipboard (OpenClipboard(NULL) + EmptyClipboard leaves no owner, and
    SetClipboardData is then documented to fail)."""
    if not _owner["hwnd"]:
        _owner["hwnd"] = user32.CreateWindowExW(0, "STATIC", "voice_asr_clipboard", 0, 0, 0, 0, 0, HWND_MESSAGE,
                                                None, None, None)
    return _owner["hwnd"]


def _open_clipboard(tries=25):
    hwnd = _owner_hwnd()
    if not hwnd:
        return False
    for _ in range(tries):
        if user32.OpenClipboard(hwnd):
            return True
        time.sleep(0.02)
    return False


def _format_name(f):
    buf = ctypes.create_unicode_buffer(128)
    return buf.value if user32.GetClipboardFormatNameW(f, buf, 128) else ""


def _read(f):
    h = user32.GetClipboardData(f)
    if not h:
        return None
    n = kernel32.GlobalSize(h)
    p = kernel32.GlobalLock(h) if n else None
    if not p:
        return None
    try:
        return ctypes.string_at(p, n)
    finally:
        kernel32.GlobalUnlock(h)


def _hglobal(data):
    h = kernel32.GlobalAlloc(GMEM_MOVEABLE, max(1, len(data)))
    if not h:
        raise MemoryError("GlobalAlloc")
    p = kernel32.GlobalLock(h)
    if not p:
        kernel32.GlobalFree(h)
        raise MemoryError("GlobalLock")
    try:
        ctypes.memmove(p, data, len(data))
    finally:
        kernel32.GlobalUnlock(h)
    return h


def _snapshot_open():
    """With the clipboard open: [(format, bytes)] if every format on it can be restored, else None."""
    saved, total, fmts = [], 0, set()
    ctypes.set_last_error(0)
    f = user32.EnumClipboardFormats(0)
    while f:
        fmts.add(f)
        if f in _SYNTH_STD:
            pass
        elif f in _COPY_STD or _format_name(f) in _COPY_NAMED:
            data = _read(f)
            if data is None:
                return None
            total += len(data)
            if total > MAX_SNAPSHOT:
                return None
            saved.append((f, data))
        else:
            return None
        f = user32.EnumClipboardFormats(f)
    if ctypes.get_last_error():  # enumeration failed part-way
        return None
    if CF_BITMAP in fmts and not fmts & {CF_DIB, CF_DIBV5}:
        return None
    return saved


def _replace_open(items):
    """With the clipboard open: empty it and put items. All memory is allocated first, so a failure leaves it as is."""
    hs = []
    try:
        for f, data in items:
            hs.append((f, _hglobal(data)))
    except MemoryError:
        for _, h in hs:
            kernel32.GlobalFree(h)
        return False
    if not user32.EmptyClipboard():
        for _, h in hs:
            kernel32.GlobalFree(h)
        return False
    ok = True
    for f, h in hs:
        if not user32.SetClipboardData(f, h):  # on success Windows owns h
            kernel32.GlobalFree(h)
            ok = False
    return ok


def _text_items(text):
    zero = (0).to_bytes(4, "little")
    return [(CF_UNICODETEXT, (text + "\0").encode("utf-16-le")),
            # keep it out of Win+V history and cloud clipboard
            (user32.RegisterClipboardFormatW("ExcludeClipboardContentFromMonitorProcessing"), b"\0"),
            (user32.RegisterClipboardFormatW("CanIncludeInClipboardHistory"), zero),
            (user32.RegisterClipboardFormatW("CanUploadToCloudClipboard"), zero)]


_clip_lock = threading.Lock()


def paste_text(text, restore_after=0.45, still_ok=None, on_sent=None):
    """Paste text at the cursor with Ctrl+V and put the previous clipboard back, as one serialised transaction.
    Returns 'pasted', 'unsafe' (the clipboard holds something we cannot restore faithfully: nothing was touched,
    caller should type instead), 'moved' (still_ok() said no just before Ctrl+V: the old clipboard is back),
    or raises InputBlocked."""
    with _clip_lock:
        if not _open_clipboard():
            return "unsafe"
        try:
            saved = _snapshot_open()
            if saved is None:
                return "unsafe"
            if not _replace_open(_text_items(text)):
                _replace_open(saved)
                return "unsafe"
        finally:
            user32.CloseClipboard()
        try:
            if still_ok and not still_ok():
                return "moved"
            send_ctrl_v()
            if on_sent:
                on_sent()
            time.sleep(restore_after)  # the target reads the clipboard asynchronously
            return "pasted"
        finally:
            if _open_clipboard():
                try:
                    if _still_ours(text):
                        _replace_open(saved) if saved else user32.EmptyClipboard()
                finally:
                    user32.CloseClipboard()


def _still_ours(text):
    """With the clipboard open: is it still exactly what paste_text put there? Not judged by the sequence number,
    which Windows bumps again at CloseClipboard (synthesised formats), so it never matches. Whoever copies after
    us empties the clipboard, which makes them its owner, and/or changes the text."""
    if user32.GetClipboardOwner() != _owner_hwnd():
        return False
    cur = _read(CF_UNICODETEXT)
    return cur is not None and cur.decode("utf-16-le", errors="replace").split("\0", 1)[0] == text


def clipboard_set_text(text):
    """Leave text on the clipboard (no restore), kept out of clipboard history."""
    with _clip_lock:
        if not _open_clipboard():
            return False
        try:
            return _replace_open(_text_items(text))
        finally:
            user32.CloseClipboard()


def clipboard_get_text():
    with _clip_lock:
        if not _open_clipboard():
            return None
        try:
            data = _read(CF_UNICODETEXT)
        finally:
            user32.CloseClipboard()
    if data is None:
        return None
    return data.decode("utf-16-le", errors="replace").split("\0", 1)[0]


def clipboard_save():
    """Snapshot for tests / callers: [(format, bytes)], or None if it cannot be restored faithfully."""
    with _clip_lock:
        if not _open_clipboard():
            return None
        try:
            return _snapshot_open()
        finally:
            user32.CloseClipboard()


def clipboard_restore(saved):
    if saved is None:
        return
    with _clip_lock:
        if _open_clipboard():
            try:
                _replace_open(saved) if saved else user32.EmptyClipboard()
            finally:
                user32.CloseClipboard()


# ---------------------------------------------------------------- misc
_sig(kernel32, "CreateMutexW", [W.LPVOID, W.BOOL, W.LPCWSTR], W.HANDLE)
ERROR_ALREADY_EXISTS = 183


def single_instance(name):
    """A handle if no other process holds the named mutex (keep it alive), else None."""
    h = kernel32.CreateMutexW(None, False, name)
    if h and ctypes.get_last_error() == ERROR_ALREADY_EXISTS:
        kernel32.CloseHandle(h)
        return None
    return h


_sig(kernel32, "CreateEventW", [W.LPVOID, W.BOOL, W.BOOL, W.LPCWSTR], W.HANDLE)
_sig(kernel32, "OpenEventW", [W.DWORD, W.BOOL, W.LPCWSTR], W.HANDLE)
_sig(kernel32, "SetEvent", [W.HANDLE], W.BOOL)
_sig(kernel32, "WaitForSingleObject", [W.HANDLE, W.DWORD], W.DWORD)
_sig(user32, "AllowSetForegroundWindow", [W.DWORD], W.BOOL)


def named_event(name):
    """An auto-reset event another process can set with signal_event(name); wait on it with wait_event."""
    return kernel32.CreateEventW(None, False, False, name)


def signal_event(name):
    """Set the named event another process made (and let it come to the front); False if there is none."""
    h = kernel32.OpenEventW(0x2, False, name)  # EVENT_MODIFY_STATE
    if not h:
        return False
    try:
        user32.AllowSetForegroundWindow(0xFFFFFFFF)  # ASFW_ANY: its window may take the focus from us
        return bool(kernel32.SetEvent(h))
    finally:
        kernel32.CloseHandle(h)


def wait_event(h, ms=0xFFFFFFFF):
    """True when the event is set (it resets itself), False on time-out or error."""
    return kernel32.WaitForSingleObject(h, ms) == 0


# overlay window styles: never take focus, let clicks through, no taskbar button
GWL_EXSTYLE = -20
WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, WS_EX_TOPMOST = \
    0x80000, 0x20, 0x80, 0x8000000, 0x8
SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE, SWP_FRAMECHANGED = 0x1, 0x2, 0x4, 0x10, 0x20
_sig(user32, "GetWindowLongPtrW", [W.HWND, ctypes.c_int], ctypes.c_ssize_t)
_sig(user32, "SetWindowLongPtrW", [W.HWND, ctypes.c_int, ctypes.c_ssize_t], ctypes.c_ssize_t)
_sig(user32, "SetWindowPos", [W.HWND, W.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, W.UINT], W.BOOL)
_sig(user32, "GetParent", [W.HWND], W.HWND)


def make_overlay(hwnd):
    st = user32.GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
    user32.SetWindowLongPtrW(hwnd, GWL_EXSTYLE, st | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW
                             | WS_EX_NOACTIVATE | WS_EX_TOPMOST)
    user32.SetWindowPos(hwnd, None, 0, 0, 0, 0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED)
