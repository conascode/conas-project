"""Builds the GaeunMemo 2 installer (P7): release exe → dist/installer/GaeunMemo2-<version>-setup.exe.

    python -I installer/build.py            (after cargo build --release --target-dir target/auto)

Uses NSIS 3 from Tauri's tool cache (%LOCALAPPDATA%\\tauri\\NSIS) or PATH. Prints the sizes
against report §18 AC-B1 (installer ≤ 1.5 MiB, exe ≤ 2.5 MB).
"""
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "auto" / "release" / "gaeunmemo2.exe"


def version():
    m = re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)
    return m.group(1)


def makensis():
    p = Path(os.environ.get("LOCALAPPDATA", "")) / "tauri" / "NSIS" / "makensis.exe"
    if p.exists():
        return str(p)
    found = shutil.which("makensis")
    if not found:
        sys.exit("makensis not found")
    return found


def main():
    if not EXE.exists():
        sys.exit(f"no exe: {EXE}")
    v = version()
    out = ROOT / "dist" / "installer" / f"GaeunMemo2-{v}-setup.exe"
    out.parent.mkdir(parents=True, exist_ok=True)
    cmd = [makensis(), "/V2", "/INPUTCHARSET", "UTF8", f"/DVERSION={v}", f"/DEXE={EXE}", f"/DOUT={out}", str(ROOT / "installer" / "gaeunmemo2.nsi")]
    r = subprocess.run(cmd, cwd=str(ROOT / "installer"))
    if r.returncode != 0:
        sys.exit(r.returncode)
    setup, exe = out.stat().st_size, EXE.stat().st_size
    print(f"{out.name}: {setup:,} B ({setup / 1048576:.2f} MiB, limit 1.5 MiB {'ok' if setup <= 1.5 * 1048576 else 'OVER'})")
    print(f"gaeunmemo2.exe: {exe:,} B (limit 2.5 MB {'ok' if exe <= 2_500_000 else 'OVER'})")


if __name__ == "__main__":
    main()
