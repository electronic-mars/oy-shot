//! The settings: one window, painted by the same hand as the overlay. Every change works at once.
use std::cell::RefCell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::gfx::{Canvas, Gfx, R, ink, rf, size_of as extent};
use crate::lang::{self, t};
use crate::menu::{self, Line};
use crate::overlay::{self, Act, Id};
use crate::settings::{self, Hotkey, PRINT, Settings, key_name};
use crate::update::{self, State, VERSION, Why};
use crate::{app, win};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Keys,
    Shot,
    Files,
    General,
    About,
}

/// Everything that can be pressed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Page(Page),
    Shoot,
    Area,
    Full,
    Snip,
    Loupe,
    Windows,
    Cursor,
    Folder,
    Look,
    Png,
    Jpeg,
    Notice,
    Auto,
    Language,
    Colour,
    Mono,
    Update,
    Updates,
    Site,
    Quit,
    Close,
}

/// Everything the window shows.
pub struct View {
    pub page: Page,
    pub set: Settings,
    /// Which of the two keys another program holds.
    pub taken: [bool; 2],
    pub auto: bool,
    pub snip: bool,
    pub lightshot: bool,
    pub update: State,
    /// Windows puts frosted glass behind the window; without it the ground is solid.
    pub glass: bool,
    pub over: Option<Item>,
    pub focus: Option<Item>,
    /// The key being chosen.
    pub catching: Option<Item>,
}

enum Control {
    Switch(Item, bool),
    Key(Item, String),
    /// The key to be noticed.
    Main(Item, String),
    /// One of several, side by side.
    Choice(Vec<(Item, &'static str, bool)>),
    /// Opens a list.
    List(Item, &'static str),
}

struct Row {
    sign: &'static str,
    title: String,
    note: String,
    /// The note tells that something is wrong.
    warn: bool,
    controls: Vec<Control>,
    /// How far it has come, percent.
    bar: Option<u32>,
}

/// What a card is made of.
enum Block {
    Row(Row),
    /// A little desktop: what the magnifier and the light of a window look like.
    Sample,
    /// The keys that work over a picture.
    Hints,
    Logo,
}

const W: f32 = 660.0;
const SIDE: f32 = 178.0;
const EDGE: f32 = 18.0;
/// The strip the window is dragged by.
const CAP: f32 = 34.0;
/// Where the cards begin.
const TOP: f32 = 80.0;
const PAD: f32 = 14.0;
const SITE: &str = "https://github.com/electronic-mars/oy-shot";

const PAGES: [Page; 5] = [Page::Keys, Page::Shot, Page::Files, Page::General, Page::About];

/// A page's sign, name and what it is about.
fn about_page(p: Page) -> (&'static str, &'static str, &'static str) {
    match p {
        Page::Keys => ("keyboard", t("Клавіші", "Keys"), t("Чим робити знімки й що натискати над ними", "What takes a picture and what works over it")),
        Page::Shot => ("area", t("Знімок", "Picture"), t("Що допомагає вибирати область", "What helps to choose an area")),
        Page::Files => ("image", t("Файли", "Files"), t("Куди та як зберігати знімки", "Where and how pictures are saved")),
        Page::General => ("sliders", t("Загальні", "General"), t("Запуск, мова та значок у треї", "Start, language and the tray icon")),
        Page::About => ("info", t("Про програму", "About"), t("Версія, оновлення та сторінка програми", "Version, updates and the page of the program")),
    }
}

fn cards(v: &View) -> Vec<Vec<Block>> {
    let row = |sign, title: &str, note: &str, controls| Row { sign, title: title.into(), note: note.into(), warn: false, controls, bar: None };
    match v.page {
        Page::Keys => {
            let same = v.set.area == v.set.full && v.set.full.vk != 0;
            let key = |sign, title: &str, note: &str, item, k: Hotkey, taken: bool, same: bool| {
                let wrong = if same {
                    Some(t("Та сама клавіша, що й вище", "The same key as above"))
                } else if taken {
                    Some(t("Клавіша зайнята, виберіть іншу", "The key is taken, choose another"))
                } else if k.vk == PRINT && k.mods == 0 && v.lightshot {
                    Some(t("Lightshot теж відповідає на PrtScn: закрийте його", "Lightshot answers PrtScn too: close it"))
                } else {
                    None
                };
                if v.catching == Some(item) {
                    let how = t("Esc залишає як було, Backspace прибирає клавішу", "Esc leaves it as it was, Backspace takes the key away");
                    return row(sign, title, how, vec![Control::Key(item, t("Натисніть клавіші…", "Press the keys…").into())]);
                }
                let name = key_name(k).replacen('+', " + ", k.mods.count_ones() as usize);
                Row { warn: wrong.is_some(), ..row(sign, title, wrong.unwrap_or(note), vec![Control::Key(item, name)]) }
            };
            vec![
                vec![
                    Block::Row(key("area", t("Знімок області", "Area"), t("Екран завмирає, і ви обводите потрібне", "The screen stands still and you draw around what you need"), Item::Area, v.set.area, v.taken[0], false)),
                    Block::Row(key("monitor", t("Весь екран у файл", "Whole screen to a file"), t("Одразу зберігає, нічого не питаючи", "Saved at once, without questions"), Item::Full, v.set.full, v.taken[1], same)),
                    Block::Row(row("scissors", t("PrtScn відкриває «Ножиці»", "PrtScn opens the Snipping Tool"), t("Налаштування Windows; вимкніть, щоб PrtScn працював тут", "A setting of Windows; turn it off for PrtScn to work here"), vec![Control::Switch(Item::Snip, v.snip)])),
                ],
                vec![Block::Hints],
            ]
        }
        Page::Shot => vec![
            vec![Block::Sample],
            vec![
                Block::Row(row("pipette", t("Піпетка з лупою", "Colour magnifier"), t("Збільшує місце під курсором і показує його колір, C копіює", "Enlarges the spot under the pointer, C copies its colour"), vec![Control::Switch(Item::Loupe, v.set.loupe)])),
                Block::Row(row("window", t("Виділяти вікна автоматично", "Highlight windows"), t("Вікно під курсором підсвічується, клацання бере його", "The window under the pointer lights up, a click takes it"), vec![Control::Switch(Item::Windows, v.set.windows)])),
                Block::Row(row("pointer", t("Курсор на знімку", "Pointer in the picture"), t("Вказівник миші залишиться на готовому знімку", "The mouse pointer stays in the finished picture"), vec![Control::Switch(Item::Cursor, v.set.cursor)])),
            ],
        ],
        Page::Files => vec![vec![
            Block::Row(row("folder", t("Папка", "Folder"), &v.set.folder.display().to_string(), vec![Control::Key(Item::Look, t("Відкрити", "Open").into()), Control::Key(Item::Folder, t("Змінити…", "Change…").into())])),
            Block::Row(row("image", t("Формат", "Format"), if v.set.jpeg { t("JPEG менший, але дрібний текст трохи розмитий", "JPEG is smaller, small letters lose their edges") } else { t("PNG зберігає кожну точку такою, як на екрані", "PNG keeps every pixel as it was on the screen") }, vec![Control::Choice(vec![(Item::Png, "PNG", !v.set.jpeg), (Item::Jpeg, "JPEG", v.set.jpeg)])])),
            Block::Row(row("bell", t("Сповіщення", "Notice"), t("Картка з мініатюрою, коли файл збережено", "A card with a small picture when a file is saved"), vec![Control::Switch(Item::Notice, v.set.notice)])),
        ]],
        Page::General => vec![vec![
            Block::Row(row("power", t("Запускати з Windows", "Start with Windows"), t("Програма чекатиме в треї", "The program will wait in the tray"), vec![Control::Switch(Item::Auto, v.auto)])),
            Block::Row(row("languages", t("Мова", "Language"), "", vec![Control::List(Item::Language, lang::ALL.iter().find(|l| l.0 == v.set.language).unwrap_or(&lang::ALL[1]).1)])),
            Block::Row(row("contrast", t("Значок у треї", "Tray icon"), t("Чорно-білий сам стає світлим або темним, як панель задач", "Black and white turns light or dark as the taskbar needs"), vec![Control::Choice(vec![(Item::Colour, t("Кольоровий", "Coloured"), !v.set.mono), (Item::Mono, t("Чорно-білий", "Black and white"), v.set.mono)])])),
        ]],
        Page::About => vec![
            vec![Block::Logo, Block::Row(version(&v.update))],
            vec![
                Block::Row(row("refresh", t("Шукати оновлення щодня", "Look for updates every day"), t("Без дозволу нічого не встановлюється", "Nothing is installed without asking"), vec![Control::Switch(Item::Updates, v.set.updates)])),
                Block::Row(row("link", t("Сторінка на GitHub", "Page on GitHub"), t("Код програми, зміни та питання", "The code, the changes and questions"), vec![Control::Key(Item::Site, t("Відкрити", "Open").into())])),
                Block::Row(row("power", t("Завершити роботу", "Quit"), t("Клавіші перестануть робити знімки", "The keys will take no more pictures"), vec![Control::Key(Item::Quit, t("Вийти", "Quit").into())])),
            ],
        ],
    }
}

/// How it stands with updates, and the one thing to press.
fn version(now: &State) -> Row {
    let row = |title: &str, note: &str, controls| Row { sign: "update", title: title.into(), note: note.into(), warn: false, controls, bar: None };
    let key = |name: &str| vec![Control::Key(Item::Update, name.into())];
    let look = t("Перевірити", "Check");
    match now {
        State::Idle => row(t("Оновлення", "Updates"), t("Ще не перевірялися після запуску", "Not looked for since the start"), key(look)),
        State::Checking => row(t("Шукаю нову версію…", "Looking for a new version…"), "", vec![]),
        State::Current => row(t("Найновіша версія", "The newest version"), t("Оновлювати нічого не потрібно", "There is nothing to update"), key(look)),
        State::Available(v) => row(&format!("{} {v}", t("Вийшла версія", "New version")), t("Програма завантажить її та запуститься знову", "The program will download it and start again"), vec![Control::Main(Item::Update, t("Оновити", "Update").into())]),
        State::Loading(percent) => Row { bar: Some(*percent), ..row(t("Завантажую оновлення…", "Downloading the update…"), &format!("{percent} %"), vec![]) },
        State::Installing => Row { bar: Some(100), ..row(t("Встановлюю…", "Installing…"), t("Програма запуститься знову сама", "The program will start again by itself"), vec![]) },
        State::Failed(why) => {
            let note = match why {
                Why::Network => t("Немає з’єднання з GitHub", "No connection to GitHub").into(),
                Why::Http(code) => format!("{} {code}", t("GitHub відповів", "GitHub answered")),
                Why::Release => t("Сторінка випуску не описує оновлення", "The release page does not describe an update").into(),
                Why::Signature => t("Файл не підписаний OY Shot, його відкинуто", "Not signed by OY Shot, so thrown away").into(),
                Why::Busy => t("Спершу закрийте закріплені знімки", "Close the pinned pictures first").into(),
                Why::Other(e) => e.trim().into(),
            };
            Row { warn: true, ..row(t("Оновлення не вдалося", "The update failed"), &note, key(t("Спробувати ще", "Try again"))) }
        }
    }
}

/// Lays the window out and, when there is a canvas, paints it: what is seen is what is pressed.
struct Hand<'a> {
    g: &'a Gfx,
    v: &'a View,
    s: f32,
    c: Option<&'a Canvas>,
    items: Vec<(Item, R)>,
    /// The rows a click takes as a whole.
    whole: Vec<(Item, R)>,
}

impl Hand<'_> {
    fn r(&self, l: f32, t: f32, w: f32, h: f32) -> R {
        let k = |v: f32| (v * self.s).round() as i32;
        R::new(k(l), k(t), k(l + w), k(t + h))
    }
    fn wide(&self, text: &str, px: f32) -> f32 {
        self.g.measure(text, px * self.s, false).0 / self.s
    }
    /// A line of text with its middle at a height.
    fn text(&self, t: &str, x: f32, mid: f32, px: f32, bold: bool, argb: u32) {
        if let Some(c) = self.c {
            let high = self.g.measure(t, px * self.s, bold).1;
            c.text(self.g, t, (x * self.s).round(), (mid * self.s - high / 2.0).round(), px * self.s, bold, argb);
        }
    }
    fn icon(&self, sign: &'static str, x: f32, mid: f32, px: f32, argb: u32) {
        if let Some(c) = self.c {
            c.icon(self.g, sign, x * self.s, mid * self.s, px * self.s, argb);
        }
    }
    fn fill(&self, r: &R, radius: f32, argb: u32) {
        if let Some(c) = self.c {
            c.fill(r.f(), radius * self.s, argb);
        }
    }
    fn put(&mut self, item: Item, r: R) {
        self.items.push((item, r));
        if let Some(c) = self.c.filter(|_| self.v.focus == Some(item)) {
            c.edge(r.grow((2.0 * self.s) as i32).f(), 7.0 * self.s, 1.5 * self.s, ink::TX);
        }
    }

    fn control_width(&self, c: &Control) -> f32 {
        match c {
            Control::Switch(..) => 38.0,
            Control::Key(_, text) | Control::Main(_, text) => (self.wide(text, 13.0) + 24.0).max(72.0),
            Control::Choice(all) => all.iter().map(|a| self.wide(a.1, 13.0) + 24.0).sum::<f32>() + 4.0,
            Control::List(_, text) => (self.wide(text, 13.0) + 48.0).max(150.0),
        }
    }

    fn control(&mut self, control: &Control, x: f32, mid: f32) {
        let (w, s) = (self.control_width(control), self.s);
        let hot = |i: Item| self.v.over == Some(i);
        match control {
            Control::Switch(item, on) => {
                let r = self.r(x, mid - 10.0, w, 20.0);
                if let Some(c) = self.c {
                    let (f, my) = (r.f(), (r.t + r.b) as f32 / 2.0);
                    if *on {
                        c.fill(f, 10.0 * s, if hot(*item) { ink::ON_HI } else { ink::ON });
                        c.dot(f.right - 10.0 * s, my, 7.0 * s, 0xFFFFFFFF);
                    } else {
                        c.fill(f, 10.0 * s, ink::CHIP);
                        c.edge(f, 10.0 * s, s.round(), if hot(*item) { ink::TX } else { 0xFF9CA2AA });
                        c.dot(f.left + 10.0 * s, my, 5.5 * s, 0xFFCFCFCF);
                    }
                }
                self.put(*item, r);
            }
            Control::Key(item, text) | Control::Main(item, text) => {
                let r = self.r(x, mid - 14.0, w, 28.0);
                let argb = match control {
                    Control::Main(..) => if hot(*item) { ink::ON_HI } else { ink::MAIN },
                    _ if self.v.catching == Some(*item) => ink::MAIN,
                    _ => if hot(*item) { ink::CHOSEN } else { ink::HOT },
                };
                self.fill(&r, 6.0, argb);
                self.text(text, x + (w - self.wide(text, 13.0)) / 2.0, mid, 13.0, false, ink::TX);
                self.put(*item, r);
            }
            Control::Choice(all) => {
                self.fill(&self.r(x, mid - 15.0, w, 30.0), 7.0, ink::CHIP);
                let mut l = x + 2.0;
                for (item, text, on) in all {
                    let ww = self.wide(text, 13.0) + 24.0;
                    let r = self.r(l, mid - 13.0, ww, 26.0);
                    if *on || hot(*item) {
                        self.fill(&r, 5.0, if *on { 0x3DFFFFFF } else { ink::CHIP });
                    }
                    self.text(text, l + 12.0, mid, 13.0, false, if *on || hot(*item) { ink::TX } else { ink::TX2 });
                    self.put(*item, r);
                    l += ww;
                }
            }
            Control::List(item, text) => {
                let r = self.r(x, mid - 14.0, w, 28.0);
                self.fill(&r, 6.0, if hot(*item) { ink::CHOSEN } else { ink::HOT });
                self.text(text, x + 12.0, mid, 13.0, false, ink::TX);
                self.icon("down", x + w - 16.0, mid, 14.0, ink::TX2);
                self.put(*item, r);
            }
        }
    }

    /// Returns the height it took.
    fn row(&mut self, row: &Row, x: f32, y: f32, w: f32) -> f32 {
        let (s, left) = (self.s, x + PAD + 32.0);
        let controls: f32 = row.controls.iter().map(|c| self.control_width(c) + 8.0).sum();
        let room = x + w - PAD - controls - 8.0 - left;
        let room = room - if row.warn { 17.0 } else { 0.0 };
        // a path has no spaces to be parted by
        let path = row.controls.iter().any(|c| matches!(c, Control::Key(Item::Folder, _)));
        let note = if path { self.g.cut(&row.note, 12.0 * s, room * s) } else { row.note.clone() };
        let layout = (!note.is_empty()).then(|| self.g.wrapped(&note, 12.0 * s, room * s));
        let low = layout.as_ref().map_or(0.0, |l| extent(l).1 / s + 1.0);
        let bar = if row.bar.is_some() { 8.0 } else { 0.0 };
        let h = (19.0 + low + 20.0 + bar).max(50.0);
        let mid = y + (h - bar) / 2.0;
        let top = mid - (19.0 + low) / 2.0;
        self.icon(row.sign, x + PAD + 9.0, mid, 18.0, ink::TX2);
        self.text(&row.title, left, top + 9.5, 14.0, false, ink::TX);
        if let (Some(c), Some(l)) = (self.c, &layout) {
            let mut l0 = left;
            if row.warn {
                c.icon(self.g, "warn", (left + 6.5) * s, (top + 28.5) * s, 13.0 * s, ink::TX);
                l0 += 17.0;
            }
            c.layout(l, (l0 * s).round(), ((top + 20.0) * s).round(), if row.warn { ink::TX } else { ink::TX3 });
        }
        if let Some(part) = row.bar {
            self.fill(&self.r(left, y + h - 14.0, x + w - PAD - left, 3.0), 1.5, ink::HOT);
            self.fill(&self.r(left, y + h - 14.0, (x + w - PAD - left) * part as f32 / 100.0, 3.0), 1.5, ink::MARK);
        }
        if let [Control::Switch(item, _)] = &row.controls[..] {
            self.whole.push((*item, self.r(x, y, w, h)));
        }
        let mut at = x + w - PAD - controls + 8.0;
        for c in &row.controls {
            self.control(c, at, mid);
            at += self.control_width(c) + 8.0;
        }
        h
    }

    fn hints(&self, x: f32, y: f32, w: f32) -> f32 {
        const LINE: f32 = 27.0;
        self.text(t("Над виділеною областю", "Over the chosen area"), x + PAD, y + 20.0, 12.0, true, ink::TX2);
        let all = [Id::Do(Act::Copy), Id::Do(Act::Save), Id::Do(Act::SaveAs), Id::Do(Act::Pin), Id::Do(Act::Ocr), Id::Do(Act::Share), Id::Undo, Id::Redo];
        // the longer names stand on the left
        let columns = [(0.0, 222.0), (242.0, w - 2.0 * PAD - 242.0)];
        for (i, id) in all.into_iter().enumerate() {
            let (l, half) = columns[i / 4];
            let (l, mid) = (x + PAD + l, y + 46.0 + (i % 4) as f32 * LINE);
            let (name, keys) = overlay::words(id);
            let wide = self.wide(keys, 11.5) + 14.0;
            self.icon(overlay::sign(id), l + 8.0, mid, 15.0, ink::TX2);
            self.text(&self.g.cut(&name, 13.0 * self.s, (half - wide - 34.0) * self.s), l + 26.0, mid, 13.0, false, ink::TX);
            self.fill(&self.r(l + half - wide, mid - 10.0, wide, 20.0), 4.0, ink::HOT);
            self.text(keys, l + half - wide + 7.0, mid, 11.5, false, ink::TX2);
        }
        46.0 + 4.0 * LINE - 4.0
    }

    fn sample(&self, x: f32, y: f32, w: f32) -> f32 {
        const H: f32 = 132.0;
        let (Some(c), s) = (self.c, self.s) else { return H };
        let at = |l: f32, t: f32, w: f32, h: f32| self.r(x + l, y + t, w, h);
        let window = |l: f32, t: f32, w: f32, h: f32, lines: &[f32]| {
            self.fill(&at(l, t, w, h), 5.0, 0xFFE6E9ED);
            self.fill(&at(l, t, w, 13.0), 5.0, 0xFFC3CAD3);
            for (i, k) in lines.iter().enumerate() {
                self.fill(&at(l + 10.0, t + 22.0 + i as f32 * 12.0, (w - 20.0) * k, 5.0), 2.5, if i == 0 { ink::ON } else { 0xFFA6AFBA });
            }
        };
        c.fade(at(0.0, 0.0, w, H).f(), 8.0 * s, 0xFF34495C, 0xFF1D2A37);
        window(26.0, 32.0, 116.0, 74.0, &[0.6, 0.9, 0.75]);
        let lit = (166.0, 18.0, 172.0, 94.0);
        window(lit.0, lit.1, lit.2, lit.3, &[0.45, 0.95, 0.8, 0.9, 0.5]);
        c.fill(at(0.0, 0.0, w, H).f(), 8.0 * s, 0x8C10141A);
        if self.v.set.windows {
            window(lit.0, lit.1, lit.2, lit.3, &[0.45, 0.95, 0.8, 0.9, 0.5]);
            c.edge(at(lit.0, lit.1, lit.2, lit.3).grow((2.0 * s) as i32).f(), 6.0 * s, 1.5 * s, ink::MARK);
        }
        // the pointer over the coloured line
        let (px, py) = (x + 226.0, y + 43.0);
        for (l, t, w, h) in [(-9.0, -0.75, 18.0, 1.5), (-0.75, -9.0, 1.5, 18.0)] {
            self.fill(&self.r(px + l, py + t, w, h).grow(1), 0.0, 0xB0000000);
            self.fill(&self.r(px + l, py + t, w, h), 0.0, 0xFFFFFFFF);
        }
        if self.v.set.loupe {
            const CELL: f32 = 9.0;
            let (l, t) = (246.0, 56.0);
            c.shadow(at(l, t, 107.0, 72.0).f(), 6.0 * s, 10.0 * s, 3.0 * s, 0.5);
            self.fill(&at(l, t, 107.0, 72.0), 6.0, ink::BG);
            for i in 0..11 {
                for j in 0..5 {
                    let argb = if j == 0 || j == 4 || (i > 7 && j > 0) { 0xFFE6E9ED } else { ink::ON };
                    self.fill(&at(l + 4.0 + i as f32 * CELL, t + 4.0 + j as f32 * CELL, CELL - 0.8, CELL - 0.8), 0.0, argb);
                }
            }
            c.edge(at(l + 4.0 + 5.0 * CELL, t + 4.0 + 2.0 * CELL, CELL - 0.8, CELL - 0.8).grow(1).f(), 0.0, 1.5 * s, 0xFFFFFFFF);
            self.fill(&at(l + 6.0, t + 55.0, 11.0, 11.0), 2.5, ink::ON);
            self.text("#2F8F96", x + l + 23.0, y + t + 60.5, 11.0, false, ink::TX);
            self.text("C", x + l + 91.0, y + t + 60.5, 11.0, false, ink::TX2);
        }
        c.edge(at(0.0, 0.0, w, H).f(), 8.0 * s, s.round(), ink::HAIR);
        H
    }

    fn logo(&self, x: f32, y: f32) -> f32 {
        if let Some(c) = self.c {
            c.logo(self.g, (x + PAD) * self.s, (y + 14.0) * self.s, (60.0 * self.s) as i32);
        }
        self.text("OY Shot", x + PAD + 78.0, y + 33.0, 20.0, true, ink::TX);
        self.text(&format!("{} {VERSION}", t("Версія", "Version")), x + PAD + 78.0, y + 57.0, 13.0, false, ink::TX2);
        88.0
    }

    fn side(&mut self, h: f32) {
        self.fill(&self.r(0.0, 0.0, SIDE, h), 0.0, 0x30000000);
        if let Some(c) = self.c {
            c.logo(self.g, 16.0 * self.s, 15.0 * self.s, (24.0 * self.s) as i32);
        }
        self.text("OY Shot", 50.0, 27.0, 14.0, true, ink::TX);
        for (i, p) in PAGES.into_iter().enumerate() {
            let last = p == Page::About;
            let y = if last { h - 96.0 } else { 56.0 + i as f32 * 36.0 };
            let (item, on) = (Item::Page(p), self.v.page == p);
            let r = self.r(10.0, y, SIDE - 20.0, 33.0);
            if on || self.v.over == Some(item) {
                self.fill(&r, 6.0, if on { ink::HOT } else { ink::CHIP });
            }
            if on {
                self.fill(&self.r(10.0, y + 9.0, 3.0, 15.0), 1.5, ink::MARK);
            }
            let (sign, name, _) = about_page(p);
            self.icon(sign, 30.0, y + 16.5, 17.0, if on { ink::TX } else { ink::TX2 });
            self.text(name, 50.0, y + 16.5, 14.0, false, if on { ink::TX } else { ink::TX2 });
            if let Some(c) = self.c.filter(|_| last && matches!(self.v.update, State::Available(_))) {
                c.dot((SIDE - 24.0) * self.s, (y + 16.5) * self.s, 4.0 * self.s, ink::MARK);
            }
            self.put(item, r);
        }
        let r = self.r(10.0, h - 50.0, SIDE - 20.0, 36.0);
        self.fill(&r, 6.0, if self.v.over == Some(Item::Shoot) { ink::ON_HI } else { ink::MAIN });
        let name = t("Зробити знімок", "Take a picture");
        let l = (SIDE - self.wide(name, 14.0) - 25.0) / 2.0;
        self.icon("camera", l + 8.5, h - 32.0, 17.0, ink::TX);
        self.text(name, l + 25.0, h - 32.0, 14.0, false, ink::TX);
        self.put(Item::Shoot, r);
    }

    /// Returns the height the page asks for.
    fn page(&mut self) -> f32 {
        let (sign, name, words) = about_page(self.v.page);
        let (x, w) = (SIDE + EDGE, W - SIDE - 2.0 * EDGE);
        self.fill(&self.r(x, 20.0, 40.0, 40.0), 9.0, 0x4038A3AB);
        self.icon(sign, x + 20.0, 40.0, 21.0, 0xFF7FD3DA);
        self.text(name, x + 53.0, 30.0, 19.0, true, ink::TX);
        self.text(words, x + 53.0, 51.5, 12.5, false, ink::TX3);
        let mut y = TOP;
        for card in cards(self.v) {
            // the ground lies under what is on it, and its height is known only after a walk
            let mut dry = Hand { c: None, items: vec![], whole: vec![], ..*self };
            let high = dry.card(&card, x, y, w);
            if !matches!(card[0], Block::Sample) {
                self.fill(&self.r(x, y, w, high), 8.0, ink::DEEP);
                if let Some(c) = self.c {
                    c.edge(self.r(x, y, w, high).f(), 8.0 * self.s, self.s.round(), 0x12FFFFFF);
                }
            }
            y += self.card(&card, x, y, w) + 12.0;
        }
        let r = self.r(W - 36.0, 8.0, 28.0, 28.0);
        if self.v.over == Some(Item::Close) {
            self.fill(&r, 6.0, ink::HOT);
        }
        self.icon("x", W - 22.0, 22.0, 15.0, ink::TX2);
        self.put(Item::Close, r);
        y - 12.0 + EDGE
    }

    fn card(&mut self, blocks: &[Block], x: f32, y: f32, w: f32) -> f32 {
        let mut at = y;
        for (i, b) in blocks.iter().enumerate() {
            if let Some(c) = self.c.filter(|_| i > 0) {
                let (l, t) = (self.r(x + PAD, at, w - 2.0 * PAD, 1.0), (at * self.s).round());
                c.fill(rf(l.l as f32, t, l.r as f32, t + 1.0), 0.0, ink::HAIR);
            }
            at += match b {
                Block::Row(row) => self.row(row, x, at, w),
                Block::Sample => self.sample(x, at, w),
                Block::Hints => self.hints(x, at, w),
                Block::Logo => self.logo(x, at),
            };
        }
        at - y
    }
}

fn hand<'a>(g: &'a Gfx, v: &'a View, s: f32, c: Option<&'a Canvas>) -> Hand<'a> {
    Hand { g, v, s, c, items: vec![], whole: vec![] }
}

/// In pixels; as high as the longest page, so that the window stands still between them.
pub fn size(g: &Gfx, v: &View, s: f32) -> (i32, i32) {
    let high = |page| {
        let v = View { page, set: v.set.clone(), update: v.update.clone(), over: None, focus: None, ..*v };
        hand(g, &v, s, None).page()
    };
    let h = PAGES.into_iter().map(high).fold(0.0, f32::max);
    ((W * s).round() as i32, (h * s).round() as i32)
}

/// The picture of the window and what can be pressed in it.
pub struct Drawn {
    pub view: Canvas,
    items: Vec<(Item, R)>,
    whole: Vec<(Item, R)>,
}

pub fn draw(g: &Gfx, v: &View, s: f32) -> Drawn {
    let (w, h) = size(g, v, s);
    let view = Canvas::new(g, w, h).unwrap();
    view.pixels(|p| p.fill(if v.glass { ink::VEIL } else { ink::BG }));
    let (mut items, mut whole) = (vec![], vec![]);
    view.draw(|c| {
        let mut hand = hand(g, v, s, Some(c));
        hand.side(h as f32 / s);
        hand.page();
        (items, whole) = (hand.items, hand.whole);
    });
    Drawn { view, items, whole }
}

struct Panel {
    h: HWND,
    v: View,
    s: f32,
    drawn: Drawn,
}

thread_local!(static OPEN: RefCell<Option<Panel>> = const { RefCell::new(None) });

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    OPEN.with_borrow_mut(|p| p.as_mut().map(f))
}

// no WS_SYSMENU: Windows would draw its own title buttons and they would show through the glass
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_MINIMIZEBOX.0);

pub fn show() {
    open(None);
}

/// The settings where they tell of the version and its update.
pub fn about() {
    open(Some(Page::About));
}

fn open(page: Option<Page>) {
    if let Some(h) = with(|p| p.h) {
        if let Some(page) = page {
            with(|p| p.v.page = page);
            refresh();
        }
        unsafe { _ = ShowWindow(h, SW_RESTORE) };
        return win::front(h);
    }
    let a = app();
    let (x, y) = win::pointer();
    let m = win::monitor_at(x, y);
    let mut v = View {
        page: page.unwrap_or(Page::Keys),
        set: a.set.borrow().clone(),
        taken: a.taken.get(),
        auto: settings::autostart(),
        snip: settings::snipping(),
        lightshot: settings::lightshot_runs(),
        update: update::state(),
        glass: false,
        over: None,
        focus: None,
        catching: None,
    };
    let (w, h) = size(&a.g(), &v, m.scale);
    let (l, t0) = (m.work.l + (m.work.w() - w) / 2, m.work.t + (m.work.h() - h) / 2);
    let hwnd = win::make(w!("OYShot.Panel"), proc, t("OY Shot: налаштування", "OY Shot: settings"), Default::default(), STYLE, R::new(l, t0, l + w, t0 + h));
    v.glass = win::glass(hwnd);
    let drawn = draw(&a.g(), &v, m.scale);
    OPEN.set(Some(Panel { h: hwnd, v, s: m.scale, drawn }));
    unsafe { _ = ShowWindow(hwnd, SW_SHOW) };
    win::front(hwnd);
}

/// Painted anew from what is true now.
pub fn refresh() {
    let now = with(|p| {
        p.v.update = update::state();
        p.v.set = app().set.borrow().clone();
        p.v.taken = app().taken.get();
        p.drawn = draw(&app().g(), &p.v, p.s);
        (p.h, p.drawn.view.w, p.drawn.view.h)
    });
    if let Some((h, ww, hh)) = now {
        unsafe {
            // a warning came or went
            _ = SetWindowPos(h, None, 0, 0, ww, hh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn at(x: i32, y: i32) -> Option<Item> {
    with(|p| p.drawn.items.iter().chain(&p.drawn.whole).find(|i| i.1.has(x, y)).map(|i| i.0)).flatten()
}

pub fn change(f: impl FnOnce(&mut Settings)) {
    f(&mut app().set.borrow_mut());
    app().set.borrow().save(&app().file);
}

fn press(h: HWND, item: Item) {
    match item {
        Item::Page(page) => _ = with(|p| p.v.page = page),
        Item::Shoot => {
            unsafe { _ = ShowWindow(h, SW_HIDE) };
            close(h);
            return crate::shoot_in(300);
        }
        Item::Area | Item::Full => {
            crate::release_keys(); // or the present key would take a picture instead of being chosen
            with(|p| p.v.catching = Some(item));
        }
        Item::Folder => {
            if let Some(dir) = ask_folder(h) {
                change(|s| s.folder = dir.into());
            }
        }
        Item::Look => crate::open(&app().set.borrow().folder),
        Item::Loupe => change(|s| s.loupe ^= true),
        Item::Windows => change(|s| s.windows ^= true),
        Item::Colour | Item::Mono => {
            change(|s| s.mono = item == Item::Mono);
            crate::tray(true);
        }
        Item::Site => crate::open(SITE),
        Item::Quit => unsafe { PostQuitMessage(0) },
        Item::Png => change(|s| s.jpeg = false),
        Item::Jpeg => change(|s| s.jpeg = true),
        Item::Cursor => change(|s| s.cursor ^= true),
        Item::Notice => change(|s| s.notice ^= true),
        Item::Updates => change(|s| s.updates ^= true),
        Item::Update => update::press(),
        Item::Auto => {
            settings::set_autostart(!settings::autostart());
            with(|p| p.v.auto = settings::autostart());
        }
        Item::Snip => {
            settings::set_snipping(!settings::snipping());
            with(|p| p.v.snip = settings::snipping());
        }
        Item::Language => {
            let now = app().set.borrow().language.clone();
            let lines = (0..).zip(lang::ALL).map(|(i, l)| Line { on: l.0 == now, ..Line::new(i + 1, "", l.1, "") }).collect();
            if let Some(i) = menu::choose(h, lines, on_screen(h, item)) {
                let code = lang::ALL[i as usize - 1].0;
                change(|s| s.language = code.into());
                lang::set(code);
                unsafe { _ = SetWindowTextW(h, &HSTRING::from(t("OY Shot: налаштування", "OY Shot: settings"))) };
                crate::tray(true);
            }
        }
        Item::Close => return close(h),
    }
    refresh();
}

fn close(h: HWND) {
    unsafe { _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

fn on_screen(h: HWND, item: Item) -> R {
    let r = with(|p| p.drawn.items.iter().find(|i| i.0 == item).map(|i| i.1)).flatten().unwrap_or_default();
    let mut p = POINT::default();
    unsafe { _ = ClientToScreen(h, &mut p) };
    r.shift(p.x, p.y)
}

/// A key while one is being chosen.
fn caught(vk: u16) {
    let Some(item) = with(|p| p.v.catching).flatten() else { return };
    let k = VIRTUAL_KEY(vk);
    if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&k) {
        return;
    }
    let mut mods = 0;
    for (key, m) in [(VK_SHIFT, MOD_SHIFT), (VK_CONTROL, MOD_CONTROL), (VK_MENU, MOD_ALT), (VK_LWIN, MOD_WIN), (VK_RWIN, MOD_WIN)] {
        if win::held(key) {
            mods |= m.0;
        }
    }
    // a bare letter would be lost for typing everywhere
    let bare = k == VK_SNAPSHOT || k == VK_PAUSE || k == VK_SCROLL || (VK_F1.0..=VK_F24.0).contains(&vk);
    let new = match k {
        VK_ESCAPE => None,
        VK_BACK | VK_DELETE if mods == 0 => Some(Hotkey::default()),
        _ if bare || mods & !MOD_SHIFT.0 != 0 => Some(Hotkey { mods, vk }),
        _ => return,
    };
    if let Some(new) = new {
        change(|s| *(if item == Item::Area { &mut s.area } else { &mut s.full }) = new);
    }
    stop_catching();
}

fn stop_catching() {
    if with(|p| p.v.catching.take()).flatten().is_some() {
        crate::take_keys();
        crate::tray(true);
        refresh();
    }
}

fn ask_folder(h: HWND) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let now = HSTRING::from(app().set.borrow().folder.as_os_str());
        if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&now, None) {
            _ = d.SetFolder(&i);
        }
        d.Show(Some(h)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = win::xy(l);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                with(|p| p.drawn.view.blit(dc, &ps.rcPaint.into()));
                _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // the title is drawn by us too, so all of the window is its inside
            WM_NCCALCSIZE => {}
            WM_NCHITTEST => {
                let mut p = POINT { x, y };
                _ = ScreenToClient(h, &mut p);
                let title = with(|o| (CAP * o.s) as i32).unwrap_or(0);
                return LRESULT(if p.y < title && at(p.x, p.y).is_none() { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_MOUSEMOVE => {
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                _ = TrackMouseEvent(&mut leave);
                let over = at(x, y);
                if with(|p| std::mem::replace(&mut p.v.over, over)) != Some(over) {
                    refresh();
                }
            }
            WM_MOUSELEAVE => {
                with(|p| p.v.over = None);
                refresh();
            }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let hand = with(|p| p.v.over.is_some()) == Some(true);
                SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                stop_catching();
                with(|p| p.v.focus = None);
                match at(x, y) {
                    Some(i) => press(h, i),
                    None => refresh(),
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if with(|p| p.v.catching.is_some()) == Some(true) {
                    caught(w.0 as u16);
                    return LRESULT(0);
                }
                match VIRTUAL_KEY(w.0 as u16) {
                    VK_ESCAPE => close(h),
                    k @ (VK_TAB | VK_DOWN | VK_UP) => {
                        let back = k == VK_UP || (k == VK_TAB && win::held(VK_SHIFT));
                        with(|p| {
                            let all: Vec<Item> = p.drawn.items.iter().map(|i| i.0).collect();
                            let i = p.v.focus.and_then(|f| all.iter().position(|a| *a == f));
                            p.v.focus = Some(match (i, back) {
                                (None, false) => all[0],
                                (None, true) => all[all.len() - 1],
                                (Some(i), false) => all[(i + 1) % all.len()],
                                (Some(i), true) => all[(i + all.len() - 1) % all.len()],
                            });
                        });
                        refresh();
                    }
                    VK_SPACE | VK_RETURN => {
                        if let Some(i) = with(|p| p.v.focus).flatten() {
                            press(h, i);
                        }
                    }
                    _ => return DefWindowProcW(h, msg, w, l),
                }
            }
            // PrtScn tells of itself only when let go
            WM_KEYUP | WM_SYSKEYUP if w.0 as u16 == PRINT => caught(PRINT),
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == 0 {
                    stop_catching();
                } else {
                    // Lightshot may have been closed meanwhile, the switches changed elsewhere
                    with(|p| (p.v.lightshot, p.v.auto, p.v.snip) = (settings::lightshot_runs(), settings::autostart(), settings::snipping()));
                    crate::take_keys();
                    refresh();
                }
                return DefWindowProcW(h, msg, w, l);
            }
            WM_DPICHANGED => {
                let s = (w.0 & 0xFFFF) as f32 / 96.0;
                let to = &*(l.0 as *const RECT);
                if let Some((ww, hh)) = with(|p| {
                    p.s = s;
                    size(&app().g(), &p.v, s)
                }) {
                    _ = SetWindowPos(h, None, to.left, to.top, ww, hh, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                refresh();
            }
            WM_DESTROY => {
                stop_catching();
                OPEN.set(None);
                SetTimer(Some(app().main), crate::T_TRIM, 500, None);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
