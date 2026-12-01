"""One short v1.1 bench run: marks arrive, windows stay off-screen, typing is saved, and the
user's own v1.1 is untouched (same process before and after)."""
import ctypes
import ctypes.wintypes as W
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare  # noqa: E402

u32 = ctypes.WinDLL("user32")
EXE = sys.argv[1]


def windows_of(pids):
    found = []

    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def cb(h, _):
        pid = W.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value in pids and u32.IsWindowVisible(h):
            r = W.RECT()
            u32.GetWindowRect(h, ctypes.byref(r))
            found.append((r.left, r.top, r.right, r.bottom))
        return True

    u32.EnumWindows(cb, 0)
    return found


before = [p for p in compare.processes() if p[2].lower() == "gaeunmemo.exe"]
seen = []


def watch():
    for _ in range(40):
        bench = [p[0] for p in compare.processes() if p[2].lower() == "gaeunmemo.exe" and p[0] not in {b[0] for b in before}]
        seen.extend(windows_of(set(bench)))
        time.sleep(0.25)


t = threading.Thread(target=watch)
t.start()
cpm = compare.cycles_per_ms()
rec = compare.run_v11(EXE, 2, False, 2, 5, cpm, "smoke")
t.join()
after = [p for p in compare.processes() if p[2].lower() == "gaeunmemo.exe"]
on_screen = [w for w in seen if w[2] > 0 and w[3] > 0 and w[0] > -5000]
print("startup ready/painted ms:", rec.get("startup_ready_ms"), rec.get("startup_painted_ms"))
print("settled:", {k: rec["settled"][k] for k in ("private_mb", "processes", "gdi", "user")}, [p["exe"] for p in rec["settled"]["per_process"]])
print("idle %:", round(rec["idle_cpu_pct"], 3), "typing %:", rec.get("typing_cpu_pct"), "typed:", rec.get("typed_chars"), "saved text len:", rec.get("saved_text_len"))
print("visible bench windows seen:", len(seen), "on screen:", on_screen[:5])
print("user's v1.1 before/after:", [b[0] for b in before], [a[0] for a in after])
