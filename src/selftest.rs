//! `OYShot --selftest <folder>`: the real overlay driven by the same calls as the mouse and the
//! keys, over an invented desktop, with no window shown. Leaves pictures to look at and a report.
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::capture::{self, Dib, Monitor, Shot};
use crate::gfx::{Canvas, Gfx, R, rf};
use crate::lang::t;
use crate::notes::Tool;
use crate::output::{Pic, free_name};
use crate::overlay::{Act, Id, Overlay};
use crate::menu::{self, Line};
use crate::panel::{self, Item, Page, View};
use crate::settings::{Hotkey, PRINT, Settings, key_name};
use crate::toast::{self, Art, Card};
use crate::update::{self, State, Why};

/// Three monitors as on a real desk: one at 125 %, two at 100 %, one of them higher than the first.
pub fn desk(g: &Gfx) -> Shot {
    let (w, h) = (4480, 2160);
    let scr = |l, t, r, b, scale| Monitor { all: R::new(l, t, r, b), work: R::new(l, t, r, b - 48), scale };
    let monitors = vec![scr(0, 261, 2560, 1861, 1.25), scr(2560, 0, 4480, 1080, 1.0), scr(2560, 1080, 4480, 2160, 1.0)];
    let windows = vec![R::new(420, 460, 1720, 1360), R::new(1500, 700, 2400, 1700), R::new(2700, 120, 3900, 900)];
    let c = Canvas::new(g, w, h).unwrap();
    c.draw(|c| {
        for (i, m) in monitors.iter().enumerate() {
            c.fade(m.all.f(), 0.0, [0xFF23486B, 0xFF3C2A55, 0xFF1F4B43][i], [0xFF6FA3C7, 0xFFB06A8C, 0xFF7DB28A][i]);
        }
        for (i, r) in windows.iter().enumerate().rev() {
            let s = if r.l < 2560 { 1.25 } else { 1.0 };
            let f = r.f();
            c.shadow(f, 8.0, 18.0, 6.0, 0.35);
            c.fill(f, 8.0, if i == 1 { 0xFF20242B } else { 0xFFFAFAF7 });
            c.fill(rf(f.left, f.top, f.right, f.top + 40.0 * s), 8.0, if i == 1 { 0xFF2C313A } else { 0xFFE9E7E1 });
            let ink = if i == 1 { 0xFFD8D5CD } else { 0xFF2A2D33 };
            c.text(g, [t("Рахунок за грудень", "December invoice"), t("Термінал", "Terminal"), t("Лист", "Letter")][i], f.left + 18.0 * s, f.top + 10.0 * s, 14.0 * s, true, ink);
            for n in 0..14 {
                let y = f.top + (64.0 + n as f32 * 38.0) * s;
                if y + 20.0 * s < f.bottom {
                    c.text(g, &format!("{:02}.12.2026   {} {}, {}   {} ₴", n + 1, t("Рядок", "Line"), n + 1, t("звичайним текстом для проби", "plain words to look at"), (n * 7919 + 1200) % 9973), f.left + 18.0 * s, y, 15.0 * s, false, ink);
                }
            }
        }
    });
    let mut px = Dib::new(w, h).unwrap();
    c.pixels(|p| px.px_mut().copy_from_slice(p));
    Shot { x: 0, y: -261, w, h, px, monitors, windows }
}

struct Test<'a> {
    o: Overlay,
    dir: &'a Path,
    log: Vec<String>,
    bad: usize,
}

impl Test<'_> {
    fn check(&mut self, what: &str, ok: bool) {
        self.bad += !ok as usize;
        self.log.push(format!("{} {what}", if ok { "ok  " } else { "FAIL" }));
    }
    fn drag(&mut self, a: (i32, i32), b: (i32, i32)) {
        self.o.mouse_move(a.0, a.1, false);
        self.o.mouse_down(a.0, a.1, false);
        for i in 1..=12 {
            self.o.mouse_move(a.0 + (b.0 - a.0) * i / 12, a.1 + (b.1 - a.1) * i / 12, false);
        }
        self.o.mouse_up(b.0, b.1);
    }
    fn click(&mut self, x: i32, y: i32) {
        self.drag((x, y), (x, y));
    }
    fn button(&mut self, id: Id) {
        let r = self.o.key_rect(id).unwrap_or_else(|| panic!("{id:?} is not on the bar"));
        self.click((r.l + r.r) / 2, (r.t + r.b) / 2);
    }
    fn vk(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        self.o.key(k.0, ctrl, shift);
    }
    fn letters(&mut self, s: &str) {
        s.chars().for_each(|c| self.o.letter(c));
    }
    fn settle(&mut self) {
        for _ in 0..60 {
            self.o.tick();
        }
    }
    /// The part `r` of what the screen would show.
    fn look(&mut self, name: &str, r: R) -> Pic {
        self.o.paint();
        let r = r.and(&R::new(0, 0, self.o.view.w, self.o.view.h));
        let w = self.o.view.w;
        let px = self.o.view.pixels(|p| (r.t..r.b).flat_map(|y| p[(y * w + r.l) as usize..(y * w + r.r) as usize].to_vec()).collect());
        let pic = Pic { px, w: r.w(), h: r.h() };
        pic.write(&self.dir.join(format!("{name}.png"))).unwrap();
        pic
    }
    /// Painting only what changed must give the same as painting it all.
    fn whole(&mut self, what: &str) {
        self.o.paint();
        let part = self.o.view.pixels(|p| p.to_vec());
        self.o.dirty.push(R::new(0, 0, self.o.view.w, self.o.view.h));
        self.o.paint();
        let w = self.o.view.w as usize;
        let diff = self.o.view.pixels(|p| {
            let mut box_ = R::default();
            for (i, (a, b)) in part.iter().zip(p.iter()).enumerate() {
                let far = (0..3).any(|k| (a >> (8 * k) & 255).abs_diff(b >> (8 * k) & 255) > 2);
                if far {
                    let (x, y) = ((i % w) as i32, (i / w) as i32);
                    box_ = box_.or(&R::new(x, y, x + 1, y + 1));
                }
            }
            box_
        });
        if !diff.empty() {
            let r = diff.grow(30).and(&R::new(0, 0, self.o.view.w, self.o.view.h));
            let px = (r.t..r.b).flat_map(|y| part[y as usize * w + r.l as usize..y as usize * w + r.r as usize].to_vec()).collect();
            Pic { px, w: r.w(), h: r.h() }.write(&self.dir.join("diff-part.png")).unwrap();
            self.look("diff-whole", r);
        }
        self.check(&format!("painting the changed part equals painting it all: {what} {}", if diff.empty() { String::new() } else { format!("{diff:?}") }), diff.empty());
    }
}

/// 0 when all is well.
pub fn run(dir: &Path) -> i32 {
    std::fs::create_dir_all(dir).unwrap();
    crate::lang::set("uk");
    let g = Rc::new(Gfx::new().unwrap());
    let shot = desk(&g);
    let clean = shot.px.px().to_vec();
    let (w, h) = (shot.w, shot.h);
    let first = shot.monitors[0].all;
    let view = Canvas::new(&g, w, h).unwrap();
    let o = Overlay::new(g.clone(), shot, view, (900, 900), Some(R::new(500, 600, 900, 900)), true, true);
    let mut t = Test { o, dir, log: vec![], bad: 0 };

    // choosing
    t.look("01-choose", first);
    t.whole("the first frame");
    t.o.mouse_move(3000, 500, false);
    for _ in 0..4 {
        t.o.tick();
    }
    t.whole("the highlight goes to another window");
    t.settle();
    t.look("02-choose-second-monitor", R::new(2560, 0, 4480, 1080));
    t.whole("another monitor");
    t.vk(VK_C, false, false);
    let act = t.o.acts.pop();
    t.check("C gives the colour under the pointer", act == Some(Act::Colour(clean[500 * w as usize + 3000])));

    // a window by a click, then an area by a drag
    t.click(3000, 500);
    t.check("a click took the whole window", t.o.sel == Some(R::new(2700, 120, 3900, 900)));
    t.whole("a window taken");
    t.o.mouse_down(500, 560, false);
    t.o.mouse_move(1300, 1000, false);
    t.look("03-dragging", first);
    t.whole("an area being dragged");
    t.o.mouse_move(1500, 1160, false);
    t.o.mouse_up(1500, 1160);
    t.check("the area is exact to a pixel", t.o.sel == Some(R::new(500, 560, 1501, 1161)));
    t.settle();
    t.look("04-area", first);
    t.whole("the area is there");

    // edges, arrows
    t.drag((1500, 860), (1540, 860));
    t.check("the right edge moved", t.o.sel == Some(R::new(500, 560, 1541, 1161)));
    t.vk(VK_RIGHT, false, true);
    t.vk(VK_UP, false, false);
    t.check("arrows move by 10 and by 1", t.o.sel == Some(R::new(510, 559, 1551, 1160)));
    t.whole("after the arrows");
    let area = t.o.sel.unwrap();

    // every tool
    t.vk(VK_B, false, false);
    t.drag((560, 640), (900, 720));
    t.vk(VK_M, false, false);
    t.vk(VK_2, false, false);
    t.drag((560, 800), (1100, 806));
    t.vk(VK_A, false, false);
    t.vk(VK_3, false, false);
    t.drag((1400, 1080), (1130, 830));
    t.vk(VK_R, false, false);
    t.vk(VK_5, false, false);
    t.drag((560, 860), (860, 930));
    t.vk(VK_O, false, false);
    t.vk(VK_4, false, false);
    t.drag((1150, 600), (1420, 740));
    t.vk(VK_L, false, false);
    t.drag((900, 1100), (1100, 1100));
    t.vk(VK_P, false, false);
    t.vk(VK_6, false, false);
    t.o.mouse_down(950, 900, false);
    for i in 0..60 {
        let a = i as f32 / 6.0;
        t.o.mouse_move(950 + i * 3, 930 + (a.sin() * 30.0) as i32, false);
    }
    t.o.mouse_up(1127, 930);
    t.vk(VK_N, false, false);
    t.vk(VK_3, false, false);
    t.click(600, 1000);
    t.click(660, 1000);
    t.click(720, 1000);
    t.vk(VK_T, false, false);
    t.vk(VK_1, false, false);
    t.click(620, 1080);
    t.letters("Перевірити суму");
    t.look("05-typing", area.grow(200));
    t.whole("typing");
    t.vk(VK_RETURN, false, false);
    t.check("every drawing is there", t.o.notes.len() == 11);
    t.check("the steps go 1, 2, 3", t.o.notes.iter().map(|n| n.n).filter(|n| *n > 0).collect::<Vec<_>>() == [1, 2, 3]);
    t.vk(VK_V, false, false);
    t.settle();
    t.look("06-drawn", first);
    t.whole("all the drawings");

    // moving, recolouring, undoing
    let before = t.o.notes.clone();
    t.click(1280, 960);
    t.check("a click picked the arrow", t.o.picked == Some(2));
    t.look("07-picked", area.grow(200));
    let started = Instant::now();
    let all = t.o.key_rect(Id::Tool(Tool::Select)).unwrap().or(&t.o.key_rect(Id::Do(Act::Close)).unwrap());
    t.o.dirty.push(all.grow(20));
    t.o.paint();
    t.log.push(format!("     the bar with its glass painted in {:.1} ms", started.elapsed().as_secs_f64() * 1e3));
    t.drag((1280, 960), (1300, 990));
    t.check("a drawing moved", t.o.notes[2].pts[0] == (1420.0, 1110.0));
    t.whole("a drawing moved");
    t.button(Id::Ink(4));
    t.check("the picked one changed its colour", t.o.notes[2].ink == crate::notes::INKS[4]);
    t.button(Id::Undo);
    t.button(Id::Undo);
    t.check("undo brought the drawings back", t.o.notes == before);
    t.vk(VK_Y, true, false);
    t.vk(VK_Y, true, false);
    t.check("redo brought the changes back", t.o.notes[2].ink == crate::notes::INKS[4] && t.o.notes[2].pts[0] == (1420.0, 1110.0));
    t.click(1300, 990);
    t.vk(VK_DELETE, false, false);
    t.check("Delete deleted", t.o.notes.len() == 10);
    t.vk(VK_Z, true, false);
    t.whole("undone");
    t.click(1300, 990);
    let undone = t.o.notes.clone();
    t.vk(VK_Z, true, false);
    t.vk(VK_Y, true, false);
    t.check("a click with no move takes no undo step", t.o.notes == undone);

    // the picture
    let started = Instant::now();
    let pic = t.o.picture().unwrap();
    t.log.push(format!("     a picture of {}×{} in {:.1} ms", pic.w, pic.h, started.elapsed().as_secs_f64() * 1e3));
    t.check("the picture is as large as the area", (pic.w, pic.h) == (area.w(), area.h()));
    let started = Instant::now();
    pic.write(&dir.join("08-saved.png")).unwrap();
    t.log.push(format!("     PNG in {:.1} ms", started.elapsed().as_secs_f64() * 1e3));
    pic.write(&dir.join("08-saved.jpg")).unwrap();
    let back = std::fs::read(dir.join("08-saved.jpg")).unwrap();
    t.check("a JPEG was written", back.starts_with(&[0xFF, 0xD8]) && back.len() > 10_000);
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(dir.join("08-saved.png")).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut buf).unwrap();
    t.check("the PNG reads back to a pixel", buf.chunks(3).zip(&pic.px).all(|(b, p)| (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32 == p & 0xFFFFFF));
    let shown = t.o.view.pixels(|p| p[(800 * w + 1000) as usize]);
    t.check("the screen and the file show the same", pic.px[((800 - area.t) * area.w() + 1000 - area.l) as usize] & 0xFFFFFF == shown & 0xFFFFFF);
    let hidden = |x: i32, y: i32| pic.px[((y - area.t) * area.w() + x - area.l) as usize];
    let same = (640..720).flat_map(|y| (560..900).map(move |x| (x, y))).filter(|&(x, y)| hidden(x, y) == clean[(y * w + x) as usize]).count();
    t.check(&format!("nothing of the original is left under the blur ({same} alike by chance)"), same < 340 * 80 / 3);

    // a picture across two monitors keeps every pixel
    t.o.notes.clear();
    t.o.sel = Some(R::new(2400, 300, 2800, 700));
    let seam = t.o.picture().unwrap();
    let exact = (0..400).all(|y| (0..400).all(|x| seam.px[y * 400 + x] == clean[(300 + y) * w as usize + 2400 + x]));
    t.check("exact across the seam of two monitors", exact);

    // the bar stays on the screen
    for (name, sel) in [("09-bar-whole-screen", first), ("10-bar-bottom", R::new(100, 1500, 700, 1861)), ("11-bar-corner", R::new(2, 263, 40, 300)), ("12-bar-low-dpi", R::new(2700, 1200, 3500, 1700))] {
        t.o.sel = Some(sel);
        t.o.mouse_move(sel.l, sel.t, false);
        t.settle();
        let m = t.o.shot.monitors.iter().find(|m| m.all.has(sel.r - 1, sel.b - 1)).unwrap().all;
        let on = [Id::Do(Act::Close), Id::Tool(Tool::Select), Id::Do(Act::Share)].iter().all(|k| t.o.key_rect(*k).is_some_and(|r| r.and(&m) == r));
        t.check(&format!("the whole bar is on the monitor: {name}"), on);
        t.o.dirty.push(R::new(0, 0, w, h));
        t.look(name, m);
    }
    let k = |id| t.o.key_rect(id).map(|r| ((r.l + r.r) / 2 - 3100, (r.t + r.b) / 2 - 1700)).unwrap();
    let from = [Id::Undo, Id::Redo, Id::Do(Act::Save), Id::Do(Act::SaveAs), Id::Do(Act::Pin), Id::Do(Act::Ocr), Id::Do(Act::Share), Id::Do(Act::Close)].map(|i| format!("{i:?} {:?}", k(i)));
    t.log.push(format!("     the keys at 100 %, from the middle of the area's foot: {}", from.join(", ")));
    // a tip
    let r = t.o.key_rect(Id::Do(Act::Ocr)).unwrap();
    t.o.mouse_move(r.l + 5, r.t + 5, false);
    std::thread::sleep(std::time::Duration::from_millis(400));
    t.o.tick();
    t.look("13-tip", r.grow(260));
    t.whole("a tip");

    words(&mut t);

    // Esc goes back a step at a time
    t.o.acts.clear();
    t.vk(VK_P, false, false);
    t.vk(VK_ESCAPE, false, false);
    t.check("Esc put the tool away first", t.o.tool == Tool::Select && t.o.acts.is_empty());
    t.vk(VK_ESCAPE, false, false);
    t.check("then closed", t.o.acts == [Act::Close]);

    // names
    let a = free_name(dir, false);
    std::fs::write(&a, b"x").unwrap();
    let b = free_name(dir, false);
    t.check("a taken name gets (2)", b != a);
    std::fs::remove_file(&a).unwrap();

    // without the magnifier and the light of windows
    let shot = desk(&g);
    let view = Canvas::new(&g, shot.w, shot.h).unwrap();
    t.o = Overlay::new(g.clone(), shot, view, (900, 900), None, false, false);
    t.o.mouse_move(1000, 900, false);
    t.settle();
    t.look("19-plain", first);
    t.click(1000, 900);
    t.vk(VK_C, false, false);
    t.check("a click takes no window, C no colour", t.o.sel.is_none() && t.o.acts.is_empty());
    t.vk(VK_RETURN, false, false);
    t.check("Enter still takes the whole monitor", t.o.sel == Some(first));

    others(&mut t, &g);
    t.log.push(format!("{} failed", t.bad));
    let report = t.log.join("\n");
    std::fs::write(dir.join("report.txt"), &report).unwrap();
    println!("{report}");
    t.bad as i32
}

/// The words in the area: read by Windows, chosen by the mouse, copied, hidden.
fn words(t: &mut Test) {
    let area = R::new(425, 520, 1500, 1010);
    t.o.sel = Some(area);
    t.o.mouse_move(area.l, area.t, false);
    t.settle();
    let clean = t.o.notes.len();
    let pic = t.o.picture().unwrap();
    t.vk(VK_T, true, false);
    let acts = std::mem::take(&mut t.o.acts);
    t.check("Ctrl+T asks for the text", acts == [Act::Ocr]);
    t.o.read_begin();
    (0..30).for_each(|_| t.o.tick());
    t.look("14-text-looking", area.grow(150));
    t.whole("looking for the text");
    let lines = std::thread::spawn(move || crate::ocr::read(&pic)).join().unwrap().unwrap();
    t.check(&format!("the words have places in the picture, lines: {}", lines.len()), lines.len() >= 8 && lines.iter().flatten().all(|w| w.r.w() > 0 && w.r.and(&R::new(0, 0, area.w(), area.h())) == w.r));
    let (first, last) = (lines[0][0].clone(), lines[1].last().unwrap().clone());
    let two = crate::ocr::joined(&lines[..2].to_vec());
    t.o.read_done(lines);
    t.look("15-text", area.grow(150));
    t.whole("the words are lit");
    let all = t.o.words();
    let mid = |r: R| (area.l + (r.l + r.r) / 2, area.t + (r.t + r.b) / 2);
    let (a, b) = (mid(first.r), mid(last.r));
    t.drag(a, b);
    t.check(&format!("the mouse chose two lines: {:?}", t.o.words()), t.o.words() == two && two.len() < all.len());
    t.look("16-text-chosen", area.grow(150));
    t.whole("two lines are chosen");
    t.vk(VK_ESCAPE, false, false);
    t.check("Esc lets the words go and stays", !t.o.has_chosen() && t.o.reading());
    t.vk(VK_A, true, false);
    t.check("Ctrl+A takes all", t.o.has_chosen() && t.o.words() == all);
    t.vk(VK_ESCAPE, false, false);
    t.click(a.0, a.1);
    t.drag(a, (a.0 + 6, a.1));
    t.check("one word", t.o.words() == first.text);
    t.vk(VK_R, true, false);
    t.check("the word is hidden and is not copied", t.o.notes.len() == clean + 1 && !t.o.words().starts_with(&first.text) && t.o.words().len() < all.len());
    t.o.mouse_move(b.0, b.1, false);
    t.look("17-text-hidden", area.grow(150));
    t.whole("a word is hidden");
    t.vk(VK_Z, true, false);
    t.check("and given back by undo", t.o.notes.len() == clean && t.o.words() == all);
    t.vk(VK_C, true, false);
    let acts = std::mem::take(&mut t.o.acts);
    t.check("Ctrl+C copies the words", acts == [Act::Words]);
    t.o.right();
    let acts = std::mem::take(&mut t.o.acts);
    t.check("the right button asks for the menu", acts == [Act::TextMenu]);
    t.vk(VK_ESCAPE, false, false);
    t.check("Esc goes back to the drawing", !t.o.reading() && t.o.sel == Some(area));
    t.o.read_begin();
    t.o.read_done(vec![]);
    t.look("18-text-none", area.grow(150));
    t.button(Id::Back);
    t.whole("the light is back");
    let (table, plain, private) = crate::overlay::text::sample();
    t.check(&format!("columns are a table: {table:?}"), table.as_deref() == Some("Item\tPrice\nGreen tea\t120\nMilk\t45"));
    t.check("plain words are none", plain.is_none());
    t.check(&format!("a telephone, an address and a card are private, a date and a sum are not: {private}"), private == 3);
}

/// What has no overlay: the settings, the notice, the recogniser, the settings file.
fn others(t: &mut Test, g: &Gfx) {
    let keep = |t: &Test, name: &str, c: &Canvas| {
        // a see-through picture over grey, as over a desktop
        let px = c.pixels(|p| p.iter().map(|p| {
            let k = 255 - (p >> 24);
            (0..3).fold(0xFF000000, |o, i| o | ((p >> (8 * i) & 255) + 0x70 * k / 255).min(255) << (8 * i))
        }).collect());
        Pic { px, w: c.w, h: c.h }.write(&t.dir.join(name)).unwrap();
    };
    // the real screens, looked at and not kept
    let mut times = vec![];
    let mut alike = vec![];
    for _ in 0..5 {
        let started = Instant::now();
        let shot = capture::take(false).unwrap();
        times.push(format!("{:.0}", started.elapsed().as_secs_f64() * 1e3));
        // the same by one plain copy of everything: each monitor's pixels must lie in their places
        let plain = Dib::new(shot.w, shot.h).unwrap();
        unsafe {
            let screen = GetDC(None);
            BitBlt(plain.dc, 0, 0, shot.w, shot.h, Some(screen), shot.x, shot.y, SRCCOPY).unwrap();
            ReleaseDC(None, screen);
            _ = GdiFlush();
        }
        alike = shot.monitors.iter().map(|m| {
            let at = |x: i32, y: i32| (y * shot.w + x) as usize;
            let same = (m.all.t..m.all.b).flat_map(|y| (m.all.l..m.all.r).map(move |x| (x, y))).filter(|&(x, y)| (shot.px.px()[at(x, y)] ^ plain.px()[at(x, y)]) & 0xFFFFFF == 0).count();
            same as f32 / (m.all.w() * m.all.h()) as f32
        }).collect();
    }
    t.log.push(format!("     all the monitors taken, ms: {}", times.join(" ")));
    t.check(&format!("every monitor in its place, alike {alike:.3?}"), alike.iter().all(|a| *a > 0.8));

    let file = t.dir.join("home").join("settings.ini");
    _ = std::fs::remove_file(&file);
    let (mut set, first) = Settings::load(&file);
    t.check("the first start is known", first);
    set.jpeg = true;
    set.language = "en".into();
    (set.loupe, set.mono) = (false, true);
    set.folder = t.dir.join("Папка з пробілом");
    set.area = Hotkey { mods: 6, vk: 0x58 };
    set.save(&file);
    let (again, first) = Settings::load(&file);
    t.check("the settings came through writing and reading", !first && again == set);
    t.check("the name of a key", key_name(set.area) == "Ctrl+Shift+X");

    std::fs::write(&file, "ukrainian=1\nmono=1\nloupe=0\n").unwrap();
    let (old, _) = Settings::load(&file);
    t.check("the language chosen in 0.1 is kept", old.language == "uk" && old.mono && !old.loupe && old.windows);

    (set.language, set.jpeg) = ("uk".into(), false);
    let mut v = View { page: Page::Keys, set, taken: [false, true], auto: false, snip: true, lightshot: true, update: State::Available("0.2.0".into()), glass: true, over: Some(Item::Page(Page::Files)), focus: None, catching: None };
    v.set.loupe = true;
    v.set.folder = "D:\\Документи\\Дуже довгий шлях\\що не вміщується\\в рядок налаштувань цілком\\Знімки".into();
    let pages = [(Page::Keys, "keys"), (Page::Shot, "picture"), (Page::Files, "files"), (Page::General, "general"), (Page::About, "about")];
    for (page, name) in pages {
        v.page = page;
        v.focus = (page == Page::Files).then_some(Item::Notice);
        keep(t, &format!("20-settings-{name}-125.png"), &panel::draw(g, &v, 1.25).view);
    }
    crate::lang::set("en");
    v.set.language = "en".into();
    v.set.area = Hotkey { mods: 0, vk: PRINT };
    v.catching = Some(Item::Full);
    (v.set.loupe, v.set.windows, v.set.mono) = (false, false, true);
    v.update = State::Failed(Why::Network);
    for (page, name) in pages {
        v.page = page;
        keep(t, &format!("21-settings-{name}-en-100.png"), &panel::draw(g, &v, 1.0).view);
    }
    v.update = State::Loading(62);
    keep(t, "22-settings-loading.png", &panel::draw(g, &v, 1.25).view);
    crate::lang::set("uk");

    let lines = vec![
        Line::new(0, "", "OY Shot", "0.1.1"),
        Line::new(1, "area", "Знімок області", "Ctrl+Shift+X"),
        Line::new(2, "timer", "Область через 3 секунди", ""),
        Line::new(3, "monitor", "Весь екран у файл", "Shift+PrtScn"),
        Line::default(),
        Line { off: true, ..Line::new(4, "table", "Копіювати як таблицю", "Ctrl+C") },
        Line { main: true, ..Line::new(5, "update", "Оновити до 0.2.0", "") },
        Line { off: true, bar: Some(62), ..Line::new(5, "update", "Завантажую оновлення", "62 %") },
        Line::new(6, "power", "Вийти", ""),
    ];
    let size = menu::size(g, &lines, 1.25);
    keep(t, "23-menu.png", &menu::draw(g, &lines, size, 1.25, Some(1), 0, true));
    let many: Vec<Line> = (1..30).map(|i| Line { on: i == 9, ..Line::new(i, "", &format!("Мова {i}"), "") }).collect();
    let (w, h) = menu::size(g, &many, 1.25);
    t.check("a long list is longer than what is seen of it", h > 425);
    keep(t, "24-list.png", &menu::draw(g, &many, (w.max(190), 425), 1.25, Some(11), 160, true));

    for (what, ok) in update::selftest() {
        t.check(what, ok);
    }

    let thumb = desk(g);
    let pic = Pic { px: thumb.px.px().to_vec(), w: thumb.w, h: thumb.h };
    let cards = [
        Card { art: Art::Thumb(pic.thumb(168, 112)), title: "Знімок збережено".into(), text: "OY Shot 2026-12-24 15-30-12 з довгою назвою (2).png".into(), path: Some("x".into()) },
        Card { art: Art::Colour(0xFF287E85), title: "#287E85".into(), text: "Колір скопійовано".into(), path: None },
        Card { art: Art::Sign("ocr"), title: "Текст скопійовано".into(), text: "Рахунок за грудень 01.12.2026 Рядок 1 звичайним текстом".into(), path: None },
        Card { art: Art::Sign("warn"), title: "Файл не записано".into(), text: "Відмовлено в доступі. (os error 5)".into(), path: None },
    ];
    for (i, card) in cards.iter().enumerate() {
        keep(t, &format!("3{i}-notice.png"), &toast::draw(g, card, [1.25, 1.0][i % 2], (i == 0).then_some("folder")));
    }

    // letters of the usual size, as on a screen
    for (name, lines, bold) in [("uk", ["Рахунок за грудень", "Разом до сплати 12450 гривень"], false), ("en", ["Invoice number 2048", "Please check the total"], true)] {
        let c = Canvas::new(g, 460, 90).unwrap();
        c.pixels(|p| p.fill(0xFFFAFAF7));
        c.draw(|c| lines.iter().enumerate().for_each(|(i, l)| c.text(g, l, 16.0, 12.0 + 30.0 * i as f32, 15.0, bold, 0xFF2A2D33)));
        let pic = Pic { px: c.pixels(|p| p.to_vec()), w: 460, h: 90 };
        let started = Instant::now();
        let got = std::thread::spawn(move || crate::ocr::read(&pic)).join().unwrap().map_or_else(|e| e.to_string(), |l| crate::ocr::joined(&l));
        t.check(&format!("text read, {name}, in {:.0} ms: {got:?}", started.elapsed().as_secs_f64() * 1e3), got == lines.join("\n"));
    }
}
