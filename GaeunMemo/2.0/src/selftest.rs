//! `--mode selftest`: P1 behaviour checks with real window messages on off-screen,
//! never-activated windows. One JSON line: every check with pass/fail and detail.

use crate::app;
use crate::confirm;
use crate::list;
use crate::menu::Act;
use crate::metrics::{self, Json};
use crate::note::{self, WM_APP_HOVER, WM_APP_MENU};
use crate::theme::{g, Band, Theme};
use crate::win::px;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_TAB};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct T {
    out: Vec<String>,
    pass: usize,
    fail: usize,
}

impl T {
    fn check(&mut self, name: &str, ok: bool, detail: String) {
        if ok {
            self.pass += 1;
        } else {
            self.fail += 1;
        }
        self.out.push(Json::default().s("name", name).b("pass", ok).s("detail", &detail).finish());
    }
}

fn pump() {
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn wrect(h: HWND) -> RECT {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h, &mut r) };
    r
}

fn hit_at(h: HWND, cx: i32, cy: i32) -> u32 {
    let mut p = POINT { x: cx, y: cy };
    unsafe {
        ClientToScreen(h, &mut p);
        let lp = ((p.y as u16 as u32) << 16 | (p.x as u16 as u32)) as isize;
        SendMessageW(h, WM_NCHITTEST, 0, lp) as u32
    }
}

fn ht_name(v: u32) -> &'static str {
    match v {
        HTCLIENT => "CLIENT",
        HTCAPTION => "CAPTION",
        HTLEFT => "LEFT",
        HTRIGHT => "RIGHT",
        HTTOPLEFT => "TOPLEFT",
        HTTOPRIGHT => "TOPRIGHT",
        HTBOTTOM => "BOTTOM",
        HTBOTTOMLEFT => "BOTTOMLEFT",
        HTBOTTOMRIGHT => "BOTTOMRIGHT",
        _ => "?",
    }
}

pub fn run(out: &str) {
    note::register_class();
    let mut t = T { out: Vec::new(), pass: 0, fail: 0 };
    app::with(|a| {
        a.theme = Theme::Dark;
        a.band = Band::Thin;
    });
    let start = metrics::sample();
    let id = app::add("장보기", "우유 2개\n계란 한 판", Some(0), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let dpi = unsafe { GetDpiForWindow(h) };
    let s = unsafe { note::state_of(h).unwrap() };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(h, &mut rc) };
    let (w, hh) = (rc.right, rc.bottom);
    t.check("note default size 260×260", (w, hh) == (px(g::NOTE_W, dpi), px(g::NOTE_H, dpi)), format!("{w}×{hh} @ dpi {dpi}"));
    // test windows sit wholly outside the desktop, so showing them exposes nothing;
    // invalidate explicitly to exercise the paint path (on screen, ShowWindow does this)
    unsafe {
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 0);
        windows_sys::Win32::Graphics::Gdi::UpdateWindow(h);
    }
    let t0 = std::time::Instant::now();
    while !s.painted && t0.elapsed().as_millis() < 500 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        pump();
    }
    t.check("first paint", s.painted, format!("{} ms", t0.elapsed().as_millis()));

    // ---- hit-testing (report §6.2, F-06)
    let b = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
    let bar_y = px(4.0 + 17.0, dpi);
    let cases = [
        ("top edge middle drags", w / 2, 1, HTCAPTION),
        ("top-left corner resizes", 1, 1, HTTOPLEFT),
        ("top-right corner resizes", w - 2, 1, HTTOPRIGHT),
        ("left edge", 1, hh / 2, HTLEFT),
        ("right edge", w - 2, hh / 2, HTRIGHT),
        ("bottom edge", w / 2, hh - 2, HTBOTTOM),
        ("bottom-right corner", w - 2, hh - 2, HTBOTTOMRIGHT),
        ("title bar drags", px(40.0, dpi), bar_y, HTCAPTION),
        ("body is client", w / 2, hh / 2, HTCLIENT),
    ];
    for (name, x, y, want) in cases {
        let got = hit_at(h, x, y);
        t.check(&format!("hit: {name}"), got == want, format!("({x},{y}) frame={b} → {}", ht_name(got)));
    }
    let close_x = w - px(5.0 + 12.0, dpi);
    let got = hit_at(h, close_x, bar_y);
    t.check("hit: tool area drags while tools are hidden", got == HTCAPTION, ht_name(got).into());
    unsafe { SendMessageW(h, WM_APP_HOVER, 0, 0) };
    let got = hit_at(h, close_x, bar_y);
    t.check("hit: × is clickable while hovered", got == HTCLIENT, ht_name(got).into());

    // ---- min / max (WM_GETMINMAXINFO, F-01, F-29)
    unsafe {
        let mut mmi: MINMAXINFO = std::mem::zeroed();
        SendMessageW(h, WM_GETMINMAXINFO, 0, &mut mmi as *mut _ as isize);
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        t.check("min size 180×130", (mmi.ptMinTrackSize.x, mmi.ptMinTrackSize.y) == (px(180.0, dpi), px(130.0, dpi)), format!("{}×{}", mmi.ptMinTrackSize.x, mmi.ptMinTrackSize.y));
        let work = (mi.rcWork.right - mi.rcWork.left, mi.rcWork.bottom - mi.rcWork.top);
        t.check("maximise = monitor work area (taskbar stays visible)", (mmi.ptMaxSize.x, mmi.ptMaxSize.y) == work, format!("max {}×{} at ({},{}) work {}×{}", mmi.ptMaxSize.x, mmi.ptMaxSize.y, mmi.ptMaxPosition.x, mmi.ptMaxPosition.y, work.0, work.1));
    }

    // ---- fold per band (F-07, F-02)
    unsafe { SendMessageW(h, WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0) };
    let fh = |h| wrect(h).bottom - wrect(h).top;
    t.check("fold (thin band) = 4 + 34", fh(h) == px(38.0, dpi), format!("{}", fh(h)));
    app::cycle_band(); // thin → full
    pump();
    t.check("fold (제목 줄 band) = 34", fh(h) == px(34.0, dpi), format!("{}", fh(h)));
    app::cycle_band(); // full → none
    pump();
    t.check("fold (no band) = 34", fh(h) == px(34.0, dpi), format!("{}", fh(h)));
    app::cycle_band(); // none → thin
    unsafe { SendMessageW(h, WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0) };
    t.check("unfold restores the height", fh(h) == px(260.0, dpi), format!("{}", fh(h)));

    // ---- ⋯ menu placement and compact rule (F-25)
    note::open_menu(s);
    pump();
    let m = s.menu;
    t.check("⋯ opens the menu", !m.is_null(), String::new());
    if !m.is_null() {
        let mr = wrect(m);
        let nr = wrect(h);
        let one = 1; // the menu outline is one device pixel (v1.1 renders 1 CSS px as 1 device px)
        t.check("menu right edge = note right − 5 (+1 outline)", mr.right == nr.right - px(5.0, dpi) + one, format!("menu {} note {}", mr.right, nr.right));
        let compact_h = px(4.0 + 20.0 * 7.0 + 20.0 + 4.0, dpi) + 2 * one;
        t.check("260 px note → compact menu (top 2, rows 20)", mr.bottom - mr.top == compact_h && mr.top == nr.top + px(2.0, dpi) - one, format!("h {} (want {compact_h}) top {}", mr.bottom - mr.top, mr.top - nr.top));
        unsafe { SetWindowPos(h, std::ptr::null_mut(), 0, 0, px(260.0, dpi), px(320.0, dpi), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
        let mr = wrect(m);
        let full_h = px(4.0 + 28.0 * 7.0 + 28.0 + 4.0, dpi) + 2 * one;
        t.check("tall note → regular menu below the bar", mr.bottom - mr.top == full_h && mr.top == wrect(h).top + px(38.0, dpi) - one, format!("h {} (want {full_h}) top {}", mr.bottom - mr.top, mr.top - wrect(h).top));
        unsafe { SendMessageW(h, WM_APP_MENU, Act::Color(3).code(), 0) };
        t.check("colour swatch recolours and keeps the menu open", app::note(id).map(|n| n.color) == Some(3) && unsafe { IsWindow(m) } != 0, String::new());
        let before = app::band();
        unsafe { SendMessageW(h, WM_APP_MENU, Act::Band.code(), 0) };
        t.check("띠 모양 cycles and keeps the menu open", app::band() == before.next() && unsafe { IsWindow(m) } != 0, format!("{:?} → {:?}", before, app::band()));
        while app::band() != Band::Thin {
            app::cycle_band();
        }
        unsafe { DestroyWindow(m) };
        pump();
        t.check("menu close clears the note's menu handle", s.menu.is_null(), String::new());
    }

    // ---- lock (F-33 visuals) and full screen (F-29)
    unsafe { SendMessageW(h, WM_APP_MENU, Act::Lock.code(), 0) };
    let ro = unsafe { GetWindowLongW(s.body, GWL_STYLE) } as u32 & ES_READONLY as u32 != 0;
    t.check("잠금: model locked + body read-only", app::note(id).map(|n| n.locked) == Some(true) && ro, String::new());
    unsafe { SendMessageW(h, WM_APP_MENU, Act::Lock.code(), 0) };
    note::FORCE_FULL.with(|f| f.set(true));
    unsafe { SendMessageW(h, WM_SIZE, 0, 0) };
    let br = wrect(s.body);
    let want_top = wrect(h).top + px(38.0, dpi) + px(32.0, dpi) + px(1.0, dpi).max(1);
    t.check("전체화면: formatting row pushes the body down", br.top == want_top, format!("body top {} want {}", br.top - wrect(h).top, want_top - wrect(h).top));
    let n = app::note(id).unwrap();
    let l = note::layout(px(260.0, dpi), dpi, &n, true, true);
    t.check("전체화면: tools = pin, new, ⋯, restore, ×", l.tools.len() == 5 && l.tools[3].0 == note::Tool::Restore, format!("{:?}", l.tools.iter().map(|t| t.0).collect::<Vec<_>>()));
    note::FORCE_FULL.with(|f| f.set(false));
    unsafe { SendMessageW(h, WM_SIZE, 0, 0) };

    // ---- 항상 위 (F-12): the pin tool makes the window topmost and back
    let topmost = |h: HWND| unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
    note::click(s, note::Part::Tool(note::Tool::Pin));
    let pinned = app::note(id).map(|n| n.pinned) == Some(true) && topmost(h);
    note::click(s, note::Part::Tool(note::Tool::Pin));
    t.check("pin → topmost, again → normal", pinned && app::note(id).map(|n| n.pinned) == Some(false) && !topmost(h), String::new());

    // ---- 글자 크기 (F-13): Ctrl+wheel steps clamp to 10–32
    let fs = |id| app::note(id).map(|n| n.font_size).unwrap_or(0);
    unsafe { SendMessageW(h, note::WM_APP_FONT, 100, 0) };
    let hi = fs(id);
    unsafe { SendMessageW(h, note::WM_APP_FONT, (-100isize) as usize, 0) };
    let lo = fs(id);
    unsafe { SendMessageW(h, note::WM_APP_FONT, (g::FONT_DEFAULT as isize - lo as isize) as usize, 0) };
    t.check("font size clamps to 10–32", hi == g::FONT_MAX && lo == g::FONT_MIN && fs(id) == g::FONT_DEFAULT, format!("max {hi} min {lo}"));

    // ---- 제목 수정 (F-03 UI): typing renames live, Esc ends the edit
    unsafe { SendMessageW(h, WM_APP_MENU, Act::Rename.code(), 0) };
    let e = s.title_edit;
    let started = !e.is_null();
    if started {
        unsafe {
            SetWindowTextW(e, crate::win::wide("새 제목").as_ptr()); // EN_CHANGE → model
            SendMessageW(e, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        }
        pump();
    }
    t.check("rename: edit opens, text saved live, Esc closes", started && app::note(id).map(|n| n.title.clone()).as_deref() == Some("새 제목") && s.title_edit.is_null(), String::new());

    // ---- 색상 (F-08): new notes take the palette in turn
    let c1 = app::add("색 1", "", None, 0);
    let c2 = app::add("색 2", "", None, 0);
    let (k1, k2) = (app::note(c1).map(|n| n.color).unwrap_or(9), app::note(c2).map(|n| n.color).unwrap_or(9));
    app::delete_note(c1);
    app::delete_note(c2);
    t.check("new notes rotate through the 6 colours", k2 == (k1 + 1) % 6, format!("{k1} → {k2}"));

    // ---- delete flow (F-11; since 2026-12-02 into the trash without the card)
    // the card itself (still used by the trash): Esc keeps, Tab → 삭제 + Enter deletes
    confirm::show(h, id);
    pump();
    t.check("the 삭제하시겠습니까? card shows", confirm::is_showing(h), String::new());
    let card = unsafe { FindWindowExW(h, std::ptr::null_mut(), crate::win::wide("GM_Confirm").as_ptr(), std::ptr::null()) };
    unsafe { SendMessageW(card, WM_KEYDOWN, VK_ESCAPE as usize, 0) };
    pump();
    t.check("Esc = 유지 (note kept, card gone)", app::note(id).is_some() && !confirm::is_showing(h), String::new());
    let other = app::add("카드로 지우기", "내용", None, 0);
    app::open_note(other, Some((-15000, -14000)), false);
    let oh = app::window_of(other).unwrap();
    confirm::show(oh, other);
    let card = unsafe { FindWindowExW(oh, std::ptr::null_mut(), crate::win::wide("GM_Confirm").as_ptr(), std::ptr::null()) };
    unsafe {
        SendMessageW(card, WM_KEYDOWN, VK_TAB as usize, 0);
        SendMessageW(card, WM_KEYDOWN, VK_RETURN as usize, 0);
    }
    pump();
    t.check("Tab → 삭제, Enter: the note goes (to the trash)", app::note(other).is_none() && app::in_trash(other) && unsafe { IsWindow(oh) } == 0, String::new());
    note::request_delete(h, id);
    pump();
    t.check("메모 삭제 on a note with content: into the trash at once, no card", app::note(id).is_none() && app::in_trash(id) && unsafe { IsWindow(h) } == 0, String::new());
    let empty = app::add("", "", None, 0);
    app::open_note(empty, Some((-15000, -14000)), false);
    let eh = app::window_of(empty).unwrap();
    note::request_delete(eh, empty);
    pump();
    t.check("an empty note is removed, not kept in the trash", app::note(empty).is_none() && !app::in_trash(empty), String::new());
    let keep = app::add("남는 메모", "내용", None, 0);
    app::open_note(keep, Some((-15000, -14000)), false);
    app::close_note(keep);
    t.check("× keeps a note with content (window closed, still listed)", app::note(keep).map(|n| !n.open) == Some(true) && app::window_of(keep).is_none(), String::new());
    let gone = app::add("", "", None, 0);
    app::open_note(gone, Some((-15000, -14000)), false);
    app::close_note(gone);
    t.check("× removes an empty note", app::note(gone).is_none(), String::new());

    // ---- list (F-15)
    app::add("회의 메모", "화요일 3시", Some(4), 7_200_000);
    // P7 user report: an imported v1.1 note without an edit time (updatedAt 0) has no "n분 전"
    // text; measuring and drawing that empty text crashed the app in USER32 on Windows 11
    // 24H2 as soon as the list showed it. Also an empty body (empty preview).
    let no_time = app::add("시각 없는 메모", "", Some(1), 60_000);
    app::update(no_time, |n| n.updated_at = 0);
    list::open(false);
    pump();
    unsafe {
        windows_sys::Win32::Graphics::Gdi::RedrawWindow(list::hwnd(), std::ptr::null(), std::ptr::null_mut(), windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE | windows_sys::Win32::Graphics::Gdi::RDW_UPDATENOW | windows_sys::Win32::Graphics::Gdi::RDW_ALLCHILDREN);
    }
    let shown = list::items("").0.iter().any(|i| i.id == no_time && i.preview.is_empty() && list::ago(i.updated_at).is_empty());
    t.check("list draws a note with no edit time and no body (empty texts: no crash)", shown, String::new());
    let (items, total) = list::items("");
    t.check("list shows every note, newest edit first", items.len() == total && items.windows(2).all(|p| p[0].updated_at >= p[1].updated_at), format!("{} rows", items.len()));
    t.check("search filters title + text, case-insensitive", list::items("회의").0.len() == 1 && list::items("화요일").0.len() == 1, String::new());
    t.check("no match → empty result, total kept", list::items("zzzz").0.is_empty() && list::items("zzzz").1 == total, String::new());
    t.check("ago(): 방금 / n분 전 / n시간 전 / 어제", list::ago(app::now_ms()) == "방금" && list::ago(app::now_ms() - 180_000) == "3분 전" && list::ago(app::now_ms() - 7_200_000) == "2시간 전" && list::ago(app::now_ms() - 100_000_000) == "어제", String::new());

    // ---- P7 user report: typing 안녕 gave ㅇㅏㄴㄴㅕㅇ — the note's save (EM_STREAMOUT) ended
    // the IME composition, so the Korean IME committed every jamo by itself. A composition is
    // opened through IMM32 the way the IME does it (the window is never focused), the note
    // saves (EN_CHANGE and the save timer), and the syllable must still be open and grow.
    ime_check(&mut t);
    enter_check(&mut t);
    click_below_check(&mut t);
    placeholder_check(&mut t);
    trash_check(&mut t);
    pic_resize_check(&mut t);
    tall_picture_and_close_size_check(&mut t);

    // ---- theme switch repaints every window without error
    app::set_theme(Theme::Light);
    pump();
    app::set_theme(Theme::Dark);
    pump();
    t.check("theme switch round trip", app::theme() == Theme::Dark, String::new());

    // ---- leak: 20 rounds × 15 notes with menu + card opened and closed
    let mut base = metrics::sample();
    let mut trace: Vec<(u32, u32, u32)> = Vec::new();
    for round in 0..22 {
        let mut ids = Vec::new();
        for k in 0..15 {
            let id = app::add(&format!("leak {k}"), "x", None, 0);
            app::open_note(id, Some((-15000 + k * 20, -13000)), false);
            ids.push(id);
        }
        pump();
        for (k, &id) in ids.iter().enumerate() {
            let h = app::window_of(id).unwrap();
            let s = unsafe { note::state_of(h).unwrap() };
            note::open_menu(s);
            pump();
            if !s.menu.is_null() {
                unsafe { DestroyWindow(s.menu) };
            }
            if k % 3 == 0 {
                note::request_delete(h, id);
                let c = unsafe { FindWindowExW(h, std::ptr::null_mut(), crate::win::wide("GM_Confirm").as_ptr(), std::ptr::null()) };
                unsafe { SendMessageW(c, WM_KEYDOWN, VK_ESCAPE as usize, 0) };
            }
            pump();
        }
        for id in ids {
            app::delete_note(id);
        }
        pump();
        let m = metrics::sample();
        trace.push((m.gdi, m.user, m.handles));
        if round == 1 {
            base = m; // two warm-up rounds, then 20 measured rounds
        }
    }
    let end = metrics::sample();
    t.check(
        "no GDI / USER / handle growth over 20 rounds × 15 notes with menus and cards",
        (end.gdi as i64 - base.gdi as i64).abs() <= 2 && (end.user as i64 - base.user as i64).abs() <= 2 && (end.handles as i64 - base.handles as i64).abs() <= 4,
        format!("ΔGDI {} ΔUSER {} Δhandles {} Δprivate {:.2} MB; per round (gdi,user,handles) {:?}", end.gdi as i64 - base.gdi as i64, end.user as i64 - base.user as i64, end.handles as i64 - base.handles as i64, end.private_mb - base.private_mb, trace),
    );
    list::close();
    pump();
    let line = Json::default()
        .s("mode", "selftest")
        .n("dpi", dpi as f64)
        .n("pass", t.pass as f64)
        .n("fail", t.fail as f64)
        .sample("start", start)
        .sample("end", metrics::sample())
        .raw("checks", format!("[{}]", t.out.join(",")))
        .finish();
    metrics::append(out, &line);
    let _ = FillRect;
}

fn ime_check(t: &mut T) {
    use windows_sys::Win32::UI::Input::Ime::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    let name = "Hangul composition stays open while the note saves (안, not ㅇㅏㄴ)";
    unsafe {
        if ImmIsIME(GetKeyboardLayout(0)) == 0 {
            t.check(name, true, "skipped: no IME keyboard on this PC".into());
            return;
        }
    }
    let id = app::add("조합", "가", Some(2), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let b = note::body_of(h);
    let mut log = Vec::new();
    let mut alive = true;
    unsafe {
        SendMessageW(b, windows_sys::Win32::UI::Controls::EM_SETSEL as u32, 1, 1);
        let c = ImmGetContext(b);
        SendMessageW(b, WM_IME_STARTCOMPOSITION, 0, 0);
        for step in ["ㅇ", "아", "안"] {
            let w: Vec<u16> = step.encode_utf16().collect();
            ImmSetCompositionStringW(c, SCS_SETSTR, w.as_ptr() as _, (w.len() * 2) as u32, std::ptr::null(), 0);
            pump();
            SendMessageW(b, WM_IME_COMPOSITION, *w.last().unwrap() as usize, (GCS_COMPSTR | GCS_COMPATTR | CS_INSERTCHAR | CS_NOMOVECARET) as isize);
            // the note saves now: EN_CHANGE after the last save's 300 ms, and the save timer
            std::thread::sleep(std::time::Duration::from_millis(320));
            SendMessageW(h, WM_COMMAND, (windows_sys::Win32::UI::WindowsAndMessaging::EN_CHANGE as usize) << 16, b as isize);
            SendMessageW(h, WM_TIMER, 1 /* TIMER_SAVE */, 0);
            pump();
            let open = note::composing_of(h);
            let body = String::from_utf16_lossy(&crate::body::plain(b));
            let saved = app::note(id).map(|n| n.text).unwrap_or_default();
            log.push(format!("{step}: open {open}, body {body:?}, saved {saved:?}"));
            alive &= open && body == format!("가{step}");
        }
        ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
        SendMessageW(b, WM_IME_ENDCOMPOSITION, 0, 0);
        ImmReleaseContext(b, c);
    }
    t.check(name, alive, log.join("; "));
    app::close_note(id);
    pump();
}

/// User report 2026-12-01: in a note just opened, Enter pushed the whole text down — the caret
/// was at the start. It must be after the last character, with the view still at the top.
fn enter_check(t: &mut T) {
    let text: String = (1..=40).map(|k| format!("줄 {k}")).collect::<Vec<_>>().join("\n");
    let id = app::add("엔터", &text, Some(3), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let b = note::body_of(h);
    // RichEdit positions count a line break as one character; plain() gives CRLF
    let len = String::from_utf16_lossy(&crate::body::plain(b)).replace("\r\n", "\r").encode_utf16().count() as i32;
    let sel = crate::richedit::selection(b);
    let mut p = POINT { x: 0, y: 0 };
    unsafe { SendMessageW(b, 0x04DD /* EM_GETSCROLLPOS */, 0, &mut p as *mut _ as isize) };
    // Enter as the keyboard sends it
    unsafe {
        SendMessageW(b, WM_KEYDOWN, VK_RETURN as usize, 0x001C_0001);
        SendMessageW(b, WM_CHAR, 0x0D, 0x001C_0001);
        SendMessageW(b, WM_KEYUP, VK_RETURN as usize, 0xC01C_0001u32 as isize);
    }
    pump();
    let after = String::from_utf16_lossy(&crate::body::plain(b)).replace("\r\n", "\n").replace('\r', "\n");
    let sel2 = crate::richedit::selection(b);
    // the line break went in after "줄 40": the text before it is unchanged
    let ok = sel == (len, len) && p.y == 0 && sel2 == (len + 1, len + 1) && after.trim_end_matches('\n') == text;
    t.check("a note opens with the caret after its text, view at the top (Enter adds a line at the end)", ok, format!("caret {sel:?} of {len}, after Enter {sel2:?}, scroll y {}, starts {:?}, ends {:?}, {} chars", p.y, after.chars().take(6).collect::<String>(), after.chars().rev().take(6).collect::<String>(), after.chars().count()));
    app::close_note(id);
    pump();
}

/// User report 2026-12-01: a pasted picture enlarged by dragging its corner handle came back
/// at its old size after the note was closed and opened again.
/// (1) a real corner drag sent as mouse messages to the never-focused, off-screen body —
/// RichEdit follows the real cursor while dragging, so the size it reaches is not ours to
/// pick; (2) RichEdit leaving the picture at exactly 200 CSS px, as a drag would: the width
/// must be saved, come back after closing and opening, and survive a narrower note.
fn pic_resize_check(t: &mut T) {
    let id = app::add("사진 크기", "", Some(4), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let b = note::body_of(h);
    let dpi = unsafe { GetDpiForWindow(h) } as f64;
    let scale = dpi / 96.0;
    let name = crate::images::add(crate::images::sample_png(120, 80)).unwrap_or_default();
    crate::richedit::insert_picture(b, &name);
    let wait_shown = |note: HWND, key: &str| {
        for _ in 0..80 {
            pump();
            if crate::images::shown_css(note, key).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        for _ in 0..8 {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    };
    let saved_width = || {
        unsafe { SendMessageW(h, WM_TIMER, 1 /* TIMER_SAVE */, 0) };
        pump();
        let html = app::note(id).map(|n| n.html).unwrap_or_default();
        html.split("width=\"").nth(1).and_then(|s| s.split('"').next()).and_then(|s| s.parse::<u32>().ok())
    };
    wait_shown(h, &name);
    let w0 = crate::richedit::picture_widths(b);

    // (1) the picture is the first character: select it, drag its bottom-right handle
    let (x, y) = unsafe {
        let mut p = POINTL { x: 0, y: 0 };
        SendMessageW(b, 0x00D6 /* EM_POSFROMCHAR */, &mut p as *mut _ as usize, 0);
        (p.x, p.y)
    };
    let css = crate::images::shown_css(h, &name).unwrap_or((0.0, 0.0));
    let (pw, ph) = ((css.0 * scale).round() as i32, (css.1 * scale).round() as i32);
    let lp = |x: i32, y: i32| ((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize;
    unsafe {
        SendMessageW(b, 0x00B1 /* EM_SETSEL */, 0, 1);
        pump();
        let (hx, hy) = (x + pw - 1, y + ph - 1);
        SendMessageW(b, WM_MOUSEMOVE, 0, lp(hx, hy));
        SendMessageW(b, WM_LBUTTONDOWN, 0x0001, lp(hx, hy));
        for k in 1..=8 {
            SendMessageW(b, WM_MOUSEMOVE, 0x0001, lp(hx + 4 * k, hy + 3 * k));
        }
        SendMessageW(b, WM_LBUTTONUP, 0, lp(hx + 32, hy + 24));
    }
    pump();
    let w1 = crate::richedit::picture_widths(b);
    let s1 = saved_width();
    t.check(
        "picture corner drag (mouse messages): the new width is saved as <img width>",
        // shown at min(saved width, text width) — a drag may go past the text width
        w1.len() == 1 && w0.len() == 1 && w1[0] != w0[0] && s1.is_some_and(|w| ((w as f64).min(crate::richedit::text_css_width(b)) * scale - w1[0] as f64).abs() <= 2.0 * scale),
        format!("{w0:?} → {w1:?} px, saved {s1:?} css px"),
    );

    // (1b) a side handle: RichEdit stretched it wide and flat (user report 2026-12-01 —
    // 260 × 20 CSS px). The width is the user's; the height follows the picture's shape again.
    let aspect = 80.0 / 120.0;
    let flat_set = crate::richedit::test_resize_picture(b, 0, 260.0, Some(20.0));
    let flat_before = crate::richedit::test_picture_css(b, 0);
    unsafe { SendMessageW(b, WM_LBUTTONUP, 0, lp(x + 5, y + 5)) };
    pump();
    let flat_after = crate::richedit::test_picture_css(b, 0);
    let text_css = crate::richedit::text_css_width(b);
    let s_flat = saved_width();
    t.check(
        "picture stretched flat by a side handle: its shape comes back, the width is kept",
        flat_set
            && flat_before.is_some_and(|(w, hh)| (w - 260.0).abs() < 1.0 && (hh - 20.0).abs() < 1.0)
            && flat_after.is_some_and(|(w, hh)| (w - 260.0f64.min(text_css)).abs() <= 1.5 && (hh - w * aspect).abs() <= 1.5)
            && s_flat == Some(260),
        format!("{flat_before:?} → {flat_after:?} css px (text {text_css:.1}), saved {s_flat:?}"),
    );

    // (2) RichEdit leaves the picture at 200 CSS px; the button comes up
    let key1 = unsafe { note::state_of(h) }.map(|_| crate::rich::pic_key(&name, s_flat)).unwrap_or_default();
    let ok_set = crate::richedit::test_resize_picture(b, 0, 200.0, None);
    unsafe {
        SendMessageW(b, 0x00B1 /* EM_SETSEL */, 0, 1);
        SendMessageW(b, WM_LBUTTONUP, 0, lp(x + 5, y + 5));
    }
    pump();
    let s2 = saved_width();
    let w2 = crate::richedit::picture_widths(b);
    t.check("picture resized to 200 CSS px: saved as width=\"200\"", ok_set && s2 == Some(200) && w2.first().is_some_and(|&w| (w - (200.0 * scale).round() as i32).abs() <= 2), format!("from {key1:?}: {w2:?} px, saved {s2:?}"));
    // only the bottom handle: squashed to 200 × 30, the width stays and the shape comes back
    let squash_set = crate::richedit::test_resize_picture(b, 0, 200.0, Some(30.0));
    unsafe {
        SendMessageW(b, 0x00B1 /* EM_SETSEL */, 0, 1); // a resized picture stays selected
        SendMessageW(b, WM_LBUTTONUP, 0, lp(x + 5, y + 5));
    }
    pump();
    let squashed = crate::richedit::test_picture_css(b, 0);
    let s3 = saved_width();
    t.check(
        "picture squashed by the bottom handle: its shape comes back at the same width",
        squash_set && s3 == Some(200) && squashed.is_some_and(|(w, hh)| (w - 200.0).abs() <= 1.5 && (hh - 200.0 * aspect).abs() <= 1.5),
        format!("{squashed:?} css px, saved {s3:?}"),
    );
    // closed with X, opened again
    unsafe { SendMessageW(h, WM_CLOSE, 0, 0) };
    pump();
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h2 = app::window_of(id).unwrap();
    let b2 = note::body_of(h2);
    wait_shown(h2, &crate::rich::pic_key(&name, Some(200)));
    let w3 = crate::richedit::picture_widths(b2);
    let want = (200.0 * scale).round() as i32;
    let shape = crate::richedit::test_picture_css(b2, 0);
    t.check(
        "resized picture: the same size after closing and opening the note",
        w3.len() == 1 && (w3[0] - want).abs() <= 2 && shape.is_some_and(|(w, hh)| (w - 200.0).abs() <= 1.5 && (hh - 200.0 * aspect).abs() <= 1.5),
        format!("{w3:?} px (want {want}), {shape:?} css px"),
    );
    // a narrower note fits it to the text; wider again, back to the user's width
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h2, &mut rc) };
    let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
    unsafe { SetWindowPos(h2, std::ptr::null_mut(), 0, 0, px(g::MIN_W, dpi as u32), wh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    pump();
    let narrow = crate::richedit::picture_widths(b2);
    let text_w = (crate::richedit::text_css_width(b2) * scale).round() as i32;
    unsafe { SetWindowPos(h2, std::ptr::null_mut(), 0, 0, ww, wh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    pump();
    let back = crate::richedit::picture_widths(b2);
    t.check(
        "resized picture: a narrower note fits it to the text, wider again shows the user's width",
        text_w < want && narrow.len() == 1 && (narrow[0] - text_w).abs() <= 2 && back.len() == 1 && (back[0] - want).abs() <= 2,
        format!("narrow {narrow:?} (text {text_w}), back {back:?} (want {want})"),
    );
    app::close_note(id);
    pump();
}

/// User report 2026-12-01: a tall screenshot at the end of a note came up squashed to one
/// text line when the note was opened again — the line spacing pass also handled a phantom
/// paragraph after the story's end and set exact spacing over the picture's paragraph.
/// Also: a note closed with X keeps its size for the next opening (the default-size
/// variant was tried and dropped — user decision 2026-12-01).
fn tall_picture_and_close_size_check(t: &mut T) {
    let name = crate::images::add(crate::images::sample_png(387, 619)).unwrap_or_default();
    let id = app::add("세로 사진", "글", Some(5), 60_000);
    app::update(id, |n| n.html = format!("글<br><img data-gm=\"{name}\">"));
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let b = note::body_of(h);
    for _ in 0..80 {
        pump();
        if crate::images::shown_css(h, &name).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    pump();
    let cps = crate::richedit::test_picture_positions(b);
    let rule = cps.first().map(|&c| crate::richedit::test_line_rule(b, c));
    let shape = cps.first().and_then(|&c| crate::richedit::test_picture_css(b, c));
    t.check(
        "a tall picture at the end of a note keeps its shape when the note opens (at-least spacing)",
        rule.is_some_and(|(r, _)| r == 3) && shape.is_some_and(|(w, hh)| (hh - w * 619.0 / 387.0).abs() <= 1.5),
        format!("rule {rule:?}, picture {shape:?} css px"),
    );
    // closed by the user: the size it had is kept
    app::set_rect(id, (-15000.0, -15000.0, 400.0, 300.0));
    unsafe { SendMessageW(h, WM_CLOSE, 0, 0) };
    pump();
    let r = app::note(id).and_then(|n| n.rect);
    t.check(
        "a note closed with X keeps its place and size for the next opening",
        r == Some((-15000.0, -15000.0, 400.0, 300.0)) && app::window_of(id).is_none(),
        format!("{r:?}"),
    );
}

/// User report 2026-12-01 (second time): clicking the empty space under a short note's text to
/// start typing put the caret on the last line where clicked — at its start — and Enter then
/// pushed the text down. A click under the text puts the caret after it; a click on the text
/// still puts it there.
fn click_below_check(t: &mut T) {
    let text = "첫 줄\n둘째 줄";
    let id = app::add("클릭", text, Some(1), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let b = note::body_of(h);
    let dpi = unsafe { GetDpiForWindow(h) } as i32;
    let lp = |x: i32, y: i32| ((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize;
    let click = |x: i32, y: i32| unsafe {
        SendMessageW(b, WM_LBUTTONDOWN, 0x0001, lp(x, y));
        SendMessageW(b, WM_LBUTTONUP, 0, lp(x, y));
        pump();
        crate::richedit::selection(b)
    };
    let s = |v: f64| (v * dpi as f64 / 96.0).round() as i32;
    let end = 8; // "첫 줄\r둘째 줄"
    let on_text = click(s(20.0), s(10.0));
    let below = click(s(20.0), s(150.0));
    unsafe {
        SendMessageW(b, WM_KEYDOWN, VK_RETURN as usize, 0x001C_0001);
        SendMessageW(b, WM_CHAR, 0x0D, 0x001C_0001);
        SendMessageW(b, WM_KEYUP, VK_RETURN as usize, 0xC01C_0001u32 as isize);
    }
    pump();
    let after = String::from_utf16_lossy(&crate::body::plain(b)).replace("\r\n", "\n").replace('\r', "\n");
    t.check(
        "a click under the text puts the caret after it (Enter adds a line, the text stays); a click on the text puts it there",
        on_text.0 < 3 && below == (end, end) && after.trim_end_matches('\n') == text && after.len() > text.len(),
        format!("on text {on_text:?}, below {below:?}, after Enter {:?}", after.replace('\n', "|")),
    );
    app::close_note(id);
    pump();
}

/// User report 2026-12-01 (third time): in an empty note, each Enter slid the "메모"
/// placeholder one line down. Real pixels of a DWM-cloaked on-screen note (never shown, never
/// focused): after three Enters nothing but paper below the first line; after a typed
/// character no placeholder pixels next to it.
fn placeholder_check(t: &mut T) {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
    let id = app::add("", "", Some(1), 60_000);
    app::open_note(id, Some((-15000, -15000)), false);
    pump();
    let h = app::window_of(id).unwrap();
    let on: i32 = 1;
    let mut cloaked: u32 = 0;
    unsafe {
        DwmSetWindowAttribute(h, 13 /* DWMWA_CLOAK */, &on as *const i32 as *const _, 4);
        DwmGetWindowAttribute(h, 14 /* DWMWA_CLOAKED */, &mut cloaked as *mut u32 as *mut _, 4);
    }
    let name = "empty note: Enter keeps the \"메모\" placeholder on the first line; typing removes it (screen pixels)";
    if cloaked == 0 {
        t.check(name, false, "could not cloak the window: not put on the screen".into());
        app::close_note(id);
        pump();
        return;
    }
    unsafe { SetWindowPos(h, HWND_BOTTOM, 120, 120, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
    for _ in 0..10 {
        pump();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let b = note::body_of(h);
    let dpi = unsafe { GetDpiForWindow(h) } as f64;
    let paper = crate::theme::pal(app::theme()).paper;
    let paper_bgrx = ((paper & 0xFF) << 16) | (paper & 0xFF00) | ((paper >> 16) & 0xFF);
    let mut br = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut nr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        GetWindowRect(b, &mut br);
        GetWindowRect(h, &mut nr);
    }
    let (bx, by) = (br.left - nr.left, br.top - nr.top);
    let line = (14.0 * 1.6 * dpi / 96.0).round() as i32;
    // non-paper pixels in body rows [y0, y1) and columns [x0, x1) (client px of the body)
    let ink = |img: &[u32], w: i32, x0: i32, x1: i32, y0: i32, y1: i32| {
        let mut n = 0;
        for y in (by + y0).max(0)..(by + y1).min(img.len() as i32 / w) {
            for x in (bx + x0).max(0)..(bx + x1).min(w) {
                if img[(y * w + x) as usize] & 0xFFFFFF != paper_bgrx {
                    n += 1;
                }
            }
        }
        n
    };
    let key = |k: u32, ch: u16| unsafe {
        SendMessageW(b, WM_KEYDOWN, k as usize, 0x001C_0001);
        SendMessageW(b, WM_CHAR, ch as usize, 0x001C_0001);
        SendMessageW(b, WM_KEYUP, k as usize, 0xC01C_0001u32 as isize);
        pump();
    };
    let text_w = (br.right - br.left) - (30.0 * dpi / 96.0) as i32;
    let (w, _, first) = crate::visual::grab(h);
    let top_before = ink(&first, w, 0, text_w, 0, line + 4);
    // the screen in the middle of each Enter (at the change notification, before any redraw)
    MID_GRABS.with(|m| m.borrow_mut().clear());
    crate::body::MID_EDIT_HOOK.with(|c| c.set(Some(mid_grab)));
    for _ in 0..3 {
        key(VK_RETURN as u32, 0x0D);
    }
    crate::body::MID_EDIT_HOOK.with(|c| c.set(None));
    let mid_below: Vec<i32> = MID_GRABS.with(|m| m.borrow().iter().map(|(w, img)| ink(img, *w, 0, text_w, line + 6, 5 * line)).collect());
    let (w, _, after) = crate::visual::grab(h);
    let top_after = ink(&after, w, 0, text_w, 0, line + 4);
    let below = ink(&after, w, 0, text_w, line + 6, 5 * line);
    // a character typed on the fourth line: the placeholder goes, also from the first line
    key(0x41, '가' as u16);
    let (w, _, typed) = crate::visual::grab(h);
    let top_typed = ink(&typed, w, 0, text_w, 0, line + 4);
    t.check(
        name,
        top_before > 0 && top_after > 0 && below == 0 && top_typed == 0 && mid_below.len() == 3 && mid_below.iter().all(|&n| n == 0),
        format!("first line ink {top_before} → {top_after} after 3 Enters, below it {below} (in the middle of each Enter: {mid_below:?}); after typing, first line {top_typed}"),
    );
    unsafe { SetWindowPos(h, std::ptr::null_mut(), -15000, -15000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    app::close_note(id);
    pump();
}

thread_local! {
    static MID_GRABS: std::cell::RefCell<Vec<(i32, Vec<u32>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// MID_EDIT_HOOK for `placeholder_check`: the note's screen pixels right now.
fn mid_grab(body: HWND) {
    let note = unsafe { GetParent(body) };
    let (w, _, img) = crate::visual::grab(note);
    MID_GRABS.with(|m| m.borrow_mut().push((w, img)));
}

/// The trash in the list window (user request 2026-12-02): the 휴지통 tool shows it; a row's
/// 복원 puts the note back; 영구 삭제 and 비우기 ask first; ← goes back; 30 days and it goes.
fn trash_check(t: &mut T) {
    list::open(false);
    pump();
    let lh = list::hwnd();
    // start from an empty trash
    app::with(|a| a.trash.clear());
    let a_id = app::add("휴지통 A", "첫째", Some(0), 0);
    let b_id = app::add("휴지통 B", "둘째", Some(1), 0);
    app::delete_note(a_id);
    app::delete_note(b_id);
    let lp = |x: i32, y: i32| ((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize;
    let click_tool = |tool: list::Tool| {
        if let Some((_, r)) = list::tools_for_test().into_iter().find(|(k, _)| *k == tool) {
            let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            unsafe {
                SendMessageW(lh, WM_LBUTTONDOWN, 1, lp(x, y));
                SendMessageW(lh, WM_LBUTTONUP, 0, lp(x, y));
            }
            pump();
            true
        } else {
            false
        }
    };
    let kinds = |v: Vec<(list::Tool, RECT)>| v.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
    let list_tools = kinds(list::tools_for_test());
    let opened = click_tool(list::Tool::Trash) && list::is_trash();
    let trash_tools = kinds(list::tools_for_test());
    let (rows, items) = list::rows_for_test();
    let titles: Vec<String> = items.iter().map(|i| i.title.clone()).collect();
    t.check(
        "list bar: 휴지통 left of + and ×; it shows the trash (newest deletion first) with ← and 비우기",
        list_tools == [list::Tool::Trash, list::Tool::New, list::Tool::Close] && opened && trash_tools == [list::Tool::Back, list::Tool::Empty, list::Tool::Close] && titles == ["휴지통 B", "휴지통 A"],
        format!("{list_tools:?} → {trash_tools:?}, rows {titles:?}"),
    );
    t.check("trash rows: 30일 후 삭제 for a note deleted now", items.first().is_some_and(|i| list::left_in_trash(i.deleted_at) == "30일 후 삭제"), items.first().map(|i| list::left_in_trash(i.deleted_at)).unwrap_or_default());
    // 복원 on row A (its button, under the mouse)
    let ia = items.iter().position(|i| i.id == a_id).unwrap_or(0);
    if let Some([restore, _]) = list::trash_buttons_for_test(ia) {
        let (x, y) = ((restore.left + restore.right) / 2, (restore.top + restore.bottom) / 2);
        unsafe {
            SendMessageW(rows, WM_MOUSEMOVE, 0, lp(x, y));
            SendMessageW(rows, WM_LBUTTONDOWN, 1, lp(x, y));
            SendMessageW(rows, WM_LBUTTONUP, 0, lp(x, y));
        }
        pump();
    }
    t.check("복원: back in the list (closed), out of the trash", app::note(a_id).is_some_and(|n| !n.open && n.title == "휴지통 A") && !app::in_trash(a_id), String::new());
    // 영구 삭제 on row B: the card asks; Esc keeps it, Tab + Enter removes it
    let (_, items) = list::rows_for_test();
    let ib = items.iter().position(|i| i.id == b_id).unwrap_or(0);
    let purge_click = || {
        if let Some([_, purge]) = list::trash_buttons_for_test(ib) {
            let (x, y) = ((purge.left + purge.right) / 2, (purge.top + purge.bottom) / 2);
            unsafe {
                SendMessageW(rows, WM_MOUSEMOVE, 0, lp(x, y));
                SendMessageW(rows, WM_LBUTTONDOWN, 1, lp(x, y));
                SendMessageW(rows, WM_LBUTTONUP, 0, lp(x, y));
            }
            pump();
        }
    };
    let card = || unsafe { FindWindowExW(lh, std::ptr::null_mut(), crate::win::wide("GM_Confirm").as_ptr(), std::ptr::null()) };
    // the narrowest list: the questions must still fit their cards
    let mut lr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(lh, &mut lr) };
    let ldpi = unsafe { GetDpiForWindow(lh) };
    unsafe { SetWindowPos(lh, std::ptr::null_mut(), 0, 0, crate::win::px(g::LIST_MIN_W, ldpi), lr.bottom - lr.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    pump();
    purge_click();
    let purge_fit = confirm::question_fit(lh);
    let asked = confirm::is_showing(lh);
    unsafe { SendMessageW(card(), WM_KEYDOWN, VK_ESCAPE as usize, 0) };
    pump();
    let kept = app::in_trash(b_id);
    purge_click();
    unsafe {
        SendMessageW(card(), WM_KEYDOWN, VK_TAB as usize, 0);
        SendMessageW(card(), WM_KEYDOWN, VK_RETURN as usize, 0);
    }
    pump();
    t.check("영구 삭제 asks first (Esc keeps it); 삭제 removes it for good", asked && kept && !app::in_trash(b_id) && app::note(b_id).is_none(), format!("asked {asked}, kept after Esc {kept}"));
    // 비우기
    let c_id = app::add("휴지통 C", "셋째", Some(2), 0);
    let d_id = app::add("휴지통 D", "넷째", Some(3), 0);
    app::delete_note(c_id);
    app::delete_note(d_id);
    click_tool(list::Tool::Empty);
    let empty_fit = confirm::question_fit(lh);
    let asked = confirm::is_showing(lh);
    unsafe {
        SendMessageW(card(), WM_KEYDOWN, VK_TAB as usize, 0);
        SendMessageW(card(), WM_KEYDOWN, VK_RETURN as usize, 0);
    }
    pump();
    let (_, left) = list::rows_for_test();
    t.check(
        "영구 삭제 / 비우기 questions fit their cards at the narrowest list (not cut)",
        purge_fit.is_some_and(|(w, room)| w <= room) && empty_fit.is_some_and(|(w, room)| w <= room),
        format!("영구 삭제 {purge_fit:?}, 비우기 {empty_fit:?} (text px, room px)"),
    );
    unsafe { SetWindowPos(lh, std::ptr::null_mut(), 0, 0, lr.right - lr.left, lr.bottom - lr.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
    pump();
    t.check("비우기 asks, then the trash is empty", asked && !app::in_trash(c_id) && !app::in_trash(d_id) && left.is_empty() && app::with(|a| a.trash.is_empty()), format!("asked {asked}, {} rows left", left.len()));
    // 30 days: a note deleted 31 days ago goes when the trash is shown
    let e_id = app::add("오래된 메모", "다섯째", Some(4), 0);
    app::delete_note(e_id);
    app::with(|a| {
        if let Some(e) = a.trash.iter_mut().find(|(n, _)| n.id == e_id) {
            e.1 = app::now_ms().saturating_sub(crate::store::TRASH_KEEP_MS as u64 + 86_400_000);
        }
    });
    click_tool(list::Tool::Back);
    let back = !list::is_trash();
    click_tool(list::Tool::Trash);
    t.check("← goes back to the notes; a note deleted 31 days ago is gone from the trash", back && !app::in_trash(e_id), String::new());
    click_tool(list::Tool::Back);
    app::delete_note(a_id);
    app::with(|a| a.trash.clear());
    list::close();
    pump();
}
