"""Turns a scratch copy of the v1.1 source into a measurement-only build (never installed):
own app id (no single-instance link to the user's v1.1, own WebView2 folder), no Run value,
no tray icon, windows may sit off-screen, Chromium keeps rendering off-screen windows, and
two bench commands: marks (ready / painted / typed) and a typing driver started by a file."""
from pathlib import Path

R = Path(r"C:\Users\kgege\AppData\Local\Temp\claude\7948ef103f91cef8\98d305c0-a4ef-46ea-8ae4-1ed5ed867e52\scratchpad\v11bench")
T = R / "src-tauri"


def edit(rel, old, new, count=1):
    p = R / rel
    s = p.read_text(encoding="utf-8")
    assert old in s, (rel, old[:60])
    s = s.replace(old, new, count)
    p.write_text(s, encoding="utf-8", newline="")


# app identity and no bundle
edit("src-tauri/tauri.conf.json", '"productName": "GaeunMemo"', '"productName": "GaeunMemoBench"')
edit("src-tauri/tauri.conf.json", '"mainBinaryName": "gaeunmemo"', '"mainBinaryName": "gaeunmemo-bench"')
edit("src-tauri/tauri.conf.json", '"identifier": "com.gaeunmemo.app"', '"identifier": "com.gaeunmemo.bench"')
edit("src-tauri/tauri.conf.json", '"active": true', '"active": false')

# no Run value ever (the user's v1.1 owns "gaeunmemo")
p = T / "src" / "autostart.rs"
p.write_text('''//! Bench build: autostart is off and the registry is never touched.
pub const AUTOSTART_ARG: &str = "--autostart";
pub fn is_enabled() -> bool {
    false
}
pub fn set_enabled(_: bool) {}
pub fn remove_legacy() {}
''', encoding="utf-8", newline="")

# no tray icon on the user's taskbar
edit("src-tauri/src/main.rs", '''            if let Err(e) = tray::create(&h) {
                log!("tray: create failed: {e}");
            }''', '''            let _ = &tray::create; // bench build: no tray icon''')

# off-screen windows stay where the test data puts them
edit("src-tauri/src/windows.rs", '''pub fn fit_rect(b: Bounds, monitors: &[Rect], primary: Rect) -> Bounds {
''', '''pub fn fit_rect(b: Bounds, monitors: &[Rect], primary: Rect) -> Bounds {
    if std::env::var_os("GM_BENCH").is_some() {
        return b; // bench build: test windows stay off-screen
    }
''')
# an off-screen window counts as occluded and Chromium would stop rendering it: keep it
# rendering like a visible window (one --disable-features list: Chromium reads the last one)
edit("src-tauri/src/windows.rs", '"--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection ',
     '"--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion ')

# bench commands
edit("src-tauri/src/commands.rs", '''fn st(app: &AppHandle) -> tauri::State<'_, AppState> {''', '''/// Bench build: appends "<unix ms>\\t<kind>\\t<id>" to bench.txt in the data folder.
#[tauri::command]
pub async fn bench_mark(kind: String, id: String) -> R<()> {
    use std::io::Write;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let p = crate::store::data_dir().join("bench.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{ms}\\t{kind}\\t{id}");
    }
    Ok(())
}

/// Bench build: typing seconds once the harness has written type.go (0 = not yet / not this
/// note: only the note titled "메모 1" types).
#[tauri::command]
pub async fn bench_poll(app: AppHandle, id: String) -> R<u32> {
    let first = st(&app).with(|d| d.find(&id).map(|n| n.title == "메모 1").unwrap_or(false));
    let go = crate::store::data_dir().join("type.go");
    Ok(if first { std::fs::read_to_string(go).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) } else { 0 })
}

fn st(app: &AppHandle) -> tauri::State<'_, AppState> {''')
edit("src-tauri/src/main.rs", "            commands::theme_set,\n", "            commands::theme_set,\n            commands::bench_mark,\n            commands::bench_poll,\n")

# note page: marks and the typing driver
edit("ui/note.js", '''    if (document.hasFocus() && !folded && !locked) bodyEl.focus();
  })();''', '''    if (document.hasFocus() && !folded && !locked) bodyEl.focus();
    benchStart();
  })();

  // ---------- bench build only ----------
  function benchStart() {
    call('bench_mark', { kind: 'ready', id });
    requestAnimationFrame(() => requestAnimationFrame(() => call('bench_mark', { kind: 'painted', id })));
    const poll = setInterval(async () => {
      const secs = await call('bench_poll', { id });
      if (!secs) return;
      clearInterval(poll);
      // the same text and pace as GaeunMemo 2's p6bench: ≈16.7 chars/s, Enter every 24th
      const typed = Array.from('가나다라 abc 한글 입력 ');
      const sel = window.getSelection();
      sel.selectAllChildren(bodyEl);
      sel.collapseToEnd();
      let k = 0;
      call('bench_mark', { kind: 'type-start', id });
      const t = setInterval(() => {
        if (k % 24 === 23) document.execCommand('insertParagraph');
        else document.execCommand('insertText', false, typed[k % typed.length]);
        k++;
      }, 60);
      setTimeout(() => { clearInterval(t); call('bench_mark', { kind: 'type-end:' + k, id }); }, secs * 1000);
    }, 250);
  }''')
print("ok")
