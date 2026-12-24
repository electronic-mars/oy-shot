//! What the program remembers: a small text file, and the two switches that live in Windows' own registry.
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

use crate::lang;

/// Modifiers as RegisterHotKey takes them, and a virtual key; no key: switched off.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u16,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub folder: PathBuf,
    pub jpeg: bool,
    /// The mouse pointer in the picture.
    pub cursor: bool,
    pub notice: bool,
    /// Once a day a look whether a newer version is out.
    pub updates: bool,
    /// The newer version already told of.
    pub told: String,
    /// Its code in `lang::ALL`.
    pub language: String,
    /// The magnifier with the colour beside the pointer.
    pub loupe: bool,
    /// The window under the pointer lights up, and a click takes it.
    pub windows: bool,
    /// The sign in the tray is white or black, as the taskbar needs.
    pub mono: bool,
    pub area: Hotkey,
    pub full: Hotkey,
}

pub const PRINT: u16 = VK_SNAPSHOT.0;

impl Settings {
    fn usual() -> Settings {
        // whoever comes from Lightshot keeps the folder, and Lightshot keeps its keys while it runs
        let shift = if lightshot_runs() { MOD_SHIFT.0 } else { 0 };
        Settings {
            folder: read_text(HKEY_CURRENT_USER, w!("Software\\SkillBrains\\Lightshot"), w!("LastSavedDir"))
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| known(&FOLDERID_Pictures)),
            jpeg: false,
            cursor: false,
            notice: true,
            updates: true,
            told: String::new(),
            language: lang::usual().into(),
            loupe: true,
            windows: true,
            mono: false,
            area: Hotkey { mods: shift, vk: PRINT },
            full: Hotkey { mods: MOD_CONTROL.0 | shift, vk: PRINT },
        }
    }

    /// The settings and whether this is the first start.
    pub fn load(file: &Path) -> (Settings, bool) {
        let mut s = Settings::usual();
        let Ok(text) = std::fs::read_to_string(file) else { return (s, true) };
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let on = v == "1";
            let key = || v.split_once('+').and_then(|(m, k)| Some(Hotkey { mods: m.parse().ok()?, vk: k.parse().ok()? }));
            match k {
                "folder" => s.folder = v.into(),
                "jpeg" => s.jpeg = on,
                "cursor" => s.cursor = on,
                "notice" => s.notice = on,
                "updates" => s.updates = on,
                "told" => s.told = v.into(),
                "language" => s.language = v.into(),
                "ukrainian" => s.language = if on { "uk" } else { "en" }.into(), // written by 0.1
                "loupe" => s.loupe = on,
                "windows" => s.windows = on,
                "mono" => s.mono = on,
                "area" => s.area = key().unwrap_or(s.area),
                "full" => s.full = key().unwrap_or(s.full),
                _ => {}
            }
        }
        (s, false)
    }

    pub fn save(&self, file: &Path) {
        let key = |k: Hotkey| format!("{}+{}", k.mods, k.vk);
        let on = |b: bool| b as u8;
        // all of it: what is usual depends on Lightshot, and must not change behind one's back
        let text = format!(
            "folder={}\njpeg={}\ncursor={}\nnotice={}\nupdates={}\ntold={}\nlanguage={}\nloupe={}\nwindows={}\nmono={}\narea={}\nfull={}\n",
            self.folder.display(),
            on(self.jpeg),
            on(self.cursor),
            on(self.notice),
            on(self.updates),
            self.told,
            self.language,
            on(self.loupe),
            on(self.windows),
            on(self.mono),
            key(self.area),
            key(self.full)
        );
        _ = std::fs::create_dir_all(file.parent().unwrap());
        _ = std::fs::write(file, text);
    }
}

/// "Ctrl+Shift+PrtScn"
pub fn key_name(k: Hotkey) -> String {
    if k.vk == 0 {
        return lang::t("немає", "none").into();
    }
    let mut s = String::new();
    for (m, name) in [(MOD_WIN, "Win+"), (MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+")] {
        if k.mods & m.0 != 0 {
            s += name;
        }
    }
    s + &match VIRTUAL_KEY(k.vk) {
        VK_SNAPSHOT => "PrtScn".into(),
        VK_PAUSE => "Pause".into(),
        VK_INSERT => "Insert".into(),
        VK_DELETE => "Delete".into(),
        VK_HOME => "Home".into(),
        VK_END => "End".into(),
        VK_PRIOR => "PgUp".into(),
        VK_NEXT => "PgDn".into(),
        VK_SPACE => "Space".into(),
        v if (VK_F1.0..=VK_F24.0).contains(&v.0) => format!("F{}", v.0 - VK_F1.0 + 1),
        v if (b'0' as u16..=b'Z' as u16).contains(&v.0) => (v.0 as u8 as char).to_string(),
        v => unsafe {
            let mut name = [0u16; 32];
            let n = GetKeyNameTextW((MapVirtualKeyW(v.0 as u32, MAPVK_VK_TO_VSC) << 16) as i32, &mut name);
            String::from_utf16_lossy(&name[..n as usize])
        },
    }
}

fn known(id: &GUID) -> PathBuf {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).unwrap();
        let s = p.to_string().unwrap();
        CoTaskMemFree(Some(p.0 as _));
        s.into()
    }
}

/// Where the settings are; trials name a folder of their own.
pub fn home() -> PathBuf {
    std::env::var_os("OYSHOT_HOME").map_or_else(|| known(&FOLDERID_RoamingAppData).join("OYShot"), PathBuf::from)
}

fn read_text(root: HKEY, sub: PCWSTR, name: PCWSTR) -> Option<String> {
    unsafe {
        let (mut buf, mut n) = ([0u16; 1024], 2048u32);
        RegGetValueW(root, sub, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').to_string())
    }
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

fn run_command() -> String {
    format!("\"{}\" --tray", std::env::current_exe().unwrap().display())
}

/// On only if Windows would start this very file: a name left by an old copy does not count.
pub fn autostart() -> bool {
    read_text(HKEY_CURRENT_USER, RUN, w!("OYShot")).is_some_and(|c| c.eq_ignore_ascii_case(&run_command()))
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let s = HSTRING::from(run_command());
            _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("OYShot"), REG_SZ.0, Some(s.as_ptr() as _), (s.len() as u32 + 1) * 2);
        } else {
            _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("OYShot"));
        }
    }
}

/// Whether the taskbar is light.
pub fn light_taskbar() -> bool {
    unsafe {
        let (mut v, mut n) = (0u32, 4u32);
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        RegGetValueW(HKEY_CURRENT_USER, key, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).is_ok() && v != 0
    }
}

const KEYBOARD: PCWSTR = w!("Control Panel\\Keyboard");
const SNIP: PCWSTR = w!("PrintScreenKeyForSnippingEnabled");

/// Whether Windows itself opens the Snipping Tool by PrtScn.
pub fn snipping() -> bool {
    unsafe {
        let (mut v, mut n) = (0u32, 4u32);
        // Windows 11 does so when nothing is written
        RegGetValueW(HKEY_CURRENT_USER, KEYBOARD, SNIP, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).is_err() || v != 0
    }
}

pub fn set_snipping(on: bool) {
    unsafe { _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEYBOARD, SNIP, REG_DWORD.0, Some(&(on as u32) as *const _ as _), 4) };
}

pub fn lightshot_runs() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut p).is_ok();
        let mut found = false;
        while more && !found {
            let name = String::from_utf16_lossy(&p.szExeFile);
            found = name.trim_end_matches('\0').eq_ignore_ascii_case("lightshot.exe");
            more = Process32NextW(snap, &mut p).is_ok();
        }
        _ = CloseHandle(snap);
        found
    }
}
