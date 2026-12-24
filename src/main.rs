//! OY Shot: a key, the screen freezes, an area is chosen, drawn on, and copied or saved.
#![windows_subsystem = "windows"]
mod capture;
mod gfx;
mod icons;
mod lang;
mod notes;
mod ocr;
mod output;
mod overlay;
mod panel;
mod pin;
mod screen;
mod selftest;
mod settings;
mod share;
mod toast;
mod update;
mod win;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use gfx::{Gfx, R};
use lang::t;
use output::Pic;
use settings::Settings;
use update::State;

pub struct App {
    /// The hidden window that hears the keys, the tray and the other threads.
    pub main: HWND,
    g: RefCell<Option<Rc<Gfx>>>,
    pub set: RefCell<Settings>,
    pub file: PathBuf,
    /// Whether another program holds our keys.
    pub taken: Cell<[bool; 2]>,
    /// The last area, colour and size: the next picture starts from them.
    pub last: Cell<Option<R>>,
    pub ink: Cell<usize>,
    pub size: Cell<usize>,
    writing: RefCell<Option<JoinHandle<()>>>,
    /// For trials: an invented desktop in place of the screen.
    invented: bool,
}

impl App {
    /// The drawing: made in 5 ms when it is wanted, let go at rest.
    pub fn g(&self) -> Rc<Gfx> {
        self.g.borrow_mut().get_or_insert_with(|| Rc::new(Gfx::new().unwrap())).clone()
    }
}

thread_local!(static APP: OnceCell<&'static App> = const { OnceCell::new() });

pub fn app() -> &'static App {
    APP.with(|a| *a.get().unwrap())
}

const M_TRAY: u32 = WM_APP + 1;
const M_SAVED: u32 = WM_APP + 2;
const M_TEXT: u32 = WM_APP + 3;
/// From a second copy of the program: 0 the settings, 1 a picture, 2 leave.
const M_CALL: u32 = WM_APP + 4;
pub const M_UPDATE: u32 = WM_APP + 5;

const T_SHOOT: usize = 1;
pub const T_TRIM: usize = 2;
pub const T_LOOK: usize = 3;

fn main() {
    unsafe {
        OleInitialize(None).unwrap();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        if let Some(dir) = after("--selftest") {
            std::process::exit(selftest::run(dir.as_ref()));
        }
        if let [_, file, signature] = &args[..]
            && args[0] == "--verify"
        {
            std::process::exit(!update::verify(file, signature) as i32);
        }
        if args.iter().any(|a| a == "--unregister") {
            return unregister();
        }
        let shoot_now = args.iter().any(|a| a == "--capture");

        // one copy for each settings folder
        let home = settings::home();
        let name = format!("Local\\OYShot {}", home.display().to_string().replace('\\', "/"));
        let _one = CreateMutexW(None, false, &HSTRING::from(name)).unwrap();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(first) = FindWindowW(w!("OYShot.Main"), None) {
                _ = AllowSetForegroundWindow(ASFW_ANY);
                _ = PostMessageW(Some(first), M_CALL, WPARAM(shoot_now as usize), LPARAM(0));
            }
            return;
        }
        dark_menus();
        let file = home.join("settings.ini");
        let (set, first) = Settings::load(&file);
        lang::set(set.ukrainian);
        let main = win::make(w!("OYShot.Main"), proc, "OY Shot", WS_EX_TOOLWINDOW, WS_POPUP, R::default());
        let a = App {
            main,
            g: Default::default(),
            set: RefCell::new(set),
            file,
            taken: Default::default(),
            last: Default::default(),
            ink: Cell::new(0),
            size: Cell::new(1),
            writing: Default::default(),
            invented: args.iter().any(|a| a == "--invented"),
        };
        APP.with(|c| _ = c.set(Box::leak(Box::new(a))));
        if first {
            app().set.borrow().save(&app().file);
        }
        take_keys();
        tray(true);
        if shoot_now {
            shoot();
        } else if !args.iter().any(|a| a == "--tray") {
            panel::show(); // started by hand: here it is
        }
        SetTimer(Some(main), T_TRIM, 2000, None);
        SetTimer(Some(main), T_LOOK, update::FIRST_LOOK, None);
        if app().set.borrow().told == update::VERSION {
            panel::change(|s| s.told.clear());
            toast::updated();
        }

        // for trials on a desk where somebody works: leaves by itself
        if let Some(s) = after("--quit-after").and_then(|s| s.parse().ok()) {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(s));
                std::process::exit(0);
            });
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        tray(false);
        if let Some(w) = app().writing.take() {
            _ = w.join(); // the last file is written to its end
        }
        update::hand_over();
    }
}

/// For the uninstaller: the running copy leaves, and Windows starts nothing that is gone.
fn unregister() {
    unsafe {
        if let Ok(first) = FindWindowW(w!("OYShot.Main"), None) {
            let mut id = 0;
            GetWindowThreadProcessId(first, Some(&mut id));
            let running = OpenProcess(PROCESS_SYNCHRONIZE, false, id);
            _ = PostMessageW(Some(first), M_CALL, WPARAM(2), LPARAM(0));
            if let Ok(p) = running {
                WaitForSingleObject(p, 5000);
                _ = CloseHandle(p);
            }
        }
    }
    if settings::autostart() {
        settings::set_autostart(false);
    }
}

/// The tray's and the pins' menus follow Windows' dark theme. There is no declared call for it;
/// this one is what Explorer itself uses since Windows 10 1903.
fn dark_menus() {
    unsafe {
        if let Ok(theme) = LoadLibraryW(w!("uxtheme.dll"))
            && let Some(set_mode) = GetProcAddress(theme, PCSTR(135 as _))
        {
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(1); // as the system is
        }
    }
}

pub fn take_keys() {
    let a = app();
    release_keys();
    let keys = [a.set.borrow().area, a.set.borrow().full];
    let mut taken = [false; 2];
    for (i, k) in keys.iter().enumerate() {
        taken[i] = k.vk != 0 && unsafe { RegisterHotKey(Some(a.main), i as i32 + 1, HOT_KEY_MODIFIERS(k.mods) | MOD_NOREPEAT, k.vk as u32) }.is_err();
    }
    a.taken.set(taken);
}

pub fn release_keys() {
    unsafe {
        _ = UnregisterHotKey(Some(app().main), 1);
        _ = UnregisterHotKey(Some(app().main), 2);
    }
}

pub fn tray(on: bool) {
    unsafe {
        let mut n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: app().main, uID: 1, ..Default::default() };
        if !on {
            _ = Shell_NotifyIconW(NIM_DELETE, &n);
            return;
        }
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        n.uCallbackMessage = M_TRAY;
        n.hIcon = win::icon(GetSystemMetrics(SM_CXSMICON));
        let mut tip = format!("OY Shot: {}", settings::key_name(app().set.borrow().area));
        if let State::Available(v) = update::state() {
            tip += &format!("\n{} {v}", t("Вийшла версія", "New version:"));
        }
        for (to, c) in n.szTip.iter_mut().zip(tip.encode_utf16()) {
            *to = c;
        }
        if !Shell_NotifyIconW(NIM_MODIFY, &n).as_bool() {
            _ = Shell_NotifyIconW(NIM_DELETE, &n); // without it an icon sometimes does not appear
            _ = Shell_NotifyIconW(NIM_ADD, &n);
        }
        n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        _ = Shell_NotifyIconW(NIM_SETVERSION, &n);
        _ = DestroyIcon(n.hIcon);
    }
}

fn menu() {
    unsafe {
        let set = app().set.borrow().clone();
        let menu = CreatePopupMenu().unwrap();
        let add = |id: usize, name: &str, key: Option<settings::Hotkey>| {
            let name = match key {
                Some(k) if k.vk != 0 => format!("{name}\t{}", settings::key_name(k)),
                _ => name.into(),
            };
            _ = AppendMenuW(menu, if id == 0 { MF_SEPARATOR } else { MF_STRING }, id, &HSTRING::from(name));
        };
        add(1, t("Знімок області", "Area"), Some(set.area));
        add(2, t("Знімок через 3 секунди", "Area in 3 seconds"), None);
        add(3, t("Весь екран у файл", "Whole screen to a file"), Some(set.full));
        add(0, "", None);
        add(4, t("Відкрити папку", "Open the folder"), None);
        add(5, t("Налаштування", "Settings"), None);
        add(0, "", None);
        if let State::Available(v) = update::state() {
            add(7, &format!("{} {v}", t("Оновити й перезапустити:", "Update and restart:")), None);
        }
        add(6, t("Вихід", "Exit"), None);
        _ = SetMenuDefaultItem(menu, 1, 0);
        let (x, y) = win::pointer();
        win::front(app().main); // or the menu would not close by a click elsewhere
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, app().main, None);
        _ = DestroyMenu(menu);
        match id.0 {
            1 => shoot_in(250),
            2 => shoot_in(3000),
            3 => {
                std::thread::sleep(std::time::Duration::from_millis(250)); // the menu fades out
                whole();
            }
            4 => _ = ShellExecuteW(None, w!("open"), &HSTRING::from(set.folder.as_os_str()), None, None, SW_SHOWNORMAL),
            5 => panel::show(),
            6 => PostQuitMessage(0),
            7 => {
                panel::show(); // it tells how the update goes
                update::install();
            }
            _ => {}
        }
    }
}

pub fn shoot_in(ms: u32) {
    unsafe { SetTimer(Some(app().main), T_SHOOT, ms, None) };
}

fn frozen() -> Result<capture::Shot> {
    if app().invented { Ok(selftest::desk(&app().g())) } else { capture::take(app().set.borrow().cursor) }
}

/// The screen freezes to choose from.
fn shoot() {
    if screen::is_open() {
        return;
    }
    toast::hide();
    let done = frozen().and_then(screen::show);
    if let Err(e) = done {
        toast::fail(t("Не вдалося зняти екран", "Could not take the screen"), &e.message());
    }
}

/// The monitor under the pointer, straight to a file.
fn whole() {
    toast::hide();
    let set = app().set.borrow().clone();
    match frozen() {
        Ok(shot) => {
            let (x, y) = win::pointer();
            let (x, y) = (x - shot.x, y - shot.y);
            let r = shot.monitors.iter().find(|m| m.all.has(x, y)).unwrap_or(&shot.monitors[0]).all;
            let px = shot.px.px().chunks(shot.w as usize).skip(r.t as usize).take(r.h() as usize).flat_map(|row| &row[r.l as usize..r.r as usize]).copied().collect();
            save(Pic { px, w: r.w(), h: r.h() }, output::free_name(&set.folder, set.jpeg));
        }
        Err(e) => toast::fail(t("Не вдалося зняти екран", "Could not take the screen"), &e.message()),
    }
}

/// Work away from the window's thread; the answer comes back as a message.
fn aside<T>(msg: u32, work: impl FnOnce() -> T + Send + 'static) {
    let main = app().main.0 as usize;
    let done = std::thread::spawn(move || unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let answer = Box::into_raw(Box::new(work()));
        _ = PostMessageW(Some(HWND(main as _)), msg, WPARAM(0), LPARAM(answer as isize));
    });
    app().writing.replace(Some(done));
}

/// With the small picture of a written file, or the whole one that was not.
type Saved = (PathBuf, std::io::Result<()>, Pic);
type Read = Result<String>;

pub fn save(pic: Pic, to: PathBuf) {
    aside::<Saved>(M_SAVED, move || {
        let done = std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| pic.write(&to));
        // twice the place it has: sharp at any scale
        let left = if done.is_ok() { pic.thumb(168, 112) } else { pic };
        (to, done, left)
    });
}

pub fn read_text(pic: Pic) {
    aside::<Read>(M_TEXT, move || ocr::read(&pic));
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_HOTKEY if w.0 == 1 => shoot(),
            WM_HOTKEY if !screen::is_open() => whole(),
            M_TRAY => match l.0 as u32 & 0xFFFF {
                WM_LBUTTONUP => shoot_in(200), // the tray's own window folds up first
                WM_CONTEXTMENU => menu(),
                _ => {}
            },
            M_CALL => match w.0 {
                0 => panel::show(),
                1 => shoot(),
                _ => PostQuitMessage(0),
            },
            M_UPDATE => update::hear(*Box::from_raw(l.0 as *mut update::News)),
            WM_TIMER => {
                _ = KillTimer(Some(h), w.0);
                match w.0 {
                    T_SHOOT => shoot(),
                    T_LOOK => {
                        SetTimer(Some(h), T_LOOK, update::DAY, None);
                        if app().set.borrow().updates {
                            update::check(false);
                        }
                    }
                    _ => {
                        app().g.take();
                        win::trim();
                    }
                }
            }
            M_SAVED => {
                let (path, done, pic) = *Box::from_raw(l.0 as *mut Saved);
                match done {
                    Ok(()) if app().set.borrow().notice => toast::saved(path, pic),
                    Ok(()) => {}
                    Err(e) => match output::copy_picture(h, &pic) {
                        Ok(()) => toast::fail(t("Файл не записано, знімок у буфері", "Not saved, but copied"), &e.to_string()),
                        Err(_) => toast::fail(t("Файл не записано", "The file was not written"), &e.to_string()),
                    },
                }
            }
            M_TEXT => match *Box::from_raw(l.0 as *mut Read) {
                Ok(s) if s.trim().is_empty() => toast::fail(t("Текст не знайдено", "No text found"), t("Виділіть область із більшими літерами", "Choose an area with larger letters")),
                Ok(s) => match output::copy_text(h, &s) {
                    Ok(()) => toast::text(&s),
                    Err(e) => toast::fail(t("Не вдалося скопіювати", "Could not copy"), &e.message()),
                },
                Err(e) => toast::fail(t("Текст не прочитано", "The text was not read"), &e.message()),
            },
            // Explorer started anew: its tray is empty
            m if m == RegisterWindowMessageW(w!("TaskbarCreated")) => tray(true),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
