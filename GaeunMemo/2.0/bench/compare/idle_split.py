"""Where v1.1's idle CPU goes: one bench run (1 note, settled 8 s), cycles per process over
IDLE seconds. Optional extra args are passed to the exe (e.g. --autostart)."""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare  # noqa: E402

exe, n, idle = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])
extra = sys.argv[4:]
cpm = compare.cycles_per_ms()
appdata = Path(tempfile.mkdtemp(prefix="gm-v11i-"))
compare.seed_v11(appdata, n, False)
p = subprocess.Popen([exe] + extra, env=dict(os.environ, APPDATA=str(appdata), GM_BENCH="1"))
try:
    time.sleep(10)
    procs = compare.tree(p.pid)
    import ctypes
    k32 = compare.k32
    import subprocess as sp
    cmd = {}
    out = sp.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId)`t$($_.CommandLine)\" }"], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    for line in out.splitlines():
        if "\t" in line:
            a, b = line.split("\t", 1)
            if a.isdigit():
                cmd[int(a)] = b
    c0 = {pid: compare.proc_cycles(pid) for pid, *_ in procs}
    w0 = time.perf_counter()
    time.sleep(idle)
    el = (time.perf_counter() - w0) * 1000
    s = compare.sample(p.pid)
    tot = 0
    for pid, _, exe_name, _ in procs:
        d = (compare.proc_cycles(pid) - c0[pid]) / cpm / el * 100
        tot += d
        kind = "host"
        c = cmd.get(pid, "")
        if "--type=" in c:
            kind = c.split("--type=")[1].split()[0]
            if "--utility-sub-type=" in c:
                kind += ":" + c.split("--utility-sub-type=")[1].split()[0]
        elif exe_name.lower().startswith("msedgewebview2"):
            kind = "browser"
        print(f"  {pid:6} {kind:40} {d:6.3f} %")
    print(f"total {tot:.3f} %  private {s['private_mb']:.1f} MB  processes {s['processes']}")
finally:
    subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
    p.wait(timeout=30)
    time.sleep(1)
    shutil.rmtree(appdata, ignore_errors=True)
