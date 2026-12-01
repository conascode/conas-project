"""Bench build: per-key latency in the typing driver — time from the inserted character to
the end of the next animation frame (input event, v1.1's save path in the page, style /
layout, frame), reported as p50 / p95 / max with the type-end mark."""
from pathlib import Path

R = Path(r"C:\Users\kgege\AppData\Local\Temp\claude\7948ef103f91cef8\98d305c0-a4ef-46ea-8ae4-1ed5ed867e52\scratchpad\v11bench")
p = R / "ui" / "note.js"
s = p.read_text(encoding="utf-8")
old = '''      const t = setInterval(() => {
        if (k % 24 === 23) document.execCommand('insertParagraph');
        else document.execCommand('insertText', false, typed[k % typed.length]);
        k++;
      }, 60);
      setTimeout(() => { clearInterval(t); call('bench_mark', { kind: 'type-end:' + k, id }); }, secs * 1000);'''
new = '''      const lat = [];
      const t = setInterval(() => {
        const t0 = performance.now();
        if (k % 24 === 23) document.execCommand('insertParagraph');
        else document.execCommand('insertText', false, typed[k % typed.length]);
        const t1 = performance.now();
        requestAnimationFrame(() => setTimeout(() => lat.push([t1 - t0, performance.now() - t0]), 0));
        k++;
      }, 60);
      setTimeout(() => {
        clearInterval(t);
        const q = (a, f) => { const s = a.slice().sort((x, y) => x - y); return s.length ? s[Math.min(s.length - 1, Math.floor(s.length * f))].toFixed(2) : 'nan'; };
        const h = lat.map((x) => x[0]), fr = lat.map((x) => x[1]);
        call('bench_mark', { kind: `type-end:${k}:handler_p50=${q(h, 0.5)},handler_p95=${q(h, 0.95)},frame_p50=${q(fr, 0.5)},frame_p95=${q(fr, 0.95)},frame_max=${q(fr, 1)}`, id });
      }, secs * 1000);'''
assert old in s
p.write_text(s.replace(old, new, 1), encoding="utf-8", newline="")
print("ok")
