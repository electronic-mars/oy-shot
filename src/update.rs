//! A newer version from the release page, checked against a key inside the program.
//!
//! The program downloads an executable and runs it. That is only defensible if the file can be
//! proved to be ours. A checksum beside it proves nothing: whoever serves a false installer serves
//! a false checksum with it. So the release carries a signature made by a key that only the build
//! server has, and the program carries the public half. The checking is done by Windows (CNG).
//!
//! Once a day the program looks and only tells; installing is always a person's click.
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows::Data::Json::JsonObject;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::{app, panel, screen, toast};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The public half of the release key, x and y; the private half lives only in the repository
/// secret UPDATE_SIGNING_KEY. Whoever changes this line changes who may publish an update
/// (tools/make_update_key.py).
const PUBLIC_KEY: &str = match option_env!("OYSHOT_TRIAL_KEY") {
    Some(key) => key,
    None => "84381a67db5a3eea98c45cc2042a9e0f0d7c54642008d39bec85794523923078e9961dc1f504d90841609eac70fd280247e45104b0d19bec8b548f712361b96d",
};

/// Always the newest release. A trial (tools/update_trial.py) is built with a page of its own on
/// this computer; a build without that variable knows only GitHub.
const FEED: &str = match TRIAL {
    Some(page) => page,
    None => "https://github.com/electronic-mars/oy-shot/releases/latest/download/latest.json",
};
const TRIAL: Option<&str> = option_env!("OYSHOT_TRIAL_FEED");

/// GitHub answers a download with a redirect to its file store; nothing comes from anywhere else.
const HOSTS: [&str; 3] = ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];

/// The installer is about 2 MB; whoever promises more than this is not describing ours.
const MOST: usize = 64 << 20;

/// After the start has settled, then every day.
pub const FIRST_LOOK: u32 = if TRIAL.is_some() { 2000 } else { 60 * 1000 };
pub const DAY: u32 = 24 * 60 * 60 * 1000;

type Res<T> = std::result::Result<T, Why>;

#[derive(Clone, PartialEq, Debug)]
pub enum Why {
    Network,
    Http(u32),
    /// The page does not describe an update.
    Release,
    Signature,
    /// Pinned pictures would be lost.
    Busy,
    Other(String),
}

impl From<Error> for Why {
    fn from(e: Error) -> Why {
        match e.code().0 as u32 {
            0x80072EE0..=0x80072FFF => Why::Network, // WinHTTP's own errors
            _ => Why::Other(e.message()),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(String),
    Loading(u32),
    Installing,
    Failed(Why),
}

#[derive(Clone)]
pub struct Offer {
    version: String,
    url: String,
    signature: Vec<u8>,
}

/// From the working thread to the window's.
pub enum News {
    /// What a look found, and whether a person asked for it.
    Looked(Res<Option<Offer>>, bool),
    Loaded(u32),
    Ready(Res<PathBuf>),
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static OFFER: RefCell<Option<Offer>> = RefCell::default();
    static INSTALLER: RefCell<Option<PathBuf>> = RefCell::default();
}

pub fn state() -> State {
    STATE.with_borrow(State::clone)
}

fn turn(to: State) {
    STATE.set(to);
    panel::refresh();
}

fn working() -> bool {
    matches!(state(), State::Checking | State::Loading(_) | State::Installing)
}

/// A look nobody asked for fails quietly; the next one is tomorrow.
pub fn check(asked: bool) {
    if working() {
        return;
    }
    _ = std::fs::remove_dir_all(folder()); // the installer of the last update
    if asked {
        turn(State::Checking);
    }
    aside(move |_| {
        let newer = latest().map(|o| Some(o).filter(|o| numbers(&o.version) > numbers(VERSION)));
        News::Looked(newer, asked)
    });
}

pub fn install() {
    let Some(offer) = OFFER.with_borrow(Option::clone).filter(|_| !working()) else { return };
    if busy() {
        return turn(State::Failed(Why::Busy));
    }
    turn(State::Loading(0));
    let to = folder().join("OYShot-setup.exe");
    aside(move |tell| News::Ready(fetch(&offer, &to, tell).map(|_| to)));
}

/// The key in the settings: installs what was found, or looks.
pub fn press() {
    match state() {
        State::Available(_) | State::Failed(Why::Busy) => install(),
        _ => check(true),
    }
}

fn folder() -> PathBuf {
    app().file.with_file_name("update")
}

/// What leaving now would cut short.
fn busy() -> bool {
    screen::is_open() || unsafe { FindWindowW(w!("OYShot.Pin"), None) }.is_ok()
}

fn aside(work: impl FnOnce(&dyn Fn(News)) -> News + Send + 'static) {
    let main = app().main.0 as usize;
    std::thread::spawn(move || unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let tell = |n: News| _ = PostMessageW(Some(HWND(main as _)), crate::M_UPDATE, WPARAM(0), LPARAM(Box::into_raw(Box::new(n)) as isize));
        tell(work(&tell));
    });
}

/// On the window's thread.
pub fn hear(news: News) {
    match news {
        News::Looked(Ok(Some(offer)), asked) => {
            let version = offer.version.clone();
            OFFER.set(Some(offer));
            turn(State::Available(version.clone()));
            crate::tray(true);
            // each version is told of once
            if app().set.borrow().told != version && !screen::is_open() {
                panel::change(|s| s.told = version.clone());
                if !asked {
                    toast::update(&version);
                }
            }
        }
        News::Looked(Ok(None), true) => turn(State::Current),
        News::Looked(Err(why), true) => turn(State::Failed(why)),
        News::Looked(..) => {}
        News::Loaded(percent) => turn(State::Loading(percent)),
        News::Ready(Ok(_)) if busy() => turn(State::Failed(Why::Busy)),
        News::Ready(Ok(installer)) => {
            turn(State::Installing);
            INSTALLER.set(Some(installer));
            unsafe { PostQuitMessage(0) };
        }
        News::Ready(Err(why)) => turn(State::Failed(why)),
    }
    unsafe { SetTimer(Some(app().main), crate::T_TRIM, 1500, None) };
}

/// The last thing before leaving, once everything is written: the installer replaces the program.
/// /RELAUNCH=1 is ours: it starts the program again only when it was started this way.
pub fn hand_over() {
    if let Some(installer) = INSTALLER.take() {
        _ = std::process::Command::new(installer)
            .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL", "/RELAUNCH=1"])
            .spawn();
    }
}

/// "v1.2.10" as [1, 2, 10].
fn numbers(version: &str) -> Vec<u32> {
    version.trim_start_matches('v').split('.').map_while(|n| n.parse().ok()).collect()
}

fn latest() -> Res<Offer> {
    let page = get(FEED, 256 << 10, &|_| {})?;
    offer(&String::from_utf8_lossy(&page)).ok_or(Why::Release)
}

fn offer(page: &str) -> Option<Offer> {
    let page = JsonObject::Parse(&HSTRING::from(page)).ok()?;
    let ours = page.GetNamedObject(h!("platforms")).ok()?.GetNamedObject(h!("windows-x86_64")).ok()?;
    let url = ours.GetNamedString(h!("url")).ok()?.to_string_lossy();
    place(&url)?;
    Some(Offer {
        version: page.GetNamedString(h!("version")).ok()?.to_string_lossy(),
        url,
        signature: bytes(&ours.GetNamedString(h!("signature")).ok()?.to_string_lossy())?,
    })
}

/// The installer is written only once it is proved ours.
fn fetch(offer: &Offer, to: &Path, tell: &dyn Fn(News)) -> Res<()> {
    let last = Cell::new(0);
    let file = get(&offer.url, MOST, &|percent| {
        if last.replace(percent) != percent {
            tell(News::Loaded(percent));
        }
    })?;
    if !signed(&file, &offer.signature) {
        return Err(Why::Signature);
    }
    let wrote = std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| std::fs::write(to, file));
    wrote.map_err(|e| Why::Other(e.to_string()))
}

/// The name of the computer, the port, the path, and whether the way is encrypted.
fn place(url: &str) -> Option<(&str, u16, &str, bool)> {
    let part = |rest: &'_ str| rest.find('/');
    if TRIAL.is_some()
        && let Some(rest) = url.strip_prefix("http://127.0.0.1:")
    {
        let at = part(rest)?;
        return Some(("127.0.0.1", rest[..at].parse().ok()?, &rest[at..], false));
    }
    let rest = url.strip_prefix("https://")?;
    let at = part(rest)?;
    HOSTS.contains(&&rest[..at]).then_some((&rest[..at], 443, &rest[at..], true))
}

struct Web(*mut c_void);
impl Web {
    fn of(h: *mut c_void) -> Result<Web> {
        if h.is_null() { Err(Error::from_thread()) } else { Ok(Web(h)) }
    }
}
impl Drop for Web {
    fn drop(&mut self) {
        unsafe { _ = WinHttpCloseHandle(self.0) };
    }
}

/// Redirects are followed by hand: every step gets the same test as the first address.
fn get(url: &str, most: usize, progress: &dyn Fn(u32)) -> Res<Vec<u8>> {
    let mut url = url.to_string();
    for _ in 0..5 {
        let (host, port, path, secure) = place(&url).ok_or(Why::Release)?;
        unsafe {
            let web = Web::of(WinHttpOpen(w!("OY Shot"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(web.0, 30_000, 30_000, 30_000, 30_000)?;
            let to = Web::of(WinHttpConnect(web.0, &HSTRING::from(host), port, 0))?;
            let how = if secure { WINHTTP_FLAG_SECURE } else { Default::default() };
            let ask = Web::of(WinHttpOpenRequest(to.0, w!("GET"), &HSTRING::from(path), None, None, null(), how))?;
            WinHttpSetOption(Some(ask.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes()))?;
            WinHttpSendRequest(ask.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(ask.0, null_mut())?;
            let number = |what: u32| {
                let (mut v, mut n) = (0u32, 4u32);
                WinHttpQueryHeaders(ask.0, what | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut v as *mut _ as _), &mut n, null_mut()).map(|_| v)
            };
            match number(WINHTTP_QUERY_STATUS_CODE)? {
                200 => {}
                301 | 302 | 303 | 307 | 308 => {
                    let mut to = [0u16; 4096];
                    let mut n = size_of_val(&to) as u32;
                    WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_LOCATION, None, Some(to.as_mut_ptr() as _), &mut n, null_mut())?;
                    url = String::from_utf16_lossy(&to[..n as usize / 2]);
                    continue;
                }
                code => return Err(Why::Http(code)),
            }
            let all = number(WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as usize;
            let mut got = vec![];
            let mut part = vec![0u8; 64 << 10];
            loop {
                let mut n = 0;
                WinHttpReadData(ask.0, part.as_mut_ptr() as _, part.len() as u32, &mut n)?;
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&part[..n as usize]);
                if got.len().max(all) > most {
                    return Err(Why::Release);
                }
                if all > 0 {
                    progress((got.len() * 100 / all) as u32); // without a length there is no honest number
                }
            }
            return Ok(got);
        }
    }
    Err(Why::Release)
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u32>> = hex.chars().map(|c| c.to_digit(16)).collect();
    Some(digits?.chunks(2).map(|d| d.iter().fold(0, |b, d| b << 4 | *d as u8)).collect())
}

/// Did the private half of our key (P-256) sign this? Windows answers, not we.
fn signed(file: &[u8], signature: &[u8]) -> bool {
    unsafe {
        let mut hash = [0u8; 32];
        let mut blob = [BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes(), 32u32.to_le_bytes()].concat();
        blob.extend(bytes(PUBLIC_KEY).unwrap());
        let mut key = BCRYPT_KEY_HANDLE::default();
        let ok = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, file, &mut hash).is_ok()
            && BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0).is_ok()
            && BCryptVerifySignature(key, None, &hash, signature, Default::default()) == STATUS_SUCCESS;
        if !key.is_invalid() {
            _ = BCryptDestroyKey(key);
        }
        ok
    }
}

/// `OYShot --verify <file> <signature>`: the build asks the program itself whether it would take
/// what is about to be published.
pub fn verify(file: &str, signature: &str) -> bool {
    std::fs::read(file).is_ok_and(|f| bytes(signature).is_some_and(|s| signed(&f, &s)))
}

pub fn selftest() -> Vec<(&'static str, bool)> {
    let page = |url: &str| format!(r#"{{"version": "9.8.7", "platforms": {{"windows-x86_64": {{"url": "{url}", "signature": "00ff10"}}}}}}"#);
    let good = offer(&page("https://github.com/a/b.exe"));
    vec![
        ("versions compare as numbers", numbers("v0.10.0") > numbers("0.9.12") && numbers("1.0.0") > numbers("0.99.99") && numbers("0.1.0") == numbers("v0.1.0")),
        ("a release page is read", good.is_some_and(|o| o.version == "9.8.7" && o.signature == [0, 255, 16])),
        ("an offer from elsewhere is refused", ["https://example.com/a.exe", "http://github.com/a.exe", "https://github.com.example.com/a.exe", "https://github.com@example.com/a.exe", "file:///a.exe"].iter().all(|u| offer(&page(u)).is_none())),
        ("a page of nonsense is refused", ["", "[]", "{}", r#"{"version": 1}"#].iter().all(|p| offer(p).is_none())),
        ("an unsigned file is refused", !signed(b"file", &[7; 64]) && !signed(b"file", &[]) && !signed(b"", &[0; 64])),
    ]
}
