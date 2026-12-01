"""Controlled v1.1 vs v2 comparison (separate performance report).

    python -I bench/compare/compare.py V11_BENCH_EXE OUT.jsonl [RUNS=3] [IDLE_S=60] [TYPE_S=30]

v1.1: a measurement-only build of the v1.1 source (own app id, no Run value, no tray, windows
may stay off-screen, Chromium keeps rendering them; marks for "ready" / "painted" and a typing
driver) run with APPDATA pointed at a new test folder. The installed v1.1 and its data are not
touched. v2: the release exe's own --mode p6bench on the same test data. Cases: tray only,
1, 10, 50 open notes (≈1 KB formatted body each), and one note holding ten 4000×3000 JPEGs.
Cases and apps are interleaved; nothing else should run meanwhile.

Both apps are measured the same way from outside where possible: process tree (parent ids),
private bytes, working set, handles, threads, GDI / USER objects, and CPU in cycles
(QueryProcessCycleTime, converted with a cycles-per-ms calibration of this PC).
"""
import ctypes
import ctypes.wintypes as W
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
V2 = ROOT / "target" / "auto" / "release" / "gaeunmemo2.exe"
PHOTO = ROOT / "bench" / "img" / "photo_4000x3000.jpg"
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32")
psapi = ctypes.WinDLL("psapi")

BODY_HTML = ("<b>장보기 목록</b><br>우유 2개, 계란 한 판, 식빵<ul><li>사과 1 kg — 토요일 시장에서</li><li>회의 메모: 다음 주 화요일 오후 3시</li></ul>"
             "GaeunMemo 2.0 native rewrite: GDI chrome, RichEdit body, SQLite store. 한글 입력과 <i>English text</i>를 섞어 약 1 KB가 되도록 채운 본문입니다. "
             "한글 입력과 English text를 섞어 약 1 KB가 되도록 채운 본문입니다. 한글 입력과 English text를 섞어 약 1 KB가 되도록 채운 본문입니다.")
BODY_TEXT = ("장보기 목록\n우유 2개, 계란 한 판, 식빵\n사과 1 kg — 토요일 시장에서\n회의 메모: 다음 주 화요일 오후 3시\n"
             "GaeunMemo 2.0 native rewrite: GDI chrome, RichEdit body, SQLite store. 한글 입력과 English text를 섞어 약 1 KB가 되도록 채운 본문입니다. "
             "한글 입력과 English text를 섞어 약 1 KB가 되도록 채운 본문입니다. 한글 입력과 English text를 섞어 약 1 KB가 되도록 채운 본문입니다.")
PALETTE = ["#AFA9EC", "#F4C0D1", "#9FE1CB", "#F6C9A0", "#B5D4F4", "#F3E9C6"]


# ------------------------------------------------------------------ process measurements

class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", W.DWORD), ("cntUsage", W.DWORD), ("th32ProcessID", W.DWORD), ("th32DefaultHeapID", ctypes.c_size_t),
                ("th32ModuleID", W.DWORD), ("cntThreads", W.DWORD), ("th32ParentProcessID", W.DWORD), ("pcPriClassBase", ctypes.c_long),
                ("dwFlags", W.DWORD), ("szExeFile", ctypes.c_wchar * 260)]


class PMC_EX(ctypes.Structure):
    _fields_ = [("cb", W.DWORD), ("PageFaultCount", W.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t), ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
                ("PrivateUsage", ctypes.c_size_t)]


k32.CreateToolhelp32Snapshot.restype = W.HANDLE
k32.OpenProcess.restype = W.HANDLE
k32.GetCurrentThread.restype = W.HANDLE
k32.OpenEventW.restype = W.HANDLE
k32.OpenEventW.argtypes = [W.DWORD, W.BOOL, W.LPCWSTR]
k32.QueryThreadCycleTime.argtypes = [W.HANDLE, ctypes.POINTER(ctypes.c_ulonglong)]
k32.QueryProcessCycleTime.argtypes = [W.HANDLE, ctypes.POINTER(ctypes.c_ulonglong)]
QUERY = 0x1000 | 0x0400 | 0x0010  # limited info, query info, vm read


def processes():
    snap = k32.CreateToolhelp32Snapshot(0x2, 0)
    e = PROCESSENTRY32W()
    e.dwSize = ctypes.sizeof(e)
    out = []
    ok = k32.Process32FirstW(snap, ctypes.byref(e))
    while ok:
        out.append((e.th32ProcessID, e.th32ParentProcessID, e.szExeFile, e.cntThreads))
        ok = k32.Process32NextW(snap, ctypes.byref(e))
    k32.CloseHandle(snap)
    return out


def tree(root):
    procs = processes()
    ids = {root}
    grew = True
    while grew:
        grew = False
        for pid, ppid, _, _ in procs:
            if ppid in ids and pid not in ids:
                ids.add(pid)
                grew = True
    return [p for p in procs if p[0] in ids]


def proc_cycles(pid):
    h = k32.OpenProcess(QUERY, False, pid)
    if not h:
        return 0
    c = ctypes.c_ulonglong()
    k32.QueryProcessCycleTime(W.HANDLE(h), ctypes.byref(c))
    k32.CloseHandle(W.HANDLE(h))
    return c.value


def tree_cycles(root):
    return sum(proc_cycles(p[0]) for p in tree(root))


def sample(root):
    rows = []
    for pid, _, exe, threads in tree(root):
        h = k32.OpenProcess(QUERY, False, pid)
        if not h:
            continue
        m = PMC_EX()
        m.cb = ctypes.sizeof(m)
        psapi.GetProcessMemoryInfo(W.HANDLE(h), ctypes.byref(m), m.cb)
        hc = W.DWORD()
        k32.GetProcessHandleCount(W.HANDLE(h), ctypes.byref(hc))
        gdi, user = u32.GetGuiResources(W.HANDLE(h), 0), u32.GetGuiResources(W.HANDLE(h), 1)
        k32.CloseHandle(W.HANDLE(h))
        rows.append({"exe": exe, "private_mb": m.PrivateUsage / 1048576, "ws_mb": m.WorkingSetSize / 1048576, "handles": hc.value, "threads": threads, "gdi": gdi, "user": user})
    tot = {k: sum(r[k] for r in rows) for k in ("private_mb", "ws_mb", "handles", "threads", "gdi", "user")}
    tot["processes"] = len(rows)
    tot["per_process"] = [{k: (round(v, 2) if isinstance(v, float) else v) for k, v in r.items()} for r in rows]
    return tot


def cycles_per_ms():
    best = 0.0
    th = k32.GetCurrentThread()
    for _ in range(3):
        c0, c1 = ctypes.c_ulonglong(), ctypes.c_ulonglong()
        k32.QueryThreadCycleTime(th, ctypes.byref(c0))
        t0 = time.perf_counter()
        while time.perf_counter() - t0 < 0.15:
            pass
        k32.QueryThreadCycleTime(th, ctypes.byref(c1))
        best = max(best, (c1.value - c0.value) / ((time.perf_counter() - t0) * 1000))
    return best


# ------------------------------------------------------------------ v1.1 runs

def seed_v11(appdata, n, pictures):
    d = appdata / "gaeunmemo"
    d.mkdir(parents=True)
    pic_html = ""
    if pictures:
        (d / "images").mkdir()
        data = PHOTO.read_bytes()
        for _ in range(10):
            name = f"{uuid.uuid4()}.jpg"
            (d / "images" / name).write_bytes(data)
            pic_html += f'<br><img data-gm="{name}">'
    notes = []
    for i in range(n):
        notes.append({"id": str(uuid.uuid4()), "title": f"메모 {i + 1}", "text": BODY_TEXT, "color": PALETTE[i % 6], "pinned": False, "folded": False,
                      "open": True, "bounds": {"x": -15000 + (i % 10) * 300, "y": -15000 + (i // 10) * 300, "width": 260, "height": 260},
                      "updatedAt": 1, "fontSize": 14, "html": BODY_HTML + (pic_html if i == 0 else ""), "locked": False, "maximized": False})
    data = {"notes": notes, "list": {"open": False, "bounds": None},
            "settings": {"theme": "dark", "nextColor": 0, "initialized": True, "band": "thin", "autostart": False}}
    (d / "notes.json").write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    return d


def marks(d):
    p = d / "bench.txt"
    if not p.exists():
        return []
    out = []
    for line in p.read_text(encoding="utf-8").splitlines():
        parts = line.split("\t")
        if len(parts) == 3:
            out.append((int(parts[0]), parts[1], parts[2]))
    return out


def run_v11(exe, n, pictures, idle_s, type_s, cpm, label):
    args = ["--autostart"] if n == 0 else []
    appdata = Path(tempfile.mkdtemp(prefix="gm-v11-"))
    d = seed_v11(appdata, n, pictures)
    env = dict(os.environ, APPDATA=str(appdata), GM_BENCH="1")
    t0 = time.time() * 1000
    p = subprocess.Popen([exe] + args, env=env)
    rec = {"app": "v1.1", "label": label, "notes": n, "pictures": pictures}
    try:
        deadline = time.time() + 120
        while time.time() < deadline:
            m = marks(d)
            if sum(1 for x in m if x[1] == "ready") >= n and (n == 0 or sum(1 for x in m if x[1] == "painted") >= n):
                break
            if n == 0 and time.time() * 1000 - t0 > 3000:
                break
            time.sleep(0.02)
        m = marks(d)
        ready = [x[0] for x in m if x[1] == "ready"]
        painted = [x[0] for x in m if x[1] == "painted"]
        rec["startup_ready_ms"] = (max(ready) - t0) if len(ready) >= n and n else None
        rec["startup_painted_ms"] = (max(painted) - t0) if len(painted) >= n and n else None
        time.sleep(8)
        rec["settled"] = sample(p.pid)
        c0, w0 = tree_cycles(p.pid), time.perf_counter()
        time.sleep(idle_s)
        rec["idle_cpu_pct"] = (tree_cycles(p.pid) - c0) / cpm / ((time.perf_counter() - w0) * 1000) * 100
        if n and type_s:
            c0, w0 = tree_cycles(p.pid), time.perf_counter()
            (d / "type.go").write_text(str(type_s), encoding="utf-8")
            ev = k32.OpenEventW(0x0002, False, f"Local\\GaeunMemoBenchType-{p.pid}")
            rec["type_triggered"] = bool(ev) and bool(k32.SetEvent(W.HANDLE(ev)))
            if ev:
                k32.CloseHandle(W.HANDLE(ev))
            end = time.time() + type_s + 15
            done = None
            while time.time() < end:
                done = [x for x in marks(d) if x[1].startswith("type-end")]
                if done:
                    break
                time.sleep(0.05)
            el = (time.perf_counter() - w0) * 1000
            rec["typing_cpu_pct"] = (tree_cycles(p.pid) - c0) / cpm / el * 100
            rec["typed_chars"] = int(done[0][1].split(":")[1]) if done else None
            if done and done[0][1].count(":") >= 2:
                rec["key_latency"] = {k: float(v) for k, v in (x.split("=") for x in done[0][1].split(":", 2)[2].split(","))}
            started = [x[0] for x in marks(d) if x[1] == "type-start"]
            rec["typing_window_ms"] = el
            rec["type_start_delay_ms"] = (started[0] - (time.time() * 1000 - el)) if started else None
            time.sleep(1.5)  # v1.1 saves 300 ms after the last change
            saved = json.loads((d / "notes.json").read_text(encoding="utf-8"))
            first = [x for x in saved["notes"] if x["title"] == "메모 1"]
            rec["saved_text_len"] = len(first[0]["text"]) if first else None
        rec["after"] = sample(p.pid)
    finally:
        subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
        p.wait(timeout=30)
        time.sleep(1)
        shutil.rmtree(appdata, ignore_errors=True)
    return rec


# ------------------------------------------------------------------ v2 runs

def run_v2(n, pictures, idle_s, type_s, label, scratch_out):
    d = Path(tempfile.mkdtemp(prefix="gm-v2c-"))
    shutil.rmtree(d)
    seed = [str(V2), "--mode", "p6seed", "--data", str(d), "--notes", str(n)]
    if pictures:
        seed += ["--images", str(PHOTO)]
    subprocess.run(seed, timeout=300)
    if scratch_out.exists():
        scratch_out.unlink()
    env = dict(os.environ, GM_TYPE_LATENCY="1")
    subprocess.run([str(V2), "--mode", "p6bench", "--data", str(d), "--notes", str(n), "--idle", str(idle_s), "--type", str(type_s if n else 0), "--label", label, "--out", str(scratch_out)], timeout=900, env=env)
    r = json.loads(scratch_out.read_text(encoding="utf-8").splitlines()[-1])
    shutil.rmtree(d, ignore_errors=True)
    return {"app": "v2", "label": label, "notes": n, "pictures": pictures, "startup_ready_ms": r["startup_ms"] if n else None,
            "settled": {"private_mb": r["settled_private_mb"], "ws_mb": r["settled_ws_mb"], "handles": r["settled_handles"], "gdi": r["settled_gdi"],
                        "user": r["settled_user"], "processes": 1},
            "idle_cpu_pct": r["idle_cpu_pct"], "typing_cpu_pct": r.get("typing_cpu_cyc_pct") if n else None, "typed_chars": r.get("typed_chars"),
            "paint_avg_us": r.get("paint_avg_us"), "key_latency": r.get("key_latency_ms"), "raw": r}


def main():
    v11 = sys.argv[1]
    out = Path(sys.argv[2])
    runs = int(sys.argv[3]) if len(sys.argv) > 3 else 3
    idle_s = int(sys.argv[4]) if len(sys.argv) > 4 else 60
    type_s = int(sys.argv[5]) if len(sys.argv) > 5 else 30
    cases = [(0, False), (1, False), (10, False), (50, False), (1, True)]
    cpm = cycles_per_ms()
    scratch = out.with_suffix(".v2tmp.jsonl")
    if out.exists():
        out.unlink()
    # warm-up: WebView2's folder for the bench app id and the file caches (not recorded)
    run_v11(v11, 1, False, 1, 0, cpm, "warmup")
    run_v2(1, False, 1, 0, "warmup", scratch)
    for r in range(runs):
        for n, pics in cases:
            label = f"{n}{'-pic' if pics else ''}"
            for app in (("v11", "v2") if r % 2 == 0 else ("v2", "v11")):
                rec = run_v11(v11, n, pics, idle_s, type_s, cpm, label) if app == "v11" else run_v2(n, pics, idle_s, type_s, label, scratch)
                rec["run"] = r
                rec["cycles_per_ms"] = cpm
                with out.open("a", encoding="utf-8") as f:
                    f.write(json.dumps(rec, ensure_ascii=False) + "\n")
                s = rec["settled"]
                print(f"run {r} {rec['app']:4} {label:6} start {rec.get('startup_ready_ms')} mem {s['private_mb']:.1f} MB procs {s['processes']} idle {rec['idle_cpu_pct']:.3f}% type {rec.get('typing_cpu_pct')}", flush=True)
    if scratch.exists():
        scratch.unlink()


if __name__ == "__main__":
    main()
