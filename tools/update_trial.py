"""An installed copy updates itself for real: installer, release page, signature, restart. All of it
under another name ("OY Shot Trial"), with a key made for this run, a release page on this computer
and windows on a desktop nobody sees. Needs Inno Setup 6 and `pip install cryptography`.
  python tools/update_trial.py"""
import ctypes, functools, glob, http.server, json, os, re, shutil, subprocess, sys, threading, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from apart import SI, PI, KEY, check, find, k, post, station, u, until
import apart
from make_update_key import pair

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out/trial"
HOME, APP, PAGE = OUT / "home", OUT / "installed", OUT / "page"
OLD, NEW = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1], "99.0.0"
ISCC = next(p for p in (Path(os.environ[v]) / d / "Inno Setup 6/ISCC.exe" for v, d in (("ProgramFiles(x86)", ""), ("LOCALAPPDATA", "Programs"))) if p.exists())
asked = []


class Page(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        asked.append(self.path)
        if self.path.startswith("/download/"):  # as GitHub does
            self.send_response(302)
            self.send_header("Location", f"http://127.0.0.1:{self.server.server_port}/{self.path[10:]}")
            self.end_headers()
        else:
            super().do_GET()

    def log_message(self, *a):
        pass


def build(version, env):
    """The program of that version and its installer, from a copy of the sources."""
    src = OUT / "src"
    shutil.rmtree(src, ignore_errors=True)
    for d in ("src", "assets", "tools"):
        shutil.copytree(ROOT / d, src / d)
    for f in ("build.rs", "Cargo.lock", "LICENSE", "THIRD-PARTY.md"):
        shutil.copy(ROOT / f, src / f)
    (src / "Cargo.toml").write_text((ROOT / "Cargo.toml").read_text(encoding="utf-8").replace(f'version = "{OLD}"', f'version = "{version}"', 1), encoding="utf-8")
    subprocess.run(["cargo", "build", "--quiet", "--profile", "fast"], cwd=src, env=env | {"CARGO_TARGET_DIR": str(ROOT / "target/trial")}, check=True)
    exe = OUT / f"{version}.exe"
    shutil.copy(ROOT / "target/trial/fast/OYShot.exe", exe)
    subprocess.run([ISCC, "/Qp", "/DTrial", f"/DAppVersion={version}", f"/DExe={exe}", f"/DOut={PAGE}", src / "tools/installer.iss"], check=True, stdout=subprocess.DEVNULL)
    return exe, PAGE / f"OYShot-{version}-setup.exe"


def start(desk, *args):
    si, pi = SI(), PI()
    si.cb, si.desk = ctypes.sizeof(SI), desk
    assert k.CreateProcessW(None, ctypes.create_unicode_buffer(subprocess.list2cmdline(map(str, args))), None, None, False, 0x08000000, None, None, ctypes.byref(si), ctypes.byref(pi)), args
    return pi


def ended(pi, s=40):
    k.WaitForSingleObject(ctypes.c_void_p(pi.p), int(s * 1000))
    code = ctypes.c_ulong()
    k.GetExitCodeProcess(ctypes.c_void_p(pi.p), ctypes.byref(code))
    return code.value


def owner(h):
    pid = ctypes.c_ulong()
    u.GetWindowThreadProcessId(ctypes.c_void_p(h), ctypes.byref(pid))
    return pid.value


def installed():
    """What Windows' list of installed programs says."""
    said = subprocess.run(["reg", "query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall", "/s", "/f", "OY Shot Trial", "/d"], capture_output=True, text=True).stdout
    at = re.search(r"^(HKEY\S+_is1)", said, re.M)
    if at:
        return re.search(r"DisplayVersion\s+REG_SZ\s+(\S+)", subprocess.run(["reg", "query", at[1]], capture_output=True, text=True).stdout)[1]


def main():
    shutil.rmtree(OUT, ignore_errors=True)
    PAGE.mkdir(parents=True)
    HOME.mkdir()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Page, directory=PAGE))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"
    pem, public = pair()
    env = os.environ | {"OYSHOT_TRIAL_KEY": public, "OYSHOT_TRIAL_FEED": f"{site}/latest.json"}
    _, first = build(OLD, env)
    exe, second = build(NEW, env)
    sign = subprocess.run([sys.executable, ROOT / "tools/sign_release.py", exe, second, NEW, f"{site}/download/{second.name}"], env=env | {"UPDATE_SIGNING_KEY": pem.decode()}, capture_output=True, text=True)
    check("the release was signed: " + (sign.stdout or sign.stderr).strip(), sign.returncode == 0)
    other = subprocess.run([sys.executable, ROOT / "tools/sign_release.py", exe, second, NEW, site], env=env | {"UPDATE_SIGNING_KEY": pair()[0].decode()}, capture_output=True, text=True)
    check("another key does not get as far as a release", other.returncode != 0 and "not the pair" in other.stderr)
    good = (PAGE / "latest.json").read_text()
    bad = json.loads(good)
    sig = bad["platforms"]["windows-x86_64"]["signature"]
    bad["platforms"]["windows-x86_64"]["signature"] = sig[:-1] + ("0" if sig[-1] != "0" else "1")
    (PAGE / "latest.json").write_text(json.dumps(bad))
    (HOME / "settings.ini").write_text(f"folder={HOME}\njpeg=1\nukrainian=1\nupdates=1\narea=0+0\nfull=0+0\n", encoding="utf-8")
    ini = lambda: (HOME / "settings.ini").read_text(encoding="utf-8")

    os.environ["OYSHOT_HOME"] = str(HOME)
    desk = station()
    code = ended(start(desk, first, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER", f"/DIR={APP}", f"/LOG={OUT / 'first.log'}"))
    program = APP / "OYShot.exe"
    check(f"version {OLD} was installed: Windows lists {installed()}", code == 0 and program.exists() and installed() == OLD)
    try:
        was = start(desk, program, "--tray")
        check("it runs", bool(until(lambda: find("OYShot.Main"), 10)))
        check("by itself it found the new version and said so", bool(until(lambda: find("OYShot.Toast"), 10)) and f"told={NEW}" in ini())
        start(desk, program)
        s = until(lambda: find("OYShot.Panel"))
        for _ in range(13):  # the key beside the version is the last one before the cross
            post(s, KEY, 0x09)
        post(s, KEY, 0x20)
        got = until(lambda: f"/{second.name}" in asked, 10)
        time.sleep(1.5)
        check("a download with a false signature was thrown away", bool(got) and not glob.glob(str(HOME / "update/*")) and find("OYShot.Main") and owner(find("OYShot.Main")) == was.pid)

        (PAGE / "latest.json").write_text(good)
        n = asked.count("/latest.json")
        post(s, KEY, 0x20)
        until(lambda: asked.count("/latest.json") > n, 10)
        time.sleep(0.7)
        t = time.perf_counter()
        post(s, KEY, 0x20)
        check("with the true one it handed over to the installer and left", ended(was, 15) == 0)
        h = until(lambda: find("OYShot.Main"), 40)
        check(f"and was back in {time.perf_counter() - t:.1f} s", bool(h) and owner(h) != was.pid)
        check("it says it is new", bool(until(lambda: find("OYShot.Toast"), 5)))
        check(f"Windows lists {installed()}", bool(until(lambda: installed() == NEW, 10)))
        check("the file is the new one", program.read_bytes() == exe.read_bytes())
        check("the settings stayed", "jpeg=1" in ini() and "told=\n" in ini())
        check("the installer was cleared away", bool(until(lambda: not (HOME / "update").exists(), 10)))
    finally:
        code = ended(start(desk, APP / "unins000.exe", "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"))
        check("uninstalling closed it and left nothing", bool(until(lambda: not find("OYShot.Main") and not program.exists() and not installed(), 15)))
    print(apart.bad, "failed")


main()
sys.exit(apart.bad)
