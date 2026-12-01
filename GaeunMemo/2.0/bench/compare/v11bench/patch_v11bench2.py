from pathlib import Path

T = Path(r"C:\Users\kgege\AppData\Local\Temp\claude\7948ef103f91cef8\98d305c0-a4ef-46ea-8ae4-1ed5ed867e52\scratchpad\v11bench\src-tauri")
p = T / "build.rs"
s = p.read_text(encoding="utf-8")
assert '"theme_set",' in s, s[:600]
s = s.replace('"theme_set",', '"theme_set",\n        "bench_mark",\n        "bench_poll",', 1)
p.write_text(s, encoding="utf-8", newline="")
p = T / "capabilities" / "default.json"
s = p.read_text(encoding="utf-8")
s = s.replace('"allow-theme-set"', '"allow-theme-set",\n    "allow-bench-mark",\n    "allow-bench-poll"', 1)
p.write_text(s, encoding="utf-8", newline="")
print("ok")
