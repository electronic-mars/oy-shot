//! The overlay's window: messages in, pixels and actions out.
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::capture::Shot;
use crate::gfx::{Canvas, R};
use crate::lang::t;
use crate::overlay::{Act, Overlay, hex};
use crate::{app, output, pin, toast, win};

thread_local! {
    static OPEN: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    /// A dialog of ours is over the overlay: losing the focus to it is no reason to close.
    static DIALOG: Cell<bool> = const { Cell::new(false) };
    static TICKING: Cell<bool> = const { Cell::new(false) };
    static HERE: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    /// How many times the text was asked for.
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|o| o.as_mut().map(f))
}

pub fn is_open() -> bool {
    OPEN.with_borrow(|o| o.is_some())
}

pub fn show(shot: Shot) -> Result<HWND> {
    let a = app();
    let view = Canvas::new(&a.g(), shot.w, shot.h)?;
    let place = R::new(shot.x, shot.y, shot.x + shot.w, shot.y + shot.h);
    let (x, y) = win::pointer();
    let (lens, guess) = (a.set.borrow().loupe, a.set.borrow().windows);
    let mut o = Overlay::new(a.g(), shot, view, (x - place.l, y - place.t), a.last.get(), lens, guess);
    (o.ink, o.size) = (a.ink.get(), a.size.get());
    let mut moves = TRUE;
    unsafe {
        _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut moves as *mut _ as _), Default::default());
        o.animate = moves.as_bool();
        o.fade_in();
        o.paint();
        let h = win::make(w!("OYShot.Overlay"), proc, "OY Shot", WS_EX_TOPMOST | WS_EX_TOOLWINDOW, WS_POPUP, place);
        // seen only when its first picture is whole
        win::dwm(h, DWMWA_TRANSITIONS_FORCEDISABLED, TRUE);
        win::dwm(h, DWMWA_CLOAK, TRUE);
        _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let dc = GetDC(Some(h));
        o.view.blit(dc, &R::new(0, 0, place.w(), place.h()));
        ReleaseDC(Some(h), dc);
        OPEN.set(Some(o));
        HERE.set(h);
        win::dwm(h, DWMWA_CLOAK, FALSE);
        win::front(h);
        after(h);
        Ok(h)
    }
}

pub fn close(h: HWND) {
    let Some(o) = OPEN.take() else { return };
    TICKING.set(false);
    let a = app();
    a.last.set(o.sel.or(a.last.get()));
    a.ink.set(o.ink);
    a.size.set(o.size);
    drop(o);
    unsafe {
        _ = DestroyWindow(h);
        SetTimer(Some(a.main), crate::T_TRIM, 1500, None);
    }
}

/// After every message: show what changed, do what was asked.
fn after(h: HWND) {
    let acts = with(|o| unsafe {
        let changed = o.paint();
        if !changed.is_empty() {
            let dc = GetDC(Some(h));
            changed.iter().for_each(|r| o.view.blit(dc, r));
            ReleaseDC(Some(h), dc);
        }
        if o.busy() != TICKING.replace(o.busy()) {
            if o.busy() {
                SetTimer(Some(h), 1, 10, None);
            } else {
                _ = KillTimer(Some(h), 1);
            }
        }
        std::mem::take(&mut o.acts)
    });
    for a in acts.unwrap_or_default() {
        act(h, a);
    }
}

fn act(h: HWND, a: Act) {
    let picture = || with(|o| o.picture()).flatten();
    match a {
        Act::Close => close(h),
        Act::Copy => {
            if let Some(pic) = picture() {
                match output::copy_picture(app().main, &pic) {
                    Ok(()) => close(h),
                    // the drawing stays to be tried again
                    Err(e) => toast::fail(t("Не вдалося скопіювати", "Could not copy"), &e.message()),
                }
            }
        }
        Act::Save => {
            if let Some(pic) = picture() {
                let (dir, jpeg) = (app().set.borrow().folder.clone(), app().set.borrow().jpeg);
                close(h);
                crate::save(pic, output::free_name(&dir, jpeg));
            }
        }
        Act::SaveAs => {
            DIALOG.set(true);
            let to = ask_name(h);
            DIALOG.set(false);
            match (to, picture()) {
                (Some(path), Some(pic)) => {
                    close(h);
                    crate::save(pic, path);
                }
                _ => win::front(h),
            }
        }
        Act::Pin => {
            let at = with(|o| o.sel.map(|s| (s.l + o.shot.x, s.t + o.shot.y))).flatten();
            if let (Some(pic), Some((x, y))) = (picture(), at) {
                close(h);
                pin::show(pic, x, y);
            }
        }
        Act::Ocr => {
            if let Some(pic) = picture() {
                ASKED.set(ASKED.get() + 1);
                crate::read_text(ASKED.get(), pic);
                with(|o| o.read_begin());
                after(h);
            }
        }
        Act::Words | Act::Table => {
            let text = with(|o| if a == Act::Table { o.table().unwrap_or_default().to_string() } else { o.words() }).unwrap_or_default();
            if text.is_empty() {
                return;
            }
            match output::copy_text(app().main, &text) {
                Ok(()) => {
                    close(h);
                    toast::text(&text);
                }
                Err(e) => toast::fail(t("Не вдалося скопіювати", "Could not copy"), &e.message()),
            }
        }
        Act::TextMenu => text_menu(h),
        Act::Share => {
            let at = with(|o| o.sel.map(|s| (s.l + o.shot.x, s.t + o.shot.y))).flatten();
            if let (Some(pic), Some((x, y))) = (picture(), at) {
                close(h);
                crate::share::show(pic, x, y);
            }
        }
        Act::Paste => {
            let text = output::clipboard_text(h).unwrap_or_default();
            with(|o| text.chars().for_each(|c| o.letter(c)));
            after(h);
        }
        Act::Colour(c) => {
            let done = output::copy_text(app().main, &hex(c));
            close(h);
            if done.is_ok() {
                toast::colour(c);
            }
        }
        Act::Nudge(dx, dy) => {
            let (x, y) = win::pointer();
            unsafe { _ = SetCursorPos(x + dx, y + dy) };
        }
    }
}

/// Windows has read the area; the answer to an older asking is thrown away.
pub fn was_read(asked: usize, found: Result<crate::ocr::Lines>) {
    if asked != ASKED.get() || with(|o| o.waits()) != Some(true) {
        return;
    }
    match found {
        Ok(lines) => _ = with(|o| o.read_done(lines)),
        Err(e) => {
            with(|o| o.back());
            toast::fail(t("Текст не прочитано", "The text was not read"), &e.message());
        }
    }
    after(HERE.get());
}

/// The menu of the right button over the words; each line does what its keys do.
fn text_menu(h: HWND) {
    use crate::menu::{Line, choose};
    let Some((words, table, hide)) = with(|o| (!o.words().is_empty(), o.table().is_some(), o.can_hide())) else { return };
    let chosen = with(|o| o.has_chosen()) == Some(true);
    let line = |id, sign, name, keys, on: bool| Line { off: !on, ..Line::new(id, sign, name, keys) };
    let copy = if chosen { t("Копіювати виділене", "Copy selected") } else { t("Копіювати весь текст", "Copy all the text") };
    let blur = if chosen { t("Приховати виділене", "Hide selected") } else { t("Приховати контакти", "Hide contacts") };
    let lines = vec![
        line(1, "copy", copy, "Ctrl+C", words),
        line(2, "table", t("Копіювати як таблицю", "Copy as a table"), "", table),
        line(3, "all", t("Виділити все", "Select all"), "Ctrl+A", words),
        Line::default(),
        line(4, "hide", blur, "Ctrl+R", hide),
        Line::default(),
        line(5, "pen", t("Назад до малювання", "Back to drawing"), "Esc", true),
    ];
    let (x, y) = win::pointer();
    DIALOG.set(true);
    let id = choose(h, lines, R::new(x, y, x, y));
    DIALOG.set(false);
    win::front(h);
    with(|o| match id {
        Some(1) => o.acts.push(Act::Words),
        Some(2) => o.acts.push(Act::Table),
        Some(3) => _ = o.key(VK_A.0, true, false),
        Some(4) => _ = o.key(VK_R.0, true, false),
        Some(5) => _ = o.key(VK_T.0, true, false),
        _ => {}
    });
    after(h);
}

fn ask_name(owner: HWND) -> Option<PathBuf> {
    let (dir, jpeg) = (app().set.borrow().folder.clone(), app().set.borrow().jpeg);
    let first = output::free_name(&dir, jpeg);
    let mut name = [0u16; 1024];
    for (to, c) in name.iter_mut().zip(first.file_name().unwrap().to_string_lossy().encode_utf16()) {
        *to = c;
    }
    let dir = HSTRING::from(dir.as_os_str());
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("PNG\0*.png\0JPEG\0*.jpg\0\0"),
        nFilterIndex: 1 + jpeg as u32,
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrInitialDir: PCWSTR(dir.as_ptr()),
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut o) }.as_bool() {
        return None;
    }
    let n = name.iter().position(|c| *c == 0).unwrap();
    let mut path = PathBuf::from(String::from_utf16_lossy(&name[..n]));
    if o.nFilterIndex == 2 && path.extension().is_some_and(|e| e == "png") {
        path.set_extension("jpg"); // the kind was changed in the list, the name was left
    }
    Some(path)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = win::xy(l);
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        match msg {
            WM_MOUSEMOVE => _ = with(|o| o.mouse_move(x, y, shift)),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(h);
                with(|o| o.mouse_down(x, y, msg == WM_LBUTTONDBLCLK));
            }
            WM_LBUTTONUP => {
                _ = ReleaseCapture();
                with(|o| o.mouse_up(x, y));
            }
            WM_RBUTTONUP => _ = with(|o| o.right()),
            WM_MOUSEWHEEL => _ = with(|o| o.wheel((w.0 >> 16) as i16 > 0)),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let taken = with(|o| o.key(w.0 as u16, ctrl, shift)).unwrap_or(true);
                if !taken && msg == WM_SYSKEYDOWN {
                    return DefWindowProcW(h, msg, w, l); // Alt+F4
                }
            }
            WM_CHAR => {
                thread_local!(static HALF: Cell<u16> = const { Cell::new(0) });
                let c = w.0 as u16;
                if (0xD800..0xDC00).contains(&c) {
                    HALF.set(c);
                } else {
                    let both = [HALF.take(), c];
                    let units = if both[0] == 0 { &both[1..] } else { &both[..] };
                    with(|o| char::decode_utf16(units.iter().copied()).flatten().for_each(|c| o.letter(c)));
                }
            }
            WM_TIMER => _ = with(|o| o.tick()),
            WM_SETCURSOR => {
                let c = with(|o| o.cursor()).unwrap_or(IDC_ARROW);
                SetCursor(LoadCursorW(None, c).ok());
                return LRESULT(1);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                with(|o| o.view.blit(dc, &ps.rcPaint.into()));
                _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // drawings are not thrown away because some window jumped out: a click comes back to them
            WM_ACTIVATE if w.0 & 0xFFFF == 0 && !DIALOG.get() => {
                if with(|o| o.has_drawings()) == Some(false) {
                    close(h);
                }
                return LRESULT(0);
            }
            WM_CLOSE | WM_DISPLAYCHANGE => {
                close(h);
                return LRESULT(0);
            }
            // it lies on monitors of different scales and keeps its size
            WM_DPICHANGED => return LRESULT(0),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        after(h);
        LRESULT(0)
    }
}
