//! Ukrainian or English.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};

static UK: AtomicBool = AtomicBool::new(true);

pub fn t(uk: &'static str, en: &'static str) -> &'static str {
    if UK.load(Relaxed) { uk } else { en }
}

pub fn set(uk: bool) {
    UK.store(uk, Relaxed);
}

/// Whoever types Ukrainian reads it, even in an English Windows.
pub fn ukrainian_here() -> bool {
    let mut keys = [HKL::default(); 32];
    unsafe {
        let n = GetKeyboardLayoutList(Some(&mut keys)) as usize;
        GetUserDefaultUILanguage() & 0x3FF == 0x22 || keys[..n].iter().any(|k| k.0 as usize & 0x3FF == 0x22)
    }
}
