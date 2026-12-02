//! GM_List: the note list window (v1.1 list.html / list.css / list.js, F-15).

use crate::app;
use crate::confirm;
use crate::gfx::{self, rect, ws, FontSpec};
use crate::icons::{self, Icon};
use crate::menu::{self, Act};
use crate::note::{self, WM_APP_CONFIRM, WM_APP_MENU, WM_APP_MENUCLOSED};
use crate::theme::{g, mix, pal, Band, EDGE, PALETTE};
use crate::win::{px, wide, x_of, y_of};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{EM_SETMARGINS, EM_SETSEL};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "GM_List";
const ROWS: &str = "GM_Rows";
const TIMER_AGO: usize = 1;

thread_local! {
    static LIST: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
    /// where the list was last time (logical px), from the store
    static SAVED: Cell<Option<(f64, f64, f64, f64)>> = const { Cell::new(None) };
}

pub fn set_saved(rect: Option<(f64, f64, f64, f64)>) {
    SAVED.with(|s| s.set(rect));
}

/// The list window's rectangle in logical px.
fn logical_rect(h: HWND) -> Option<(f64, f64, f64, f64)> {
    unsafe {
        let mut r = rect(0, 0, 0, 0);
        if IsIconic(h) != 0 {
            // minimised from its taskbar button: the place it comes back to, not the
            // off-screen icon position
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(h, &mut wp) == 0 {
                return None;
            }
            r = wp.rcNormalPosition;
        } else if GetWindowRect(h, &mut r) == 0 {
            return None;
        }
        let k = 96.0 / GetDpiForWindow(h).max(96) as f64;
        let l = |v: i32| (v as f64 * k * 10.0).round() / 10.0;
        Some((l(r.left), l(r.top), l(r.right - r.left), l(r.bottom - r.top)))
    }
}

fn remember(h: HWND, open: bool) {
    if crate::store::active() {
        let rect = logical_rect(h).or_else(|| SAVED.with(|s| s.get()));
        SAVED.with(|s| s.set(rect));
        crate::store::send(crate::store::Cmd::Window { name: "list".into(), open, rect });
    }
}

pub fn is_open() -> bool {
    !LIST.with(|l| l.get()).is_null()
}
/// Test helper: the list's v1.1 scroll bar window.
pub fn bar_for_test() -> HWND {
    unsafe { st(hwnd()).map_or(std::ptr::null_mut(), |s| s.vbar) }
}

pub fn hwnd() -> HWND {
    LIST.with(|l| l.get())
}

#[derive(Clone)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub preview: String,
    pub color: usize,
    pub open: bool,
    pub locked: bool,
    pub updated_at: u64,
    /// in the trash: when it was deleted (ms); 0 in the list
    pub deleted_at: u64,
}

/// What the confirm card over the list is asking about.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Purge(u64),
    Empty,
}

/// The tools of the list's top bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Trash,
    New,
    Close,
    Back,
    Empty,
}

struct State {
    search: HWND,
    rows: HWND,
    vbar: HWND,
    hot: Option<usize>,
    down: Option<usize>,
    ctx: Option<u64>,
    /// showing the trash instead of the notes (user request 2026-12-02)
    trash: bool,
    ask: Option<Ask>,
}

struct Rows {
    /// the trash's rows (복원 / 영구 삭제 on the hovered row)
    trash: bool,
    items: Vec<Item>,
    scroll: i32,
    hot: Option<usize>,
    focus: Option<usize>,
    keyboard: bool,
    total: usize,
}

fn register() {
    unsafe {
        for (name, p) in [(CLASS, list_proc as unsafe extern "system" fn(_, _, _, _) -> _), (ROWS, rows_proc as _)] {
            let n = wide(name);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: if name == ROWS { CS_DBLCLKS } else { 0 },
                lpfnWndProc: Some(p),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: if name == ROWS { std::ptr::null_mut() } else { crate::shell::app_icon(GetSystemMetrics(SM_CXICON)) },
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: n.as_ptr(),
                hIconSm: if name == ROWS { std::ptr::null_mut() } else { crate::shell::app_icon(GetSystemMetrics(SM_CXSMICON)) },
            };
            RegisterClassExW(&wc);
        }
    }
}

/// "방금 / n분 전 / n시간 전 / 어제 / n일 전 / M월 D일" (list.js ago()).
pub fn ago(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    let s = app::now_ms().saturating_sub(ms) as f64 / 1000.0;
    if s < 60.0 {
        "방금".into()
    } else if s < 3600.0 {
        format!("{}분 전", (s / 60.0) as u64)
    } else if s < 86400.0 {
        format!("{}시간 전", (s / 3600.0) as u64)
    } else if s < 172800.0 {
        "어제".into()
    } else if s < 604800.0 {
        format!("{}일 전", (s / 86400.0) as u64)
    } else {
        // local date without chrono: SYSTEMTIME of the timestamp
        unsafe {
            use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
            use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
            let t = ms * 10_000 + 116_444_736_000_000_000;
            let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
            let mut utc: SYSTEMTIME = std::mem::zeroed();
            let mut loc: SYSTEMTIME = std::mem::zeroed();
            FileTimeToSystemTime(&ft, &mut utc);
            SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc);
            format!("{}월 {}일", loc.wMonth, loc.wDay)
        }
    }
}

thread_local! {
    /// The search text of each note, lower-cased, while the list is open (P6: lower-casing
    /// every note on each key cost 1.7 ms at 1,000 notes; the target is ≤ 1 ms). Each entry
    /// carries a fingerprint of the note's title and text, so an edited note is redone.
    /// Freed when the list window closes.
    static LOWER: RefCell<HashMap<u64, (u64, String)>> = RefCell::new(HashMap::new());
}

/// A fast 64-bit fingerprint of title + text (not cryptographic: it only tells whether the
/// cached lower-case copy is still the note's text).
fn fingerprint(title: &str, text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ ((title.len() as u64) << 32 | text.len() as u64);
    for part in [title.as_bytes(), text.as_bytes()] {
        let mut chunks = part.chunks_exact(8);
        for c in &mut chunks {
            h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x0000_0100_0000_01B3);
            h ^= h >> 29;
        }
        let mut w = [0u8; 8];
        w[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
        h = (h ^ u64::from_le_bytes(w)).wrapping_mul(0x0000_0100_0000_01B3);
        h ^= h >> 29;
    }
    h
}

/// `format!("{title}\n{text}").to_lowercase().contains(q)` (`q` already lower-cased), the
/// lower-cased text kept between keys.
fn matches(cache: &mut HashMap<u64, (u64, String)>, n: &app::Note, q: &str) -> bool {
    let fp = fingerprint(&n.title, &n.text);
    let e = cache.entry(n.id).or_insert_with(|| (!fp, String::new()));
    if e.0 != fp {
        *e = (fp, format!("{}\n{}", n.title, n.text).to_lowercase());
    }
    e.1.contains(q)
}

/// Newest edit first; ties keep "newest created first"; filtered by the search box.
pub fn items(query: &str) -> (Vec<Item>, usize) {
    items_in(query, false)
}

/// The list's rows, or the trash's (newest deletion first).
pub fn items_in(query: &str, trash: bool) -> (Vec<Item>, usize) {
    let q = query.trim().to_lowercase();
    app::with(|a| {
        let deleted: HashMap<u64, u64> = if trash { a.trash.iter().map(|(n, at)| (n.id, *at)).collect() } else { HashMap::new() };
        let mut v: Vec<&app::Note> = if trash { a.trash.iter().map(|(n, _)| n).collect() } else { a.notes.iter().collect() };
        if trash {
            v.sort_by(|x, y| deleted[&y.id].cmp(&deleted[&x.id]).then(y.seq.cmp(&x.seq)));
        } else {
            v.sort_by(|x, y| y.updated_at.cmp(&x.updated_at).then(y.seq.cmp(&x.seq)));
        }
        let total = v.len();
        let items = LOWER.with(|c| {
            let mut cache = c.borrow_mut();
            if !q.is_empty() && cache.len() > total {
                // deleted notes
                let ids: std::collections::HashSet<u64> = v.iter().map(|n| n.id).collect();
                cache.retain(|id, _| ids.contains(id));
            }
            v.into_iter()
            .filter(|n| q.is_empty() || matches(&mut cache, n, &q))
            .map(|n| Item {
                id: n.id,
                title: n.title.clone(),
                preview: n.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string(),
                color: n.color,
                open: n.open,
                locked: n.locked,
                updated_at: n.updated_at,
                deleted_at: deleted.get(&n.id).copied().unwrap_or(0),
            })
            .collect()
        });
        (items, total)
    })
}

unsafe fn st<'a>(h: HWND) -> Option<&'a mut State> {
    (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut State).as_mut()
}
unsafe fn rs<'a>(h: HWND) -> Option<&'a mut Rows> {
    (GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Rows).as_mut()
}

pub fn open(focus: bool) {
    let focus = focus && !crate::quiet();
    let h = hwnd();
    if !h.is_null() {
        unsafe {
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOWNA });
            if focus {
                SetForegroundWindow(h);
            }
        }
        return;
    }
    register();
    unsafe {
        let dpi = GetDpiForSystem();
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (w, hh) = (px(g::LIST_W, dpi), px(g::LIST_H, dpi));
        let mut x = mi.rcWork.right - w - px(24.0, dpi);
        let mut y = mi.rcWork.top + px(72.0, dpi);
        let (mut w, mut hh) = (w, hh);
        // the saved place, if a monitor still shows its top (F-27)
        if let Some((lx, ly, lw, lh)) = SAVED.with(|s| s.get()) {
            let k = dpi as f64 / 96.0;
            let (sx, sy, sw, sh) = ((lx * k) as i32, (ly * k) as i32, (lw * k) as i32, (lh * k) as i32);
            let top = rect(sx, sy, sx + sw, sy + px(g::LIST_BAR, dpi));
            if sw > 0 && sh > 0 && !MonitorFromRect(&top, MONITOR_DEFAULTTONULL).is_null() {
                (x, y, w, hh) = (sx, sy, sw.max(px(g::LIST_MIN_W, dpi)), sh.max(px(g::LIST_MIN_H, dpi)));
            }
        }
        // test / measurement modes: created off-screen, so nothing ever flashes on the user's desktop
        let (x, y) = if crate::cfg().onscreen { (x, y) } else { (-15000, -15000) };
        let s = Box::new(State { search: std::ptr::null_mut(), rows: std::ptr::null_mut(), vbar: std::ptr::null_mut(), hot: None, down: None, ctx: None, trash: false, ask: None });
        // a taskbar button of its own (user decision 2026-11-16 — v1.1 kept the list off the
        // taskbar); WS_MINIMIZEBOX so its button minimises and restores it like a note's
        let ex = if crate::cfg().taskbar { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW };
        let h = CreateWindowExW(
            ex,
            wide(CLASS).as_ptr(),
            wide("메모 목록").as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            x,
            y,
            w,
            hh,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            Box::into_raw(s) as *const _,
        );
        LIST.with(|l| l.set(h));
        ShowWindow(h, if focus { SW_SHOW } else { SW_SHOWNOACTIVATE });
        remember(h, true);
        if focus {
            SetForegroundWindow(h);
            if let Some(s) = st(h) {
                SetFocus(s.search); // list.js: search.focus()
            }
        }
    }
}

pub fn close() {
    let h = hwnd();
    if !h.is_null() {
        unsafe { DestroyWindow(h) };
    }
}

pub fn refresh() {
    let h = hwnd();
    if h.is_null() {
        return;
    }
    unsafe {
        if let Some(s) = st(h) {
            rebuild(s.rows, s.search);
        }
        InvalidateRect(h, std::ptr::null(), 0);
    }
}

/// Shows the trash (true) or the notes (false) in the list window; notes deleted more than 30
/// days ago go first.
pub fn set_trash(on: bool) {
    let h = hwnd();
    unsafe {
        let Some(s) = st(h) else { return };
        if on {
            app::purge_expired();
        }
        s.trash = on;
        s.hot = None;
        s.down = None;
        s.ctx = None;
        if let Some(r) = rs(s.rows) {
            r.trash = on;
            r.focus = None;
            r.scroll = 0;
        }
        SetWindowTextW(s.search, wide("").as_ptr());
        rebuild(s.rows, s.search);
        relayout(h);
        RedrawWindow(h, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

pub fn is_trash() -> bool {
    unsafe { st(hwnd()).is_some_and(|s| s.trash) }
}

/// Test hook: the top bar's tools and where they are (list client px).
pub fn tools_for_test() -> Vec<(Tool, RECT)> {
    let h = hwnd();
    if h.is_null() {
        return Vec::new();
    }
    lay(h).tools
}

/// Test hook: the rows window and its items.
pub fn rows_for_test() -> (HWND, Vec<Item>) {
    unsafe { st(hwnd()).map(|s| (s.rows, rs(s.rows).map(|r| r.items.clone()).unwrap_or_default())).unwrap_or((std::ptr::null_mut(), Vec::new())) }
}

/// Test hook: the 복원 / 영구 삭제 buttons of trash row `i` (rows client px).
pub fn trash_buttons_for_test(i: usize) -> Option<[RECT; 2]> {
    unsafe {
        let s = st(hwnd())?;
        let r = rs(s.rows)?;
        let dpi = GetDpiForWindow(s.rows);
        let m = metrics(dpi);
        let mut rc = rect(0, 0, 0, 0);
        GetClientRect(s.rows, &mut rc);
        let top: i32 = r.items.iter().take(i).map(|it| row_h(it, &m)).sum::<i32>() - r.scroll;
        let it = r.items.get(i)?;
        Some(row_buttons(&rect(0, top, rc.right, top + row_h(it, &m)), &m, dpi))
    }
}

/// Test / screenshot hooks.
pub fn set_query(q: &str) {
    let h = hwnd();
    unsafe {
        if let Some(s) = st(h) {
            SetWindowTextW(s.search, wide(q).as_ptr());
            rebuild(s.rows, s.search);
        }
    }
}

/// P6 timing: the filter alone (the rows rebuilt for query `q`), without the search box.
pub fn filter_for_bench(q: &str) {
    let h = hwnd();
    unsafe {
        if let Some(s) = st(h) {
            if let Some(r) = rs(s.rows) {
                let (items, total) = items(q);
                r.items = items;
                r.total = total;
            }
        }
    }
}

/// Opens the row context menu as a right-click at list-client (x, y) would; returns the menu.
pub fn context_at(x: i32, y: i32) -> HWND {
    let h = hwnd();
    unsafe {
        let Some(s) = st(h) else { return std::ptr::null_mut() };
        let mut p = POINT { x, y };
        ClientToScreen(h, &mut p);
        let mut q = p;
        ScreenToClient(s.rows, &mut q);
        let Some(i) = row_at(s.rows, q.y) else { return std::ptr::null_mut() };
        let it = rs(s.rows).unwrap().items[i].clone();
        s.ctx = Some(it.id);
        InvalidateRect(s.rows, std::ptr::null(), 0);
        if s.trash {
            menu::show_trash_menu(h, p)
        } else {
            menu::show_list_menu(h, it.locked, p)
        }
    }
}

pub fn refresh_one(_id: u64) {
    refresh();
}

pub fn apply_theme() {
    let h = hwnd();
    if h.is_null() {
        return;
    }
    unsafe {
        relayout(h);
        if let Some(s) = st(h) {
            InvalidateRect(s.vbar, std::ptr::null(), 0);
        }
        RedrawWindow(h, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

fn query(search: HWND) -> String {
    String::from_utf16_lossy(&crate::body::plain(search))
}

fn rebuild(rows: HWND, search: HWND) {
    unsafe {
        if let Some(r) = rs(rows) {
            let focused_id = r.focus.and_then(|i| r.items.get(i)).map(|it| it.id);
            let (items, total) = items_in(&query(search), r.trash);
            r.focus = focused_id.and_then(|id| items.iter().position(|it| it.id == id)).or(r.focus.map(|i| i.min(items.len().saturating_sub(1)))).filter(|_| !items.is_empty());
            r.items = items;
            r.total = total;
            r.hot = None;
            update_scroll(rows);
            InvalidateRect(rows, std::ptr::null(), 0);
        }
    }
}

// ---------------------------------------------------------------- list window layout

struct Lay {
    band: i32,
    bar: RECT,
    /// list: 휴지통, +, ×; trash: ← (left), 비우기, ×
    tools: Vec<(Tool, RECT)>,
    /// where the heading starts
    head_x: i32,
    search_box: RECT,
    rows: RECT,
}

fn lay(h: HWND) -> Lay {
    let dpi = unsafe { GetDpiForWindow(h) };
    let mut rc = rect(0, 0, 0, 0);
    unsafe { GetClientRect(h, &mut rc) };
    let band = if app::band() == Band::None { 0 } else { px(4.0, dpi) };
    let bar = rect(0, band, rc.right, band + px(g::LIST_BAR, dpi));
    let t = px(g::TOOL, dpi);
    let ty = bar.top + (bar.bottom - bar.top - t) / 2;
    let right = rc.right - px(6.0, dpi);
    let gap = px(1.0, dpi);
    let close = rect(right - t, ty, right, ty + t);
    let trash = unsafe { st(h) }.is_some_and(|s| s.trash);
    let mut tools = Vec::new();
    let mut head_x = px(14.0, dpi);
    if trash {
        let back = rect(px(6.0, dpi), ty, px(6.0, dpi) + t, ty + t);
        head_x = back.right + px(4.0, dpi);
        // 비우기: a text tool as wide as its word
        let w = empty_w(h, dpi);
        let empty = rect(close.left - gap - w, ty, close.left - gap, ty + t);
        tools.push((Tool::Back, back));
        tools.push((Tool::Empty, empty));
    } else {
        let new = rect(close.left - gap - t, ty, close.left - gap, ty + t);
        let bin = rect(new.left - gap - t, ty, new.left - gap, ty + t);
        tools.push((Tool::Trash, bin));
        tools.push((Tool::New, new));
    }
    tools.push((Tool::Close, close));
    let m = px(10.0, dpi);
    let search_box = rect(m, bar.bottom, rc.right - m, bar.bottom + px(g::SEARCH_H, dpi));
    let one = 1; // the window's black edge is one device pixel; rows sit just inside it
    let rows = rect(one, search_box.bottom + px(6.0, dpi), rc.right - one, rc.bottom - one);
    Lay { band, bar, tools, head_x, search_box, rows }
}

/// Width of the 비우기 tool: its word plus 8 px each side.
fn empty_w(h: HWND, dpi: u32) -> i32 {
    unsafe {
        let dc = GetDC(h);
        let w = gfx::text_w(dc, &ws("비우기"), gfx::font(FontSpec::px(125), dpi));
        ReleaseDC(h, dc);
        w + px(16.0, dpi)
    }
}

fn relayout(h: HWND) {
    unsafe {
        let Some(s) = st(h) else { return };
        let dpi = GetDpiForWindow(h);
        let l = lay(h);
        let dc = GetDC(h);
        let f = gfx::font(FontSpec::px(130), dpi);
        let lh = gfx::line_h(dc, f);
        ReleaseDC(h, dc);
        let pad = px(10.0, dpi);
        let y = l.search_box.top + (l.search_box.bottom - l.search_box.top - lh) / 2;
        SetWindowPos(s.search, std::ptr::null_mut(), l.search_box.left + pad, y, l.search_box.right - l.search_box.left - 2 * pad, lh, SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(s.search, WM_SETFONT, f as usize, 1);
        update_scroll(s.rows);
    }
}

pub static PAINTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn paint(h: HWND) {
    PAINTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dpi = unsafe { GetDpiForWindow(h) };
    let Some(s) = (unsafe { st(h) }) else { return };
    let p = pal(app::theme());
    let total = app::with(|a| if s.trash { a.trash.len() } else { a.notes.len() });
    gfx::paint_buffered(h, |dc, w, hh| {
        let l = lay(h);
        gfx::fill(dc, &rect(0, 0, w, hh), p.paper);
        if l.band > 0 {
            // the six pastels side by side
            for k in 0..6 {
                gfx::fill(dc, &rect(w * k / 6, 0, w * (k + 1) / 6, l.band), PALETTE[k as usize]);
            }
        }
        let fh = gfx::font(FontSpec::bold(140), dpi);
        let x = l.head_x;
        let head = ws(if s.trash { "휴지통" } else { "메모" });
        gfx::text(dc, &head, &rect(x, l.bar.top, w, l.bar.bottom), fh, p.ink, DT_SINGLELINE | DT_VCENTER);
        let hw = gfx::text_w(dc, &head, fh);
        gfx::text(dc, &ws(&total.to_string()), &rect(x + hw + px(6.0, dpi), l.bar.top, w, l.bar.bottom), gfx::font(FontSpec::px(140), dpi), p.muted, DT_SINGLELINE | DT_VCENTER);
        for (i, (tool, r)) in l.tools.iter().enumerate() {
            // 비우기 does nothing on an empty trash
            let off = *tool == Tool::Empty && total == 0;
            let hot = s.hot == Some(i) && !off;
            if hot {
                gfx::fill(dc, r, if s.down == Some(i) { p.rule } else { p.paper3 });
            }
            let c = if hot { p.ink } else { p.muted };
            match tool {
                Tool::Empty => gfx::text(dc, &ws("비우기"), r, gfx::font(FontSpec::px(125), dpi), if off { mix(p.muted, p.paper, 0.5) } else { c }, DT_SINGLELINE | DT_VCENTER | DT_CENTER),
                _ => icons::draw_centered(
                    dc,
                    match tool {
                        Tool::Trash => Icon::Trash,
                        Tool::New => Icon::New,
                        Tool::Back => Icon::Back,
                        _ => Icon::Close,
                    },
                    r,
                    g::ICON,
                    dpi,
                    c,
                    false,
                ),
            }
        }
        gfx::fill(dc, &l.search_box, p.paper2);
        gfx::frame(dc, &rect(0, 0, w, hh), EDGE);
    });
}

fn frame_px(dpi: u32) -> i32 {
    unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
}

fn hit(h: HWND, sx: i32, sy: i32) -> u32 {
    let mut p = POINT { x: sx, y: sy };
    unsafe { ScreenToClient(h, &mut p) };
    let dpi = unsafe { GetDpiForWindow(h) };
    let mut rc = rect(0, 0, 0, 0);
    unsafe { GetClientRect(h, &mut rc) };
    let b = frame_px(dpi);
    let (w, hh) = (rc.right, rc.bottom);
    if p.y < b {
        return if p.x < 2 * b {
            HTTOPLEFT
        } else if p.x >= w - 2 * b {
            HTTOPRIGHT
        } else {
            HTCAPTION
        };
    }
    // as in a note: 6 CSS px bands (also over the rows, which answer HTTRANSPARENT there),
    // 12 px corners, only the outer 3 px along a scroll bar
    let edge = px(6.0, dpi);
    let bar = unsafe { st(h).map_or(false, |s| !s.vbar.is_null() && IsWindowVisible(s.vbar) != 0) };
    let edge_right = if bar { px(3.0, dpi) } else { edge };
    if let Some(code) = crate::win::edge_hit(p.x, p.y, w, hh, edge, edge_right, px(12.0, dpi)) {
        return code;
    }
    let l = lay(h);
    if p.y < l.bar.bottom {
        if l.tools.iter().any(|(_, r)| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom) {
            return HTCLIENT;
        }
        return HTCAPTION;
    }
    HTCLIENT
}

fn tool_at(h: HWND, x: i32, y: i32) -> Option<usize> {
    lay(h).tools.iter().position(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

unsafe extern "system" fn list_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(h, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(h, msg, wp, lp);
    }
    let Some(s) = st(h) else { return DefWindowProcW(h, msg, wp, lp) };
    match msg {
        WM_CREATE => {
            let pref: i32 = 1;
            DwmSetWindowAttribute(h, 33, &pref as *const i32 as *const _, 4);
            let hinst = GetModuleHandleW(std::ptr::null());
            s.search = CreateWindowExW(0, wide("EDIT").as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | ES_AUTOHSCROLL as u32, 0, 0, 10, 10, h, std::ptr::null_mut(), hinst, std::ptr::null());
            SendMessageW(s.search, EM_SETMARGINS, 3, 0);
            SetWindowSubclass(s.search, Some(search_proc), 2, 0);
            let r = Box::new(Rows { trash: false, items: Vec::new(), scroll: 0, hot: None, focus: None, keyboard: false, total: 0 });
            s.rows = CreateWindowExW(0, wide(ROWS).as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, 10, 10, h, std::ptr::null_mut(), hinst, Box::into_raw(r) as *const _);
            s.vbar = crate::sbar::create(h, crate::sbar::Target::Rows(s.rows));
            relayout(h);
            rebuild(s.rows, s.search);
            SetTimer(h, TIMER_AGO, 60_000, None); // keep "n분 전" fresh while the list is open
            0
        }
        WM_NCCALCSIZE => 0, // client = whole window (also the wp = 0 form from CreateWindowEx)
        // No non-client area (WM_NCCALCSIZE = 0), but on activation changes DefWindowProc
        // still paints the classic WS_THICKFRAME border over the client edges
        // (gray bevel on the left, right and bottom). lParam -1 = update state, don't draw.
        WM_NCACTIVATE => DefWindowProcW(h, WM_NCACTIVATE, wp, -1),
        WM_NCPAINT => 0,
        WM_NCHITTEST => hit(h, x_of(lp), y_of(lp)) as LRESULT,
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lp as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h);
            mmi.ptMinTrackSize = POINT { x: px(g::LIST_MIN_W, dpi), y: px(g::LIST_MIN_H, dpi) };
            0
        }
        WM_SIZE => {
            if wp as u32 != SIZE_MINIMIZED {
                relayout(h);
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(h, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            relayout(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(h);
            0
        }
        WM_PRINTCLIENT => {
            gfx::print_into(wp as HDC, || paint(h));
            0
        }
        WM_MOUSEMOVE => {
            note::track(h, false);
            let t = tool_at(h, x_of(lp), y_of(lp));
            if t != s.hot {
                s.hot = t;
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        0x02A3 => {
            s.hot = None;
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(t) = tool_at(h, x_of(lp), y_of(lp)) {
                s.down = Some(t);
                SetCapture(h);
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(t) = s.down.take() {
                ReleaseCapture();
                InvalidateRect(h, std::ptr::null(), 0);
                if tool_at(h, x_of(lp), y_of(lp)) == Some(t) {
                    match lay(h).tools.get(t).map(|(k, _)| *k) {
                        Some(Tool::New) => {
                            app::new_note(None);
                        }
                        Some(Tool::Close) => {
                            PostMessageW(h, WM_CLOSE, 0, 0);
                        }
                        Some(Tool::Trash) => set_trash(true),
                        Some(Tool::Back) => set_trash(false),
                        Some(Tool::Empty) => {
                            if !app::with(|a| a.trash.is_empty()) && !confirm::is_showing(h) {
                                s.ask = Some(Ask::Empty);
                                confirm::show_with(h, 0, "휴지통을 비울까요?", "비우기");
                            }
                        }
                        None => {}
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            if lp as HWND == s.search && ((wp >> 16) & 0xFFFF) as u32 == EN_CHANGE {
                InvalidateRect(s.search, std::ptr::null(), 1); // placeholder on/off
                rebuild(s.rows, s.search);
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let p = pal(app::theme());
            SetTextColor(wp as HDC, p.ink);
            SetBkColor(wp as HDC, p.paper2);
            gfx::brush(p.paper2) as LRESULT
        }
        WM_TIMER if wp == TIMER_AGO => {
            InvalidateRect(s.rows, std::ptr::null(), 0);
            0
        }
        WM_APP_MENU => {
            match Act::from_code(wp) {
                Act::ListDelete => {
                    if let Some(id) = s.ctx.take() {
                        note::request_delete(h, id);
                    }
                }
                Act::ListRestore => {
                    if let Some(id) = s.ctx.take() {
                        app::restore_note(id);
                    }
                }
                Act::ListPurge => {
                    if let Some(id) = s.ctx.take() {
                        ask_purge(h, id);
                    }
                }
                _ => {}
            }
            0
        }
        WM_APP_MENUCLOSED => {
            s.ctx = None;
            if let Some(r) = rs(s.rows) {
                let _ = r;
            }
            InvalidateRect(s.rows, std::ptr::null(), 0);
            0
        }
        WM_APP_CONFIRM => {
            let ask = s.ask.take();
            if wp == 1 {
                match ask {
                    Some(Ask::Purge(id)) => {
                        app::purge_note(id);
                    }
                    Some(Ask::Empty) => {
                        app::empty_trash();
                    }
                    None => {
                        app::delete_note(lp as u64);
                    }
                }
            }
            SetFocus(s.rows);
            0
        }
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_EXITSIZEMOVE => {
            remember(h, true);
            0
        }
        WM_DESTROY => {
            remember(h, false);
            KillTimer(h, TIMER_AGO);
            LIST.with(|l| l.set(std::ptr::null_mut()));
            LOWER.with(|c| *c.borrow_mut() = HashMap::new());
            if crate::cfg().quit_when_empty && app::open_windows().is_empty() {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            let p = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *mut State;
            if !p.is_null() {
                drop(Box::from_raw(p));
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// 영구 삭제 of a trash row: the card asks first (it cannot be undone).
fn ask_purge(list: HWND, id: u64) {
    unsafe {
        let Some(s) = st(list) else { return };
        if confirm::is_showing(list) {
            return;
        }
        s.ask = Some(Ask::Purge(id));
        confirm::show_with(list, id, "영구 삭제할까요? 되돌릴 수 없어요.", "삭제");
    }
}

unsafe extern "system" fn search_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _i: usize, _d: usize) -> LRESULT {
    let list = GetParent(h);
    match msg {
        WM_KEYDOWN => match wp as u16 {
            VK_DOWN => {
                if let Some(s) = st(list) {
                    if let Some(r) = rs(s.rows) {
                        if !r.items.is_empty() {
                            r.focus = Some(0);
                            r.keyboard = true;
                        }
                    }
                    SetFocus(s.rows);
                }
                return 0;
            }
            VK_RETURN => {
                if let Some(s) = st(list) {
                    if let Some(id) = rs(s.rows).and_then(|r| r.items.first().map(|i| i.id)) {
                        if !s.trash {
                            app::open_note(id, None, true);
                        }
                    }
                }
                return 0;
            }
            VK_ESCAPE => {
                if GetWindowTextLengthW(h) > 0 {
                    SetWindowTextW(h, wide("").as_ptr());
                } else if is_trash() {
                    set_trash(false); // Esc on an empty search: back to the notes
                }
                return 0;
            }
            _ => {}
        },
        WM_CHAR if wp == 0x0D || wp == 0x1B => return 0,
        // "검색" placeholder in --color-muted, shown while empty even with the caret in it
        // (::placeholder; the system cue banner is COLOR_GRAYTEXT and hides on focus)
        WM_PAINT | WM_PRINTCLIENT => {
            let r = DefSubclassProc(h, msg, wp, lp);
            if GetWindowTextLengthW(h) == 0 {
                let dc = if msg == WM_PAINT { GetDC(h) } else { wp as HDC };
                let mut rc = rect(0, 0, 0, 0);
                GetClientRect(h, &mut rc);
                let f = SendMessageW(h, WM_GETFONT, 0, 0) as HFONT;
                gfx::text(dc, &ws("검색"), &rc, f, pal(app::theme()).muted, DT_SINGLELINE | DT_VCENTER | DT_LEFT);
                if msg == WM_PAINT {
                    ReleaseDC(h, dc);
                }
            }
            return r;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(h, Some(search_proc), 2);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

// ---------------------------------------------------------------- rows

struct RowMetrics {
    pad_y: i32,
    /// top + bottom padding together (7 + 7 CSS px; 10.5 + 10.5 at 150 % is 21, not 2 × 11)
    pad_y2: i32,
    pad_x: i32,
    title_line: i32,
    prev_line: i32,
}

fn metrics(dpi: u32) -> RowMetrics {
    let f = |v: f32| (v * dpi as f32 / 96.0).round() as i32;
    RowMetrics { pad_y: px(7.0, dpi), pad_y2: px(14.0, dpi), pad_x: px(14.0, dpi) - 1 /* rows child starts 1 px in */, title_line: f(13.5 * 1.55), prev_line: f(12.5 * 1.55) }
}

fn row_h(it: &Item, m: &RowMetrics) -> i32 {
    m.pad_y2 + m.title_line + if it.preview.is_empty() { 0 } else { m.prev_line }
}

/// The 복원 and 영구 삭제 buttons at the right end of a trash row (title line).
fn row_buttons(row: &RECT, m: &RowMetrics, dpi: u32) -> [RECT; 2] {
    let t = px(g::TOOL, dpi);
    let y = row.top + m.pad_y + (m.title_line - t) / 2;
    let right = row.right - m.pad_x + px(4.0, dpi);
    let purge = rect(right - t, y, right, y + t);
    let restore = rect(purge.left - px(2.0, dpi) - t, y, purge.left - px(2.0, dpi), y + t);
    [restore, purge]
}

/// "n일 후 삭제" — what is left of the 30 days.
pub fn left_in_trash(deleted_at: u64) -> String {
    let keep = crate::store::TRASH_KEEP_MS as u64;
    let left = (deleted_at + keep).saturating_sub(app::now_ms());
    let days = left.div_ceil(86_400_000);
    if days <= 1 {
        "오늘 삭제".into()
    } else {
        format!("{days}일 후 삭제")
    }
}

fn content_h(r: &Rows, dpi: u32) -> i32 {
    let m = metrics(dpi);
    if r.items.is_empty() {
        return 0;
    }
    r.items.iter().map(|it| row_h(it, &m)).sum::<i32>() + px(8.0, dpi)
}

fn update_scroll(h: HWND) {
    unsafe {
        let Some(r) = rs(h) else { return };
        let dpi = GetDpiForWindow(h);
        let mut rc = rect(0, 0, 0, 0);
        GetClientRect(h, &mut rc);
        let total = content_h(r, dpi);
        r.scroll = r.scroll.clamp(0, (total - rc.bottom).max(0));
        // v1.1 scroll bar (8 px, takes its width from the rows only while there is something
        // to scroll); the rows are placed here, from the list's layout
        let list = GetParent(h);
        let Some(s) = st(list) else { return };
        let l = lay(list);
        let sb = px(crate::sbar::WIDTH, dpi);
        let area_h = (l.rows.bottom - l.rows.top).max(1);
        let need = total > area_h;
        let w = l.rows.right - l.rows.left - if need { sb } else { 0 };
        let mut cur = rect(0, 0, 0, 0);
        GetWindowRect(h, &mut cur);
        if cur.right - cur.left != w || cur.bottom - cur.top != area_h {
            SetWindowPos(h, std::ptr::null_mut(), l.rows.left, l.rows.top, w, area_h, SWP_NOZORDER | SWP_NOACTIVATE);
            return; // WM_SIZE calls this again at the new size
        }
        // as in the note: from `sb` before the window edge, the last pixel under the border
        SetWindowPos(s.vbar, std::ptr::null_mut(), l.rows.right + 1 - sb, l.rows.top, sb - 1, area_h, SWP_NOZORDER | SWP_NOACTIVATE);
        crate::sbar::set(s.vbar, total, area_h, r.scroll);
    }
}

fn row_at(h: HWND, y: i32) -> Option<usize> {
    let r = unsafe { rs(h)? };
    let m = metrics(unsafe { GetDpiForWindow(h) });
    let mut top = -r.scroll;
    for (i, it) in r.items.iter().enumerate() {
        let hh = row_h(it, &m);
        if y >= top && y < top + hh {
            return Some(i);
        }
        top += hh;
    }
    None
}

fn ensure_visible(h: HWND, i: usize) {
    unsafe {
        let Some(r) = rs(h) else { return };
        let m = metrics(GetDpiForWindow(h));
        let top: i32 = r.items.iter().take(i).map(|it| row_h(it, &m)).sum();
        let hh = r.items.get(i).map(|it| row_h(it, &m)).unwrap_or(0);
        let mut rc = rect(0, 0, 0, 0);
        GetClientRect(h, &mut rc);
        if top < r.scroll {
            r.scroll = top;
        } else if top + hh > r.scroll + rc.bottom {
            r.scroll = top + hh - rc.bottom;
        }
        update_scroll(h);
    }
}

fn paint_rows(h: HWND) {
    let Some(r) = (unsafe { rs(h) }) else { return };
    let dpi = unsafe { GetDpiForWindow(h) };
    let p = pal(app::theme());
    let ctx = unsafe { st(GetParent(h)).and_then(|s| s.ctx) };
    let focused = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == h };
    let m = metrics(dpi);
    gfx::paint_buffered(h, |dc, w, hh| unsafe {
        gfx::fill(dc, &rect(0, 0, w, hh), p.paper);
        if r.items.is_empty() {
            let msg = if r.total == 0 {
                if r.trash { "휴지통이 비어 있어요" } else { "메모가 없어요" }
            } else {
                "찾는 메모가 없어요"
            };
            let y = px(28.0, dpi);
            gfx::text(dc, &ws(msg), &rect(0, y, w, y + px(20.0, dpi)), gfx::font(FontSpec::px(130), dpi), p.muted, DT_SINGLELINE | DT_CENTER | DT_VCENTER);
            return;
        }
        let ft_open = gfx::font(FontSpec::bold(135), dpi);
        let ft_closed = gfx::font(FontSpec::px(135), dpi);
        let fw = gfx::font(FontSpec::px(115), dpi);
        let fp = gfx::font(FontSpec::px(125), dpi);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let mut top = -r.scroll;
        for (i, it) in r.items.iter().enumerate() {
            let rh = row_h(it, &m);
            if top + rh > 0 && top < hh {
                let row = rect(0, top, w, top + rh);
                let is_ctx = ctx == Some(it.id);
                if is_ctx {
                    gfx::fill(dc, &row, p.paper3);
                } else if r.hot == Some(i) || (focused && r.focus == Some(i)) {
                    gfx::fill(dc, &row, p.paper2);
                }
                let y0 = top + m.pad_y;
                let dot = px(8.0, dpi);
                let dc_col = if it.open && !r.trash { PALETTE[it.color] } else { mix(PALETTE[it.color], p.paper, 0.4) };
                gfx::fill(dc, &rect(m.pad_x, y0 + px(6.0, dpi), m.pad_x + dot, y0 + px(6.0, dpi) + dot), dc_col);
                let tx = m.pad_x + dot + px(10.0, dpi);
                // the trash: days left; on the hovered / focused row, 복원 and 영구 삭제 instead
                let buttons = r.trash && (r.hot == Some(i) || (focused && r.focus == Some(i)) || is_ctx);
                let when = ws(&if r.trash { if buttons { String::new() } else { left_in_trash(it.deleted_at) } } else { ago(it.updated_at) });
                let ww = gfx::text_w(dc, &when, fw);
                let wx = if buttons { row_buttons(&row, &m, dpi)[0].left - px(4.0, dpi) + px(10.0, dpi) } else { w - m.pad_x - ww };
                let ft = if it.open { ft_open } else { ft_closed };
                // baseline alignment of title and time (grid align-items: baseline)
                let old = SelectObject(dc, ft);
                GetTextMetricsW(dc, &mut tm);
                let (t_asc, t_h) = (tm.tmAscent, tm.tmHeight);
                SelectObject(dc, fw);
                GetTextMetricsW(dc, &mut tm);
                let w_asc = tm.tmAscent;
                SelectObject(dc, old);
                let baseline = y0 + (m.title_line - t_h) / 2 + t_asc;
                let untitled = it.title.trim().is_empty();
                let title_c = if !it.open || untitled { p.muted } else { p.ink };
                let mut x = tx;
                if it.locked {
                    let isz = px(12.0, dpi);
                    icons::draw(dc, Icon::Lock, x, baseline - isz + px(1.0, dpi), 12.0, dpi, title_c, false);
                    x += isz + px(4.0, dpi);
                }
                let title = if untitled { ws("제목 없음") } else { ws(it.title.trim()) };
                gfx::text(dc, &title, &rect(x, y0, wx - px(10.0, dpi), y0 + m.title_line), if untitled { ft_closed } else { ft }, title_c, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                gfx::text(dc, &when, &rect(wx, baseline - w_asc, w - m.pad_x, baseline - w_asc + m.title_line), fw, p.muted, DT_SINGLELINE | DT_TOP | DT_LEFT);
                if buttons {
                    let [rb, pb] = row_buttons(&row, &m, dpi);
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    ScreenToClient(h, &mut pt);
                    for (b, icon) in [(rb, Icon::Undo), (pb, Icon::Trash)] {
                        let over = pt.x >= b.left && pt.x < b.right && pt.y >= b.top && pt.y < b.bottom && r.hot == Some(i);
                        if over {
                            gfx::fill(dc, &b, p.rule);
                        }
                        icons::draw_centered(dc, icon, &b, g::ICON, dpi, if over { p.ink } else { p.muted }, false);
                    }
                }
                if !it.preview.is_empty() {
                    let py = y0 + m.title_line;
                    gfx::text(dc, &ws(&it.preview), &rect(tx, py, w - m.pad_x, py + m.prev_line), fp, p.muted, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
                }
                if focused && r.keyboard && r.focus == Some(i) {
                    let t = px(1.5, dpi).max(1);
                    for k in 0..t {
                        gfx::frame(dc, &rect(row.left + k, row.top + k, row.right - k, row.bottom - k), p.ink);
                    }
                }
            }
            top += rh;
        }
    });
}

unsafe extern "system" fn rows_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(h, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(h, msg, wp, lp);
    }
    let Some(r) = rs(h) else { return DefWindowProcW(h, msg, wp, lp) };
    let list = GetParent(h);
    match msg {
        WM_ERASEBKGND => 1,
        WM_NCHITTEST if crate::win::on_parent_edge(h, lp) => HTTRANSPARENT as LRESULT,
        WM_PAINT => {
            paint_rows(h);
            0
        }
        WM_PRINTCLIENT => {
            gfx::print_into(wp as HDC, || paint_rows(h));
            0
        }
        WM_SIZE => {
            update_scroll(h);
            0
        }
        WM_MOUSEMOVE => {
            note::track(h, false);
            let hot = row_at(h, y_of(lp));
            // the trash's buttons light up under the mouse: repaint on every move there
            if hot != r.hot || r.trash {
                r.hot = hot;
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        0x02A3 => {
            r.hot = None;
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            r.keyboard = false;
            0
        }
        WM_LBUTTONUP => {
            if let Some(i) = row_at(h, y_of(lp)) {
                r.focus = Some(i);
                let id = r.items[i].id;
                if r.trash {
                    // the trash opens nothing: its row buttons act
                    if let Some(b) = trash_buttons_for_test(i) {
                        let (x, y) = (x_of(lp), y_of(lp));
                        let inr = |q: &RECT| x >= q.left && x < q.right && y >= q.top && y < q.bottom;
                        if inr(&b[0]) {
                            app::restore_note(id);
                        } else if inr(&b[1]) {
                            ask_purge(list, id);
                        }
                    }
                    InvalidateRect(h, std::ptr::null(), 0);
                } else {
                    app::open_note(id, None, true);
                }
            }
            0
        }
        WM_RBUTTONUP => {
            if let Some(i) = row_at(h, y_of(lp)) {
                let it = r.items[i].clone();
                if let Some(s) = st(list) {
                    s.ctx = Some(it.id);
                }
                InvalidateRect(h, std::ptr::null(), 0);
                let mut pt = POINT { x: x_of(lp), y: y_of(lp) };
                ClientToScreen(h, &mut pt);
                if r.trash {
                    menu::show_trash_menu(list, pt);
                } else {
                    menu::show_list_menu(list, it.locked, pt);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as u16 as i16 as i32;
            r.scroll -= delta * px(40.0, GetDpiForWindow(h)) / 120;
            update_scroll(h);
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        crate::sbar::WM_APP_SCROLLTO => {
            r.scroll = lp as i32;
            update_scroll(h);
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if msg == WM_SETFOCUS && r.focus.is_none() && !r.items.is_empty() {
                r.focus = Some(0);
            }
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_GETDLGCODE => DLGC_WANTARROWS as LRESULT,
        WM_KEYDOWN => {
            let n = r.items.len();
            r.keyboard = true;
            match wp as u16 {
                VK_DOWN if n > 0 => {
                    let i = r.focus.map(|i| (i + 1).min(n - 1)).unwrap_or(0);
                    r.focus = Some(i);
                    ensure_visible(h, i);
                }
                VK_UP => match r.focus {
                    Some(0) | None => {
                        if let Some(s) = st(list) {
                            SetFocus(s.search);
                            SendMessageW(s.search, EM_SETSEL, 0, -1);
                        }
                    }
                    Some(i) => {
                        r.focus = Some(i - 1);
                        ensure_visible(h, i - 1);
                    }
                },
                VK_RETURN => {
                    if let Some(id) = r.focus.and_then(|i| r.items.get(i)).map(|it| it.id) {
                        if r.trash {
                            app::restore_note(id); // Enter in the trash: 복원
                        } else {
                            app::open_note(id, None, true);
                        }
                    }
                }
                VK_DELETE => {
                    if let Some(id) = r.focus.and_then(|i| r.items.get(i)).map(|it| it.id) {
                        if r.trash {
                            ask_purge(list, id);
                        } else if !confirm::is_showing(list) {
                            note::request_delete(list, id);
                        }
                    }
                }
                _ => {}
            }
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_NCDESTROY => {
            let p = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *mut Rows;
            if !p.is_null() {
                drop(Box::from_raw(p));
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Note;
    use std::collections::HashMap;

    fn note(id: u64, title: &str, text: &str) -> Note {
        Note { id, uuid: String::new(), title: title.into(), text: text.into(), html: String::new(), color: 0, pinned: false, folded: false, open: false, locked: false, maximized: false, rect: None, font_size: 14, created_at: 0, updated_at: 0, seq: 0 }
    }

    #[test]
    fn matches_is_lowercase_contains() {
        let notes = [("메모 1", "장보기 목록
사과 1 kg — 토요일"), ("Résumé", "ÉCOLE Straße İstanbul"), ("ΟΔΟΣ", "ΣΊΣΥΦΟΣ end"), ("", "")];
        let queries = ["메모", "kg —", "résumé", "école", "straße", "i̇stanbul", "οδος", "σίσυφος", "
장보기", "없음", "a", ""];
        let mut cache = HashMap::new();
        for _ in 0..2 {
            for (k, (t, x)) in notes.iter().enumerate() {
                for q in queries {
                    let want = format!("{t}
{x}").to_lowercase().contains(q);
                    assert_eq!(super::matches(&mut cache, &note(k as u64, t, x), q), want, "{t:?} {x:?} {q:?}");
                }
            }
        }
    }

    #[test]
    fn edited_note_is_searched_anew() {
        let mut cache = HashMap::new();
        assert!(super::matches(&mut cache, &note(1, "a", "사과 하나"), "사과"));
        // same length, other text
        assert!(!super::matches(&mut cache, &note(1, "a", "배배 하나"), "사과"));
        assert!(super::matches(&mut cache, &note(1, "b", "배배 하나"), "b
배배"));
        assert_ne!(super::fingerprint("ab", "c"), super::fingerprint("a", "bc"));
        assert_ne!(super::fingerprint("12345678", "x"), super::fingerprint("12345679", "x"));
    }
}
