//! The settings: one window, painted by the same hand as the overlay. Every change works at once.
use std::cell::RefCell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::gfx::{Canvas, Gfx, R, ink};
use crate::lang::{self, t};
use crate::settings::{self, Hotkey, PRINT, Settings, key_name};
use crate::update::{self, State, VERSION, Why};
use crate::{app, win};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Area,
    Full,
    Folder,
    Png,
    Jpeg,
    Cursor,
    Notice,
    Auto,
    Snip,
    Ukrainian,
    English,
    Updates,
    Update,
    Close,
}

/// Everything the window shows.
pub struct View {
    pub set: Settings,
    /// Which of the two keys another program holds.
    pub taken: [bool; 2],
    pub auto: bool,
    pub snip: bool,
    pub lightshot: bool,
    pub update: State,
    /// Windows puts frosted glass behind the window; without it the ground is solid.
    pub glass: bool,
    pub over: Option<Item>,
    pub focus: Option<Item>,
    /// The key being chosen.
    pub catching: Option<Item>,
}

/// A switch has no words in it, the others stand side by side.
struct Row {
    title: String,
    warn: Option<String>,
    items: Vec<(Item, String)>,
}

/// The colour of the glass, 72 % of it, over what Windows shows from behind.
const VEIL: u32 = 0xB80E1117;

const W: f32 = 370.0;
const EDGE: f32 = 14.0;
const CAP: f32 = 30.0;
const HEAD: f32 = 24.0;
const ROW: f32 = 28.0;
/// The line that appears under a row when something is wrong with it.
const WARN: f32 = 19.0;
const GAP: f32 = 8.0;
const FOOT: f32 = 10.0;

fn rows(v: &View) -> [(&'static str, Vec<Row>); 3] {
    let key = |title: &str, item, k: Hotkey, taken: bool, same: bool| {
        let warn = if same {
            Some(t("Та сама клавіша, що й вище", "The same key as above"))
        } else if taken {
            Some(t("Клавіша зайнята, виберіть іншу", "The key is taken, choose another"))
        } else if k.vk == PRINT && k.mods == 0 && v.lightshot {
            Some(t("Lightshot теж відповідає на PrtScn: закрийте його", "Lightshot answers PrtScn too: close it"))
        } else {
            None
        };
        let title = title.into();
        let name = if v.catching == Some(item) {
            t("Натисніть клавіші", "Press the keys").into()
        } else {
            key_name(k).replacen('+', " + ", k.mods.count_ones() as usize)
        };
        Row { title, warn: warn.map(String::from), items: vec![(item, name)] }
    };
    let row = |title: &str, items: &[(Item, &str)]| Row { title: title.into(), warn: None, items: items.iter().map(|i| (i.0, i.1.into())).collect() };
    let same = v.set.area == v.set.full && v.set.full.vk != 0;
    [
        (
            t("Клавіші", "Keys"),
            vec![
                key(t("Знімок області", "Area"), Item::Area, v.set.area, v.taken[0], false),
                key(t("Весь екран", "Whole screen"), Item::Full, v.set.full, v.taken[1], same),
                row(t("PrtScn відкриває «Ножиці»", "PrtScn opens the Snipping Tool"), &[(Item::Snip, "")]),
            ],
        ),
        (
            t("Файли", "Files"),
            vec![
                row(t("Папка", "Folder"), &[(Item::Folder, &v.set.folder.display().to_string())]),
                row(t("Формат", "Format"), &[(Item::Png, "PNG"), (Item::Jpeg, "JPEG")]),
                row(t("Курсор на знімку", "Pointer in the picture"), &[(Item::Cursor, "")]),
                row(t("Сповіщення", "Notice of a saved file"), &[(Item::Notice, "")]),
            ],
        ),
        (
            t("Система", "System"),
            vec![
                row(t("Запускати з Windows", "Start with Windows"), &[(Item::Auto, "")]),
                row(t("Мова", "Language"), &[(Item::Ukrainian, "Українська"), (Item::English, "English")]),
                row(t("Шукати оновлення", "Look for updates"), &[(Item::Updates, "")]),
                version(&v.update),
            ],
        ),
    ]
}

/// How it stands with updates, and the one thing to press.
fn version(now: &State) -> Row {
    let ours = format!("{} {VERSION}", t("Версія", "Version"));
    let look = t("Перевірити", "Check");
    let row = |title: String, press: &str| Row { title, warn: None, items: if press.is_empty() { vec![] } else { vec![(Item::Update, press.into())] } };
    match now {
        State::Idle => row(ours, look),
        State::Checking => row(t("Шукаю нову версію…", "Looking for a new version…").into(), ""),
        State::Current => row(format!("{ours}, {}", t("найновіша", "the newest")), look),
        State::Available(v) => row(format!("{} {v}", t("Вийшла версія", "New version")), t("Оновити й перезапустити", "Update and restart")),
        State::Loading(percent) => row(format!("{} {percent} %", t("Завантажую оновлення…", "Downloading the update…")), ""),
        State::Installing => row(t("Встановлюю, програма запуститься знову", "Installing, the program will start again").into(), ""),
        State::Failed(why) => {
            let warn = match why {
                Why::Network => t("Немає з’єднання з GitHub", "No connection to GitHub").into(),
                Why::Http(code) => format!("{} {code}", t("GitHub відповів", "GitHub answered")),
                Why::Release => t("Сторінка випуску не описує оновлення", "The release page does not describe an update").into(),
                Why::Signature => t("Файл не підписаний OY Shot, його відкинуто", "Not signed by OY Shot, so thrown away").into(),
                Why::Busy => t("Спершу закрийте закріплені знімки", "Close the pinned pictures first").into(),
                Why::Other(e) => format!("{} {}", t("Оновлення не вдалося:", "The update failed:"), e.trim()),
            };
            Row { warn: Some(warn), ..row(ours, t("Спробувати ще", "Try again")) }
        }
    }
}

/// Width and height at 100 %.
pub fn size(v: &View) -> (f32, f32) {
    let all = rows(v);
    let lines: f32 = all.iter().flat_map(|g| &g.1).map(|r| ROW + if r.warn.is_some() { WARN } else { 0.0 }).sum();
    (W, CAP + 3.0 * HEAD + 2.0 * GAP + lines + FOOT)
}

struct Place {
    item: Item,
    r: R,
    text: String,
}

/// Where everything stands: the switches and keys, and the rows a click can take as a whole.
fn places(g: &Gfx, v: &View, s: f32) -> (Vec<Place>, Vec<(Item, R)>) {
    let r = |l: f32, t: f32, w: f32, h: f32| R::new((l * s).round() as i32, (t * s).round() as i32, ((l + w) * s).round() as i32, ((t + h) * s).round() as i32);
    let wide = |text: &str| g.measure(text, 13.0 * s, false).0 / s;
    let (mut items, mut whole, mut y) = (vec![], vec![], CAP);
    for (_, group) in rows(v) {
        y += HEAD;
        for row in group {
            let room = W - 2.0 * EDGE - g.measure(&row.title, 14.0 * s, false).0 / s - 12.0 - 18.0;
            let mut x = W - EDGE;
            let first = items.len();
            for (item, text) in row.items.into_iter().rev() {
                let (w, h) = if text.is_empty() {
                    whole.push((item, r(EDGE, y, W - 2.0 * EDGE, ROW)));
                    (36.0, 18.0)
                } else {
                    (wide(&text).min(room) + 18.0, 22.0)
                };
                x -= w;
                items.push(Place { item, r: r(x, y + (ROW - h) / 2.0, w, h), text: g.cut(&text, 13.0 * s, room * s) });
            }
            items[first..].reverse(); // they were laid from the right
            y += ROW + if row.warn.is_some() { WARN } else { 0.0 };
        }
        y += GAP;
    }
    items.push(Place { item: Item::Close, r: r(W - EDGE - 7.0 - 12.0, 3.0, 24.0, 24.0), text: String::new() });
    (items, whole)
}

pub fn draw(g: &Gfx, v: &View, s: f32) -> Canvas {
    let (w, h) = size(v);
    let c = Canvas::new(g, (w * s).round() as i32, (h * s).round() as i32).unwrap();
    let (items, _) = places(g, v, s);
    c.pixels(|p| p.fill(if v.glass { VEIL } else { ink::BG }));
    c.draw(|c| {
        // the middle of a line of text at a height
        let text = |t: &str, x: f32, mid: f32, px: f32, bold| c.text(g, t, (x * s).round(), (mid * s - g.measure(t, px * s, bold).1 / 2.0).round(), px * s, bold, ink::TX);
        text(t("Налаштування", "Settings"), EDGE, CAP / 2.0, 12.0, false);
        let mut y = CAP;
        for (name, group) in rows(v) {
            text(name, EDGE, y + HEAD / 2.0, 13.0, true);
            y += HEAD;
            for row in group {
                text(&row.title, EDGE, y + ROW / 2.0, 14.0, false);
                y += ROW;
                if let Some(warn) = &row.warn {
                    c.icon(g, "warn", (EDGE + 6.0) * s, (y + 7.0) * s, 13.0 * s, ink::TX);
                    text(&g.cut(warn, 12.0 * s, (W - 2.0 * EDGE - 18.0) * s), EDGE + 18.0, y + 7.0, 12.0, false);
                    y += WARN;
                }
            }
            y += GAP;
        }
        for Place { item, r, text } in &items {
            let (hot, f) = (v.over == Some(*item), r.f());
            let (mx, my) = ((f.left + f.right) / 2.0, (f.top + f.bottom) / 2.0);
            let switch = |on: bool| {
                if on {
                    c.fill(f, 9.0 * s, if hot { ink::ON_HI } else { ink::ON });
                    c.dot(f.right - 9.0 * s, my, 6.0 * s, 0xFFFFFFFF);
                } else {
                    c.edge(f, 9.0 * s, s.round(), if hot { ink::TX } else { 0xFFA8A8A8 });
                    c.dot(f.left + 9.0 * s, my, 5.0 * s, 0xFFCFCFCF);
                }
            };
            let words = |argb: u32| c.text_mid(g, text, mx, my, 13.0 * s, false, argb);
            let one_of = |on: bool| {
                c.fill(f, 4.0 * s, if on { ink::CHOSEN } else if hot { ink::HOT } else { 0x10FFFFFF });
                words(if on || hot { 0xFFFFFFFF } else { 0xFFC4C4C4 });
            };
            match item {
                Item::Area | Item::Full | Item::Folder => {
                    let catching = v.catching == Some(*item);
                    c.fill(f, 4.0 * s, if catching { ink::CHOSEN } else if hot { ink::HOT } else { ink::CHIP });
                    words(ink::TX);
                }
                Item::Update if matches!(v.update, State::Available(_)) => {
                    c.fill(f, 4.0 * s, if hot { ink::ON_HI } else { ink::ON });
                    words(0xFFFFFFFF);
                }
                Item::Update => {
                    c.fill(f, 4.0 * s, if hot { ink::HOT } else { ink::CHIP });
                    words(ink::TX);
                }
                Item::Png => one_of(!v.set.jpeg),
                Item::Jpeg => one_of(v.set.jpeg),
                Item::Ukrainian => one_of(v.set.ukrainian),
                Item::English => one_of(!v.set.ukrainian),
                Item::Cursor => switch(v.set.cursor),
                Item::Notice => switch(v.set.notice),
                Item::Auto => switch(v.auto),
                Item::Updates => switch(v.set.updates),
                Item::Snip => switch(v.snip),
                Item::Close => {
                    if hot {
                        c.fill(f, 5.0 * s, ink::HOT);
                    }
                    c.icon(g, "x", mx, my, 14.0 * s, ink::TX);
                }
            }
            if v.focus == Some(*item) {
                c.edge(r.grow((3.0 * s) as i32).f(), 6.0 * s, 1.5 * s, ink::TX);
            }
        }
    });
    c
}

struct Panel {
    h: HWND,
    v: View,
    s: f32,
    view: Canvas,
}

thread_local!(static OPEN: RefCell<Option<Panel>> = const { RefCell::new(None) });

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|p| p.as_mut().map(f))
}

// no WS_SYSMENU: Windows would draw its own title buttons and they would show through the glass
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_MINIMIZEBOX.0);

pub fn show() {
    if let Some(h) = with(|p| p.h) {
        unsafe { _ = ShowWindow(h, SW_RESTORE) };
        return win::front(h);
    }
    let a = app();
    let (x, y) = win::pointer();
    let m = win::monitor_at(x, y);
    let mut v = View {
        set: a.set.borrow().clone(),
        taken: a.taken.get(),
        auto: settings::autostart(),
        snip: settings::snipping(),
        lightshot: settings::lightshot_runs(),
        update: update::state(),
        glass: false,
        over: None,
        focus: None,
        catching: None,
    };
    let (w, h) = size(&v);
    let (w, h) = ((w * m.scale).round() as i32, (h * m.scale).round() as i32);
    let (l, t0) = (m.work.l + (m.work.w() - w) / 2, m.work.t + (m.work.h() - h) / 2);
    let hwnd = win::make(w!("OYShot.Panel"), proc, t("OY Shot: налаштування", "OY Shot: settings"), Default::default(), STYLE, R::new(l, t0, l + w, t0 + h));
    win::dwm(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, TRUE);
    win::dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    v.glass = win::dwm(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
    if v.glass {
        // the glass lies under the whole window, not under its title alone
        unsafe { _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }) };
    }
    let view = draw(&a.g(), &v, m.scale);
    OPEN.set(Some(Panel { h: hwnd, v, s: m.scale, view }));
    unsafe { _ = ShowWindow(hwnd, SW_SHOW) };
    win::front(hwnd);
}

/// Painted anew from what is true now.
pub fn refresh() {
    let now = with(|p| {
        p.v.update = update::state();
        p.v.set = app().set.borrow().clone();
        p.v.taken = app().taken.get();
        p.view = draw(&app().g(), &p.v, p.s);
        (p.h, p.view.w, p.view.h)
    });
    if let Some((h, ww, hh)) = now {
        unsafe {
            // a warning came or went
            _ = SetWindowPos(h, None, 0, 0, ww, hh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn at(x: i32, y: i32) -> Option<Item> {
    with(|p| {
        let (items, whole) = places(&app().g(), &p.v, p.s);
        items.iter().map(|i| (i.item, i.r)).chain(whole).find(|i| i.1.has(x, y)).map(|i| i.0)
    })
    .flatten()
}

pub fn change(f: impl FnOnce(&mut Settings)) {
    f(&mut app().set.borrow_mut());
    app().set.borrow().save(&app().file);
}

fn press(h: HWND, item: Item) {
    match item {
        Item::Area | Item::Full => {
            crate::release_keys(); // or the present key would take a picture instead of being chosen
            with(|p| p.v.catching = Some(item));
        }
        Item::Folder => {
            if let Some(dir) = ask_folder(h) {
                change(|s| s.folder = dir.into());
            }
        }
        Item::Png => change(|s| s.jpeg = false),
        Item::Jpeg => change(|s| s.jpeg = true),
        Item::Cursor => change(|s| s.cursor ^= true),
        Item::Notice => change(|s| s.notice ^= true),
        Item::Updates => change(|s| s.updates ^= true),
        Item::Update => update::press(),
        Item::Auto => {
            settings::set_autostart(!settings::autostart());
            with(|p| p.v.auto = settings::autostart());
        }
        Item::Snip => {
            settings::set_snipping(!settings::snipping());
            with(|p| p.v.snip = settings::snipping());
        }
        Item::Ukrainian | Item::English => {
            change(|s| s.ukrainian = item == Item::Ukrainian);
            lang::set(item == Item::Ukrainian);
            unsafe { _ = SetWindowTextW(h, &HSTRING::from(t("OY Shot: налаштування", "OY Shot: settings"))) };
            crate::tray(true);
        }
        Item::Close => {
            unsafe { _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            return;
        }
    }
    refresh();
}

/// A key while one is being chosen.
fn caught(vk: u16) {
    let Some(item) = with(|p| p.v.catching).flatten() else { return };
    let k = VIRTUAL_KEY(vk);
    if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&k) {
        return;
    }
    let mut mods = 0;
    for (key, m) in [(VK_SHIFT, MOD_SHIFT), (VK_CONTROL, MOD_CONTROL), (VK_MENU, MOD_ALT), (VK_LWIN, MOD_WIN), (VK_RWIN, MOD_WIN)] {
        if win::held(key) {
            mods |= m.0;
        }
    }
    // a bare letter would be lost for typing everywhere
    let bare = k == VK_SNAPSHOT || k == VK_PAUSE || k == VK_SCROLL || (VK_F1.0..=VK_F24.0).contains(&vk);
    let new = match k {
        VK_ESCAPE => None,
        VK_BACK | VK_DELETE if mods == 0 => Some(Hotkey::default()),
        _ if bare || mods & !MOD_SHIFT.0 != 0 => Some(Hotkey { mods, vk }),
        _ => return,
    };
    if let Some(new) = new {
        change(|s| *(if item == Item::Area { &mut s.area } else { &mut s.full }) = new);
    }
    stop_catching();
}

fn stop_catching() {
    if with(|p| p.v.catching.take()).flatten().is_some() {
        crate::take_keys();
        crate::tray(true);
        refresh();
    }
}

fn ask_folder(h: HWND) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let now = HSTRING::from(app().set.borrow().folder.as_os_str());
        if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&now, None) {
            _ = d.SetFolder(&i);
        }
        d.Show(Some(h)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = win::xy(l);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                with(|p| p.view.blit(dc, &ps.rcPaint.into()));
                _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // the title is drawn by us too, so all of the window is its inside
            WM_NCCALCSIZE => {}
            WM_NCHITTEST => {
                let mut p = POINT { x, y };
                _ = ScreenToClient(h, &mut p);
                let title = with(|o| (CAP * o.s) as i32).unwrap_or(0);
                return LRESULT(if p.y < title && at(p.x, p.y).is_none() { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_MOUSEMOVE => {
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                _ = TrackMouseEvent(&mut leave);
                let over = at(x, y);
                if with(|p| std::mem::replace(&mut p.v.over, over)) != Some(over) {
                    refresh();
                }
            }
            WM_MOUSELEAVE => {
                with(|p| p.v.over = None);
                refresh();
            }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let hand = with(|p| p.v.over.is_some()) == Some(true);
                SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                stop_catching();
                with(|p| p.v.focus = None);
                match at(x, y) {
                    Some(i) => press(h, i),
                    None => refresh(),
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if with(|p| p.v.catching.is_some()) == Some(true) {
                    caught(w.0 as u16);
                    return LRESULT(0);
                }
                match VIRTUAL_KEY(w.0 as u16) {
                    VK_ESCAPE => _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)),
                    k @ (VK_TAB | VK_DOWN | VK_UP) => {
                        let back = k == VK_UP || (k == VK_TAB && win::held(VK_SHIFT));
                        with(|p| {
                            let all: Vec<Item> = places(&app().g(), &p.v, p.s).0.iter().map(|i| i.item).collect();
                            let i = p.v.focus.and_then(|f| all.iter().position(|a| *a == f));
                            p.v.focus = Some(match (i, back) {
                                (None, false) => all[0],
                                (None, true) => all[all.len() - 1],
                                (Some(i), false) => all[(i + 1) % all.len()],
                                (Some(i), true) => all[(i + all.len() - 1) % all.len()],
                            });
                        });
                        refresh();
                    }
                    VK_SPACE | VK_RETURN => {
                        if let Some(i) = with(|p| p.v.focus).flatten() {
                            press(h, i);
                        }
                    }
                    _ => return DefWindowProcW(h, msg, w, l),
                }
            }
            // PrtScn tells of itself only when let go
            WM_KEYUP | WM_SYSKEYUP if w.0 as u16 == PRINT => caught(PRINT),
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == 0 {
                    stop_catching();
                } else {
                    // Lightshot may have been closed meanwhile, the switches changed elsewhere
                    with(|p| (p.v.lightshot, p.v.auto, p.v.snip) = (settings::lightshot_runs(), settings::autostart(), settings::snipping()));
                    crate::take_keys();
                    refresh();
                }
                return DefWindowProcW(h, msg, w, l);
            }
            WM_DPICHANGED => {
                let s = (w.0 & 0xFFFF) as f32 / 96.0;
                let to = &*(l.0 as *const RECT);
                if let Some((ww, hh)) = with(|p| {
                    p.s = s;
                    size(&p.v)
                }) {
                    _ = SetWindowPos(h, None, to.left, to.top, (ww * s).round() as i32, (hh * s).round() as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                refresh();
            }
            WM_DESTROY => {
                stop_catching();
                OPEN.set(None);
                SetTimer(Some(app().main), crate::T_TRIM, 500, None);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
