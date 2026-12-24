//! A picture left over all windows: dragged by any place, resized by the wheel, seen through with
//! Ctrl and the wheel, closed by a double click.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::capture::Dib;
use crate::gfx::R;
use crate::lang::t;
use crate::output::{Pic, copy_picture, free_name};
use crate::{app, win};

struct Pin {
    pic: Pic,
    dib: Dib,
    zoom: f32,
    alpha: f32,
}

pub fn show(pic: Pic, x: i32, y: i32) -> HWND {
    let mut dib = Dib::new(pic.w, pic.h).unwrap();
    dib.px_mut().copy_from_slice(&pic.px);
    let place = R::new(x, y, x + pic.w, y + pic.h);
    let h = win::make(w!("OYShot.Pin"), proc, "OY Shot", WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, WS_POPUP, place);
    let state = Box::new(Pin { pic, dib, zoom: 1.0, alpha: 1.0 });
    unsafe {
        SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(state) as isize);
        _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        win::dwm(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL);
        win::dwm(h, DWMWA_BORDER_COLOR, 0x007A7A7Au32); // seen over light and dark alike
        _ = ShowWindow(h, SW_SHOW);
    }
    h
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Pin;
        if p.is_null() {
            return DefWindowProcW(h, msg, w, l);
        }
        match msg {
            WM_PAINT => {
                let p = &*p;
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                _ = GetClientRect(h, &mut r);
                SetStretchBltMode(dc, HALFTONE);
                _ = StretchBlt(dc, 0, 0, r.right, r.bottom, Some(p.dib.dc), 0, 0, p.pic.w, p.pic.h, SRCCOPY);
                _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_SIZEALL).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                // Windows moves it itself, as by a title
                _ = ReleaseCapture();
                SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(l));
            }
            WM_LBUTTONDBLCLK | WM_CLOSE => _ = DestroyWindow(h),
            WM_MOUSEWHEEL => {
                let up = (w.0 >> 16) as i16 > 0;
                let p = &mut *p;
                if win::held(VK_CONTROL) {
                    p.alpha = (p.alpha + if up { 0.1 } else { -0.1 }).clamp(0.2, 1.0);
                    _ = SetLayeredWindowAttributes(h, COLORREF(0), (p.alpha * 255.0) as u8, LWA_ALPHA);
                } else {
                    p.zoom = (p.zoom * if up { 1.1 } else { 1.0 / 1.1 }).clamp(0.1, 8.0);
                    if (p.zoom - 1.0).abs() < 0.04 {
                        p.zoom = 1.0; // its own size is easy to come back to
                    }
                    let (x, y) = win::xy(l);
                    resize(h, p, x, y);
                }
            }
            WM_KEYDOWN => match (VIRTUAL_KEY(w.0 as u16), w.0 as u8) {
                (VK_ESCAPE, _) => _ = DestroyWindow(h),
                (_, b'C') if win::held(VK_CONTROL) => command(h, &*p, 1),
                (_, b'S') if win::held(VK_CONTROL) => command(h, &*p, 2),
                _ => {}
            },
            WM_RBUTTONUP => {
                let menu = CreatePopupMenu().unwrap();
                for (id, name) in [
                    (1, t("Копіювати\tCtrl+C", "Copy\tCtrl+C")),
                    (2, t("Зберегти\tCtrl+S", "Save\tCtrl+S")),
                    (3, t("Початковий розмір", "Original size")),
                    (4, t("Закрити\tEsc", "Close\tEsc")),
                ] {
                    _ = AppendMenuW(menu, MF_STRING, id, &HSTRING::from(name));
                }
                let (x, y) = win::pointer();
                let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, h, None);
                _ = DestroyMenu(menu);
                match id.0 {
                    3 => {
                        (*p).zoom = 1.0;
                        resize(h, &*p, x, y);
                    }
                    4 => _ = DestroyWindow(h),
                    id => command(h, &*p, id),
                }
            }
            WM_DPICHANGED => {} // the picture stays pixel for pixel on any monitor
            WM_NCDESTROY => {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
                SetTimer(Some(app().main), crate::T_TRIM, 1500, None);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}

fn command(h: HWND, p: &Pin, id: i32) {
    match id {
        1 => _ = copy_picture(h, &p.pic),
        2 => {
            let to = free_name(&app().set.borrow().folder, app().set.borrow().jpeg);
            crate::save(p.pic.clone(), to);
        }
        _ => {}
    }
}

/// To its present zoom, the point under the mouse staying where it is.
fn resize(h: HWND, p: &Pin, x: i32, y: i32) {
    unsafe {
        let mut r = RECT::default();
        _ = GetWindowRect(h, &mut r);
        let (w, hh) = ((p.pic.w as f32 * p.zoom).max(16.0) as i32, (p.pic.h as f32 * p.zoom).max(16.0) as i32);
        let l = x - (x - r.left) * w / (r.right - r.left).max(1);
        let t = y - (y - r.top) * hh / (r.bottom - r.top).max(1);
        _ = SetWindowPos(h, None, l, t, w, hh, SWP_NOZORDER | SWP_NOACTIVATE);
        _ = InvalidateRect(Some(h), None, false);
    }
}
