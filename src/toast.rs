//! The notice in the corner: what became of the picture. A saved file can be opened, shown in its
//! folder or dragged straight out of it.
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT_COPY, IDropSource};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::capture::Dib;
use crate::gfx::{Canvas, Gfx, R, ink, rf};
use crate::lang::t;
use crate::output::Pic;
use crate::overlay::hex;
use crate::{app, win};

/// What stands at the left of the words.
pub enum Art {
    Thumb(Pic),
    Colour(u32),
    Sign(&'static str),
}

pub struct Card {
    pub art: Art,
    pub title: String,
    pub text: String,
    /// The file it tells of.
    pub path: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Body,
    Folder,
    Close,
}

struct Toast {
    h: HWND,
    card: Card,
    s: f32,
    dib: Dib,
    w: i32,
    height: i32,
    at: (i32, i32),
    over: Option<Part>,
    pressed: Option<(Part, i32, i32)>,
    since: Instant,
    alpha: f32,
    leaving: bool,
}

thread_local!(static NOW: RefCell<Option<Toast>> = const { RefCell::new(None) });

/// Room around the card for its shadow.
const PAD: f32 = 18.0;
const W: f32 = 348.0;
const H: f32 = 78.0;
const STAY: u128 = 4500;

pub fn saved(path: PathBuf, thumb: Pic) {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into();
    show(Card { art: Art::Thumb(thumb), title: t("Знімок збережено", "Screenshot saved").into(), text: name, path: Some(path) });
}
pub fn colour(c: u32) {
    show(Card { art: Art::Colour(c), title: hex(c), text: t("Колір скопійовано", "Colour copied").into(), path: None });
}
pub fn text(s: &str) {
    let first = s.split_whitespace().collect::<Vec<_>>().join(" ");
    show(Card { art: Art::Sign("ocr"), title: t("Текст скопійовано", "Text copied").into(), text: first, path: None });
}
pub fn update(version: &str) {
    let title = format!("{} {version}", t("Вийшов OY Shot", "OY Shot is out:"));
    show(Card { art: Art::Sign("update"), title, text: t("Оновити можна в налаштуваннях", "Update it in the settings").into(), path: None });
}
pub fn updated() {
    let title = format!("OY Shot {}", crate::update::VERSION);
    show(Card { art: Art::Sign("check"), title, text: t("Програму оновлено", "The program is up to date").into(), path: None });
}
pub fn fail(title: &str, why: &str) {
    show(Card { art: Art::Sign("warn"), title: title.into(), text: why.trim().into(), path: None });
}

fn spot(p: Part, s: f32) -> R {
    let r = |l: f32, t: f32, r: f32, b: f32| R::new(((l + PAD) * s) as i32, ((t + PAD) * s) as i32, ((r + PAD) * s) as i32, ((b + PAD) * s) as i32);
    match p {
        Part::Body => r(0.0, 0.0, W, H),
        Part::Folder => r(W - 76.0, 23.0, W - 44.0, 55.0),
        Part::Close => r(W - 40.0, 23.0, W - 8.0, 55.0),
    }
}

/// The card painted at a scale; the size of the whole bitmap is that of the card and its shadow.
pub fn draw(g: &Gfx, card: &Card, s: f32, over: Option<&str>) -> Canvas {
    let c = Canvas::new(g, ((W + 2.0 * PAD) * s) as i32, ((H + 2.0 * PAD) * s) as i32).unwrap();
    c.pixels(|p| p.fill(0));
    c.draw(|c| {
        let b = spot(Part::Body, s).f();
        c.shadow(b, 8.0 * s, 13.0 * s, 4.0 * s, 0.36);
        c.fill(b, 8.0 * s, ink::BG);
        c.edge(b, 8.0 * s, 1.0, ink::LINE_HI);
        let (l, t, mid) = (b.left + 12.0 * s, b.top + 11.0 * s, (b.top + b.bottom) / 2.0);
        let (aw, ah) = (if matches!(card.art, Art::Thumb(_)) { 84.0 * s } else { 52.0 * s }, 56.0 * s);
        let frame = rf(l, t, l + aw, t + ah);
        c.fill(frame, 4.0 * s, ink::CHIP);
        match &card.art {
            Art::Thumb(p) => {
                let k = (aw / p.w as f32).min(ah / p.h as f32).min(1.0);
                let (w, h) = (p.w as f32 * k, p.h as f32 * k);
                let (x, y) = (l + (aw - w) / 2.0, t + (ah - h) / 2.0);
                let to = rf(x, y, x + w, y + h);
                c.picture(&p.px, p.w as u32, p.h as u32, to, to, 4.0 * s, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            }
            Art::Colour(v) => c.fill(frame, 4.0 * s, v | 0xFF000000),
            Art::Sign(name) => c.icon(g, name, l + aw / 2.0, mid, 24.0 * s, ink::TX),
        }
        c.edge(frame, 4.0 * s, 1.0, 0x1FFFFFFF);
        let x = l + aw + 13.0 * s;
        let end = if card.path.is_some() { b.right - 84.0 * s } else { b.right - 48.0 * s };
        c.clip(&R::new(x as i32, b.top as i32, end as i32, b.bottom as i32));
        c.text(g, &card.title, x, mid - 20.0 * s, 14.0 * s, true, ink::TX);
        c.text(g, &g.cut(&card.text, 12.0 * s, end - x), x, mid + 2.0 * s, 12.0 * s, false, ink::TX2);
        c.unclip();
        let key = |p: Part, sign: &'static str| {
            let r = spot(p, s);
            let hot = over == Some(sign);
            if hot {
                c.fill(r.f(), 5.0 * s, ink::HOT);
            }
            c.icon(g, sign, (r.l + r.r) as f32 / 2.0, (r.t + r.b) as f32 / 2.0, 17.0 * s, if hot { ink::TX } else { ink::TX2 });
        };
        if card.path.is_some() {
            key(Part::Folder, "folder");
        }
        key(Part::Close, "x");
    });
    c
}

pub fn show(card: Card) {
    hide();
    let a = app();
    let (x, y) = win::pointer();
    let m = win::monitor_at(x, y);
    let s = m.scale;
    let c = draw(&a.g(), &card, s, None);
    let mut dib = Dib::new(c.w, c.h).unwrap();
    c.pixels(|p| dib.px_mut().copy_from_slice(p));
    let at = (m.work.r - c.w, m.work.b - c.h);
    let h = win::make(
        w!("OYShot.Toast"),
        proc,
        "OY Shot",
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        WS_POPUP,
        R::new(at.0, at.1, at.0 + c.w, at.1 + c.h),
    );
    NOW.set(Some(Toast { h, card, s, dib, w: c.w, height: c.h, at, over: None, pressed: None, since: Instant::now(), alpha: 0.0, leaving: false }));
    push();
    unsafe {
        _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(Some(h), 1, 15, None);
    }
}

/// Gone at once, before a new picture is taken.
pub fn hide() {
    if let Some(t) = NOW.take() {
        unsafe {
            _ = DestroyWindow(t.h);
            _ = DwmFlush();
            SetTimer(Some(app().main), crate::T_TRIM, 1500, None);
        }
    }
}

/// The bitmap, with its present strength, to the screen.
fn push() {
    NOW.with_borrow(|t| {
        let Some(t) = t else { return };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: (t.alpha * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let rise = ((1.0 - t.alpha) * 10.0 * t.s) as i32;
        let (at, size, zero) = (POINT { x: t.at.0, y: t.at.1 + rise }, SIZE { cx: t.w, cy: t.height }, POINT::default());
        unsafe { _ = UpdateLayeredWindow(t.h, None, Some(&at), Some(&size), Some(t.dib.dc), Some(&zero), COLORREF(0), Some(&blend), ULW_ALPHA) };
    });
}

fn hover(p: Option<Part>) {
    let changed = NOW.with_borrow_mut(|t| {
        let Some(t) = t.as_mut().filter(|t| t.over != p) else { return false };
        t.over = p;
        t.since = Instant::now();
        let sign = match p {
            Some(Part::Folder) => Some("folder"),
            Some(Part::Close) => Some("x"),
            _ => None,
        };
        draw(&app().g(), &t.card, t.s, sign).pixels(|px| t.dib.px_mut().copy_from_slice(px));
        true
    });
    if changed {
        push();
    }
}

fn part_at(x: i32, y: i32) -> Option<Part> {
    NOW.with_borrow(|t| {
        let t = t.as_ref()?;
        [Part::Close, Part::Folder, Part::Body]
            .into_iter()
            .find(|p| spot(*p, t.s).has(x, y) && (*p != Part::Folder || t.card.path.is_some()))
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = win::xy(l);
        match msg {
            WM_TIMER => {
                let gone = NOW.with_borrow_mut(|t| {
                    let Some(t) = t else { return false };
                    if t.over.is_some() {
                        (t.since, t.leaving) = (Instant::now(), false);
                    } else if t.since.elapsed().as_millis() > STAY {
                        t.leaving = true;
                    }
                    t.alpha = (t.alpha + if t.leaving { -0.12 } else { 0.16 }).clamp(0.0, 1.0);
                    t.leaving && t.alpha == 0.0
                });
                if gone { hide() } else { push() }
            }
            WM_MOUSEMOVE => {
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                _ = TrackMouseEvent(&mut leave);
                hover(part_at(x, y));
                let far = NOW.with_borrow(|t| {
                    let (p, px, py) = t.as_ref()?.pressed?;
                    (p == Part::Body && (x - px).abs() + (y - py).abs() > 6).then(|| t.as_ref()?.card.path.clone()).flatten()
                });
                if let Some(path) = far {
                    NOW.with_borrow_mut(|t| t.as_mut().map(|t| t.pressed = None));
                    drag_file(h, &path);
                }
            }
            WM_MOUSELEAVE => hover(None),
            WM_LBUTTONDOWN => _ = NOW.with_borrow_mut(|t| t.as_mut().map(|t| t.pressed = part_at_in(t, x, y).map(|p| (p, x, y)))),
            WM_LBUTTONUP => {
                let (pressed, path, newer) =
                    NOW.with_borrow_mut(|t| t.as_mut().map(|t| (t.pressed.take(), t.card.path.clone(), matches!(t.card.art, Art::Sign("update"))))).unwrap_or_default();
                let at = part_at(x, y);
                if pressed.map(|p| p.0) == at
                    && let Some(p) = at
                {
                    hide();
                    match (p, path) {
                        (Part::Body, Some(f)) => _ = ShellExecuteW(None, w!("open"), &HSTRING::from(f.as_os_str()), None, None, SW_SHOWNORMAL),
                        (Part::Folder, Some(f)) => reveal(&f),
                        (Part::Body, None) if newer => crate::panel::about(),
                        _ => {}
                    }
                }
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}

fn part_at_in(t: &Toast, x: i32, y: i32) -> Option<Part> {
    [Part::Close, Part::Folder, Part::Body].into_iter().find(|p| spot(*p, t.s).has(x, y) && (*p != Part::Folder || t.card.path.is_some()))
}

/// Explorer with the file chosen in it.
pub fn reveal(path: &Path) {
    unsafe {
        let id = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        _ = SHOpenFolderAndSelectItems(id, None, 0);
        ILFree(Some(id as *const ITEMIDLIST));
    }
}

/// The file itself goes with the mouse: into a chat, a letter, a folder.
fn drag_file(h: HWND, path: &Path) {
    unsafe {
        _ = ReleaseCapture();
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path.as_os_str()), None)
            && let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)
        {
            _ = SHDoDragDrop(Some(h), &data, None::<&IDropSource>, DROPEFFECT_COPY);
        }
    }
}
