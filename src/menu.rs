//! Our own menus and lists: the glass of the settings, a sign and the keys on every line. Opened
//! as Windows' own are: the call ends with the choice.
use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::gfx::{Canvas, Gfx, R, ink, rf};
use crate::{app, win};

/// Without a number it is not to be chosen: with words the head of the menu, else a thin line.
#[derive(Clone, Default)]
pub struct Line {
    pub id: i32,
    pub sign: &'static str,
    pub name: String,
    pub keys: String,
    /// There is nothing to do with it now.
    pub off: bool,
    /// The one to be noticed.
    pub main: bool,
    /// The present choice of a list.
    pub on: bool,
    /// How far it has come, percent.
    pub bar: Option<u32>,
}

impl Line {
    pub fn new(id: i32, sign: &'static str, name: &str, keys: &str) -> Line {
        Line { id, sign, name: name.into(), keys: keys.into(), ..Default::default() }
    }
    fn high(&self) -> f32 {
        match (self.id, self.name.is_empty()) {
            (0, true) => 9.0,
            (0, false) => 42.0,
            _ => 32.0,
        }
    }
    fn free(&self) -> bool {
        self.id != 0 && !self.off
    }
}

const PAD: f32 = 5.0;
/// A list under its key shows about ten lines, the wheel brings the others.
const MOST: f32 = 340.0;

struct Menu {
    h: HWND,
    lines: Vec<Line>,
    s: f32,
    glass: bool,
    over: Option<usize>,
    scroll: i32,
    view: Canvas,
}

thread_local! {
    static OPEN: RefCell<Option<Menu>> = const { RefCell::new(None) };
    static DONE: Cell<Option<Option<i32>>> = const { Cell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Menu) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|m| m.as_mut().map(f))
}

/// Where each line stands, as if all of them were seen.
fn places(lines: &[Line], w: i32, s: f32) -> Vec<R> {
    let mut y = PAD * s;
    let pad = (PAD * s).round() as i32;
    lines
        .iter()
        .map(|l| {
            let top = y;
            y += l.high() * s;
            R::new(pad, top.round() as i32, w - pad, y.round() as i32)
        })
        .collect()
}

/// The size all the lines ask for.
pub fn size(g: &Gfx, lines: &[Line], s: f32) -> (i32, i32) {
    let wide = |l: &Line| {
        let keys = if l.keys.is_empty() { 0.0 } else { g.measure(&l.keys, 12.0 * s, false).0 + 30.0 * s };
        let sign = if l.sign.is_empty() && l.id != 0 { 10.0 } else { 38.0 };
        g.measure(&l.name, 14.0 * s, l.id == 0).0 + keys + (sign + if l.on { 30.0 } else { 0.0 } + 12.0 + 2.0 * PAD) * s
    };
    let h: f32 = lines.iter().map(Line::high).sum();
    (lines.iter().map(wide).fold(0.0, f32::max).ceil() as i32, ((h + 2.0 * PAD) * s).round() as i32)
}

pub fn draw(g: &Gfx, lines: &[Line], (w, h): (i32, i32), s: f32, over: Option<usize>, scroll: i32, glass: bool) -> Canvas {
    let c = Canvas::new(g, w, h).unwrap();
    c.pixels(|p| p.fill(if glass { ink::VEIL } else { ink::BG }));
    let all = places(lines, w, s);
    c.draw(|c| {
        for (i, (l, r)) in lines.iter().zip(&all).enumerate() {
            let r = r.shift(0, -scroll);
            if r.b < 0 || r.t > h {
                continue;
            }
            let (f, mid) = (r.f(), (r.t + r.b) as f32 / 2.0);
            let text = |t: &str, x: f32, px: f32, bold, argb| c.text(g, t, x.round(), (mid - g.measure(t, px * s, bold).1 / 2.0).round(), px * s, bold, argb);
            if l.id == 0 {
                if l.name.is_empty() {
                    c.fill(rf(f.left + 6.0 * s, mid.floor(), f.right - 6.0 * s, mid.floor() + 1.0), 0.0, ink::HAIR);
                } else {
                    let px = (22.0 * s) as i32;
                    c.logo(g, f.left + 7.0 * s, mid - px as f32 / 2.0, px);
                    text(&l.name, f.left + 38.0 * s, 14.0, true, ink::TX);
                    text(&l.keys, f.right - 11.0 * s - g.measure(&l.keys, 12.0 * s, false).0, 12.0, false, ink::TX2);
                }
                continue;
            }
            let hot = over == Some(i);
            if l.main {
                c.fill(f, 5.0 * s, if hot { ink::ON_HI } else { ink::MAIN });
            } else if hot {
                c.fill(f, 5.0 * s, ink::HOT);
            }
            let argb = if l.off { ink::OFF } else { ink::TX };
            let mut x = f.left + 10.0 * s;
            if !l.sign.is_empty() {
                c.icon(g, l.sign, x + 8.0 * s, mid, 16.0 * s, argb);
                x = f.left + 38.0 * s;
            }
            text(&l.name, x, 14.0, false, argb);
            if !l.keys.is_empty() {
                text(&l.keys, f.right - 11.0 * s - g.measure(&l.keys, 12.0 * s, false).0, 12.0, false, if l.off { ink::OFF } else if l.main { ink::TX } else { ink::TX2 });
            }
            if l.on {
                c.icon(g, "check", f.right - 18.0 * s, mid, 15.0 * s, ink::MARK);
            }
            if let Some(part) = l.bar {
                let track = rf(x, f.bottom - 5.0 * s, f.right - 11.0 * s, f.bottom - 3.0 * s);
                c.fill(track, s, ink::HOT);
                c.fill(rf(track.left, track.top, track.left + (track.right - track.left) * part as f32 / 100.0, track.bottom), s, ink::MARK);
            }
        }
        let full = all.last().map_or(0, |r| r.b) as f32 + PAD * s;
        if full > h as f32 + 1.0 {
            // how much of the list is seen, and which part
            let (track, k) = (h as f32 - 8.0 * s, h as f32 / full);
            let top = 4.0 * s + track * scroll as f32 / full;
            c.fill(rf(w as f32 - 4.5 * s, top, w as f32 - 2.0 * s, top + track * k), 1.2 * s, 0x66FFFFFF);
        }
    });
    c
}

/// Asks to choose; `at` is a place on the screen: a point for a menu, a key for a list under it.
pub fn choose(owner: HWND, lines: Vec<Line>, at: R) -> Option<i32> {
    if OPEN.with_borrow(|m| m.is_some()) {
        return None;
    }
    let g = app().g();
    let m = win::monitor_at(at.l, at.t);
    let (s, list) = (m.scale, at.w() > 0);
    let (w, h) = size(&g, &lines, s);
    let (w, high) = (w.max(at.w()).max(((if list { 0.0 } else { 220.0 }) * s) as i32), h.min(m.work.h()).min(if list { (MOST * s) as i32 } else { h }));
    let gap = if list { (4.0 * s) as i32 } else { 0 };
    let mut r = R::new(at.l, at.b + gap, at.l + w, at.b + gap + high);
    if r.b > m.work.b {
        r = r.shift(0, at.t - gap - r.b);
    }
    let r = r.inside(&m.work);
    let over = if list { lines.iter().position(|l| l.on) } else { None };
    // the present choice in the middle of what is seen
    let scroll = over.map_or(0, |i| ((places(&lines, w, s)[i].t) - high / 2).clamp(0, h - high));
    // the frame of a usual window: without it Windows gives neither the glass nor the shadow
    let hwnd = win::make(w!("OYShot.Menu"), proc, "OY Shot", WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0), r);
    win::dwm(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, TRUE);
    let glass = win::glass(hwnd);
    let view = draw(&g, &lines, (w, high), s, over, scroll, glass);
    DONE.set(None);
    OPEN.set(Some(Menu { h: hwnd, lines, s, glass, over, scroll, view }));
    unsafe {
        _ = SetWindowPos(hwnd, None, r.l, r.t, r.w(), r.h(), SWP_NOZORDER | SWP_FRAMECHANGED);
        _ = ShowWindow(hwnd, SW_SHOW);
        win::front(hwnd);
        let mut msg = MSG::default();
        while DONE.get().is_none() {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32); // for the loop outside this one
                break;
            }
            // the click that closed the menu does nothing else in its window
            if DONE.get().is_some() && msg.hwnd == owner && matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN) {
                break;
            }
            _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if GetForegroundWindow() == hwnd && IsWindowVisible(owner).as_bool() {
            _ = SetForegroundWindow(owner);
        }
        OPEN.take();
        _ = DestroyWindow(hwnd);
        SetTimer(Some(app().main), crate::T_TRIM, 1500, None);
    }
    DONE.take().flatten()
}

fn done(id: Option<i32>) {
    if DONE.get().is_none() {
        DONE.set(Some(id));
        // the loop waits for a message
        _ = with(|m| unsafe { PostMessageW(Some(m.h), WM_NULL, WPARAM(0), LPARAM(0)) });
    }
}

fn point(over: Option<usize>, show: bool) {
    let h = with(|m| {
        let (r, high) = (over.map(|i| places(&m.lines, m.view.w, m.s)[i]), m.view.h);
        let pad = (PAD * m.s) as i32;
        let scroll = r.filter(|_| show).map_or(m.scroll, |r| m.scroll.max(r.b + pad - high).min(r.t - pad));
        (m.over != over || m.scroll != scroll).then(|| {
            (m.over, m.scroll) = (over, scroll);
            repaint(m);
            m.h
        })
    });
    if let Some(Some(h)) = h {
        unsafe { _ = InvalidateRect(Some(h), None, false) };
    }
}

fn repaint(m: &mut Menu) {
    m.view = draw(&app().g(), &m.lines, (m.view.w, m.view.h), m.s, m.over, m.scroll, m.glass);
}

fn at(x: i32, y: i32) -> Option<usize> {
    with(|m| places(&m.lines, m.view.w, m.s).iter().zip(&m.lines).position(|(r, l)| l.free() && r.has(x, y + m.scroll))).flatten()
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = win::xy(l);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                with(|m| m.view.blit(dc, &ps.rcPaint.into()));
                _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_NCCALCSIZE => {}
            WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
            WM_MOUSEMOVE => {
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                _ = TrackMouseEvent(&mut leave);
                // the pointer that only stands there does not take the choice from the keys
                thread_local!(static LAST: Cell<(i32, i32)> = const { Cell::new((-1, -1)) });
                let now = win::pointer();
                if LAST.replace(now) != now {
                    point(at(x, y), false);
                }
            }
            WM_MOUSELEAVE => point(None, false),
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some(i) = at(x, y) {
                    done(with(|m| m.lines[i].id));
                }
            }
            WM_MOUSEWHEEL => {
                let step = if (w.0 >> 16) as i16 > 0 { -96.0 } else { 96.0 };
                let moved = with(|m| {
                    let full = places(&m.lines, m.view.w, m.s).last().map_or(0, |r| r.b) + (PAD * m.s) as i32;
                    let to = (m.scroll + (step * m.s) as i32).clamp(0, (full - m.view.h).max(0));
                    let moved = to != m.scroll;
                    (m.scroll, m.over) = (to, if moved { None } else { m.over });
                    repaint(m);
                    moved
                });
                if moved == Some(true) {
                    _ = InvalidateRect(Some(h), None, false);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE | VK_MENU | VK_F10 => done(None),
                VK_RETURN | VK_SPACE => {
                    if let Some(id) = with(|m| m.over.map(|i| m.lines[i].id)).flatten() {
                        done(Some(id));
                    }
                }
                k @ (VK_DOWN | VK_TAB | VK_UP | VK_HOME | VK_END) => {
                    let to = with(|m| {
                        let free: Vec<usize> = (0..m.lines.len()).filter(|i| m.lines[*i].free()).collect();
                        let now = m.over.and_then(|o| free.iter().position(|f| *f == o));
                        let n = free.len();
                        free[match (k, now) {
                            (VK_HOME, _) | (VK_DOWN | VK_TAB, None) => 0,
                            (VK_END, _) | (_, None) => n - 1,
                            (VK_UP, Some(i)) => (i + n - 1) % n,
                            (_, Some(i)) => (i + 1) % n,
                        }]
                    });
                    point(to, true);
                }
                _ => {}
            },
            // a letter goes to the next line that begins with it
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32).filter(|c| c.is_alphanumeric()) {
                    let to = with(|m| {
                        let n = m.lines.len();
                        let from = m.over.map_or(0, |i| i + 1);
                        (0..n).map(|i| (from + i) % n).find(|i| m.lines[*i].free() && m.lines[*i].name.to_lowercase().starts_with(&*c.to_lowercase().to_string()))
                    });
                    if let Some(Some(i)) = to {
                        point(Some(i), true);
                    }
                }
            }
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == 0 {
                    done(None);
                }
            }
            WM_CLOSE => done(None),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
