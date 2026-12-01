"""Bench build: the typing trigger waits on a named event (no polling, no CPU while idle)."""
from pathlib import Path

R = Path(r"C:\Users\kgege\AppData\Local\Temp\claude\7948ef103f91cef8\98d305c0-a4ef-46ea-8ae4-1ed5ed867e52\scratchpad\v11bench")
p = R / "src-tauri" / "src" / "commands.rs"
s = p.read_text(encoding="utf-8")
old = '''/// Bench build: waits (file check every 250 ms, no IPC) for type.go, then tells the pages.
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
}'''
new = '''#[link(name = "kernel32")]
extern "system" {
    fn CreateEventW(attrs: *const core::ffi::c_void, manual: i32, initial: i32, name: *const u16) -> isize;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
}

/// Bench build: blocks (no CPU) on the event "Local\\GaeunMemoBenchType-<pid>" the harness sets
/// after writing type.go, then tells the pages.
pub fn bench_watch(app: AppHandle) {
    use tauri::Emitter;
    std::thread::spawn(move || {
        let name: Vec<u16> = format!("Local\\\\GaeunMemoBenchType-{}", std::process::id()).encode_utf16().chain(Some(0)).collect();
        let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        if ev == 0 {
            return;
        }
        unsafe { WaitForSingleObject(ev, u32::MAX) };
        let go = crate::store::data_dir().join("type.go");
        if let Some(secs) = std::fs::read_to_string(&go).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
            let _ = app.emit("bench-type", secs);
        }
    });
}'''
assert old in s
p.write_text(s.replace(old, new, 1), encoding="utf-8", newline="")
print("ok")
