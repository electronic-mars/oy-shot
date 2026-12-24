//! The frozen screen: choose an area, draw on it, send it off. Knows nothing of windows and
//! messages: it takes the mouse and the keys as plain calls, says what to repaint in `dirty` and
//! what to do in `acts`. The self-test drives it by the same calls.
pub mod text;

use std::rc::Rc;
use std::time::Instant;

use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR};
use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::capture::{Monitor, Shot};
use crate::gfx::{Canvas, Gfx, R, ink, rf, size_of};
use crate::lang::t;
use crate::output::Pic;
use crate::notes::{INKS, Note, P, Tool, blurred, straight};
use text::{Place, Text};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Copy,
    Save,
    SaveAs,
    Pin,
    Ocr,
    Share,
    /// The words found in the area: those chosen or all, the same as a table, their menu.
    Words,
    Table,
    TextMenu,
    Close,
    /// The clipboard's text into the text being typed.
    Paste,
    Colour(u32),
    /// Move the pointer by pixels.
    Nudge(i32, i32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Id {
    Tool(Tool),
    Ink(usize),
    Size(usize),
    Undo,
    Redo,
    Trash,
    /// A blur over the chosen words, or over addresses and telephones.
    Hide,
    /// From the words to the drawing.
    Back,
    Do(Act),
}

#[derive(Clone, PartialEq, Debug)]
enum Drag {
    None,
    /// A new area from its first corner.
    Area { x: i32, y: i32, moved: bool },
    Move { x: i32, y: i32, from: R },
    /// Edges by bits: left 1, top 2, right 4, bottom 8.
    Edge { bits: u8, from: R },
    Draw,
    Note { x: f32, y: f32, pts: Vec<P> },
    Grip(usize),
    Button(Id),
    Bar { x: i32, y: i32 },
    Words { x: i32, y: i32, from: Place, moved: bool },
}

struct Bar {
    /// Both islands together.
    r: R,
    /// The pieces of glass: the tools, the actions, the colours while something is drawn.
    cards: Vec<R>,
    s: f32,
    keys: Vec<(Id, R)>,
}

/// Everything over the picture that has a place, to know what to repaint when it changes.
#[derive(Clone, PartialEq)]
struct Marks {
    lit: R,
    framed: bool,
    label: R,
    size: (i32, i32),
    bar: R,
    bar_state: (Option<Id>, Option<Id>, Tool, Tool, usize, usize, bool, bool, usize),
    loupe: R,
    mouse: (i32, i32),
    hint: R,
    tip: R,
    picked: R,
}

pub struct Overlay {
    pub g: Rc<Gfx>,
    pub shot: Shot,
    pub view: Canvas,
    pub sel: Option<R>,
    pub notes: Vec<Note>,
    pub tool: Tool,
    pub ink: usize,
    pub size: usize,
    pub picked: Option<usize>,
    pub last: Option<R>,
    pub acts: Vec<Act>,
    pub dirty: Vec<R>,
    /// The note being typed and the caret's place in it, letters.
    pub typing: Option<(usize, usize)>,
    undo: Vec<Vec<Note>>,
    redo: Vec<Vec<Note>>,
    /// The drawings as they were when a drag or a typing began.
    before: Vec<Note>,
    draft: Option<Note>,
    drag: Drag,
    mouse: (i32, i32),
    hover: Option<R>,
    lit: [f32; 4],
    dim: f32,
    pub animate: bool,
    /// The magnifier with the colour is wanted.
    lens: bool,
    /// So is the window that lights up under the pointer.
    guess: bool,
    text: Option<Text>,
    /// Another number: the bar of the words is not as it was.
    stamp: usize,
    bar: Option<Bar>,
    bar_moved: (i32, i32),
    over: Option<Id>,
    over_since: Instant,
    tip: Option<Id>,
    seen: Option<Marks>,
    soft: Vec<(R, i32, Vec<u32>)>,
}

impl Overlay {
    pub fn new(g: Rc<Gfx>, shot: Shot, view: Canvas, mouse: (i32, i32), last: Option<R>, lens: bool, guess: bool) -> Overlay {
        let all = R::new(0, 0, shot.w, shot.h);
        let mut o = Overlay {
            g,
            shot,
            view,
            sel: None,
            notes: vec![],
            tool: Tool::Select,
            ink: 0,
            size: 1,
            picked: None,
            last,
            acts: vec![],
            dirty: vec![all],
            typing: None,
            undo: vec![],
            redo: vec![],
            before: vec![],
            draft: None,
            drag: Drag::None,
            mouse,
            hover: None,
            lit: [0.0; 4],
            dim: 1.0,
            animate: true,
            lens,
            guess,
            text: None,
            stamp: 0,
            bar: None,
            bar_moved: (0, 0),
            over: None,
            over_since: Instant::now(),
            tip: None,
            seen: None,
            soft: vec![],
        };
        o.hover = o.window_at(mouse.0, mouse.1);
        o.snap_lit();
        o.seen = Some(o.marks());
        o
    }

    fn all(&self) -> R {
        R::new(0, 0, self.shot.w, self.shot.h)
    }

    fn monitor_at(&self, x: i32, y: i32) -> &Monitor {
        let far = |m: &&Monitor| {
            let dx = (m.all.l - x).max(x - m.all.r + 1).max(0) as i64;
            let dy = (m.all.t - y).max(y - m.all.b + 1).max(0) as i64;
            dx * dx + dy * dy
        };
        self.shot.monitors.iter().min_by_key(far).unwrap()
    }

    /// The topmost window under a point, else its whole monitor; nothing if nobody asked to guess.
    fn window_at(&self, x: i32, y: i32) -> Option<R> {
        if !self.guess {
            return None;
        }
        self.shot.windows.iter().find(|r| r.has(x, y)).copied().or_else(|| Some(self.monitor_at(x, y).all))
    }

    fn scale(&self) -> f32 {
        let (x, y) = self.sel.map_or(self.mouse, |s| (s.r - 1, s.b - 1));
        self.monitor_at(x, y).scale
    }

    pub fn has_drawings(&self) -> bool {
        !self.notes.is_empty()
    }

    // ---------------------------------------------------------------- input

    pub fn mouse_move(&mut self, x: i32, y: i32, shift: bool) {
        let (x, y) = (x.clamp(0, self.shot.w - 1), y.clamp(0, self.shot.h - 1));
        self.mouse = (x, y);
        let p = (x as f32, y as f32);
        match self.drag.clone() {
            Drag::None => {
                if self.sel.is_none() {
                    self.hover = self.window_at(x, y);
                }
                let over = self.key_at(x, y);
                if over != self.over {
                    self.over = over;
                    self.over_since = Instant::now();
                    self.tip = None;
                }
            }
            Drag::Area { x: ax, y: ay, moved } => {
                if moved || (x - ax).abs() > 3 || (y - ay).abs() > 3 {
                    self.drag = Drag::Area { x: ax, y: ay, moved: true };
                    let mut r = R::span(ax, ay, x, y);
                    if shift {
                        let d = r.w().max(r.h());
                        r = R::span(ax, ay, if x < ax { ax - d } else { ax + d }, if y < ay { ay - d } else { ay + d });
                    }
                    // the pixel under the pointer counts in
                    self.sel = Some(R::new(r.l, r.t, r.r + 1, r.b + 1).and(&self.all()));
                    self.snap_lit();
                }
            }
            Drag::Move { x: ax, y: ay, from } => {
                self.sel = Some(from.shift(x - ax, y - ay).inside(&self.all()));
                self.snap_lit();
            }
            Drag::Edge { bits, from } => {
                let (mut l, mut t, mut r, mut b) = (from.l, from.t, from.r, from.b);
                if bits & 1 != 0 {
                    l = x
                }
                if bits & 2 != 0 {
                    t = y
                }
                if bits & 4 != 0 {
                    r = x + 1
                }
                if bits & 8 != 0 {
                    b = y + 1
                }
                let s = R::span(l, t, r, b);
                self.sel = Some(R::new(s.l, s.t, s.r.max(s.l + 1), s.b.max(s.t + 1)));
                self.snap_lit();
            }
            Drag::Draw => {
                let mut d = self.draft.take().unwrap();
                self.touch(&d);
                let first = d.pts[0];
                if d.kind == Tool::Pen || (d.kind == Tool::Marker && !shift) {
                    let q = *d.pts.last().unwrap();
                    if (p.0 - q.0).hypot(p.1 - q.1) > 2.0 {
                        d.pts.push(p);
                    }
                } else {
                    d.pts.truncate(1);
                    d.pts.push(if shift { straight(d.kind, first, p) } else { p });
                }
                self.touch(&d);
                self.draft = Some(d);
            }
            Drag::Note { x: ax, y: ay, pts } => {
                let i = self.picked.unwrap();
                self.touch_at(i);
                self.notes[i].pts = pts.iter().map(|q| (q.0 + p.0 - ax, q.1 + p.1 - ay)).collect();
                self.touch_at(i);
            }
            Drag::Grip(k) => {
                let i = self.picked.unwrap();
                self.touch_at(i);
                self.notes[i].move_grip(k, p);
                self.touch_at(i);
            }
            Drag::Button(_) => self.over = self.key_at(x, y),
            Drag::Words { x: ax, y: ay, from, moved } => self.text_drag(x, y, from, moved, (ax, ay)),
            Drag::Bar { x: ax, y: ay } => {
                self.bar_moved = (x - ax, y - ay);
            }
        }
        self.sync();
    }

    pub fn mouse_down(&mut self, x: i32, y: i32, double: bool) {
        self.mouse = (x, y);
        self.tip = None;
        let p = (x as f32, y as f32);
        let Some(sel) = self.sel else {
            self.drag = Drag::Area { x, y, moved: false };
            return self.sync();
        };
        if let Some(id) = self.key_at(x, y) {
            // a key acts on what is typed, as Enter would
            self.finish_typing();
            self.over = Some(id);
            self.drag = Drag::Button(id);
            return self.sync();
        }
        if self.on_bar(x, y) {
            self.drag = Drag::Bar { x: x - self.bar_moved.0, y: y - self.bar_moved.1 };
            return;
        }
        if self.reading() {
            return self.text_down(x, y, double);
        }
        let typed = self.typing.is_some();
        self.finish_typing();
        self.before = self.notes.clone();
        if let Some(k) = self.grip_at(p) {
            self.drag = Drag::Grip(k);
            return self.sync();
        }
        if let Some(bits) = self.edge_at(x, y) {
            self.drag = Drag::Edge { bits, from: sel };
            return self.sync();
        }
        if self.tool == Tool::Select {
            let hit = self.note_at(p);
            self.picked = hit;
            if let Some(i) = hit {
                if double && self.notes[i].kind == Tool::Text {
                    self.typing = Some((i, self.notes[i].text.chars().count()));
                } else {
                    self.drag = Drag::Note { x: p.0, y: p.1, pts: self.notes[i].pts.clone() };
                }
            } else if sel.has(x, y) {
                if double {
                    self.acts.push(Act::Copy);
                } else {
                    self.drag = Drag::Move { x, y, from: sel };
                }
            } else {
                self.drag = Drag::Area { x, y, moved: false };
            }
            return self.sync();
        }
        if !sel.has(x, y) {
            return self.sync();
        }
        let note = Note { kind: self.tool, ink: INKS[self.ink], size: self.size, scale: self.monitor_at(x, y).scale, pts: vec![p], text: String::new(), n: 0 };
        match self.tool {
            Tool::Text => {
                // a click past the text just typed only ends it
                if !typed {
                    let h = self.g.measure("Ag", note.text_px(), true).1;
                    self.notes.push(Note { pts: vec![(p.0, p.1 - (h / 2.0).round())], ..note });
                    self.typing = Some((self.notes.len() - 1, 0));
                }
            }
            Tool::Step => {
                let n = 1 + self.notes.iter().map(|n| n.n).max().unwrap_or(0);
                self.notes.push(Note { n, ..note });
                self.picked = Some(self.notes.len() - 1);
                self.touch_at(self.notes.len() - 1);
                self.drag = Drag::Note { x: p.0, y: p.1, pts: vec![p] };
            }
            _ => {
                self.picked = None;
                self.draft = Some(Note { pts: vec![p, p], ..note });
                self.drag = Drag::Draw;
            }
        }
        self.sync();
    }

    pub fn mouse_up(&mut self, x: i32, y: i32) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Area { moved: false, .. } => {
                if self.sel.is_none() {
                    self.sel = self.window_at(x, y);
                    self.snap_lit();
                }
            }
            Drag::Area { .. } => self.bar_moved = (0, 0),
            Drag::Draw => {
                if let Some(d) = self.draft.take() {
                    self.touch(&d);
                    if !d.is_nothing() {
                        self.notes.push(d);
                        self.commit();
                    }
                }
            }
            Drag::Note { .. } | Drag::Grip(_) => {
                self.commit();
                if self.tool == Tool::Step {
                    self.picked = None;
                }
            }
            Drag::Button(id) => {
                if self.key_at(x, y) == Some(id) {
                    self.press(id);
                }
            }
            _ => {}
        }
        self.mouse_move(x, y, false);
    }

    /// The right button: over the words their menu, else a step back.
    pub fn right(&mut self) {
        if self.reading() && !self.waits() { self.acts.push(Act::TextMenu) } else { self.back() }
    }

    /// A step back, as Esc.
    pub fn back(&mut self) {
        if self.reading() {
            self.drag = Drag::None;
            if self.has_chosen() { self.choose(None) } else { self.read_end() }
        } else if self.typing.is_some() {
            self.finish_typing();
        } else if self.drag != Drag::None {
            if let Some(d) = self.draft.take() {
                self.touch(&d);
            }
            if matches!(self.drag, Drag::Note { .. } | Drag::Grip(_)) {
                self.notes = std::mem::take(&mut self.before);
                self.replaced();
            }
            if matches!(self.drag, Drag::Area { .. }) {
                self.sel = None;
                self.hover = self.window_at(self.mouse.0, self.mouse.1);
            }
            self.drag = Drag::None;
        } else if self.picked.is_some() {
            self.picked = None;
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else {
            self.acts.push(Act::Close);
        }
        self.sync();
    }

    pub fn wheel(&mut self, up: bool) {
        if self.sel.is_some() && !self.reading() {
            let i = if up { (self.size + 1).min(2) } else { self.size.saturating_sub(1) };
            self.press(Id::Size(i));
            self.sync();
        }
    }

    /// A key; true if it was taken (then its letter must not be typed).
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        let k = VIRTUAL_KEY(vk);
        if k == VK_ESCAPE {
            self.back();
            return true;
        }
        if self.drag != Drag::None {
            return true;
        }
        if self.typing.is_some() && ctrl && vk as u8 == b'V' {
            self.acts.push(Act::Paste);
            return true;
        }
        if self.typing.is_some() && !(ctrl && matches!(vk as u8, b'C' | b'S')) {
            let taken = self.type_key(k, shift);
            self.sync();
            return taken;
        }
        if self.reading() {
            match (k, vk as u8, ctrl) {
                (VK_RETURN, _, _) | (_, b'C', true) if !self.words().is_empty() => self.acts.push(Act::Words),
                (_, b'A', true) => self.choose_all(),
                (_, b'R', true) => self.hide(),
                (_, b'T', true) => self.read_end(),
                (_, b'Z', true) => self.press(if shift { Id::Redo } else { Id::Undo }),
                (_, b'Y', true) => self.press(Id::Redo),
                _ => return false,
            }
            self.stamp += 1;
            self.sync();
            return true;
        }
        let far = if shift { 10 } else { 1 };
        let step = match k {
            VK_LEFT => Some((-far, 0)),
            VK_RIGHT => Some((far, 0)),
            VK_UP => Some((0, -far)),
            VK_DOWN => Some((0, far)),
            _ => None,
        };
        let Some(sel) = self.sel else {
            match (k, vk as u8, ctrl) {
                (_, b'A', true) | (VK_RETURN, _, _) => {
                    self.sel = Some(self.monitor_at(self.mouse.0, self.mouse.1).all);
                    self.snap_lit();
                }
                (_, b'R', false) if self.last.is_some() => {
                    self.sel = self.last;
                    self.snap_lit();
                }
                (_, b'C', _) if self.lens => {
                    let (x, y) = self.mouse;
                    self.acts.push(Act::Colour(self.shot.px.px()[(y * self.shot.w + x) as usize]));
                }
                _ => {
                    if let Some((dx, dy)) = step {
                        self.acts.push(Act::Nudge(dx, dy));
                    }
                }
            }
            self.sync();
            return true;
        };
        if let Some((dx, dy)) = step {
            if let Some(i) = self.picked {
                self.remember();
                self.touch_at(i);
                for q in &mut self.notes[i].pts {
                    *q = (q.0 + dx as f32, q.1 + dy as f32);
                }
                self.touch_at(i);
            } else if ctrl {
                let r = R::new(sel.l, sel.t, (sel.r + dx).max(sel.l + 1), (sel.b + dy).max(sel.t + 1));
                self.sel = Some(r.and(&self.all()));
            } else {
                self.sel = Some(sel.shift(dx, dy).inside(&self.all()));
            }
            self.snap_lit();
            self.sync();
            return true;
        }
        let id = match (k, vk as u8, ctrl) {
            (VK_RETURN, _, _) | (_, b'C', true) => Id::Do(Act::Copy),
            (_, b'S', true) if shift => Id::Do(Act::SaveAs),
            (_, b'S', true) => Id::Do(Act::Save),
            (_, b'P', true) => Id::Do(Act::Pin),
            (_, b'T', true) => Id::Do(Act::Ocr),
            (_, b'E', true) => Id::Do(Act::Share),
            (_, b'Z', true) if shift => Id::Redo,
            (_, b'Z', true) => Id::Undo,
            (_, b'Y', true) => Id::Redo,
            (_, b'A', true) => {
                self.sel = Some(self.monitor_at(sel.l, sel.t).all);
                self.bar_moved = (0, 0);
                self.snap_lit();
                self.sync();
                return true;
            }
            (VK_DELETE | VK_BACK, _, _) => Id::Trash,
            (_, n @ b'1'..=b'6', false) => Id::Ink((n - b'1') as usize),
            (_, c, false) => match TOOLS.iter().find(|t| t.2 == c as char) {
                Some(t) => Id::Tool(t.0),
                None => return false,
            },
            _ => return false,
        };
        self.press(id);
        self.sync();
        true
    }

    /// A letter typed into a text.
    pub fn letter(&mut self, c: char) {
        if c < ' ' || c == '\x7F' {
            return;
        }
        let Some((i, at)) = self.typing else { return };
        self.touch_at(i);
        insert(&mut self.notes[i].text, at, c);
        self.typing = Some((i, at + 1));
        self.touch_at(i);
        self.sync();
    }

    fn type_key(&mut self, k: VIRTUAL_KEY, shift: bool) -> bool {
        let (i, at) = self.typing.unwrap();
        self.touch_at(i);
        let n = self.notes[i].text.chars().count();
        let to = match k {
            VK_RETURN if shift => {
                insert(&mut self.notes[i].text, at, '\n');
                at + 1
            }
            VK_RETURN => {
                self.finish_typing();
                return true;
            }
            VK_BACK if at > 0 => {
                remove(&mut self.notes[i].text, at - 1);
                at - 1
            }
            VK_DELETE if at < n => {
                remove(&mut self.notes[i].text, at);
                at
            }
            VK_LEFT => at.saturating_sub(1),
            VK_RIGHT => (at + 1).min(n),
            VK_HOME => 0,
            VK_END => n,
            _ => return false,
        };
        self.typing = Some((i, to));
        self.touch_at(i);
        true
    }

    pub fn finish_typing(&mut self) {
        let Some((i, _)) = self.typing.take() else { return };
        self.touch_at(i);
        if self.notes[i].is_nothing() {
            self.notes.remove(i);
            self.picked = None;
        }
        self.commit();
    }

    /// The end of a drag or a typing: a step to undo, if anything came of it.
    fn commit(&mut self) {
        if self.notes != self.before {
            self.undo.push(std::mem::take(&mut self.before));
            self.redo.clear();
        }
    }

    pub fn press(&mut self, id: Id) {
        match id {
            Id::Tool(k) => {
                self.finish_typing();
                self.tool = k;
                self.picked = None;
            }
            Id::Ink(i) => {
                self.ink = i;
                self.restyle(|n| n.ink = INKS[i]);
            }
            Id::Size(i) => {
                self.size = i;
                self.restyle(|n| n.size = i);
            }
            Id::Undo => {
                self.finish_typing();
                if let Some(old) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.notes, old));
                    self.replaced();
                }
            }
            Id::Redo => {
                if let Some(new) = self.redo.pop() {
                    self.undo.push(std::mem::replace(&mut self.notes, new));
                    self.replaced();
                }
            }
            Id::Trash => {
                if let Some(i) = self.picked.take() {
                    self.remember();
                    self.touch_at(i);
                    self.notes.remove(i);
                }
            }
            Id::Hide => self.hide(),
            Id::Back => self.read_end(),
            Id::Do(a) => {
                self.finish_typing();
                self.acts.push(a);
            }
        }
    }

    /// A colour or a size for the chosen drawing or the text being typed.
    fn restyle(&mut self, f: impl Fn(&mut Note)) {
        let Some(i) = self.typing.map(|t| t.0).or(self.picked) else { return };
        let mut new = self.notes[i].clone();
        f(&mut new);
        if new != self.notes[i] {
            if self.typing.is_none() {
                self.remember();
            }
            self.touch_at(i);
            self.notes[i] = new;
            self.touch_at(i);
        }
    }

    fn remember(&mut self) {
        self.undo.push(self.notes.clone());
        self.redo.clear();
    }

    fn replaced(&mut self) {
        self.picked = None;
        self.dirty.push(self.sel.unwrap_or(self.all()));
    }

    // ---------------------------------------------------------------- what is where

    fn note_at(&self, p: P) -> Option<usize> {
        (0..self.notes.len()).rev().find(|&i| self.notes[i].hit(&self.g, p.0, p.1))
    }

    fn grip_at(&self, p: P) -> Option<usize> {
        let n = &self.notes[self.picked?];
        let d = 9.0 * n.scale;
        n.grips().iter().position(|q| (q.0 - p.0).abs() < d && (q.1 - p.1).abs() < d)
    }

    /// The edges of the area under a point, as bits.
    fn edge_at(&self, x: i32, y: i32) -> Option<u8> {
        let s = self.sel?;
        let d = (7.0 * self.scale()) as i32;
        // a small area keeps a middle to take it by
        let (dx, dy) = (d.min(s.w() / 3).max(2), d.min(s.h() / 3).max(2));
        if !s.grow(d).has(x, y) {
            return None;
        }
        let mut bits = 0;
        if x < s.l + dx {
            bits |= 1
        } else if x >= s.r - dx {
            bits |= 4
        }
        if y < s.t + dy {
            bits |= 2
        } else if y >= s.b - dy {
            bits |= 8
        }
        (bits != 0).then_some(bits)
    }

    fn key_at(&self, x: i32, y: i32) -> Option<Id> {
        self.bar.as_ref()?.keys.iter().find(|k| k.1.has(x, y)).map(|k| k.0)
    }

    fn on_bar(&self, x: i32, y: i32) -> bool {
        self.bar.as_ref().is_some_and(|b| b.cards.iter().any(|c| c.has(x, y)))
    }

    pub fn key_rect(&self, id: Id) -> Option<R> {
        self.bar.as_ref()?.keys.iter().find(|k| k.0 == id).map(|k| k.1)
    }

    pub fn cursor(&self) -> PCWSTR {
        let (x, y) = self.mouse;
        let edge = |bits| match bits {
            1 | 4 => IDC_SIZEWE,
            2 | 8 => IDC_SIZENS,
            3 | 12 => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        };
        match self.drag {
            Drag::Edge { bits, .. } => return edge(bits),
            Drag::Move { .. } | Drag::Note { .. } => return IDC_SIZEALL,
            Drag::Area { .. } | Drag::Draw | Drag::Grip(_) => return IDC_CROSS,
            _ => {}
        }
        let Some(sel) = self.sel else { return IDC_CROSS };
        if self.on_bar(x, y) {
            return if self.key_at(x, y).is_some() { IDC_HAND } else { IDC_ARROW };
        }
        if self.reading() {
            return if self.on_words(x, y) || matches!(self.drag, Drag::Words { .. }) { IDC_IBEAM } else { IDC_ARROW };
        }
        let p = (x as f32, y as f32);
        if self.grip_at(p).is_some() {
            return IDC_CROSS;
        }
        if let Some(bits) = self.edge_at(x, y) {
            return edge(bits);
        }
        match self.tool {
            Tool::Select if self.note_at(p).is_some() || sel.has(x, y) => IDC_SIZEALL,
            Tool::Select => IDC_CROSS,
            _ if !sel.has(x, y) => IDC_ARROW,
            Tool::Text => IDC_IBEAM,
            _ => IDC_CROSS,
        }
    }

    // ---------------------------------------------------------------- repainting

    fn touch(&mut self, n: &Note) {
        let r = n.bounds(&self.g).grow((12.0 * n.scale) as i32);
        self.dirty.push(r);
    }
    fn touch_at(&mut self, i: usize) {
        let n = self.notes[i].clone();
        self.touch(&n);
    }

    fn lit_target(&self) -> R {
        self.sel.or(self.hover).unwrap_or_default()
    }
    fn lit_now(&self) -> R {
        let l = self.lit.map(|v| v.round() as i32);
        R::new(l[0], l[1], l[2], l[3])
    }
    fn snap_lit(&mut self) {
        let r = self.lit_target();
        self.lit = [r.l as f32, r.t as f32, r.r as f32, r.b as f32];
    }

    /// Something still moves or waits: call `tick` in a few milliseconds.
    pub fn busy(&self) -> bool {
        self.dim < 1.0 || self.waits() || self.lit_now() != self.lit_target() || (self.over.is_some() && self.tip.is_none() && self.drag == Drag::None)
    }

    pub fn tick(&mut self) {
        if self.dim < 1.0 {
            self.dim = (self.dim + 0.2).min(1.0);
            self.dirty.push(self.all());
        }
        let to = self.lit_target();
        let to = [to.l as f32, to.t as f32, to.r as f32, to.b as f32];
        for i in 0..4 {
            let d = to[i] - self.lit[i];
            self.lit[i] = if d.abs() < 1.5 || !self.animate { to[i] } else { self.lit[i] + d * 0.4 };
        }
        self.text_tick();
        if self.over.is_some() && self.drag == Drag::None && self.over_since.elapsed().as_millis() > 380 {
            self.tip = self.over;
        }
        self.sync();
    }

    /// Start dark-free and fade in.
    pub fn fade_in(&mut self) {
        if self.animate {
            self.dim = 0.4;
        }
    }

    fn sync(&mut self) {
        self.lay_bar();
        if self.sel.is_some() {
            self.hover = None;
            if !matches!(self.drag, Drag::None) || !self.animate {
                self.snap_lit();
            }
        }
        let new = self.marks();
        let old = self.seen.replace(new.clone()).unwrap();
        let d = &mut self.dirty;
        // the glass takes its light from what lies behind it
        let light = new.lit != old.lit;
        if light || new.framed != old.framed {
            // only the strips the edges went over; the middle and the outside stay
            let (a, b) = (old.lit, new.lit);
            let all = a.or(&b).grow(8 * 2);
            if a.empty() || b.empty() || !a.hits(&b) {
                d.push(a.grow(16));
                d.push(b.grow(16));
            } else {
                for r in [
                    R::new(a.l.min(b.l) - 16, all.t, a.l.max(b.l) + 16, all.b),
                    R::new(a.r.min(b.r) - 16, all.t, a.r.max(b.r) + 16, all.b),
                    R::new(all.l, a.t.min(b.t) - 16, all.r, a.t.max(b.t) + 16),
                    R::new(all.l, a.b.min(b.b) - 16, all.r, a.b.max(b.b) + 16),
                ] {
                    d.push(r);
                }
            }
        }
        for (a, b, changed) in [
            (old.label, new.label, old.size != new.size),
            (old.bar, new.bar, light || old.bar_state != new.bar_state),
            (old.loupe, new.loupe, light || old.mouse != new.mouse),
            (old.hint, new.hint, light),
            (old.tip, new.tip, false),
            (old.picked, new.picked, false),
        ] {
            if a != b || changed {
                d.push(a);
                d.push(b);
            }
        }
        d.retain(|r| !r.empty());
    }

    fn marks(&self) -> Marks {
        let lit = self.lit_now();
        Marks {
            lit,
            framed: self.sel.is_some(),
            label: self.sel.map(|s| self.label(&s)).unwrap_or_default(),
            size: self.sel.map(|s| (s.w(), s.h())).unwrap_or_default(),
            bar: self.bar.as_ref().map(|b| b.cards.iter().fold(b.r, |a, c| a.or(c)).grow((SHADE * b.s) as i32)).unwrap_or_default(),
            bar_state: (
                self.over,
                if let Drag::Button(id) = self.drag { Some(id) } else { None },
                self.tool,
                self.shown_kind(),
                self.shown_ink(),
                self.shown_size(),
                self.undo.is_empty(),
                self.redo.is_empty(),
                self.stamp,
            ),
            loupe: self.loupe().unwrap_or_default(),
            mouse: self.mouse,
            hint: self.hint().map(|h| h.0.grow(20)).unwrap_or_default(),
            tip: self.tip_at().map(|h| h.0.grow(8)).unwrap_or_default(),
            picked: self.picked.map(|i| self.notes[i].bounds(&self.g).grow((14.0 * self.notes[i].scale) as i32)).unwrap_or_default(),
        }
    }

    // ---------------------------------------------------------------- places of the cards

    fn choosing(&self) -> bool {
        self.sel.is_none() || matches!(self.drag, Drag::Area { .. } | Drag::Edge { .. })
    }

    /// The size of the area, over its top left corner.
    fn label(&self, s: &R) -> R {
        let m = self.monitor_at(s.l, s.t);
        let k = m.scale;
        let (w, h) = ((self.g.measure(&size_text(s), 13.0 * k, false).0 + 16.0 * k) as i32, (24.0 * k) as i32);
        let up = R::new(s.l, s.t - h - (8.0 * k) as i32, s.l + w, s.t - (8.0 * k) as i32);
        let free = up.t >= m.all.t && !self.bar.as_ref().is_some_and(|b| b.cards.iter().any(|c| c.hits(&up)));
        if !free && s.h() < 3 * h {
            // it would hide a small area: beside it
            return up.shift(s.w() + (10.0 * k) as i32, s.t - up.t).inside(&m.all);
        }
        if free { up.inside(&m.all) } else { up.shift((8.0 * k) as i32, h + (14.0 * k) as i32).inside(&m.all) }
    }

    fn loupe(&self) -> Option<R> {
        if !self.lens || !self.choosing() {
            return None;
        }
        let (x, y) = self.mouse;
        let m = self.monitor_at(x, y);
        let s = m.scale;
        let (w, h, d) = ((LENS * cell(s) + 2 * pad(s)), LENS * cell(s) + 2 * pad(s) + (40.0 * s) as i32, (22.0 * s) as i32);
        let l = if x + d + w + 8 <= m.all.r { x + d } else { x - d - w };
        let t = if y + d + h + 8 <= m.all.b { y + d } else { y - d - h };
        Some(R::new(l, t, l + w, t + h))
    }

    /// What can be done before an area is chosen: its card and the parts of its line.
    fn hint(&self) -> Option<(R, Vec<(bool, &'static str)>, f32)> {
        if self.sel.is_some() || self.drag != Drag::None {
            return None;
        }
        let m = self.monitor_at(self.mouse.0, self.mouse.1);
        let s = m.scale;
        let first = if self.guess { t("Виділіть область або клацніть вікно", "Drag an area or click a window") } else { t("Виділіть область", "Drag an area") };
        let mut parts = vec![(false, first)];
        parts.push((true, "Enter"));
        parts.push((false, t("весь екран", "whole screen")));
        if self.last.is_some() {
            parts.push((true, "R"));
            parts.push((false, t("минула область", "last area")));
        }
        if self.lens {
            parts.push((true, "C"));
            parts.push((false, t("колір", "colour")));
        }
        parts.push((true, "Esc"));
        parts.push((false, t("вихід", "exit")));
        let w: f32 = parts.iter().map(|p| hint_part(&self.g, p, s)).sum::<f32>() + 22.0 * s;
        let (w, h) = (w as i32, (34.0 * s) as i32);
        let l = m.all.l + (m.all.w() - w) / 2;
        let top = m.all.t + (24.0 * s) as i32;
        let r = R::new(l, top, l + w, top + h);
        let near = r.grow((60.0 * s) as i32).has(self.mouse.0, self.mouse.1);
        Some((if near { r.shift(0, m.all.h() - h - (110.0 * s) as i32) } else { r }, parts, s))
    }

    fn tip_at(&self) -> Option<(R, String, &'static str, f32)> {
        let id = self.tip?;
        let bar = self.bar.as_ref()?;
        let key = self.key_rect(id)?;
        let (_, keys) = words(id);
        // a key with its name on it needs only the keys that do the same
        let name = match id {
            Id::Do(Act::Words | Act::Table) => return None,
            Id::Hide if !self.has_chosen() => t("Пошта, телефони, номери карток", "Mail, telephones, card numbers").to_string(),
            _ => self.name(id),
        };
        let s = bar.s;
        let mut w = self.g.measure(&name, 12.0 * s, false).0 + 20.0 * s;
        if !keys.is_empty() {
            w += self.g.measure(keys, 11.0 * s, false).0 + 10.0 * s;
        }
        let (w, h) = (w as i32, (28.0 * s) as i32);
        let m = self.monitor_at(bar.r.l, bar.r.t);
        let l = (key.l + key.r - w) / 2;
        // under the piece of glass its key is on
        let on = bar.cards.iter().find(|c| c.hits(&key))?;
        let below = R::new(l, on.b + (6.0 * s) as i32, l + w, on.b + (6.0 * s) as i32 + h);
        let r = if below.b <= m.all.b { below } else { below.shift(0, -(on.h() + h + (12.0 * s) as i32)) };
        Some((r.inside(&m.all), name, keys, s))
    }

    fn lay_bar(&mut self) {
        self.bar = None;
        let Some(sel) = self.sel else { return };
        if matches!(self.drag, Drag::Area { .. } | Drag::Edge { .. } | Drag::Move { .. }) {
            return;
        }
        let m = self.monitor_at(sel.r - 1, sel.b - 1).clone();
        let s = m.scale;
        let d = |v: f32| (v * s).round() as i32;
        let (cell, rim, gap, split) = (d(28.0), d(3.0), d(8.0), d(11.0));
        let h = cell + 2 * rim;
        let mut keys = vec![];
        let mut x = rim;
        let mut put = |id, w: i32, x: &mut i32| {
            keys.push((id, R::new(*x, rim, *x + w, rim + cell)));
            *x += w;
        };
        if self.reading() {
            return self.lay_text_bar(&sel, &m);
        }
        for t in TOOLS {
            put(Id::Tool(t.0), cell, &mut x);
        }
        x += split;
        put(Id::Undo, cell, &mut x);
        put(Id::Redo, cell, &mut x);
        let tools = R::new(0, 0, x + rim, h);
        x = tools.r + gap + rim;
        put(Id::Do(Act::Copy), (self.g.measure(words(Id::Do(Act::Copy)).0.as_str(), 14.0 * s, false).0 + 24.0 * s) as i32, &mut x);
        x += rim;
        for a in [Act::Save, Act::SaveAs, Act::Pin, Act::Ocr, Act::Share] {
            put(Id::Do(a), cell, &mut x);
        }
        x += split;
        put(Id::Do(Act::Close), cell, &mut x);
        let doing = R::new(tools.r + gap, 0, x + rim, h);

        // the colours have their place between the area and the bar
        let strip = d(32.0);
        let room = m.all.grow(-gap);
        let (at, mut under) = self.bar_place(&sel, &room, doing.r, h, d(56.0), gap);
        for k in &mut keys {
            k.1 = k.1.shift(at.l, at.t);
        }
        let mut cards = vec![tools.shift(at.l, at.t), doing.shift(at.l, at.t)];
        let kind = self.shown_kind();
        if kind != Tool::Select {
            let (dot, dash, edge) = (d(23.0), d(21.0), d(6.5));
            let inks = if kind == Tool::Blur { 0 } else { INKS.len() as i32 };
            let part = if inks > 0 { d(10.0) } else { 0 };
            let bin = if self.picked.is_some() { split + cell } else { 0 };
            let w = 2 * edge + inks * dot + part + 3 * dash + bin;
            let tool = keys.iter().find(|k| k.0 == Id::Tool(self.tool)).unwrap().1;
            under = if under { at.b + gap + strip <= room.b } else { at.t - gap - strip < room.t };
            let t = if under { at.b + gap } else { at.t - gap - strip };
            let l = (tool.l + tool.r - w) / 2;
            let card = R::new(l, t, l + w, t + strip).inside(&room);
            for i in 0..inks {
                let l = card.l + edge + i * dot;
                keys.push((Id::Ink(i as usize), R::new(l, card.t, l + dot, card.b)));
            }
            for i in 0..3 {
                let l = card.l + edge + inks * dot + part + i * dash;
                keys.push((Id::Size(i as usize), R::new(l, card.t, l + dash, card.b)));
            }
            if bin > 0 {
                let t = card.t + (strip - cell) / 2;
                keys.push((Id::Trash, R::new(card.r - edge - cell, t, card.r - edge, t + cell)));
            }
            cards.push(card);
        }
        self.bar = Some(Bar { r: at, cards, s, keys });
    }

    /// By the area: under it, over it (then true), or on its foot when there is no room outside.
    fn bar_place(&self, sel: &R, room: &R, w: i32, h: i32, away: i32, gap: i32) -> (R, bool) {
        let l = (sel.l + sel.r - w) / 2;
        let mut at = R::new(l, sel.b + away, l + w, sel.b + away + h);
        let mut under = false;
        if at.b > room.b {
            under = true;
            at = at.shift(0, sel.t - away - h - at.t);
            if at.t < room.t {
                under = false;
                at = at.shift(0, sel.b.min(room.b) - h - gap - at.t);
            }
        }
        (at.shift(self.bar_moved.0, self.bar_moved.1).inside(room), under)
    }

    /// The bar over the words found: keys with their names on them.
    fn lay_text_bar(&mut self, sel: &R, m: &Monitor) {
        let s = m.scale;
        let d = |v: f32| (v * s).round() as i32;
        let (cell, rim, gap) = (d(28.0), d(3.0), d(8.0));
        let (mut keys, mut x) = (vec![], rim);
        let mut put = |id, w: i32| {
            keys.push((id, R::new(x, rim, x + w, rim + cell)));
            x += w + d(2.0);
        };
        let all = self.text_keys();
        if all.is_empty() {
            put(Id::Back, self.g.measure(self.text_word(), 14.0 * s, false).0 as i32 + d(52.0));
        } else {
            for (id, _) in all {
                put(id, self.g.measure(&self.name(id), 14.0 * s, false).0 as i32 + d(42.0));
            }
            x += d(9.0);
            keys.push((Id::Back, R::new(x, rim, x + cell, rim + cell)));
            x += cell + d(2.0);
        }
        let room = m.all.grow(-gap);
        let (at, _) = self.bar_place(sel, &room, x + rim - d(2.0), cell + 2 * rim, d(12.0), gap);
        for k in &mut keys {
            k.1 = k.1.shift(at.l, at.t);
        }
        self.bar = Some(Bar { r: at, cards: vec![at], s, keys });
    }

    /// A key's name as it stands now: over the words some keys change theirs.
    fn name(&self, id: Id) -> String {
        match id {
            Id::Do(Act::Words) if self.has_chosen() => t("Копіювати виділене", "Copy selected").into(),
            Id::Hide if self.has_chosen() => t("Приховати виділене", "Hide selected").into(),
            _ => words(id).0,
        }
    }

    /// The kind of the drawing the colours are for; Select: there is none.
    fn shown_kind(&self) -> Tool {
        self.typing.map(|t| t.0).or(self.picked).map_or(self.tool, |i| self.notes[i].kind)
    }
    fn shown_ink(&self) -> usize {
        let of = self.typing.map(|t| t.0).or(self.picked).map(|i| self.notes[i].ink);
        of.and_then(|c| INKS.iter().position(|i| *i == c)).unwrap_or(self.ink)
    }
    fn shown_size(&self) -> usize {
        self.typing.map(|t| t.0).or(self.picked).map_or(self.size, |i| self.notes[i].size)
    }

    // ---------------------------------------------------------------- painting

    /// Everything in `dirty` painted into the view; gives back what to show.
    pub fn paint(&mut self) -> Vec<R> {
        let all = self.all();
        let mut todo: Vec<R> = vec![];
        for r in std::mem::take(&mut self.dirty) {
            let mut r = r.and(&all);
            if r.empty() {
                continue;
            }
            // rectangles that share much are cheaper as one
            while let Some(i) = todo.iter().position(|o| {
                let u = o.or(&r);
                area(&u) <= area(o) + area(&r)
            }) {
                r = r.or(&todo.swap_remove(i));
            }
            todo.push(r);
        }
        for r in &todo {
            self.paint_part(r);
        }
        todo
    }

    fn paint_part(&mut self, r: &R) {
        let lit = self.lit_now();
        self.soften();
        let k = self.light();
        let w = self.shot.w as usize;
        self.view.pixels(|out| {
            compose(out, self.shot.px.px(), w, r, &lit, k);
            for (area, _, px) in &self.soft {
                let c = area.and(&lit).and(r);
                if c.empty() {
                    continue;
                }
                for y in c.t..c.b {
                    let from = ((y - area.t) * area.w() + c.l - area.l) as usize;
                    let to = y as usize * w + c.l as usize;
                    let n = c.w() as usize;
                    out[to..to + n].copy_from_slice(&px[from..from + n]);
                }
            }
        });
        let me = &*self;
        me.view.draw(|c| unsafe {
            c.rt.PushAxisAlignedClip(&r.f(), D2D1_ANTIALIAS_MODE_ALIASED);
            if me.sel.is_some() {
                c.clip(&lit);
                for n in me.notes.iter().chain(&me.draft) {
                    if n.bounds(&me.g).grow(8).hits(r) {
                        n.paint(c, &me.g);
                    }
                }
                c.unclip();
            }
            if !me.reading() {
                me.paint_over(c, r, &lit);
            }
            c.rt.PopAxisAlignedClip();
        });
        if me.reading() {
            me.view.pixels(|p| me.paint_veil(p, r));
            me.view.draw(|c| {
                c.clip(r);
                me.paint_chosen(c);
                me.paint_over(c, r, &lit);
                c.unclip();
            });
        }
    }

    /// Everything that is not in the picture.
    fn paint_over(&self, c: &Canvas, r: &R, lit: &R) {
        self.paint_frame(c, lit);
        self.paint_picked(c);
        self.paint_hint(c, r);
        self.paint_label(c);
        self.paint_bar(c, r);
        self.paint_loupe(c, r);
        self.paint_tip(c);
    }

    /// The blurred parts, worked out once for each place and strength.
    fn soften(&mut self) {
        let want: Vec<(R, i32)> = self
            .notes
            .iter()
            .chain(&self.draft)
            .filter(|n| n.kind == Tool::Blur)
            .map(|n| (n.area().and(&self.all()), n.cell()))
            .filter(|(r, _)| !r.empty())
            .collect();
        self.soft.retain(|s| want.contains(&(s.0, s.1)));
        for (r, cell) in want {
            if !self.soft.iter().any(|s| (s.0, s.1) == (r, cell)) {
                let px = blurred(self.shot.px.px(), self.shot.w, &r, cell);
                self.soft.push((r, cell, px));
            }
        }
    }

    fn paint_frame(&self, c: &Canvas, lit: &R) {
        if lit.empty() {
            return;
        }
        let s = self.monitor_at((lit.l + lit.r) / 2, (lit.t + lit.b) / 2).scale;
        if self.sel.is_none() {
            return c.edge(lit.f(), 0.0, (2.0 * s).round(), 0xFFFFFFFF);
        }
        // the line lies outside the area: it never covers what will be saved
        let w = (1.5 * s).round().max(1.0);
        let o = rf(lit.l as f32 - w, lit.t as f32 - w, lit.r as f32 + w, lit.b as f32 + w);
        c.edge(o, 0.0, w, 0xFFFFFFFF);
        if self.reading() || matches!(self.drag, Drag::Draw | Drag::Note { .. } | Drag::Grip(_)) {
            return;
        }
        let (l, t, r, b) = (o.left + w / 2.0, o.top + w / 2.0, o.right - w / 2.0, o.bottom - w / 2.0);
        let (mx, my) = ((l + r) / 2.0, (t + b) / 2.0);
        let mut at = vec![(l, t), (r, t), (l, b), (r, b)];
        if r - l > 60.0 * s {
            at.extend([(mx, t), (mx, b)]);
        }
        if b - t > 60.0 * s {
            at.extend([(l, my), (r, my)]);
        }
        for (x, y) in at {
            let d = (4.0 * s).round();
            let k = rf((x - d).round(), (y - d).round(), (x + d).round(), (y + d).round());
            c.fill(k, 2.0 * s, 0xFFFFFFFF);
            c.edge(k, 2.0 * s, 1.0, 0xFF555555);
        }
    }

    fn paint_picked(&self, c: &Canvas) {
        if let Some((i, at)) = self.typing {
            let n = &self.notes[i];
            let l = n.layout(&self.g);
            let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
            let units: usize = n.text.chars().take(at).map(char::len_utf16).sum();
            unsafe { _ = l.HitTestTextPosition(units as u32, false, &mut x, &mut y, &mut m) };
            let (w, h) = size_of(&l);
            let (px, py, s) = (n.pts[0].0, n.pts[0].1, n.scale);
            let line = (2.0 * s).round();
            c.edge(rf(px - 6.0 * s, py - 3.0 * s, px + w.max(12.0 * s) + 7.0 * s, py + h + 3.0 * s), 4.0 * s, s.round(), 0xB3EDEAE3);
            let caret = rf(px + x, py + y, px + x + line, py + y + m.height.max(h));
            c.fill(rf(caret.left - s, caret.top - s, caret.right + s, caret.bottom + s), 0.0, 0xD9000000);
            c.fill(caret, 0.0, 0xFFFFFFFF);
            return;
        }
        let Some(i) = self.picked else { return };
        let n = &self.notes[i];
        let s = n.scale;
        let b = n.bounds(&self.g).grow((4.0 * s) as i32).f();
        unsafe {
            c.rt.DrawRectangle(&b, c.brush(0xD9000000), 2.0 * s, None);
            c.rt.DrawRectangle(&b, c.brush(0xFFEDEAE3), s, &self.g.dash);
        }
        for (x, y) in n.grips() {
            c.dot(x, y, 5.0 * s, 0xD9000000);
            c.dot(x, y, 4.0 * s, 0xFFFFFFFF);
        }
    }

    fn paint_label(&self, c: &Canvas) {
        let Some(s) = self.sel else { return };
        let r = self.label(&s);
        let k = self.monitor_at(s.l, s.t).scale;
        c.fill(r.f(), 5.0 * k, ink::CARD);
        c.text_mid(&self.g, &size_text(&s), (r.l + r.r) as f32 / 2.0, (r.t + r.b) as f32 / 2.0, 13.0 * k, false, ink::TX);
    }

    fn paint_hint(&self, c: &Canvas, part: &R) {
        let Some((r, parts, s)) = self.hint() else { return };
        if !r.grow(20).hits(part) {
            return;
        }
        c.shadow(r.f(), 8.0 * s, 10.0 * s, 3.0 * s, 0.3);
        self.glass(c, &r, s);
        let (mut x, mid) = (r.l as f32 + 14.0 * s, (r.t + r.b) as f32 / 2.0);
        for p in &parts {
            let w = hint_part(&self.g, p, s);
            if p.0 {
                let k = rf(x + 6.0 * s, mid - 11.0 * s, x + w - 6.0 * s, mid + 11.0 * s);
                c.fill(k, 4.0 * s, ink::CHIP);
                c.text_mid(&self.g, p.1, (k.left + k.right) / 2.0, mid, 13.0 * s, false, ink::TX);
            } else {
                let h = self.g.measure(p.1, 13.0 * s, false).1;
                c.text(&self.g, p.1, x, mid - h / 2.0, 13.0 * s, false, ink::TX);
            }
            x += w;
        }
    }

    fn paint_loupe(&self, c: &Canvas, part: &R) {
        let Some(r) = self.loupe() else { return };
        if !r.hits(part) {
            return;
        }
        let (mx, my) = self.mouse;
        let s = self.monitor_at(mx, my).scale;
        let (n, cell, pad) = (LENS, cell(s), pad(s));
        let src = self.shot.px.px();
        let mut px = Vec::with_capacity((n * n) as usize);
        for y in my - n / 2..=my + n / 2 {
            for x in mx - n / 2..=mx + n / 2 {
                px.push(if self.all().has(x, y) { src[(y * self.shot.w + x) as usize] } else { ink::BG });
            }
        }
        self.glass(c, &r, s);
        let lens = R::new(r.l + pad, r.t + pad, r.l + pad + n * cell, r.t + pad + n * cell);
        c.magnify(&px, n as u32, n as u32, lens.f(), 4.0 * s);
        // a cross through the middle pixel, that pixel framed
        let mid = R::new(lens.l + n / 2 * cell, lens.t + n / 2 * cell, lens.l + (n / 2 + 1) * cell, lens.t + (n / 2 + 1) * cell);
        for bar in [R::new(lens.l, mid.t, mid.l, mid.b), R::new(mid.r, mid.t, lens.r, mid.b), R::new(mid.l, lens.t, mid.r, mid.t), R::new(mid.l, mid.b, mid.r, lens.b)] {
            c.fill(bar.f(), 0.0, 0x66808080);
        }
        c.edge(mid.grow(2).f(), 0.0, 1.0, 0xFF000000);
        c.edge(mid.grow(1).f(), 0.0, 1.0, 0xFFFFFFFF);
        let colour = src[(my * self.shot.w + mx) as usize];
        let foot = (lens.b + r.b) as f32 / 2.0;
        let x = lens.l as f32;
        let chip = rf(x + 2.0 * s, foot - 9.0 * s, x + 20.0 * s, foot + 9.0 * s);
        c.fill(chip, 4.0 * s, colour);
        c.edge(chip, 4.0 * s, 1.0, 0x40FFFFFF);
        c.text(&self.g, &hex(colour), x + 27.0 * s, foot - 16.0 * s, 12.0 * s, true, ink::TX);
        c.text(&self.g, &format!("{mx}, {my}"), x + 27.0 * s, foot, 11.0 * s, false, ink::TX2);
    }

    fn paint_bar(&self, c: &Canvas, part: &R) {
        let Some(bar) = &self.bar else { return };
        let s = bar.s;
        let shade = (SHADE * s) as i32;
        if !bar.cards.iter().any(|c| c.grow(shade).hits(part)) {
            return;
        }
        let g = &self.g;
        for card in &bar.cards {
            c.shadow(card.f(), 8.0 * s, 16.0 * s, 6.0 * s, 0.34);
        }
        for card in &bar.cards {
            self.glass(c, card, s);
        }
        let down = if let Drag::Button(id) = self.drag { Some(id) } else { None };
        let idle: Vec<Id> = self.text_keys().iter().filter(|k| !k.1).map(|k| k.0).collect();
        for (id, r) in &bar.keys {
            let off = (*id == Id::Undo && self.undo.is_empty()) || (*id == Id::Redo && self.redo.is_empty()) || idle.contains(id);
            let hot = self.over == Some(*id) && !off;
            let push = hot && down == Some(*id);
            let (mx, my) = ((r.l + r.r) as f32 / 2.0, (r.t + r.b) as f32 / 2.0);
            match *id {
                Id::Ink(i) => {
                    if self.shown_ink() == i {
                        c.ring(mx, my, 9.75 * s, 1.5 * s, 0xFFFFFFFF);
                    } else if hot {
                        c.ring(mx, my, 9.75 * s, 1.5 * s, 0x80FFFFFF);
                    }
                    c.dot(mx, my, 7.0 * s, INKS[i]);
                    c.ring(mx, my, 6.5 * s, 1.0, ink::LINE_HI);
                }
                Id::Size(i) => {
                    let on = self.shown_size() == i;
                    if on || hot {
                        c.fill(rf(mx - 9.5 * s, my - 11.0 * s, mx + 9.5 * s, my + 11.0 * s), 4.0 * s, if on { ink::CHOSEN } else { ink::HOT });
                    }
                    let h = [1.0, 2.0, 3.5][i] * s;
                    c.fill(rf(mx - 6.0 * s, my - h, mx + 6.0 * s, my + h), h.min(3.0 * s), if on { ink::TX } else { ink::TX2 });
                }
                Id::Do(Act::Copy) => {
                    c.fill(r.f(), 5.0 * s, if hot && !push { ink::ON_HI } else { ink::MAIN });
                    c.text_mid(g, &words(*id).0, mx, my, 14.0 * s, false, 0xFFFFFFFF);
                }
                Id::Do(Act::Words | Act::Table) | Id::Hide => {
                    if *id == Id::Do(Act::Words) {
                        c.fill(r.f(), 5.0 * s, if hot && !push { ink::ON_HI } else { ink::MAIN });
                    } else if hot {
                        c.fill(r.f(), 5.0 * s, if push { ink::CHIP } else { ink::HOT });
                    }
                    let argb = if off { ink::OFF } else { ink::TX };
                    c.icon(g, sign(*id), r.l as f32 + 18.0 * s, my, 16.0 * s, argb);
                    c.text_mid(g, &self.name(*id), (r.l as f32 + 31.0 * s + r.r as f32 - 11.0 * s) / 2.0, my, 14.0 * s, false, argb);
                }
                Id::Back if bar.keys.len() == 1 => {
                    let word = self.text_word();
                    c.text(g, word, r.l as f32 + 11.0 * s, my - g.measure(word, 14.0 * s, false).1 / 2.0, 14.0 * s, false, ink::TX);
                    c.icon(g, "x", r.r as f32 - 15.0 * s, my, 16.0 * s, if hot { ink::TX } else { ink::TX2 });
                    if self.waits() {
                        self.paint_wait(c, r.l as f32 + 11.0 * s, r.b as f32 - 3.0 * s, r.w() as f32 - 22.0 * s, s);
                    }
                }
                _ => {
                    let on = *id == Id::Tool(self.tool);
                    if on || hot {
                        c.fill(r.f(), 5.0 * s, if push { ink::CHIP } else { ink::HOT });
                    }
                    let argb = if off { ink::OFF } else { ink::TX };
                    c.icon(g, sign(*id), mx, my, 18.0 * s, argb);
                    if on {
                        let w = r.w() as f32 * 0.2;
                        c.fill(rf(mx - w, r.b as f32 - 4.0 * s, mx + w, r.b as f32 - 2.0 * s), s, ink::MARK);
                    }
                }
            }
        }
        let parts = [(Id::Tool(Tool::Blur), Id::Undo, 9.0), (Id::Do(Act::Share), Id::Do(Act::Close), 9.0), (Id::Ink(5), Id::Size(0), 8.0), (Id::Size(2), Id::Trash, 8.0), (Id::Hide, Id::Back, 9.0)];
        for (a, b, h) in parts {
            if let (Some(a), Some(b)) = (self.key_rect(a), self.key_rect(b)) {
                let x = ((a.r + b.l) / 2) as f32;
                let mid = (a.t + a.b) as f32 / 2.0;
                c.fill(rf(x, mid - h * s, x + 1.0, mid + h * s), 0.0, ink::LINE_HI);
            }
        }
    }

    /// Dark glass: the frozen screen behind it, softened, under a veil. Only the screen shows
    /// through, not the drawings.
    fn glass(&self, c: &Canvas, r: &R, s: f32) {
        /// How far beyond the card the light is gathered, in cells.
        const FAR: i32 = 18;
        let cell = (4.0 * s).round() as i32;
        let lit = self.lit_now();
        let (m, k) = (self.monitor_at(r.l, r.t).all, self.light());
        let (w, h) = (r.w() / cell + 2 * FAR + 1, r.h() / cell + 2 * FAR + 1);
        let (l, t) = (r.l - FAR * cell, r.t - FAR * cell);
        let src = self.shot.px.px();
        let mut grid = Vec::with_capacity((w * h) as usize);
        for j in 0..h {
            for i in 0..w {
                let (x, y) = ((l + i * cell).clamp(m.l, m.r - cell), (t + j * cell).clamp(m.t, m.b - cell));
                let mut sum = [0u32; 3];
                for y in y..y + cell {
                    for p in &src[(y * self.shot.w + x) as usize..][..cell as usize] {
                        (0..3).for_each(|n| sum[n] += p >> (8 * n) & 255);
                    }
                }
                let left = if lit.has(x + cell / 2, y + cell / 2) { 256 } else { k };
                grid.push(sum.map(|v| (v * left) as f32 / (cell * cell * 256) as f32));
            }
        }
        for _ in 0..3 {
            smooth(&mut grid, w as usize, h as usize, 6);
        }
        let px: Vec<u32> = grid.iter().map(|p| 0xFF000000 | (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32).collect();
        let to = R::new(l, t, l + w * cell, t + h * cell);
        c.picture(&px, w as u32, h as u32, to.f(), r.f(), 8.0 * s, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        // over what is not dimmed white letters need a denser veil
        c.fill(r.f(), 8.0 * s, if lit.hits(r) { 0xB8 << 24 } else { 0x8C << 24 } | ink::GLASS);
        c.edge(r.f(), 8.0 * s, 1.0, ink::LINE_HI);
    }

    /// What is left of the light outside the area, of 256.
    fn light(&self) -> u32 {
        256 - (self.dim * 128.0) as u32
    }

    fn paint_tip(&self, c: &Canvas) {
        let Some((r, name, keys, s)) = self.tip_at() else { return };
        c.fill(r.f(), 5.0 * s, ink::BG);
        c.edge(r.f(), 5.0 * s, 1.0, ink::LINE_HI);
        let mid = (r.t + r.b) as f32 / 2.0;
        let (w, h) = self.g.measure(&name, 12.0 * s, false);
        c.text(&self.g, &name, r.l as f32 + 10.0 * s, mid - h / 2.0, 12.0 * s, false, ink::TX);
        let h = self.g.measure(keys, 11.0 * s, false).1;
        c.text(&self.g, keys, r.l as f32 + 20.0 * s + w, mid - h / 2.0, 11.0 * s, false, ink::TX2);
    }

    /// The chosen area with its drawings: what is copied and saved.
    pub fn picture(&mut self) -> Option<Pic> {
        self.finish_typing();
        let s = self.sel?;
        self.soften();
        let c = Canvas::new(&self.g, s.w(), s.h()).ok()?;
        let src = self.shot.px.px();
        c.pixels(|out| {
            for y in 0..s.h() {
                let from = ((s.t + y) * self.shot.w + s.l) as usize;
                let to = (y * s.w()) as usize;
                let n = s.w() as usize;
                out[to..to + n].copy_from_slice(&src[from..from + n]);
            }
            for (area, _, px) in &self.soft {
                let k = area.and(&s);
                if k.empty() {
                    continue;
                }
                for y in k.t..k.b {
                    let from = ((y - area.t) * area.w() + k.l - area.l) as usize;
                    let to = ((y - s.t) * s.w() + k.l - s.l) as usize;
                    let n = k.w() as usize;
                    out[to..to + n].copy_from_slice(&px[from..from + n]);
                }
            }
        });
        if self.notes.iter().any(|n| n.kind != Tool::Blur) {
            c.draw(|c| {
                c.offset(-s.l as f32, -s.t as f32);
                for n in &self.notes {
                    n.paint(c, &self.g);
                }
                c.offset(0.0, 0.0);
            });
        }
        Some(Pic { px: c.pixels(|p| p.to_vec()), w: s.w(), h: s.h() })
    }
}

/// The pixels across the loupe, an odd number: one is the middle.
const LENS: i32 = 17;
fn cell(s: f32) -> i32 {
    (7.0 * s).round() as i32
}
fn pad(s: f32) -> i32 {
    (7.0 * s).round() as i32
}

/// How far the shadow of the bar reaches.
const SHADE: f32 = 24.0;

fn area(r: &R) -> i64 {
    r.w() as i64 * r.h() as i64
}

fn size_text(r: &R) -> String {
    format!("{} × {}", r.w(), r.h())
}

pub fn hex(argb: u32) -> String {
    format!("#{:06X}", argb & 0xFFFFFF)
}

fn hint_part(g: &Gfx, p: &(bool, &str), s: f32) -> f32 {
    if p.0 { g.measure(p.1, 13.0 * s, false).0 + 28.0 * s } else { g.measure(p.1, 13.0 * s, false).0 + 4.0 * s }
}

fn insert(s: &mut String, at: usize, c: char) {
    let i = s.char_indices().nth(at).map_or(s.len(), |p| p.0);
    s.insert(i, c);
}
fn remove(s: &mut String, at: usize) {
    let i = s.char_indices().nth(at).unwrap().0;
    s.remove(i);
}

/// Each cell becomes the mean of its neighbours up to `far` away, along the rows and the columns.
fn smooth(grid: &mut [[f32; 3]], w: usize, h: usize, far: usize) {
    let mut line = vec![];
    let lines = (0..h).map(|j| (j * w, 1, w)).chain((0..w).map(|i| (i, w, h)));
    for (from, step, n) in lines {
        line.clear();
        line.extend((0..n).map(|i| grid[from + i * step]));
        for i in 0..n {
            let near = &line[i.saturating_sub(far)..(i + far + 1).min(n)];
            let sum = near.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
            grid[from + i * step] = sum.map(|v| v / near.len() as f32);
        }
    }
}

/// The picture under `r`: as it is inside `lit`, darker outside. `k` of 256 is what is left of the light.
fn compose(out: &mut [u32], src: &[u32], w: usize, r: &R, lit: &R, k: u32) {
    let rows = (r.b - r.t) as usize;
    let threads = if rows * r.w() as usize > 1_000_000 { 4 } else { 1 };
    let band = rows.div_ceil(threads);
    let part = &mut out[r.t as usize * w..r.b as usize * w];
    // a dark that leans to the graphite of the cards
    let tint = |c: u32| c * (256 - k) >> 8;
    let (rb, g) = (tint(0x0E) << 16 | tint(0x14), tint(0x10) << 8);
    let dark = |o: &mut [u32], i: &[u32]| {
        for (o, i) in o.iter_mut().zip(i) {
            *o = 0xFF000000 | ((((i & 0xFF00FF) * k) >> 8 & 0xFF00FF) + rb) | ((((i & 0xFF00) * k) >> 8 & 0xFF00) + g);
        }
    };
    std::thread::scope(|scope| {
        for (n, rows) in part.chunks_mut(band * w).enumerate() {
            let mut work = move || {
                for (j, line) in rows.chunks_mut(w).enumerate() {
                    let y = r.t + (n * band + j) as i32;
                    let from = &src[y as usize * w..][..w];
                    let (a, b) = (r.l as usize, r.r as usize);
                    let (la, lb) = if y >= lit.t && y < lit.b { (lit.l.clamp(r.l, r.r) as usize, lit.r.clamp(r.l, r.r) as usize) } else { (b, b) };
                    let lb = lb.max(la);
                    dark(&mut line[a..la], &from[a..la]);
                    line[la..lb].copy_from_slice(&from[la..lb]);
                    dark(&mut line[lb..b], &from[lb..b]);
                }
            };
            if threads > 1 {
                scope.spawn(work);
            } else {
                work();
            }
        }
    });
}

/// The tools: what each is, its sign and its key.
pub const TOOLS: [(Tool, &str, char); 10] = [
    (Tool::Select, "select", 'V'),
    (Tool::Pen, "pen", 'P'),
    (Tool::Marker, "marker", 'M'),
    (Tool::Line, "line", 'L'),
    (Tool::Arrow, "arrow", 'A'),
    (Tool::Rect, "rect", 'R'),
    (Tool::Ellipse, "ellipse", 'O'),
    (Tool::Text, "text", 'T'),
    (Tool::Step, "step", 'N'),
    (Tool::Blur, "blur", 'B'),
];

pub fn sign(id: Id) -> &'static str {
    match id {
        Id::Tool(k) => TOOLS.iter().find(|t| t.0 == k).unwrap().1,
        Id::Undo => "undo",
        Id::Redo => "redo",
        Id::Trash => "trash",
        Id::Hide => "hide",
        Id::Do(Act::Copy | Act::Words) => "copy",
        Id::Do(Act::Table) => "table",
        Id::Do(Act::SaveAs) => "saveas",
        Id::Do(Act::Save) => "save",
        Id::Do(Act::Pin) => "pin",
        Id::Do(Act::Ocr) => "ocr",
        Id::Do(Act::Share) => "share",
        _ => "x",
    }
}

/// A key's name and the keys that do the same.
pub fn words(id: Id) -> (String, &'static str) {
    let (name, keys) = match id {
        Id::Tool(k) => match k {
            Tool::Select => (t("Вибрати й рухати", "Pick and move"), "V"),
            Tool::Pen => (t("Олівець", "Pencil"), "P"),
            Tool::Marker => (t("Маркер", "Highlighter"), "M"),
            Tool::Line => (t("Лінія", "Line"), "L"),
            Tool::Arrow => (t("Стрілка", "Arrow"), "A"),
            Tool::Rect => (t("Рамка", "Rectangle"), "R"),
            Tool::Ellipse => (t("Коло", "Circle"), "O"),
            Tool::Text => (t("Текст", "Text"), "T"),
            Tool::Step => (t("Номер кроку", "Step number"), "N"),
            Tool::Blur => (t("Розмити", "Blur"), "B"),
        },
        Id::Ink(i) => {
            const KEYS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
            let names = t("Синій|Зелений|Червоний|Білий|Жовтий|Чорний", "Blue|Green|Red|White|Yellow|Black");
            (names.split('|').nth(i).unwrap(), KEYS[i])
        }
        Id::Size(i) => {
            let names = t("Тонко|Середньо|Товсто", "Thin|Medium|Thick");
            (names.split('|').nth(i).unwrap(), t("коліщатко миші", "mouse wheel"))
        }
        Id::Undo => (t("Скасувати", "Undo"), "Ctrl+Z"),
        Id::Redo => (t("Повторити", "Redo"), "Ctrl+Y"),
        Id::Trash => (t("Видалити малюнок", "Delete the drawing"), "Delete"),
        Id::Hide => (t("Приховати контакти", "Hide contacts"), "Ctrl+R"),
        Id::Back => (t("Назад до малювання", "Back to drawing"), "Esc"),
        Id::Do(a) => match a {
            Act::Copy => (t("Копіювати", "Copy"), "Ctrl+C"),
            Act::Save => (t("Зберегти", "Save"), "Ctrl+S"),
            Act::Pin => (t("Закріпити на екрані", "Pin to the screen"), "Ctrl+P"),
            Act::SaveAs => (t("Зберегти як…", "Save as…"), "Ctrl+Shift+S"),
            Act::Ocr => (t("Текст на знімку", "Read the text"), "Ctrl+T"),
            Act::Words => (t("Копіювати весь текст", "Copy all the text"), "Ctrl+C"),
            Act::Table => (t("Як таблицю", "As a table"), ""),
            Act::Share => (t("Поділитися", "Share"), "Ctrl+E"),
            _ => (t("Закрити", "Close"), "Esc"),
        },
    };
    (name.to_string(), keys)
}
