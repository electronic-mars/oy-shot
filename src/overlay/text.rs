//! The words found in the area: the picture grows dim around them, the mouse chooses them as in
//! an editor, and they are copied, copied as a table or hidden.
use super::*;
use crate::ocr::{Lines, Word, bounds};

/// The number of a line and of a word in it.
pub type Place = (usize, usize);

#[derive(Default)]
pub struct Text {
    /// None while Windows reads.
    lines: Option<Lines>,
    /// The first and the last of the chosen words, in the order the mouse took them.
    chosen: Option<(Place, Place)>,
    /// How far each pixel of the area lies from the words: 255 under none of them.
    veil: Vec<u8>,
    table: Option<String>,
    /// Addresses, telephones and card numbers.
    private: Vec<R>,
    /// The way of the sign of waiting, 0 to 1.
    way: f32,
}

impl Overlay {
    pub fn reading(&self) -> bool {
        self.text.is_some()
    }

    pub fn read_begin(&mut self) {
        self.finish_typing();
        (self.tool, self.picked) = (Tool::Select, None);
        self.text = Some(Text::default());
        self.renew();
    }

    /// The places come in the pixels of the area.
    pub fn read_done(&mut self, mut lines: Lines) {
        let Some(sel) = self.sel else { return };
        lines.iter_mut().flatten().for_each(|w| w.r = w.r.shift(sel.l, sel.t));
        let veil = veil(&sel, &lines, self.monitor_at(sel.l, sel.t).scale);
        self.text = Some(Text { chosen: None, veil, table: table(&lines), private: private(&lines), lines: Some(lines), way: 0.0 });
        self.renew();
    }

    pub(super) fn read_end(&mut self) {
        self.text = None;
        self.renew();
    }

    fn renew(&mut self) {
        (self.over, self.tip) = (None, None);
        self.dirty.push(self.sel.unwrap_or_default().grow(16));
        self.stamp += 1;
        self.sync();
    }

    fn lines(&self) -> &[Vec<Word>] {
        self.text.as_ref().and_then(|t| t.lines.as_deref()).unwrap_or_default()
    }

    /// A word under a blur is not given away.
    fn hidden(&self, r: &R) -> bool {
        self.notes.iter().any(|n| n.kind == Tool::Blur && n.area().has((r.l + r.r) / 2, (r.t + r.b) / 2))
    }

    fn ordered(&self) -> Option<(Place, Place)> {
        self.text.as_ref()?.chosen.map(|(a, b)| (a.min(b), a.max(b)))
    }

    /// The chosen words, line by line; with `all` every word there is.
    fn taken(&self, all: bool) -> Vec<&[Word]> {
        let lines = self.lines();
        if all {
            return lines.iter().map(|l| &l[..]).collect();
        }
        let Some((a, b)) = self.ordered() else { return vec![] };
        (a.0..=b.0).map(|i| &lines[i][if i == a.0 { a.1 } else { 0 }..if i == b.0 { b.1 + 1 } else { lines[i].len() }]).collect()
    }

    pub fn has_chosen(&self) -> bool {
        self.ordered().is_some()
    }

    /// The words to copy: the chosen ones, or all.
    pub fn words(&self) -> String {
        let lines = self.taken(!self.has_chosen()).into_iter().map(|l| l.iter().filter(|w| !self.hidden(&w.r)).map(|w| &*w.text).collect::<Vec<_>>().join(" "));
        lines.filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
    }

    pub fn table(&self) -> Option<&str> {
        self.text.as_ref()?.table.as_deref()
    }

    /// What the key of hiding would hide.
    fn to_hide(&self) -> Vec<R> {
        let all: Vec<R> = if self.has_chosen() {
            self.taken(false).into_iter().map(bounds).collect()
        } else {
            self.text.as_ref().map(|t| t.private.clone()).unwrap_or_default()
        };
        all.into_iter().filter(|r| !self.hidden(r)).collect()
    }

    pub fn can_hide(&self) -> bool {
        !self.to_hide().is_empty()
    }

    pub(super) fn hide(&mut self) {
        let all = self.to_hide();
        if all.is_empty() {
            return;
        }
        self.remember();
        let scale = self.scale();
        for r in all {
            let r = r.grow((2.0 * scale) as i32);
            self.notes.push(Note { kind: Tool::Blur, ink: INKS[0], size: 2, scale, pts: vec![(r.l as f32, r.t as f32), (r.r as f32, r.b as f32)], text: String::new(), n: 0 });
        }
        self.choose(None);
        self.renew();
    }

    pub(super) fn choose(&mut self, new: Option<(Place, Place)>) {
        let Some(t) = &mut self.text else { return };
        let old = std::mem::replace(&mut t.chosen, new);
        if old == new {
            return;
        }
        let of = |c: Option<(Place, Place)>| c.map(|(a, b)| (a.min(b).0, a.max(b).0));
        let lines = t.lines.as_deref().unwrap_or_default();
        for (a, b) in [of(old), of(new)].into_iter().flatten() {
            self.dirty.extend(lines[a..=b].iter().map(|l| bounds(l).grow(12)));
        }
        self.stamp += 1;
    }

    pub(super) fn choose_all(&mut self) {
        if let Some(last) = self.lines().last() {
            self.choose(Some(((0, 0), (self.lines().len() - 1, last.len() - 1))));
        }
    }

    /// The word nearest to a point; a line counts for more than the way along it.
    fn nearest(&self, x: i32, y: i32) -> Option<Place> {
        let off = |a: i32, b: i32, v: i32| (a - v).max(v - b + 1).max(0) as i64;
        let words = self.lines().iter().enumerate().flat_map(|(i, l)| l.iter().enumerate().map(move |(j, w)| ((i, j), w.r)));
        words.min_by_key(|(_, r)| off(r.t, r.b, y) * 6 + off(r.l, r.r, x)).map(|w| w.0)
    }

    pub(super) fn text_down(&mut self, x: i32, y: i32, double: bool) {
        self.choose(None);
        if let Some(p) = self.nearest(x, y) {
            if double {
                self.choose(Some((p, p)));
            } else {
                self.drag = Drag::Words { x, y, from: p, moved: false };
            }
        }
        self.sync();
    }

    pub(super) fn text_drag(&mut self, x: i32, y: i32, from: Place, moved: bool, start: (i32, i32)) {
        if moved || (x - start.0).abs() + (y - start.1).abs() > 3 {
            self.drag = Drag::Words { x: start.0, y: start.1, from, moved: true };
            self.choose(self.nearest(x, y).map(|to| (from, to)));
        }
    }

    pub(super) fn on_words(&self, x: i32, y: i32) -> bool {
        self.lines().iter().any(|l| bounds(l).grow(4).has(x, y))
    }

    /// While Windows reads, the sign of waiting goes its way.
    pub(super) fn text_tick(&mut self) {
        if let Some(t) = self.text.as_mut().filter(|t| t.lines.is_none()) {
            t.way = (t.way + 0.012) % 1.0;
            self.stamp += 1;
        }
    }
    pub fn waits(&self) -> bool {
        self.text.as_ref().is_some_and(|t| t.lines.is_none())
    }

    /// The keys of the bar with their words; nothing while there is nothing to do.
    pub(super) fn text_keys(&self) -> Vec<(Id, bool)> {
        if self.lines().is_empty() {
            return vec![];
        }
        vec![(Id::Do(Act::Words), true), (Id::Do(Act::Table), self.table().is_some()), (Id::Hide, self.can_hide())]
    }

    pub(super) fn text_word(&self) -> &'static str {
        if self.waits() { t("Шукаю текст…", "Looking for text…") } else { t("Тексту не знайдено", "No text found") }
    }

    pub(super) fn paint_wait(&self, c: &Canvas, l: f32, y: f32, w: f32, s: f32) {
        let Some(way) = self.text.as_ref().map(|t| t.way) else { return };
        c.fill(rf(l, y, l + w, y + 2.0 * s), s, ink::HOT);
        let (a, b) = ((way * 1.4 - 0.4).max(0.0), (way * 1.4).min(1.0));
        c.fill(rf(l + a * w, y, l + b * w, y + 2.0 * s), s, ink::MARK);
    }

    /// The light goes from everything but the words.
    pub(super) fn paint_veil(&self, out: &mut [u32], part: &R) {
        let (Some(sel), Some(t)) = (self.sel, &self.text) else { return };
        let (r, w) = (sel.and(part), self.shot.w);
        for y in r.t..r.b {
            for x in r.l..r.r {
                let far = t.veil.get(((y - sel.t) * sel.w() + x - sel.l) as usize).copied().unwrap_or(120) as u32;
                let (p, k) = (&mut out[(y * w + x) as usize], far * 150 / 255);
                let mix = |s: u32, to: u32| ((*p >> s & 255) * (255 - k) + to * k) / 255 << s;
                *p = 0xFF000000 | mix(16, 0x1A) | mix(8, 0x1E) | mix(0, 0x26);
            }
        }
    }

    pub(super) fn paint_chosen(&self, c: &Canvas) {
        let s = self.scale();
        for l in self.taken(false) {
            c.fill(bounds(l).grow((2.0 * s) as i32).f(), 3.0 * s, 0x5C2F8F96);
        }
    }
}

/// Every line in a rounded box of its own; those of one paragraph grow together.
fn veil(sel: &R, lines: &Lines, s: f32) -> Vec<u8> {
    let mut veil = vec![255u8; (sel.w() * sel.h()) as usize];
    let mut open = |b: R, radius: f32| {
        let r = b.grow(1).and(sel);
        let (cx, cy) = ((b.l + b.r) as f32 / 2.0, (b.t + b.b) as f32 / 2.0);
        let (hw, hh) = (b.w() as f32 / 2.0 - radius, b.h() as f32 / 2.0 - radius);
        for y in r.t..r.b {
            for x in r.l..r.r {
                let (dx, dy) = ((x as f32 + 0.5 - cx).abs() - hw, (y as f32 + 0.5 - cy).abs() - hh);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
                let v = &mut veil[((y - sel.t) * sel.w() + x - sel.l) as usize];
                *v = (*v).min(((d + 0.5).clamp(0.0, 1.0) * 255.0) as u8);
            }
        }
    };
    let boxes: Vec<R> = lines.iter().map(|l| bounds(l)).collect();
    for b in &boxes {
        let k = |v: f32| (v * s) as i32;
        open(R::new(b.l - k(7.0), b.t - k(5.0), b.r + k(7.0), b.b + k(5.0)), (6.0 * s).min(b.h() as f32 / 2.0));
        for next in boxes.iter().filter(|n| n.t >= b.t + b.h() / 2 && n.t - b.b < b.h() * 9 / 10 && n.l < b.r && n.r > b.l) {
            open(R::new(b.l.max(next.l) - k(7.0), (b.t + b.b) / 2, b.r.min(next.r) + k(7.0), (next.t + next.b) / 2), 0.0);
        }
    }
    veil
}

/// Words that stand in columns, as cells between tabs; None if they are plain text.
fn table(lines: &Lines) -> Option<String> {
    let mut words: Vec<&Word> = lines.iter().flatten().collect();
    words.sort_by_key(|w| w.r.t + w.r.b);
    let mut rows: Vec<Vec<&Word>> = vec![];
    for w in words {
        match rows.last_mut() {
            Some(row) if (w.r.t + w.r.b) / 2 < row[0].r.b => row.push(w),
            _ => rows.push(vec![w]),
        }
    }
    // a gap wider than a letter is high parts two cells
    let cells: Vec<Vec<(R, String)>> = rows
        .into_iter()
        .map(|mut row| {
            row.sort_by_key(|w| w.r.l);
            let mut cells: Vec<(R, String)> = vec![];
            for w in row {
                match cells.last_mut() {
                    Some((r, text)) if w.r.l - r.r < w.r.h().max(r.h()) * 6 / 5 => {
                        *r = r.or(&w.r);
                        *text += " ";
                        *text += &w.text;
                    }
                    _ => cells.push((w.r, w.text.clone())),
                }
            }
            cells
        })
        .collect();
    let mut columns: Vec<(i32, i32)> = cells.iter().filter(|c| c.len() > 1).flatten().map(|c| (c.0.l, c.0.r)).collect();
    columns.sort();
    columns.dedup_by(|b, a| {
        let one = b.0 < a.1;
        if one {
            a.1 = a.1.max(b.1);
        }
        one
    });
    let many = cells.iter().filter(|c| c.len() > 1).count();
    if columns.len() < 2 || many < 2 || many * 2 < cells.len() {
        return None;
    }
    let row = |cells: &Vec<(R, String)>| {
        let mut out = vec![String::new(); columns.len()];
        for (r, text) in cells {
            let i = columns.iter().position(|c| r.l < c.1).unwrap_or(columns.len() - 1);
            if !out[i].is_empty() {
                out[i] += " ";
            }
            out[i] += text;
        }
        out.join("\t")
    };
    Some(cells.iter().map(row).collect::<Vec<_>>().join("\n"))
}

/// Where addresses of mail, telephones and numbers of cards stand.
fn private(lines: &Lines) -> Vec<R> {
    let mut found = vec![];
    for l in lines {
        found.extend(l.iter().filter(|w| w.text.contains('@')).map(|w| w.r));
        let number = |w: &Word| w.text.chars().all(|c| c.is_ascii_digit() || "+-()".contains(c));
        for run in l.split(|w| !number(w)).filter(|r| !r.is_empty()) {
            let all: String = run.iter().map(|w| &*w.text).collect();
            let digits = all.chars().filter(char::is_ascii_digit).count();
            // a plain long number, a date or a sum is none of these
            if digits == 16 || ((9..=15).contains(&digits) && all.starts_with(['+', '(', '0'])) {
                found.push(bounds(run));
            }
        }
    }
    found
}

/// What the self-test looks at.
pub fn sample() -> (Option<String>, Option<String>, usize) {
    let line = |y: i32, words: &[(i32, &str)]| words.iter().map(|(x, t)| Word { text: t.to_string(), r: R::new(*x, y, x + 9 * t.chars().count() as i32, y + 18) }).collect::<Vec<_>>();
    let rows = vec![line(0, &[(0, "Item"), (200, "Price")]), line(30, &[(0, "Green"), (55, "tea"), (200, "120")]), line(60, &[(0, "Milk"), (204, "45")])];
    let plain = vec![line(0, &[(0, "Only"), (45, "words"), (100, "here")]), line(30, &[(0, "and"), (36, "here")])];
    let who = vec![line(0, &[(0, "+380"), (45, "67"), (70, "123"), (110, "45"), (135, "67"), (300, "a@b.ua")]), line(30, &[(0, "24.12.2026"), (100, "12450")]), line(60, &[(0, "4149"), (50, "4999"), (100, "1234"), (150, "5678")])];
    (table(&rows), table(&plain), private(&who).len())
}
