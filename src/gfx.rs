//! Drawing: Direct2D in software over a plain memory bitmap. No GPU device is made, so there is
//! nothing to wait for at the hotkey and no driver memory to keep. The same calls paint the
//! screen and the saved file.
use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

/// A rectangle in whole pixels: left, top, right, bottom.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct R {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl R {
    pub const fn new(l: i32, t: i32, r: i32, b: i32) -> R {
        R { l, t, r, b }
    }
    /// From two corners in any order.
    pub fn span(ax: i32, ay: i32, bx: i32, by: i32) -> R {
        R::new(ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
    pub fn grow(&self, d: i32) -> R {
        R::new(self.l - d, self.t - d, self.r + d, self.b + d)
    }
    pub fn shift(&self, dx: i32, dy: i32) -> R {
        R::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    pub fn and(&self, o: &R) -> R {
        R::new(self.l.max(o.l), self.t.max(o.t), self.r.min(o.r), self.b.min(o.b))
    }
    pub fn or(&self, o: &R) -> R {
        if self.empty() {
            return *o;
        }
        if o.empty() {
            return *self;
        }
        R::new(self.l.min(o.l), self.t.min(o.t), self.r.max(o.r), self.b.max(o.b))
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn hits(&self, o: &R) -> bool {
        !self.and(o).empty()
    }
    /// Moved, not resized, to lie inside `o`.
    pub fn inside(&self, o: &R) -> R {
        let dx = (o.l - self.l).max(0) + (o.r - self.r).min(0);
        let dy = (o.t - self.t).max(0) + (o.b - self.b).min(0);
        self.shift(dx, dy)
    }
    pub fn f(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l as f32, top: self.t as f32, right: self.r as f32, bottom: self.b as f32 }
    }
}

impl From<RECT> for R {
    fn from(r: RECT) -> R {
        R::new(r.left, r.top, r.right, r.bottom)
    }
}

/// The house colours: smoked glass, white letters, and teal only for what is on.
pub mod ink {
    /// The glass; how dense it lies is said where it is laid.
    pub const GLASS: u32 = 0x141820;
    /// The same where nothing can show through.
    pub const BG: u32 = 0xFF141820;
    pub const CARD: u32 = 0xD91C1F24;
    pub const LINE_HI: u32 = 0x2EFFFFFF;
    /// The colour of the glass, 72 % of it, over what Windows shows from behind.
    pub const VEIL: u32 = 0xB80E1117;
    /// A card lies lower than the glass around it.
    pub const DEEP: u32 = 0x38000000;
    pub const HAIR: u32 = 0x1AFFFFFF;
    pub const TX: u32 = 0xFFF3F3F3;
    pub const TX2: u32 = 0xFFD0D0D0;
    /// Explanations under the names.
    pub const TX3: u32 = 0xFFAEB4BC;
    pub const OFF: u32 = 0x59F3F3F3;
    /// What lies on the glass: a key, a key under the mouse, a tool in use.
    pub const CHIP: u32 = 0x17FFFFFF;
    pub const HOT: u32 = 0x1FFFFFFF;
    pub const CHOSEN: u32 = 0x30FFFFFF;
    pub const ON: u32 = 0xFF2F8F96;
    pub const ON_HI: u32 = 0xFF38A3AB;
    pub const MAIN: u32 = 0xFF287E85;
    pub const MARK: u32 = 0xFF3FA6AD;
}

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

pub fn rf(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn colour(argb: u32) -> D2D1_COLOR_F {
    let c = |s: u32| ((argb >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: c(24) }
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub wic: IWICImagingFactory,
    pub round: ID2D1StrokeStyle,
    pub dash: ID2D1StrokeStyle,
    family: HSTRING,
    icons: RefCell<HashMap<&'static str, ID2D1PathGeometry>>,
    formats: RefCell<HashMap<(u32, bool), IDWriteTextFormat>>,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None::<&IUnknown>, CLSCTX_INPROC_SERVER)?;
            let style = |dash| D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: dash,
                dashOffset: 0.0,
            };
            let round = d2d.CreateStrokeStyle(&style(D2D1_DASH_STYLE_SOLID), None)?;
            let dash = d2d.CreateStrokeStyle(&style(D2D1_DASH_STYLE_CUSTOM), Some(&[4.0, 3.0]))?;
            // Windows 10 has no Variable face
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let (mut at, mut there) = (0, BOOL(0));
            if let Some(f) = &fonts {
                f.FindFamilyName(w!("Segoe UI Variable Text"), &mut at, &mut there)?;
            }
            let family = HSTRING::from(if there.as_bool() { "Segoe UI Variable Text" } else { "Segoe UI" });
            Ok(Gfx { d2d, dw, wic, round, dash, family, icons: Default::default(), formats: Default::default() })
        }
    }

    pub fn format(&self, px: f32, bold: bool) -> IDWriteTextFormat {
        self.formats
            .borrow_mut()
            .entry((px.to_bits(), bold))
            .or_insert_with(|| unsafe {
                let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
                let f = self
                    .dw
                    .CreateTextFormat(&self.family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px, w!("uk-UA"))
                    .unwrap();
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).unwrap();
                f
            })
            .clone()
    }

    pub fn layout(&self, text: &str, px: f32, bold: bool) -> IDWriteTextLayout {
        let s: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.dw.CreateTextLayout(&s, &self.format(px, bold), 1e5, 1e5).unwrap() }
    }

    /// The text in as many lines as the width asks for.
    pub fn wrapped(&self, text: &str, px: f32, w: f32) -> IDWriteTextLayout {
        let l = self.layout(text, px, false);
        unsafe {
            l.SetMaxWidth(w).unwrap();
            l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).unwrap();
        }
        l
    }

    /// Width and height of a line of text.
    pub fn measure(&self, text: &str, px: f32, bold: bool) -> (f32, f32) {
        size_of(&self.layout(text, px, bold))
    }

    /// The text, ending in "…" if it is wider than `w`.
    pub fn cut(&self, text: &str, px: f32, w: f32) -> String {
        if self.measure(text, px, false).0 <= w {
            return text.into();
        }
        let s: Vec<char> = text.chars().collect();
        let cut = |n: usize| s[..n].iter().collect::<String>().trim_end().to_string() + "…";
        let fits = |n: &usize| self.measure(&cut(*n), px, false).0 <= w;
        cut((0..s.len()).collect::<Vec<_>>().partition_point(fits).saturating_sub(1))
    }

    fn icon(&self, name: &'static str) -> ID2D1PathGeometry {
        self.icons.borrow_mut().entry(name).or_insert_with(|| svg_path(&self.d2d, crate::icons::path(name)).unwrap()).clone()
    }
}

pub fn size_of(l: &IDWriteTextLayout) -> (f32, f32) {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe { l.GetMetrics(&mut m).unwrap() };
    (m.widthIncludingTrailingWhitespace, m.height)
}

/// Memory to paint on: premultiplied BGRA, top row first.
pub struct Canvas {
    bmp: IWICBitmap,
    pub rt: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    pub fn new(g: &Gfx, w: i32, h: i32) -> Result<Canvas> {
        unsafe {
            let bmp = g.wic.CreateBitmap(w as u32, h as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = g.d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&colour(0xFFFFFFFF), None)?;
            Ok(Canvas { bmp, rt, brush, w, h })
        }
    }

    /// The pixels themselves; only between draws.
    pub fn pixels<T>(&self, f: impl FnOnce(&mut [u32]) -> T) -> T {
        unsafe {
            let all = WICRect { X: 0, Y: 0, Width: self.w, Height: self.h };
            let lock = self.bmp.Lock(&all, (WICBitmapLockRead.0 | WICBitmapLockWrite.0) as u32).unwrap();
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            lock.GetDataPointer(&mut n, &mut p).unwrap();
            debug_assert_eq!(lock.GetStride().unwrap(), self.w as u32 * 4);
            f(std::slice::from_raw_parts_mut(p as *mut u32, n as usize / 4))
        }
    }

    pub fn draw(&self, f: impl FnOnce(&Canvas)) {
        unsafe {
            self.rt.BeginDraw();
            f(self);
            self.rt.EndDraw(None, None).unwrap();
        }
    }

    pub fn clip(&self, r: &R) {
        unsafe { self.rt.PushAxisAlignedClip(&r.f(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }
    pub fn unclip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() }
    }
    pub fn offset(&self, x: f32, y: f32) {
        unsafe { self.rt.SetTransform(&Matrix3x2::translation(x, y)) }
    }

    pub fn brush(&self, argb: u32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&colour(argb)) };
        &self.brush
    }

    pub fn fill(&self, r: D2D_RECT_F, radius: f32, argb: u32) {
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.brush(argb)) }
    }

    /// An outline that lies inside the rectangle's edge.
    pub fn edge(&self, r: D2D_RECT_F, radius: f32, width: f32, argb: u32) {
        let d = width / 2.0;
        let rr = D2D1_ROUNDED_RECT {
            rect: rf(r.left + d, r.top + d, r.right - d, r.bottom - d),
            radiusX: (radius - d).max(0.0),
            radiusY: (radius - d).max(0.0),
        };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.brush(argb), width, None) }
    }

    pub fn fade(&self, r: D2D_RECT_F, radius: f32, top: u32, bottom: u32) {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: colour(top) },
                D2D1_GRADIENT_STOP { position: 1.0, color: colour(bottom) },
            ];
            let stops = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).unwrap();
            let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(0.0, r.top), endPoint: v2(0.0, r.bottom) };
            let brush = self.rt.CreateLinearGradientBrush(&line, None, &stops).unwrap();
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
        }
    }

    /// A soft shadow: a stack of faint rounded rectangles, each a pixel wider.
    pub fn shadow(&self, r: D2D_RECT_F, radius: f32, blur: f32, dy: f32, alpha: f32) {
        let n = blur.round().max(1.0) as i32;
        for i in 0..n {
            let d = (i + 1) as f32;
            let a = alpha * 2.0 * (1.0 - i as f32 / n as f32) / n as f32;
            self.fill(rf(r.left - d, r.top - d + dy, r.right + d, r.bottom + d + dy), radius + d, ((a * 255.0) as u32) << 24);
        }
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, argb: u32) {
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: r, radiusY: r }, self.brush(argb)) }
    }
    pub fn ring(&self, x: f32, y: f32, r: f32, width: f32, argb: u32) {
        unsafe { self.rt.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: r, radiusY: r }, self.brush(argb), width, None) }
    }

    pub fn text(&self, g: &Gfx, s: &str, x: f32, y: f32, px: f32, bold: bool, argb: u32) {
        self.layout(&g.layout(s, px, bold), x, y, argb)
    }
    pub fn layout(&self, l: &IDWriteTextLayout, x: f32, y: f32, argb: u32) {
        unsafe { self.rt.DrawTextLayout(v2(x, y), l, self.brush(argb), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
    }
    /// Text with its middle at a point.
    pub fn text_mid(&self, g: &Gfx, s: &str, x: f32, y: f32, px: f32, bold: bool, argb: u32) {
        let l = g.layout(s, px, bold);
        let (w, h) = size_of(&l);
        self.layout(&l, (x - w / 2.0).round(), (y - h / 2.0).round(), argb)
    }

    /// A sign of `size` pixels with its middle at a point.
    pub fn icon(&self, g: &Gfx, name: &'static str, x: f32, y: f32, size: f32, argb: u32) {
        let k = size / 24.0;
        unsafe {
            let mut old = Matrix3x2::default();
            self.rt.GetTransform(&mut old);
            let m = Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: x - size / 2.0 + old.m31, m32: y - size / 2.0 + old.m32 };
            self.rt.SetTransform(&m);
            // never thinner than a pixel on the screen
            self.rt.DrawGeometry(&g.icon(name), self.brush(argb), 1.6f32.max(1.0 / k), &g.round);
            self.rt.SetTransform(&old);
        }
    }

    /// The program's own sign, `size` pixels wide.
    pub fn logo(&self, g: &Gfx, x: f32, y: f32, size: i32) {
        unsafe {
            // up to 48 each size has a drawing of its own
            let icon = crate::win::icon(if size <= 48 { size } else { 256 });
            let whole = g.wic.CreateBitmapFromHICON(icon).unwrap();
            _ = DestroyIcon(icon);
            let small = g.wic.CreateBitmapScaler().unwrap();
            small.Initialize(&whole, size as u32, size as u32, WICBitmapInterpolationModeFant).unwrap();
            let ready = g.wic.CreateFormatConverter().unwrap();
            ready.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).unwrap();
            let bmp = self.rt.CreateBitmapFromWicBitmap(&ready, None).unwrap();
            let (x, y) = (x.round(), y.round());
            self.rt.DrawBitmap(&bmp, Some(&rf(x, y, x + size as f32, y + size as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }

    /// Pixels (BGRA, opaque) drawn enlarged without smoothing, in a rounded frame.
    pub fn magnify(&self, px: &[u32], w: u32, h: u32, to: D2D_RECT_F, radius: f32) {
        self.picture(px, w, h, to, to, radius, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)
    }

    /// Pixels stretched over `to`; only what falls into the rounded `shown` is seen.
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&self, px: &[u32], w: u32, h: u32, to: D2D_RECT_F, shown: D2D_RECT_F, radius: f32, how: D2D1_BITMAP_INTERPOLATION_MODE) {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = self.rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props).unwrap();
            let brush = self
                .rt
                .CreateBitmapBrush(
                    &bmp,
                    Some(&D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: how }),
                    None,
                )
                .unwrap();
            let (sx, sy) = ((to.right - to.left) / w as f32, (to.bottom - to.top) / h as f32);
            brush.SetTransform(&Matrix3x2 { m11: sx, m12: 0.0, m21: 0.0, m22: sy, m31: to.left, m32: to.top });
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: shown, radiusX: radius, radiusY: radius }, &brush);
        }
    }

    /// The part `r` onto a window's DC, whose own zero is this canvas's zero.
    pub fn blit(&self, dc: HDC, r: &R) {
        let r = r.and(&R::new(0, 0, self.w, self.h));
        if r.empty() {
            return;
        }
        self.pixels(|px| unsafe {
            let from = px.as_ptr().add((r.t * self.w) as usize);
            let info = header(self.w, r.h());
            SetDIBitsToDevice(dc, r.l, r.t, r.w() as u32, r.h() as u32, r.l, 0, 0, r.h() as u32, from as _, &info, DIB_RGB_COLORS);
        })
    }
}

/// A 32-bit bitmap with its top row first.
pub fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of_val(&BITMAPINFOHEADER::default()) as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The `d` of an SVG path as a Direct2D geometry (every command but T; SVG arcs are Direct2D's own).
fn svg_path(d2d: &ID2D1Factory, d: &str) -> Result<ID2D1PathGeometry> {
    unsafe {
        let geo = d2d.CreatePathGeometry()?;
        let sink = geo.Open()?;
        let mut at = d.as_bytes();
        let (mut x, mut y, mut sx, mut sy, mut cx, mut cy) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        let (mut cmd, mut open) = (b'M', false);
        loop {
            while let [b' ' | b',', rest @ ..] = at {
                at = rest;
            }
            let Some(&c) = at.first() else { break };
            if c.is_ascii_alphabetic() {
                cmd = c;
                at = &at[1..];
            }
            let rel = cmd.is_ascii_lowercase();
            let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
            let mut n = || number(&mut at);
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    (x, y) = (ox + n(), oy + n());
                    (sx, sy) = (x, y);
                    sink.BeginFigure(v2(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'Z' => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                    (x, y) = (sx, sy);
                }
                b'H' => {
                    x = ox + n();
                    sink.AddLine(v2(x, y));
                }
                b'V' => {
                    y = oy + n();
                    sink.AddLine(v2(x, y));
                }
                b'A' => {
                    let (rx, ry, turn, big, sweep) = (n(), n(), n(), n(), n());
                    (x, y) = (ox + n(), oy + n());
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: v2(x, y),
                        size: D2D_SIZE_F { width: rx, height: ry },
                        rotationAngle: turn,
                        sweepDirection: if sweep != 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if big != 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    });
                }
                b'C' | b'S' => {
                    let p1 = if cmd.eq_ignore_ascii_case(&b'C') { v2(ox + n(), oy + n()) } else { v2(2.0 * x - cx, 2.0 * y - cy) };
                    (cx, cy) = (ox + n(), oy + n());
                    (x, y) = (ox + n(), oy + n());
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p1, point2: v2(cx, cy), point3: v2(x, y) });
                    continue;
                }
                _ => {
                    (x, y) = (ox + n(), oy + n());
                    sink.AddLine(v2(x, y));
                }
            }
            (cx, cy) = (x, y);
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        Ok(geo)
    }
}

/// The next number of a path; Lucide packs them ("a2 2 0 0 1-2.8 0", ".6.6").
fn number(at: &mut &[u8]) -> f32 {
    while let [b' ' | b',', rest @ ..] = at {
        *at = rest;
    }
    let (mut i, mut dot) = (0, false);
    while let Some(&c) = at.get(i) {
        match c {
            b'-' if i == 0 => {}
            b'.' if !dot => dot = true,
            b'0'..=b'9' => {}
            _ => break,
        }
        i += 1;
    }
    let v = std::str::from_utf8(&at[..i]).unwrap().parse().unwrap_or(0.0);
    *at = &at[i..];
    v
}
