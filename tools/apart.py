"""The whole program, windows and all, on a window station of its own: another desktop, another
clipboard, nothing seen or touched on the real one. What it cannot tell: how the screen looks and
how fast it is copied (there is no screen there).
  python tools/apart.py <OYShot.exe>"""
import ctypes, ctypes.wintypes as w, glob, os, shutil, struct, subprocess, sys, time

u, k, ps, g = ctypes.windll.user32, ctypes.windll.kernel32, ctypes.windll.psapi, ctypes.windll.gdi32
for f in (u.CreateWindowStationW, u.CreateDesktopW, u.FindWindowW, u.FindWindowExW, u.GetClipboardData, k.GlobalLock, k.OpenProcess):
    f.restype = ctypes.c_void_p
k.GlobalLock.argtypes = k.GlobalSize.argtypes = k.GlobalUnlock.argtypes = [ctypes.c_void_p]
k.GlobalSize.restype = ctypes.c_size_t
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
HOME = os.path.abspath("out/apart")
bad = 0


def check(what, ok):
    global bad
    bad += not ok
    print("ok  " if ok else "FAIL", what)


class SI(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("r", w.LPWSTR), ("desk", w.LPWSTR), ("title", w.LPWSTR)] + [(n, w.DWORD) for n in "abcdefgh"] + \
               [("show", w.WORD), ("r2", w.WORD), ("r3", ctypes.c_void_p), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]


class PI(ctypes.Structure):
    _fields_ = [("p", w.HANDLE), ("t", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


def find(name):
    return u.FindWindowW(name, None)


def post(h, msg, wp=0, lp=0):
    u.PostMessageW(ctypes.c_void_p(h), msg, ctypes.c_size_t(wp), ctypes.c_ssize_t(lp))


def until(f, s=4.0):
    t = time.perf_counter()
    while time.perf_counter() - t < s:
        r = f()
        if r:
            return r
        time.sleep(0.002)


def rect(h):
    r = w.RECT()
    u.GetWindowRect(ctypes.c_void_p(h), ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def memory(pid):
    class M(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "ws", "a", "b", "c", "e", "page", "peakpage", "private")]
    m, h = M(), k.OpenProcess(0x1010, False, pid)
    ps.GetProcessMemoryInfo(ctypes.c_void_p(h), ctypes.byref(m), ctypes.sizeof(M))
    return f"private {m.private / 1e6:.1f} MB, working set {m.ws / 1e6:.1f} MB, peak {m.peakpage / 1e6:.0f} MB"


def objects(pid):
    h = ctypes.c_void_p(k.OpenProcess(0x0400, False, pid))
    return u.GetGuiResources(h, 0), u.GetGuiResources(h, 1)


def clip():
    """The PNG and the bitmap in this station's clipboard."""
    out = {}
    if until(lambda: u.OpenClipboard(None), 1):
        for f in (u.RegisterClipboardFormatW("PNG"), 8):
            h = u.GetClipboardData(f)
            if h:
                out[f] = ctypes.string_at(k.GlobalLock(h), k.GlobalSize(h))
                k.GlobalUnlock(h)
        u.CloseClipboard()
    return list(out.values())


def text():
    s = ""
    if until(lambda: u.OpenClipboard(None), 1):
        h = u.GetClipboardData(13)
        if h:
            s = ctypes.wstring_at(k.GlobalLock(h))
            k.GlobalUnlock(h)
        u.CloseClipboard()
    return s


MOVE, DOWN, UP, KEY = 0x200, 0x201, 0x202, 0x100
xy = lambda x, y: (y & 0xFFFF) << 16 | (x & 0xFFFF)


def shoot(main):
    post(main, 0x312, 1)
    t = time.perf_counter()
    h = until(lambda: find("OYShot.Overlay"))
    return h, (time.perf_counter() - t) * 1000


def drag(h, a, b):
    post(h, MOVE, 0, xy(*a)); post(h, DOWN, 1, xy(*a))
    for i in range(1, 11):
        post(h, MOVE, 1, xy(a[0] + (b[0] - a[0]) * i // 10, a[1] + (b[1] - a[1]) * i // 10))
    post(h, UP, 0, xy(*b))


def click(h, x, y):
    drag(h, (x, y), (x, y))


def station():
    """This script moves to a window station of its own; what it starts there stays there."""
    # a key held on the real keyboard at the start would stay held there for good
    u.GetAsyncKeyState.restype = ctypes.c_short
    until(lambda: all(u.GetAsyncKeyState(v) >= 0 for v in (0x10, 0x11, 0x12)), 20)
    st = u.CreateWindowStationW(None, 0, 0x37F, None)  # a name of one's own needs an administrator
    assert st, k.GetLastError()
    name = ctypes.create_unicode_buffer(128)
    u.GetUserObjectInformationW(ctypes.c_void_p(st), 2, name, 256, None)
    assert u.SetProcessWindowStation(ctypes.c_void_p(st))
    d = u.CreateDesktopW("d", None, None, 0, 0x1FF, None)
    assert d and u.SetThreadDesktop(ctypes.c_void_p(d))
    return f"{name.value}\\d"


def main(exe):
    shutil.rmtree(HOME, ignore_errors=True)
    os.makedirs(HOME)
    open(f"{HOME}/settings.ini", "w", encoding="utf-8").write(f"folder={HOME}\\shots\nukrainian=1\nupdates=0\narea=0+0\nfull=0+0\n")
    os.environ["OYSHOT_HOME"] = HOME
    desk = station()
    si, pi = SI(), PI()
    si.cb, si.desk = ctypes.sizeof(SI), desk
    cmd = ctypes.create_unicode_buffer(f'"{os.path.abspath(exe)}" --tray --invented --quit-after 80')
    assert k.CreateProcessW(None, cmd, None, None, False, 0x08000000, None, None, ctypes.byref(si), ctypes.byref(pi))
    try:
        trial(exe, si, pi)
    finally:
        k.TerminateProcess(ctypes.c_void_p(pi.p), 0)


def trial(exe, si, pi):
    t = time.perf_counter()
    m = until(lambda: find("OYShot.Main"))
    print(f"     started in {(time.perf_counter() - t) * 1000:.0f} ms")
    time.sleep(2.8)
    print("     at rest:", memory(pi.pid), "GDI and USER objects", objects(pi.pid))

    h, ms = shoot(m)
    assert h, "no overlay"
    x0, y0, x1, y1 = rect(h)
    print(f"     overlay {x1 - x0}x{y1 - y0} at {x0},{y0} in {ms:.0f} ms")
    # an area on the monitor of 100 %: the second one stands at x 2560
    ax, ay = 2560 - x0 + 200, 0 - y0 + 200
    drag(h, (ax, ay), (ax + 599, ay + 399))
    post(h, KEY, ord("A")); drag(h, (ax + 50, ay + 50), (ax + 300, ay + 200)); post(h, KEY, ord("V"))
    post(h, KEY, 0x0D)
    check("Enter copied and closed", bool(until(lambda: not find("OYShot.Overlay"))))
    c = clip()
    check("the clipboard holds a PNG and a bitmap", len(c) == 2)
    if len(c) == 2:
        check("both 600x400", struct.unpack(">II", c[0][16:24]) == (600, 400) and struct.unpack("<ii", c[1][4:12]) == (600, 400))
        open(f"{HOME}/clipboard.png", "wb").write(c[0])

    time.sleep(1.7)
    print("     after one picture:", memory(pi.pid), objects(pi.pid))
    key = lambda n: (ax + 605 - n, ay + 400 + 73)  # keys of the bar, from its right end
    h, ms = shoot(m)
    drag(h, (ax, ay), (ax + 599, ay + 399)); click(h, *key(168))
    f = until(lambda: glob.glob(HOME + "/shots/*.png"))
    check("Save wrote a file", bool(f))
    check("a notice came", bool(until(lambda: find("OYShot.Toast"))))
    time.sleep(0.5)

    h, ms = shoot(m)
    check("the notice is gone from the next picture", not find("OYShot.Toast"))
    drag(h, (ax, ay), (ax + 599, ay + 399)); click(h, *key(140))
    p = until(lambda: find("OYShot.Pin"))
    check("a pinned picture stands where it was taken", bool(p) and rect(p) == (ax + x0, ay + y0, ax + x0 + 600, ay + y0 + 400))
    post(p, 0x20A, 120 << 16, xy(ax + x0 + 300, ay + y0 + 200)); time.sleep(0.2)
    r = rect(p)
    print("     with a pin:", memory(pi.pid), objects(pi.pid))
    check("the wheel made it larger", r[2] - r[0] == 660 and r[3] - r[1] == 440)
    post(p, KEY, 0x1B)
    check("Esc closed it", bool(until(lambda: not find("OYShot.Pin"))))

    h, ms = shoot(m)
    drag(h, (ax, ay), (ax + 599, ay + 399)); click(h, *key(112))
    check("reading answers", bool(until(lambda: find("OYShot.Toast"), 6)))
    words = text()
    check(f"the words are in the clipboard: {words[:40]!r}", "звичайним текстом" in words)


    # the arrow is taken back by its key and brought again from the menu under the dots
    h, ms = shoot(m)
    drag(h, (ax, ay), (ax + 599, ay + 399))
    post(h, KEY, ord("A")); drag(h, (ax + 50, ay + 50), (ax + 300, ay + 200)); click(h, *key(45))
    post(h, KEY, ord("V")); click(h, *key(306))
    menu = until(lambda: find("#32768"))
    check("the dots opened a menu", bool(menu))
    time.sleep(0.2)
    post(h, KEY, 0x28); post(h, KEY, 0x0D)
    check("the menu closed", bool(until(lambda: not find("#32768"))))
    time.sleep(0.2)
    post(h, KEY, 0x0D)
    until(lambda: not find("OYShot.Overlay"))
    c = clip()
    if c:
        import io
        from PIL import Image
        blue = sum(p == (0x0A, 0x64, 0xD8) for p in Image.open(io.BytesIO(c[0])).convert("RGB").get_flattened_data())
        check(f"the arrow came back: {blue} pixels of its colour", blue > 300)

    # the last line of the menu asks for a name
    h, ms = shoot(m)
    drag(h, (ax, ay), (ax + 599, ay + 399)); click(h, *key(306))
    until(lambda: find("#32768"))
    time.sleep(0.2)
    post(h, KEY, 0x26); post(h, KEY, 0x0D)
    ask = until(lambda: find("#32770"))
    check("Save as asked for a name", bool(ask))
    if ask:
        time.sleep(0.5)
        post(ask, 0x111, 2)
        check("Cancel leaves the picture where it was", bool(until(lambda: not find("#32770"))) and bool(find("OYShot.Overlay")))
    post(h, KEY, 0x1B)
    until(lambda: not find("OYShot.Overlay"))

    time.sleep(1.7)
    print("     after reading:", memory(pi.pid), objects(pi.pid))

    def settings():
        """A second copy hands its wish to the first."""
        si2, pi2 = SI(), PI()
        si2.cb, si2.desk = si.cb, si.desk
        k.CreateProcessW(None, ctypes.create_unicode_buffer(f'"{os.path.abspath(exe)}"'), None, None, False, 0x08000000, None, None, ctypes.byref(si2), ctypes.byref(pi2))
        return until(lambda: find("OYShot.Panel")), pi2
    s, pi2 = settings()
    check("a second start opened the settings of the first", bool(s))
    check("and left", k.WaitForSingleObject(ctypes.c_void_p(pi2.p), 3000) == 0)
    if s:
        # keys, Snipping Tool, folder, PNG, JPEG, pointer, notice, autostart, two languages, updates, the key beside the version, the cross
        for _ in range(6):
            post(s, KEY, 0x09)
        post(s, KEY, 0x20)
        check("Tab and Space chose JPEG", bool(until(lambda: "jpeg=1" in open(HOME + "/settings.ini", encoding="utf-8").read())))
        run = lambda: subprocess.run(["reg", "query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "OYShot"], capture_output=True, text=True).stdout
        was = run()
        for _ in range(3):
            post(s, KEY, 0x09)
        post(s, KEY, 0x20)
        turned = until(lambda: run() != was and (run() or " "))
        check("the switch turned autostart over: " + (turned or "").strip().split("REG_SZ")[-1].strip(), bool(turned))
        post(s, KEY, 0x20)
        check("and back", bool(until(lambda: run() == was)))
        for _ in range(6):
            post(s, KEY, 0x09)  # round to the first key
        post(s, KEY, 0x20); post(s, KEY, 0x77)
        check("a new key was caught", bool(until(lambda: "area=0+119" in open(HOME + "/settings.ini", encoding="utf-8").read())))
        post(s, KEY, 0x1B)
        check("Esc closed the settings", bool(until(lambda: not find("OYShot.Panel"))))
        s, _ = settings()
        post(s, 0x112, 0xF020)
        check("it goes down to the taskbar", bool(until(lambda: u.IsIconic(ctypes.c_void_p(s)))))
        post(s, 0x112, 0xF120)
        check("and up again", bool(until(lambda: not u.IsIconic(ctypes.c_void_p(s)))))
        post(s, 0x112, 0xF060)
        check("the taskbar closes it", bool(until(lambda: not find("OYShot.Panel"))))
        s, _ = settings()
        post(s, 0x104, 0x73, 1 << 29)
        check("Alt+F4 closes it", bool(until(lambda: not find("OYShot.Panel"))))

    post(m, 0x312, 2)
    j = until(lambda: glob.glob(HOME + "/shots/*.jpg"))
    check("the whole-screen key wrote a file", bool(j))
    if j:
        from PIL import Image
        time.sleep(0.3)
        check(f"of one monitor: {Image.open(j[0]).size}", Image.open(j[0]).size in ((2560, 1600), (1920, 1080)))
    print("     after the settings:", memory(pi.pid), objects(pi.pid))
    before, ms = objects(pi.pid), []
    for i in range(12):
        h, t = shoot(m)
        ms.append(round(t))
        drag(h, (ax, ay), (ax + 300 + i, ay + 200))
        post(h, KEY, 0x1B)
        until(lambda: not find("OYShot.Overlay"))
    time.sleep(2.2)
    print("     twelve more pictures, ms:", *ms)
    print("     after them:", memory(pi.pid), "objects", before, "to", objects(pi.pid))
    a, b = before, objects(pi.pid)
    check("nothing piles up", b[0] - a[0] < 12 and b[1] - a[1] < 12)
    check("still alive", k.WaitForSingleObject(ctypes.c_void_p(pi.p), 0) != 0)
    print(bad, "failed")


if __name__ == "__main__":
    main(sys.argv[1])
    sys.exit(bad)
