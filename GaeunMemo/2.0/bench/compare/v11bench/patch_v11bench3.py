"""Bench build: note windows are created hidden, moved to their (off-screen) test place, then
shown — the builder's position alone left them at Windows' default place on screen. The JS
typing poll is replaced by a Rust thread that waits for type.go and emits an event (the poll
was an IPC call every 250 ms, i.e. load during the idle measurement)."""
from pathlib import Path

R = Path(r"C:\Users\kgege\AppData\Local\Temp\claude\7948ef103f91cef8\98d305c0-a4ef-46ea-8ae4-1ed5ed867e52\scratchpad\v11bench")


def edit(rel, old, new):
    p = R / rel
    s = p.read_text(encoding="utf-8")
    assert old in s, (rel, old[:70])
    p.write_text(s.replace(old, new, 1), encoding="utf-8", newline="")


edit("src-tauri/src/windows.rs", '''        .position(b.x, b.y);
    builder = if note.folded {''', '''        .position(b.x, b.y);
    let bench = std::env::var_os("GM_BENCH").is_some();
    if bench {
        builder = builder.visible(false);
    }
    builder = if note.folded {''')
edit("src-tauri/src/windows.rs", '''        Ok(w) => {
            free_top_edge(&w);''', '''        Ok(w) => {
            if bench {
                let _ = w.set_position(tauri::LogicalPosition::new(b.x, b.y));
                let _ = w.show();
            }
            free_top_edge(&w);''')

# typing trigger: a quiet Rust thread instead of the page polling over IPC
edit("src-tauri/src/commands.rs", '''/// Bench build: typing seconds once the harness has written type.go (0 = not yet / not this
/// note: only the note titled "메모 1" types).
#[tauri::command]
pub async fn bench_poll(app: AppHandle, id: String) -> R<u32> {
    let first = st(&app).with(|d| d.find(&id).map(|n| n.title == "메모 1").unwrap_or(false));
    let go = crate::store::data_dir().join("type.go");
    Ok(if first { std::fs::read_to_string(go).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) } else { 0 })
}''', '''/// Bench build: whether note `id` is the one that types ("메모 1").
#[tauri::command]
pub async fn bench_poll(app: AppHandle, id: String) -> R<u32> {
    Ok(st(&app).with(|d| d.find(&id).map(|n| n.title == "메모 1").unwrap_or(false)) as u32)
}

/// Bench build: waits (file check every 250 ms, no IPC) for type.go, then tells the pages.
pub fn bench_watch(app: AppHandle) {
    use tauri::Emitter;
    std::thread::spawn(move || {
        let go = crate::store::data_dir().join("type.go");
        loop {
            std::thread::sleep(Duration::from_millis(250));
            if let Some(secs) = std::fs::read_to_string(&go).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
                let _ = app.emit("bench-type", secs);
                return;
            }
        }
    });
}''')
edit("src-tauri/src/main.rs", '''            let _ = &tray::create; // bench build: no tray icon''', '''            let _ = &tray::create; // bench build: no tray icon
            commands::bench_watch(h.clone());''')
edit("ui/note.js", '''    const poll = setInterval(async () => {
      const secs = await call('bench_poll', { id });
      if (!secs) return;
      clearInterval(poll);''', '''    window.GM.T.event.listen('bench-type', async (e) => {
      const secs = e.payload;
      if (!(await call('bench_poll', { id }))) return;''')
edit("ui/note.js", '''      setTimeout(() => { clearInterval(t); call('bench_mark', { kind: 'type-end:' + k, id }); }, secs * 1000);
    }, 250);
  }''', '''      setTimeout(() => { clearInterval(t); call('bench_mark', { kind: 'type-end:' + k, id }); }, secs * 1000);
    });
  }''')
print("ok")
