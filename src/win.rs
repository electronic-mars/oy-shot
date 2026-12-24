//! Small helpers around windows.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::gfx::R;

type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

pub fn me() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).unwrap().into() }
}

/// The program's sign at the size asked for.
pub fn icon(px: i32) -> HICON {
    unsafe { HICON(LoadImageW(Some(me()), PCWSTR(1 as _), IMAGE_ICON, px, px, LR_DEFAULTCOLOR).unwrap().0) }
}

/// The sign for the tray, at the size the taskbar's own monitor needs.
pub fn tray_icon(mono: bool) -> HICON {
    let id = match (mono, crate::settings::light_taskbar()) {
        (false, _) => 2,
        (true, false) => 3,
        (true, true) => 4,
    };
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None).map_or_else(|_| GetDpiForSystem(), |bar| GetDpiForWindow(bar));
        let px = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        HICON(LoadImageW(Some(me()), PCWSTR(id as _), IMAGE_ICON, px, px, LR_DEFAULTCOLOR).unwrap().0)
    }
}

/// A window of a class of its own; the class is made at the first call.
pub fn make(class: PCWSTR, proc: Proc, title: &str, ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, r: R) -> HWND {
    unsafe {
        if GetClassInfoExW(Some(me()), class, &mut WNDCLASSEXW::default()).is_err() {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc),
                hInstance: me(),
                hIcon: icon(GetSystemMetrics(SM_CXICON)),
                hIconSm: icon(GetSystemMetrics(SM_CXSMICON)),
                lpszClassName: class,
                ..Default::default()
            });
        }
        CreateWindowExW(ex, class, &HSTRING::from(title), style, r.l, r.t, r.w(), r.h(), None, None, Some(me()), None).unwrap()
    }
}

/// Dark, round, with Windows' frosted glass behind all of it; false: this Windows has no such
/// glass, and the ground must be solid.
pub fn glass(h: HWND) -> bool {
    dwm(h, DWMWA_USE_IMMERSIVE_DARK_MODE, TRUE);
    dwm(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    let there = dwm(h, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
    if there {
        // under the whole window, not under its title alone
        unsafe { _ = DwmExtendFrameIntoClientArea(h, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }) };
    }
    there
}

/// Whether this Windows knows how.
pub fn dwm<T>(h: HWND, what: DWMWINDOWATTRIBUTE, v: T) -> bool {
    unsafe { DwmSetWindowAttribute(h, what, &v as *const _ as _, size_of::<T>() as u32).is_ok() }
}

/// To the front for sure: Windows gives the foreground to whoever was touched last, and after a
/// delay or a click in the tray that is not us.
pub fn front(h: HWND) {
    unsafe {
        if SetForegroundWindow(h).as_bool() && GetForegroundWindow() == h {
            return;
        }
        let (us, them) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
        _ = AttachThreadInput(us, them, true);
        _ = BringWindowToTop(h);
        _ = SetForegroundWindow(h);
        _ = AttachThreadInput(us, them, false);
    }
}

pub fn xy(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

pub fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe { _ = GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// The monitor under a point of the screen.
pub fn monitor_at(x: i32, y: i32) -> crate::capture::Monitor {
    let all = crate::capture::monitors();
    let i = all.iter().position(|m| m.all.has(x, y)).unwrap_or(0);
    all[i].clone()
}

/// The pages of the last picture go back to Windows.
pub fn trim() {
    unsafe {
        // Direct2D and the fonts leave the heaps half empty; without this 8 MB stay instead of 5
        let all = [1u32, 0]; // version, flags
        _ = HeapSetInformation(None, HeapOptimizeResources, Some(all.as_ptr() as _), size_of_val(&all));
        _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX)
    }
}
