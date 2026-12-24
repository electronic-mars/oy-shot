//! Drawings over the picture. The kinds, the arrow's head and the text's contrasting edge are
//! those of OY Player's editor. Points are pixels of the whole desktop picture, so a
//! drawing stays on its spot when the chosen area changes.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;
use windows_numerics::Matrix3x2;

use crate::gfx::{Canvas, Gfx, R, rf, size_of, v2};

pub type P = (f32, f32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pen,
    Marker,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Text,
    Step,
    Blur,
}

pub const INKS: [u32; 6] = [0xFF0A64D8, 0xFF3FA35A, 0xFFD9443C, 0xFFF2F2F2, 0xFFFFD60A, 0xFF000000];

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    pub kind: Tool,
    pub ink: u32,
    /// Thin, medium, thick.
    pub size: usize,
    /// The scale of the monitor it was drawn on.
    pub scale: f32,
    pub pts: Vec<P>,
    pub text: String,
    /// The number a step carries.
    pub n: u32,
}

impl Note {
    /// The width of its line, pixels.
    pub fn line(&self) -> f32 {
        let w = match self.kind {
            Tool::Marker => [12.0, 20.0, 32.0],
            Tool::Blur => [0.0; 3],
            _ => [2.0, 3.5, 6.0],
        };
        w[self.size] * self.scale
    }
    pub fn text_px(&self) -> f32 {
        ([17.0, 25.0, 40.0][self.size] * self.scale).round()
    }
    pub fn radius(&self) -> f32 {
        [11.0, 15.0, 22.0][self.size] * self.scale
    }
    /// The side of a blurred cell.
    pub fn cell(&self) -> i32 {
        ([7.0, 12.0, 20.0][self.size] * self.scale) as i32
    }

    pub fn layout(&self, g: &Gfx) -> IDWriteTextLayout {
        g.layout(&self.text, self.text_px(), true)
    }

    /// What it covers, with its line.
    pub fn bounds(&self, g: &Gfx) -> R {
        let (x, y) = self.pts[0];
        let out = |l: f32, t: f32, r: f32, b: f32| R::new(l.floor() as i32, t.floor() as i32, r.ceil() as i32, b.ceil() as i32);
        match self.kind {
            Tool::Text => {
                let (w, h) = size_of(&self.layout(g));
                out(x, y, x + w.max(self.text_px() / 2.0), y + h)
            }
            Tool::Step => {
                let r = self.radius();
                out(x - r, y - r, x + r, y + r)
            }
            _ => {
                let mut d = self.line() / 2.0;
                if self.kind == Tool::Arrow {
                    d = self.head() * 0.55;
                }
                let (mut l, mut t, mut r, mut b) = (x, y, x, y);
                for &(x, y) in &self.pts {
                    (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
                }
                out(l - d, t - d, r + d, b + d)
            }
        }
    }

    /// The box of a blur, whole pixels.
    pub fn area(&self) -> R {
        let (a, b) = (self.pts[0], self.pts[1]);
        R::span(a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32)
    }

    fn head(&self) -> f32 {
        (4.0 * self.line()).max(11.0 * self.scale)
    }

    pub fn hit(&self, g: &Gfx, x: f32, y: f32) -> bool {
        let near = 6.0 * self.scale;
        match self.kind {
            Tool::Pen | Tool::Marker | Tool::Line | Tool::Arrow => {
                let d = self.line() / 2.0 + near;
                self.pts.windows(2).any(|s| from_segment((x, y), s[0], s[1]) <= d)
            }
            _ => self.bounds(g).grow(near as i32).has(x as i32, y as i32),
        }
    }

    /// The points that can be taken and moved: a line's ends, a box's corners.
    pub fn grips(&self) -> Vec<P> {
        match self.kind {
            Tool::Line | Tool::Arrow | Tool::Marker if self.pts.len() == 2 => self.pts.clone(),
            Tool::Rect | Tool::Ellipse | Tool::Blur => {
                let (a, b) = (self.pts[0], self.pts[1]);
                vec![a, (b.0, a.1), (a.0, b.1), b]
            }
            _ => vec![],
        }
    }

    pub fn move_grip(&mut self, k: usize, p: P) {
        if self.pts.len() == 2 && matches!(self.kind, Tool::Rect | Tool::Ellipse | Tool::Blur) {
            self.pts[k & 1].0 = p.0;
            self.pts[k >> 1].1 = p.1;
        } else {
            self.pts[k] = p;
        }
    }

    /// Too small to have been meant.
    pub fn is_nothing(&self) -> bool {
        match self.kind {
            Tool::Text => self.text.trim().is_empty(),
            // a click leaves a dot
            Tool::Step | Tool::Pen | Tool::Marker => false,
            _ => {
                let (a, b) = (self.pts[0], *self.pts.last().unwrap());
                (a.0 - b.0).abs() < 4.0 && (a.1 - b.1).abs() < 4.0
            }
        }
    }

    pub fn paint(&self, c: &Canvas, g: &Gfx) {
        let w = self.line();
        let p = &self.pts;
        unsafe {
            match self.kind {
                Tool::Rect => {
                    let r = rf(p[0].0.min(p[1].0), p[0].1.min(p[1].1), p[0].0.max(p[1].0), p[0].1.max(p[1].1));
                    c.rt.DrawRectangle(&r, c.brush(self.ink), w, &g.round);
                }
                Tool::Ellipse => {
                    let e = D2D1_ELLIPSE {
                        point: v2((p[0].0 + p[1].0) / 2.0, (p[0].1 + p[1].1) / 2.0),
                        radiusX: (p[1].0 - p[0].0).abs() / 2.0,
                        radiusY: (p[1].1 - p[0].1).abs() / 2.0,
                    };
                    c.rt.DrawEllipse(&e, c.brush(self.ink), w, None);
                }
                Tool::Line => c.rt.DrawLine(v2(p[0].0, p[0].1), v2(p[1].0, p[1].1), c.brush(self.ink), w, &g.round),
                Tool::Pen => {
                    if let Ok(path) = smooth(g, p) {
                        c.rt.DrawGeometry(&path, c.brush(self.ink), w, &g.round);
                    }
                }
                Tool::Marker => {
                    // one outline, one coat: a stroke over itself does not get darker
                    if let Ok(path) = smooth(g, p) {
                        c.rt.DrawGeometry(&path, c.brush(self.ink & 0xFFFFFF | 0x66000000), w, &g.round);
                    }
                }
                Tool::Arrow => {
                    let (a, b) = (p[0], p[1]);
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let d = dx.hypot(dy).max(1e-3);
                    let len = self.head().min(d);
                    let (ux, uy) = (dx / d, dy / d);
                    let base = (b.0 - ux * len, b.1 - uy * len);
                    let half = len * 0.55;
                    if d > len {
                        c.rt.DrawLine(v2(a.0, a.1), v2(base.0 + ux, base.1 + uy), c.brush(self.ink), w, &g.round);
                    }
                    let tip = [b, (base.0 - uy * half, base.1 + ux * half), (base.0 + uy * half, base.1 - ux * half)];
                    if let Ok(path) = polygon(g, &tip) {
                        c.rt.FillGeometry(&path, c.brush(self.ink), None);
                    }
                }
                Tool::Text => {
                    let edge = if light(self.ink) { 0xC0000000 } else { 0xC0FFFFFF };
                    let wide = (self.text_px() * 0.108).max(1.5 * self.scale);
                    for shape in glyphs(g, &self.layout(g), p[0]) {
                        c.rt.DrawGeometry(&shape, c.brush(edge), wide, &g.round);
                    }
                    for shape in glyphs(g, &self.layout(g), p[0]) {
                        c.rt.FillGeometry(&shape, c.brush(self.ink), None);
                    }
                }
                Tool::Step => {
                    let r = self.radius();
                    let on = if light(self.ink) { 0xFF1C1F24 } else { 0xFFFFFFFF };
                    c.dot(p[0].0, p[0].1, r, if light(self.ink) { 0x96000000 } else { 0x96FFFFFF });
                    c.dot(p[0].0, p[0].1, r - 1.5 * self.scale, self.ink);
                    let l = g.layout(&self.n.to_string(), (r * 1.15).round(), true);
                    let (w, h) = size_of(&l);
                    c.layout(&l, p[0].0 - w / 2.0, p[0].1 - h / 2.0, on);
                }
                Tool::Blur | Tool::Select => {}
            }
        }
    }
}

/// Whether an ink asks for a dark edge and dark figures on it.
fn light(argb: u32) -> bool {
    let c = |s: u32| (argb >> s & 255) as f32;
    0.299 * c(16) + 0.587 * c(8) + 0.114 * c(0) > 130.0
}

fn from_segment(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// With Shift: a square, or an angle in steps of 45°.
pub fn straight(kind: Tool, a: P, b: P) -> P {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    match kind {
        Tool::Rect | Tool::Ellipse | Tool::Blur => {
            let d = dx.abs().max(dy.abs());
            (a.0 + d.copysign(dx), a.1 + d.copysign(dy))
        }
        _ => {
            let step = std::f32::consts::FRAC_PI_4;
            let (turn, d) = ((dy.atan2(dx) / step).round() * step, dx.hypot(dy));
            (a.0 + d * turn.cos(), a.1 + d * turn.sin())
        }
    }
}

/// A hand's line: curves through the middles of its steps.
fn smooth(g: &Gfx, p: &[P]) -> Result<ID2D1PathGeometry> {
    unsafe {
        let geo = g.d2d.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.BeginFigure(v2(p[0].0, p[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
        for s in p[1..].windows(2) {
            let mid = v2((s[0].0 + s[1].0) / 2.0, (s[0].1 + s[1].1) / 2.0);
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(s[0].0, s[0].1), point2: mid });
        }
        let last = p[p.len() - 1];
        sink.AddLine(v2(last.0, last.1));
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(geo)
    }
}

fn polygon(g: &Gfx, p: &[P]) -> Result<ID2D1PathGeometry> {
    unsafe {
        let geo = g.d2d.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.BeginFigure(v2(p[0].0, p[0].1), D2D1_FIGURE_BEGIN_FILLED);
        for q in &p[1..] {
            sink.AddLine(v2(q.0, q.1));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(geo)
    }
}

/// The outlines of a text's letters, each run where it stands.
fn glyphs(g: &Gfx, l: &IDWriteTextLayout, at: P) -> Vec<ID2D1Geometry> {
    let mut out: Outlines = (g.d2d.clone(), vec![]);
    let r: IDWriteTextRenderer = Outliner.into();
    unsafe { _ = l.Draw(Some(&mut out as *mut _ as _), &r, at.0, at.1) };
    out.1
}

/// What the renderer below is handed: the maker of geometries and the place for them.
type Outlines = (ID2D1Factory, Vec<ID2D1Geometry>);

#[implement(IDWriteTextRenderer, Agile = false)]
struct Outliner;

impl IDWritePixelSnapping_Impl for Outliner_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(TRUE)
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, m: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe { *m = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Outliner_Impl {
    fn DrawGlyphRun(
        &self,
        out: *const core::ffi::c_void,
        x: f32,
        y: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            let run = &*run;
            let out = &mut *(out as *mut Outlines);
            let geo = out.0.CreatePathGeometry()?;
            let sink = geo.Open()?;
            if let Some(face) = run.fontFace.as_ref() {
                face.GetGlyphRunOutline(
                    run.fontEmSize,
                    run.glyphIndices,
                    Some(run.glyphAdvances),
                    (!run.glyphOffsets.is_null()).then_some(run.glyphOffsets),
                    run.glyphCount,
                    run.isSideways.as_bool(),
                    run.bidiLevel % 2 == 1,
                    &sink,
                )?;
            }
            sink.Close()?;
            let placed = out.0.CreateTransformedGeometry(&geo, &Matrix3x2::translation(x, y))?;
            out.1.push(placed.cast()?);
        }
        Ok(())
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}

/// The part `r` of a picture `w` wide made unreadable: averaged in cells, then spread smoothly
/// between them. What was under it cannot be worked back from the averages.
pub fn blurred(px: &[u32], w: i32, r: &R, cell: i32) -> Vec<u32> {
    let cell = cell.max(4);
    let (nx, ny) = ((r.w() + cell - 1) / cell, (r.h() + cell - 1) / cell);
    let mut grid = vec![[0f32; 3]; (nx * ny) as usize];
    for j in 0..ny {
        for i in 0..nx {
            let c = R::new(r.l + i * cell, r.t + j * cell, r.l + (i + 1) * cell, r.t + (j + 1) * cell).and(r);
            let (mut s, mut n) = ([0u32; 3], 0);
            for y in c.t..c.b {
                for &p in &px[(y * w + c.l) as usize..(y * w + c.r) as usize] {
                    s[0] += p & 255;
                    s[1] += p >> 8 & 255;
                    s[2] += p >> 16 & 255;
                    n += 1;
                }
            }
            grid[(j * nx + i) as usize] = s.map(|v| v as f32 / n as f32);
        }
    }
    let mut out = Vec::with_capacity((r.w() * r.h()) as usize);
    let at = |i: i32, j: i32| grid[(j.clamp(0, ny - 1) * nx + i.clamp(0, nx - 1)) as usize];
    for y in 0..r.h() {
        let fy = (y as f32 + 0.5) / cell as f32 - 0.5;
        let (j, ky) = (fy.floor() as i32, fy - fy.floor());
        for x in 0..r.w() {
            let fx = (x as f32 + 0.5) / cell as f32 - 0.5;
            let (i, kx) = (fx.floor() as i32, fx - fx.floor());
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            let mut p = 0xFF000000;
            for k in 0..3 {
                let v = (a[k] * (1.0 - kx) + b[k] * kx) * (1.0 - ky) + (c[k] * (1.0 - kx) + d[k] * kx) * ky;
                p |= (v as u32).min(255) << (8 * k);
            }
            out.push(p);
        }
    }
    out
}
