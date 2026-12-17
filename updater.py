"""New-version check and one-click update for soritype (standard library only).

What goes over the internet, and when:
- At most once a day (and when 지금 확인 is pressed), a plain HTTPS GET of the release list of the GitHub repo
  bluekds/soritype: version numbers, notes links and the update installers' names, sizes and SHA-256. Nothing about
  the user or their speech is sent; like any web request, GitHub sees the IP address. Off in the settings window.
- Only when 업데이트 is pressed: the update installer (about 4 MB) of the newest release. It is checked against the
  SHA-256 GitHub reports for the file, then run silently: it stops soritype, replaces the code (settings, the
  replacement list and the models stay), and starts soritype again.
Trust: the installer is what the repo's release holds, over HTTPS; the hash guards against a broken or swapped
download, not against someone who can publish releases there (the same as downloading it by hand).
"""
import hashlib
import json
import os
import re
import subprocess
import sys
import threading
import time
import urllib.request
from pathlib import Path

REPO = "bluekds/soritype"
RELEASES_URL = f"https://api.github.com/repos/{REPO}/releases?per_page=30"
DOWNLOAD_PREFIX = f"https://github.com/{REPO}/releases/download/"
PAGE_PREFIX = f"https://github.com/{REPO}/releases/"
RELEASES_PAGE = f"https://github.com/{REPO}/releases/latest"
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54}_is1"
MAX_SIZE = 64 << 20  # the update installer is ~4 MB
DAY = 24 * 3600


class UpdateError(Exception):
    pass


def parse_version(s):
    """"v1.4.0" / "1.4.0" -> (1, 4, 0); anything else (e.g. a model release's tag) -> None."""
    m = re.fullmatch(r"v?(\d{1,4})\.(\d{1,4})\.(\d{1,4})", str(s).strip())
    return tuple(int(x) for x in m.groups()) if m else None


class _HttpsOnly(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not newurl.lower().startswith("https://"):
            raise UpdateError("안전하지 않은 주소로 넘어가려 해서 멈췄습니다")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


_opener = urllib.request.build_opener(_HttpsOnly)


def _open(url, version, timeout):
    req = urllib.request.Request(url, headers={"User-Agent": f"soritype/{version}",
                                               "Accept": "application/vnd.github+json"})
    return _opener.open(req, timeout=timeout)


def _chunks(r, deadline):
    """The body in pieces, but never past `deadline` (time.monotonic): a server that sends a byte now and then
    must not keep the check or the download busy for ever (the socket time-out is per read)."""
    read = getattr(r, "read1", r.read)  # (read() waits for all it asked for; read1 returns what has come)
    while True:
        if time.monotonic() > deadline:
            raise UpdateError("응답이 너무 늦습니다")
        chunk = read(1 << 16)
        if not chunk:
            return
        yield chunk


def fetch_latest(version, timeout=15, total=60):
    """The newest app release (not draft or pre-release; model releases are skipped) if newer than `version`,
    as a dict (version, name, url, size, sha256, page); else None. Raises UpdateError (or OSError)."""
    cur = parse_version(version)
    if cur is None:
        raise UpdateError(f"지금 버전을 알 수 없습니다: {version}")
    deadline, body = time.monotonic() + total, b""
    with _open(RELEASES_URL, version, timeout) as r:
        for chunk in _chunks(r, deadline):
            body += chunk
            if len(body) > 8 << 20:
                raise UpdateError("GitHub 응답이 너무 큽니다")
    try:
        data = json.loads(body.decode("utf-8"))
    except ValueError as e:
        raise UpdateError(f"GitHub 응답을 읽지 못했습니다: {e}") from e
    if not isinstance(data, list):
        raise UpdateError("GitHub 응답이 이상합니다")
    apps = [(parse_version(d.get("tag_name", "")), d) for d in data if isinstance(d, dict)
            and d.get("draft") is False and d.get("prerelease") is False]
    apps = [(v, d) for v, d in apps if v is not None]
    if not apps:
        raise UpdateError("릴리스 목록에서 soritype 버전을 찾지 못했습니다")
    ver, rel = max(apps, key=lambda x: x[0])
    if ver <= cur:
        return None
    vs = ".".join(map(str, ver))
    name = f"soritype-update-{vs}.exe"
    assets = rel.get("assets")
    asset = next((a for a in assets if isinstance(a, dict) and a.get("name") == name), None) \
        if isinstance(assets, list) else None
    if asset is None:
        raise UpdateError(f"새 버전 {vs} 의 업데이트 파일이 아직 없습니다")
    url, size = asset.get("browser_download_url"), asset.get("size")
    m = re.fullmatch(r"sha256:([0-9a-f]{64})", str(asset.get("digest") or ""))
    if not isinstance(url, str) or not url.startswith(DOWNLOAD_PREFIX) or not url.endswith("/" + name):
        raise UpdateError("업데이트 파일 주소가 이상합니다")
    if m is None:
        raise UpdateError("업데이트 파일의 지문(SHA-256)이 없습니다")
    if type(size) is not int or not 0 < size <= MAX_SIZE:
        raise UpdateError("업데이트 파일 크기가 이상합니다")
    page = rel.get("html_url")
    if not isinstance(page, str) or not page.startswith(PAGE_PREFIX):
        page = RELEASES_PAGE
    return {"version": vs, "name": name, "url": url, "size": size, "sha256": m.group(1), "page": page}


def download(info, folder, version, progress=None, timeout=60, total=900):
    """Download the update installer into `folder`; returns its path once its size and SHA-256 match `info`.
    Raises UpdateError / OSError (nothing is left behind then)."""
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    clean(folder)
    exe, part = folder / info["name"], folder / (info["name"] + ".part")
    h, n = hashlib.sha256(), 0
    try:
        with _open(info["url"], version, timeout) as r, open(part, "wb") as f:
            for chunk in _chunks(r, time.monotonic() + total):
                n += len(chunk)
                if n > info["size"]:
                    raise UpdateError("받은 파일이 예상보다 큽니다")
                h.update(chunk)
                f.write(chunk)
                if progress:
                    progress(n / info["size"])
        if n != info["size"]:
            raise UpdateError("파일을 끝까지 받지 못했습니다")
        if h.hexdigest() != info["sha256"]:
            raise UpdateError("받은 파일이 GitHub 에 올라온 파일과 다릅니다")
        os.replace(part, exe)
    except BaseException:
        for p in (part, exe):
            try:
                p.unlink()
            except OSError:
                pass
        raise
    return exe


def clean(folder):
    """Remove installers left from an earlier update (one still running stays: it is locked)."""
    for p in Path(folder).glob("soritype-update-*"):
        try:
            p.unlink()
        except OSError:
            pass


def installed_here(here):
    """True if the update installer applies to this copy: the one the installer put there, with the CPU model the
    update installer requires (installer/soritype.iss, InitializeSetup)."""
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY) as k:
            loc = winreg.QueryValueEx(k, "InstallLocation")[0]
        return os.path.samefile(loc, here) and (Path(loc) / "models" / "int8" / "encoder.onnx").is_file()
    except (OSError, TypeError, ValueError):
        return False


def start_installer(exe):
    """Run the update installer on its own (it outlives this process): progress only, no questions; it stops
    soritype, and starts it again when done (/relaunch=1, see installer/soritype.iss)."""
    args = [str(exe), "/SILENT", "/SP-", "/NOCANCEL", "/relaunch=1"]
    flags = 0x8 | 0x200  # DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    try:
        subprocess.Popen(args, creationflags=flags | 0x01000000, close_fds=True)  # | CREATE_BREAKAWAY_FROM_JOB
    except OSError:  # a job that does not allow breaking away
        subprocess.Popen(args, creationflags=flags, close_fds=True)


class Updater:
    """The check (a background thread: FIRST_DELAY after start, then at most once a day, or again soon after a
    start while a known new version waits) and the update. UI threads read status() and call set_enabled /
    check_now / install; callbacks: on_change() after a value to save or show changed, notify(version) once per new
    version, quit_app() once the installer runs. Network work never runs on the caller's thread."""
    FIRST_DELAY = 60  # (seconds) not while soritype and the PC are starting
    RETRY = 3600
    BUSY = ("checking", "downloading", "installing")

    def __init__(self, version, here, enabled=True, checked=0.0, notified="", on_change=None, notify=None,
                 quit_app=None):
        self.version, self.here = version, Path(here)
        self.enabled, self.checked, self.notified = enabled, checked, notified
        self.on_change, self.notify, self.quit_app = on_change, notify, quit_app
        self.lock = threading.Lock()
        self.state, self.info, self.error, self.progress = "idle", None, "", 0.0
        self.installed = installed_here(self.here)
        self.wake = threading.Event()
        self.thread = None

    def start(self):
        self.thread = threading.Thread(target=self._loop, daemon=True, name="update")
        self.thread.start()
        return self

    def status(self):
        with self.lock:
            return {"state": self.state, "info": self.info, "error": self.error, "progress": self.progress,
                    "checked": self.checked, "enabled": self.enabled, "installed": self.installed,
                    "version": self.version, "notified": self.notified}

    def set_enabled(self, on):
        with self.lock:
            self.enabled = bool(on)
        self._changed()
        if on:
            self.wake.set()

    def check_now(self):
        threading.Thread(target=self._check, args=(True,), daemon=True, name="update-check").start()

    def install(self):
        with self.lock:
            if self.state != "available" or not self.installed or self.info is None:
                return False
            self.state, self.progress, self.error = "downloading", 0.0, ""
        threading.Thread(target=self._install, daemon=True, name="update-install").start()
        return True

    # internals
    def _changed(self):
        if self.on_change:
            try:
                self.on_change()
            except Exception as e:
                print(f"업데이트 상태 저장 실패: {e}", file=sys.stderr, flush=True)

    def _due(self):  # (under self.lock)
        age = time.time() - self.checked
        waiting = (parse_version(self.notified) or ()) > (parse_version(self.version) or ())
        return self.enabled and (waiting and self.info is None or not 0 <= age < DAY)  # (ahead: the clock moved)

    def _loop(self):
        self.wake.wait(self.FIRST_DELAY)
        with self.lock:
            busy = self.state in self.BUSY
        if not busy:  # (an update pressed in the first minute is using that folder)
            clean(self.here / ".cache" / "update")
        while True:
            self.wake.clear()
            self._check(False)
            self.wake.wait(self.RETRY)

    def _check(self, manual):
        with self.lock:
            if self.state in self.BUSY or not manual and not self._due():
                return
            before, self.state, self.error = self.state, "checking", ""
        self._changed()
        try:
            info = fetch_latest(self.version)
        except Exception as e:  # offline, GitHub down, a release being made: say so only when asked
            print(f"새 버전 확인 실패: {e}", file=sys.stderr, flush=True)
            with self.lock:
                self.state = "available" if self.info else "error" if manual else before
                self.error = str(e) if isinstance(e, UpdateError) else "인터넷 연결을 확인하세요"
            self._changed()
            return
        with self.lock:
            self.checked, self.info = time.time(), info
            self.state = "available" if info else "latest"
            news = info is not None and info["version"] != self.notified
            if news:
                self.notified = info["version"]
            toast = news and not manual and self.enabled  # (asked by hand: the tab shows it; turned off meanwhile)
        self._changed()
        if toast and self.notify:
            try:
                self.notify(info["version"])
            except Exception as e:
                print(f"알림 실패: {e}", file=sys.stderr, flush=True)

    def _install(self):
        info = self.info

        def progress(x):
            with self.lock:
                self.progress = x
        try:
            exe = download(info, self.here / ".cache" / "update", self.version, progress)
            if not installed_here(self.here):  # (again now: the installer refuses a copy it does not know)
                self.installed = False
                raise UpdateError("설치된 soritype 을 찾지 못했습니다. 설치 파일로 직접 업데이트하세요")
            with self.lock:
                self.state = "installing"
            start_installer(exe)
        except Exception as e:
            print(f"업데이트 실패: {e}", file=sys.stderr, flush=True)
            with self.lock:
                self.state = "available"
                self.error = str(e) if isinstance(e, UpdateError) else f"받지 못했습니다: {e}"
            self._changed()
            return
        if self.quit_app:
            self.quit_app()
