//! What is on the screens: one picture of the whole desktop, its monitors and its windows.
//! Everything here is in physical pixels with zero at the desktop's top left corner.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::gfx::{R, header};

#[derive(Clone, Debug)]
pub struct Monitor {
    pub all: R,
    /// Without the taskbar.
    pub work: R,
    pub scale: f32,
}

pub struct Shot {
    /// The desktop's top left corner in screen coordinates.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub px: Dib,
    pub monitors: Vec<Monitor>,
    /// The windows a click can take, the topmost first.
    pub windows: Vec<R>,
}

/// A bitmap that GDI can draw into and we can read.
pub struct Dib {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    len: usize,
}

impl Dib {
    pub fn new(w: i32, h: i32) -> Result<Dib> {
        Dib::over(None, 0, w, h)
    }
    /// On shared memory, `at` bytes from its start.
    fn over(map: Option<HANDLE>, at: u32, w: i32, h: i32) -> Result<Dib> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &header(w, h), DIB_RGB_COLORS, &mut bits, map, at)?;
            let old = SelectObject(dc, bmp.into());
            Ok(Dib { dc, bmp, old, bits: bits as _, len: (w * h) as usize })
        }
    }
    pub fn px(&self) -> &[u32] {
        unsafe { std::slice::from_raw_parts(self.bits, self.len) }
    }
    pub fn px_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            _ = DeleteObject(self.bmp.into());
            _ = DeleteDC(self.dc);
        }
    }
}

pub fn desktop() -> R {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        R::new(x, y, x + GetSystemMetrics(SM_CXVIRTUALSCREEN), y + GetSystemMetrics(SM_CYVIRTUALSCREEN))
    }
}

/// The monitors are copied at once, each by its own thread: half of the wait is each one's own.
/// The threads' bitmaps lie on the rows of one big one.
pub fn take(cursor: bool) -> Result<Shot> {
    let d = desktop();
    let monitors: Vec<Monitor> =
        monitors().into_iter().map(|m| Monitor { all: m.all.shift(-d.l, -d.t), work: m.work.shift(-d.l, -d.t), ..m }).collect();
    let (w, h) = (d.w(), d.h());
    let map = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, (w * h * 4) as u32, None)? };
    let shared = map.0 as usize;
    let done: Result<()> = std::thread::scope(|s| {
        let parts: Vec<_> = monitors
            .iter()
            .map(|m| {
                s.spawn(move || unsafe {
                    let m = m.all;
                    let mut part = Dib::over(Some(HANDLE(shared as _)), (m.t * w * 4) as u32, w, m.h())?;
                    let screen = GetDC(None);
                    let done = BitBlt(part.dc, m.l, 0, m.w(), m.h(), Some(screen), d.l + m.l, d.t + m.t, SRCCOPY);
                    ReleaseDC(None, screen);
                    _ = GdiFlush();
                    for row in part.px_mut().chunks_mut(w as usize) {
                        for p in &mut row[m.l as usize..m.r as usize] {
                            *p |= 0xFF000000; // GDI leaves the alpha empty
                        }
                    }
                    done
                })
            })
            .collect();
        parts.into_iter().try_for_each(|p| p.join().unwrap())
    });
    let px = Dib::over(Some(map), 0, w, h);
    unsafe { _ = CloseHandle(map) };
    let px = px?;
    done?;
    if cursor {
        unsafe {
            draw_cursor(px.dc, d.l, d.t);
            _ = GdiFlush();
        }
    }
    Ok(Shot { x: d.l, y: d.t, w, h, px, monitors, windows: windows_on(&d) })
}

unsafe fn draw_cursor(dc: HDC, x: i32, y: i32) {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let mut i = ICONINFO::default();
        if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
            _ = DrawIconEx(dc, c.ptScreenPos.x - x - i.xHotspot as i32, c.ptScreenPos.y - y - i.yHotspot as i32, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
            _ = DeleteObject(i.hbmMask.into());
            _ = DeleteObject(i.hbmColor.into());
        }
    }
}

/// The monitors in screen coordinates.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let (mut dx, mut dy) = (96, 96);
            _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            if GetMonitorInfoW(m, &mut i).as_bool() {
                (*(out.0 as *mut Vec<Monitor>)).push(Monitor { all: i.rcMonitor.into(), work: i.rcWork.into(), scale: dx as f32 / 96.0 });
            }
            TRUE
        }
    }
    let mut out: Vec<Monitor> = vec![];
    unsafe { _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// The visible frame of a window: without the invisible border Windows counts in.
pub fn frame(h: HWND) -> R {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            _ = GetWindowRect(h, &mut r);
        }
    }
    r.into()
}

fn windows_on(d: &R) -> Vec<R> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return TRUE;
            }
            let mut cloaked = 0u32; // on another virtual desktop, or a sleeping store app
            _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            if cloaked != 0 || ex.contains(WS_EX_TRANSPARENT) {
                return TRUE;
            }
            let mut name = [0u16; 64];
            let n = GetClassNameW(h, &mut name) as usize;
            let name = String::from_utf16_lossy(&name[..n]);
            if name != "Progman" && name != "WorkerW" {
                (*(out.0 as *mut Vec<R>)).push(frame(h));
            }
            TRUE
        }
    }
    let mut all: Vec<R> = vec![];
    unsafe { _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all.iter().map(|r| r.and(d).shift(-d.l, -d.t)).filter(|r| r.w() > 8 && r.h() > 8).collect()
}
