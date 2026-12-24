//! The languages of the interface.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};

/// Their codes in the settings and their own names, in the order of the words `t` takes.
pub const ALL: [(&str, &str); 2] = [("uk", "Українська"), ("en", "English")];

static NOW: AtomicUsize = AtomicUsize::new(0);

pub fn t(uk: &'static str, en: &'static str) -> &'static str {
    [uk, en][NOW.load(Relaxed)]
}

pub fn set(code: &str) {
    NOW.store(ALL.iter().position(|l| l.0 == code).unwrap_or(1), Relaxed);
}

/// Whoever types Ukrainian reads it, even in an English Windows.
pub fn usual() -> &'static str {
    let mut keys = [HKL::default(); 32];
    unsafe {
        let n = GetKeyboardLayoutList(Some(&mut keys)) as usize;
        if GetUserDefaultUILanguage() & 0x3FF == 0x22 || keys[..n].iter().any(|k| k.0 as usize & 0x3FF == 0x22) { "uk" } else { "en" }
    }
}
