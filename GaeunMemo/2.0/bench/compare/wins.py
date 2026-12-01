"""Debug: where the v1.1 bench build's windows are (1 note), sampled for 4 s; then ended."""
import ctypes
import ctypes.wintypes as W
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare  # noqa: E402

u32 = ctypes.WinDLL("user32")


def wins(pids):
    out = []

    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def cb(h, _):
        pid = W.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value in pids and u32.IsWindowVisible(h):
            r = W.RECT()
            u32.GetWindowRect(h, ctypes.byref(r))
            cls = ctypes.create_unicode_buffer(128)
            u32.GetClassNameW(h, cls, 128)
            out.append((cls.value, r.left, r.top, r.right - r.left, r.bottom - r.top))
        return True

    u32.EnumWindows(cb, 0)
    return out


appdata = Path(tempfile.mkdtemp(prefix="gm-v11w-"))
compare.seed_v11(appdata, 1, False)
p = subprocess.Popen([sys.argv[1]], env=dict(os.environ, APPDATA=str(appdata), GM_BENCH="1"))
try:
    t0 = time.time()
    last = None
    while time.time() - t0 < 4:
        pids = {x[0] for x in compare.tree(p.pid)}
        w = wins(pids)
        if w != last:
            print(round((time.time() - t0) * 1000), w)
            last = w
        time.sleep(0.02)
finally:
    subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
    p.wait(timeout=30)
    time.sleep(1)
    shutil.rmtree(appdata, ignore_errors=True)
