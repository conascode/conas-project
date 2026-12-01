"""Windows Sticky Notes (Microsoft.MicrosoftStickyNotes) measured from outside, with the same
metrics as the v1.1 / v2 comparison (compare.py): startup, process tree, private bytes, GDI /
USER, idle CPU (60 s) and typing CPU (30 s, ≈16.7 chars/s, "가나다라 abc 한글 입력 ", Enter
every 24th key), CPU in cycles converted with this PC's cycles-per-ms.

    python -I bench/compare/sticky.py OUT.jsonl [RUNS=3] [IDLE_S=60] [TYPE_S=30]

The installed app and the user's own notes are used as they are (nothing is seeded). Typing
needs the keyboard: Sticky Notes is started by the shell (it comes to the front), Ctrl+N makes
one new note, keys go in with SendInput (KEYEVENTF_UNICODE) and every key first checks that
the foreground window is Sticky Notes — anything else in front stops the typing. The test
note is deleted (Ctrl+D, Enter) and the note count is checked before / after. The app must
not be running before a run (a running copy is the user's and is left alone).
"""
import ctypes
import ctypes.wintypes as W
import json
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as C  # noqa: E402

u32 = ctypes.WinDLL("user32", use_last_error=True)
k32 = C.k32
APPID = r"shell:AppsFolder\Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App"
EXE = "Microsoft.Notes.exe"
DATA = Path(__import__("os").environ["LOCALAPPDATA"]) / "Packages" / "Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe" / "LocalState"
TEXT = "가나다라 abc 한글 입력 "

u32.GetForegroundWindow.restype = W.HWND
u32.GetWindowThreadProcessId.argtypes = [W.HWND, ctypes.POINTER(W.DWORD)]
EnumProc = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
u32.EnumWindows.argtypes = [EnumProc, W.LPARAM]
u32.EnumChildWindows.argtypes = [W.HWND, EnumProc, W.LPARAM]
u32.IsWindowVisible.argtypes = [W.HWND]
u32.GetClassNameW.argtypes = [W.HWND, W.LPWSTR, ctypes.c_int]


def pid_of(h):
    p = W.DWORD()
    u32.GetWindowThreadProcessId(h, ctypes.byref(p))
    return p.value


def cls(h):
    b = ctypes.create_unicode_buffer(256)
    u32.GetClassNameW(h, b, 256)
    return b.value


def notes_pids():
    return [p[0] for p in C.processes() if p[2].lower() == EXE.lower()]


def frames(pid):
    """Visible top-level windows showing Sticky Notes: its own, or ApplicationFrameWindows
    holding one of its CoreWindows."""
    out = []

    def child(h, lp):
        if pid_of(h) == pid:
            found.append(h)
        return True

    def top(h, lp):
        if not u32.IsWindowVisible(h):
            return True
        if pid_of(h) == pid:
            out.append(h)
        elif cls(h) == "ApplicationFrameWindow":
            found.clear()
            u32.EnumChildWindows(h, EnumProc(child), 0)
            if found:
                out.append(h)
        return True

    found = []
    u32.EnumWindows(EnumProc(top), 0)
    return out


def front_is_notes(pid):
    return u32.GetForegroundWindow() in frames(pid)


# ------------------------------------------------------------------ keyboard (SendInput)

class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", W.WORD), ("wScan", W.WORD), ("dwFlags", W.DWORD), ("time", W.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class _U(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("pad", ctypes.c_byte * 32)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", W.DWORD), ("u", _U)]


KEYUP, UNICODE = 0x2, 0x4


def send(seq):
    arr = (INPUT * len(seq))()
    for i, (vk, scan, fl) in enumerate(seq):
        arr[i].type = 1
        arr[i].u.ki = KEYBDINPUT(vk, scan, fl, 0, 0)
    return u32.SendInput(len(seq), arr, ctypes.sizeof(INPUT))


def char(c):
    if c == "\r":
        return send([(0x0D, 0, 0), (0x0D, 0, KEYUP)])
    return send([(0, ord(c), UNICODE), (0, ord(c), UNICODE | KEYUP)])


def chord(mod, vk):
    return send([(mod, 0, 0), (vk, 0, 0), (vk, 0, KEYUP), (mod, 0, KEYUP)])


def key(vk):
    return send([(vk, 0, 0), (vk, 0, KEYUP)])


# ------------------------------------------------------------------ data check (count only)

def note_counts():
    """(rows, not deleted) in the user's plum.sqlite, from a temp copy deleted right after —
    no note text is read."""
    d = Path(tempfile.mkdtemp(prefix="gm-plum-"))
    try:
        for f in ("plum.sqlite", "plum.sqlite-wal", "plum.sqlite-shm"):
            if (DATA / f).exists():
                shutil.copy2(DATA / f, d / f)
        c = sqlite3.connect(d / "plum.sqlite")
        r = (c.execute("select count(*) from Note").fetchone()[0], c.execute("select count(*) from Note where DeletedAt is null").fetchone()[0])
        c.close()
        return r
    finally:
        shutil.rmtree(d, ignore_errors=True)


def system_hosts():
    """Private MB of the shared hosts a UWP window uses (frame host, runtime brokers)."""
    tot = {}
    for pid, _, exe, _ in C.processes():
        if exe.lower() in ("applicationframehost.exe", "runtimebroker.exe"):
            s = C.sample(pid)
            own = s["per_process"][0]["private_mb"] if s["per_process"] else 0.0
            tot[exe] = tot.get(exe, 0.0) + own
    return {k: round(v, 2) for k, v in tot.items()}


# ------------------------------------------------------------------ one run

def run(idle_s, type_s, cpm, label):
    rec = {"app": "sticky", "label": label}
    if notes_pids():
        rec["error"] = "Sticky Notes already running: left alone"
        return rec
    rec["notes_before"] = note_counts()
    hosts0 = system_hosts()
    t0 = time.perf_counter()
    subprocess.Popen(["explorer.exe", APPID])
    pid = None
    t_proc = t_win = None
    while time.perf_counter() - t0 < 30:
        if pid is None:
            ps = notes_pids()
            if ps:
                pid, t_proc = ps[0], time.perf_counter()
        if pid is not None and frames(pid):
            t_win = time.perf_counter()
            break
        time.sleep(0.005)
    if t_win is None:
        rec["error"] = "no window in 30 s"
        return rec
    rec["process_ms"] = (t_proc - t0) * 1000
    rec["window_ms"] = (t_win - t0) * 1000
    # settled: two 250 ms windows in a row under 2 % of one core
    calm, last_c, last_t = 0, C.tree_cycles(pid), time.perf_counter()
    while time.perf_counter() - t0 < 30 and calm < 2:
        time.sleep(0.25)
        c, t = C.tree_cycles(pid), time.perf_counter()
        pct = (c - last_c) / cpm / ((t - last_t) * 1000) * 100
        calm = calm + 1 if pct < 2.0 else 0
        last_c, last_t = c, t
    rec["settled_ms"] = (time.perf_counter() - 0.5 - t0) * 1000
    rec["windows_shown"] = len(frames(pid))
    time.sleep(max(0.0, 8 - (time.perf_counter() - t_win)))
    rec["settled"] = C.sample(pid)
    rec["hosts_before"], rec["hosts_after_start"] = hosts0, system_hosts()
    # idle
    c0, w0 = C.tree_cycles(pid), time.perf_counter()
    time.sleep(idle_s)
    rec["idle_cpu_pct"] = (C.tree_cycles(pid) - c0) / cpm / ((time.perf_counter() - w0) * 1000) * 100
    rec["front_at_typing"] = front_is_notes(pid)
    rec["typed_chars"] = 0
    if type_s and rec["front_at_typing"]:
        n0 = len(frames(pid))
        chord(0x11, ord("N"))  # Ctrl+N: a new note
        time.sleep(1.5)
        rec["new_note_window"] = len(frames(pid)) > n0
        if rec["new_note_window"] and front_is_notes(pid):
            k, nxt = 0, time.perf_counter()
            c1, t1 = C.tree_cycles(pid), time.perf_counter()
            while time.perf_counter() - t1 < type_s:
                if not front_is_notes(pid):
                    rec["typing_stopped"] = "another window came to the front"
                    break
                char("\r" if k % 24 == 23 else TEXT[k % len(TEXT)])
                k += 1
                nxt += 0.060
                time.sleep(max(0.0, nxt - time.perf_counter()))
            el = (time.perf_counter() - t1) * 1000
            rec["typing_cpu_pct"] = (C.tree_cycles(pid) - c1) / cpm / el * 100
            rec["typed_chars"] = k
            rec["typing_ms"] = el
            rec["after_typing"] = C.sample(pid)
            time.sleep(1.0)
            # the test note is deleted: Ctrl+D, then Enter on "이 메모를 삭제하시겠습니까?" (삭제)
            # (an emptied, closed note is kept — trial run, 2026-11-23)
            if front_is_notes(pid):
                chord(0x11, ord("D"))
                time.sleep(1.0)
                if front_is_notes(pid):
                    key(0x0D)
                    rec["test_note_deleted"] = True
                time.sleep(1.5)
    # close Sticky Notes (Alt+F4 on its window while it is in front), then wait for it to end
    for _ in range(3):
        if pid not in notes_pids():
            break
        if front_is_notes(pid):
            chord(0x12, 0x73)
        time.sleep(2.0)
    t_end = time.perf_counter()
    while pid in notes_pids() and time.perf_counter() - t_end < 15:
        time.sleep(0.5)
    rec["exited"] = pid not in notes_pids()
    if not rec["exited"]:
        # closed but kept (suspended UWP): end it so the next run starts the same way
        subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)
        time.sleep(2.0)
        rec["ended_by_taskkill"] = True
    rec["notes_after"] = note_counts()
    return rec


def main():
    out = Path(sys.argv[1])
    runs = int(sys.argv[2]) if len(sys.argv) > 2 else 3
    idle_s = int(sys.argv[3]) if len(sys.argv) > 3 else 60
    type_s = int(sys.argv[4]) if len(sys.argv) > 4 else 30
    cpm = C.cycles_per_ms()
    for r in range(runs):
        rec = run(idle_s, type_s, cpm, f"run{r}")
        rec["cycles_per_ms"] = cpm
        rec["time"] = time.strftime("%Y-%m-%d %H:%M:%S")
        with open(out, "a", encoding="utf-8") as f:
            f.write(json.dumps(rec, ensure_ascii=False) + "\n")
        s = rec.get("settled", {})
        print(f"run {r} win {rec.get('window_ms')} settled {rec.get('settled_ms')} mem {s.get('private_mb')} procs {s.get('processes')} "
              f"idle {rec.get('idle_cpu_pct')} type {rec.get('typing_cpu_pct')} chars {rec.get('typed_chars')} notes {rec.get('notes_before')}->{rec.get('notes_after')} "
              f"err {rec.get('error') or rec.get('typing_stopped')}", flush=True)
        if rec.get("error") or rec.get("typing_stopped"):
            break
        time.sleep(10)


if __name__ == "__main__":
    main()
