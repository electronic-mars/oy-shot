//! Where a picture goes: a file or the clipboard.
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::*;

use crate::gfx::header;

/// A picture taken out of the overlay: opaque BGRA, top row first.
#[derive(Clone)]
pub struct Pic {
    pub px: Vec<u32>,
    pub w: i32,
    pub h: i32,
}

impl Pic {
    fn rgb(&self, order: [u32; 3]) -> Vec<u8> {
        self.px.iter().flat_map(|p| order.map(|s| (p >> s) as u8)).collect()
    }

    pub fn png(&self) -> Vec<u8> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&self.rgb([16, 8, 0])).unwrap();
        w.finish().unwrap();
        out
    }

    /// By Windows' own encoder; the thread must have COM.
    pub fn jpeg(&self) -> Result<Vec<u8>> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None::<&IUnknown>, CLSCTX_INPROC_SERVER)?;
            let stream = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut frame, mut bag) = (None, None);
            enc.CreateNewFrame(&mut frame, &mut bag)?;
            let (frame, bag): (IWICBitmapFrameEncode, IPropertyBag2) = (frame.unwrap(), bag.unwrap());
            // no colour thinning: thin red letters on white stay sharp
            for (name, value) in [(w!("ImageQuality"), VARIANT::from(0.92f32)), (w!("JpegYCrCbSubsampling"), VARIANT::from(WICJpegYCrCbSubsampling444.0 as u8))] {
                bag.Write(1, &PROPBAG2 { pstrName: PWSTR(name.0 as _), ..Default::default() }, &value)?;
            }
            frame.Initialize(&bag)?;
            frame.SetSize(self.w as u32, self.h as u32)?;
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format)?;
            frame.WritePixels(self.h as u32, self.w as u32 * 3, &self.rgb([0, 8, 16]))?;
            frame.Commit()?;
            enc.Commit()?;
            let mut end = 0u64;
            stream.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut out = vec![0u8; end as usize];
            stream.Read(out.as_mut_ptr() as _, end as u32, None).ok()?;
            Ok(out)
        }
    }

    pub fn write(&self, to: &Path) -> std::io::Result<()> {
        let jpeg = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
        let bytes = if jpeg { self.jpeg().map_err(std::io::Error::other)? } else { self.png() };
        std::fs::File::create(to)?.write_all(&bytes)
    }

    /// Smaller, to fit `w` by `h`: averaged, for the notice's thumbnail.
    pub fn thumb(&self, w: i32, h: i32) -> Pic {
        let k = (self.w as f32 / w as f32).max(self.h as f32 / h as f32).max(1.0);
        let (w, h) = (((self.w as f32 / k) as i32).max(1), ((self.h as f32 / k) as i32).max(1));
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let (t, b) = (y * self.h / h, ((y + 1) * self.h / h).max(y * self.h / h + 1));
            for x in 0..w {
                let (l, r) = (x * self.w / w, ((x + 1) * self.w / w).max(x * self.w / w + 1));
                let (mut s, mut n) = ([0u32; 3], 0);
                for v in t..b {
                    for p in &self.px[(v * self.w + l) as usize..(v * self.w + r) as usize] {
                        for (i, s) in s.iter_mut().enumerate() {
                            *s += p >> (8 * i) & 255;
                        }
                        n += 1;
                    }
                }
                px.push(0xFF000000 | s[2] / n << 16 | s[1] / n << 8 | s[0] / n);
            }
        }
        Pic { px, w, h }
    }
}

/// A name by the clock that is not taken yet: "OY Shot 2026-12-24 15-30-12 (2).png".
pub fn free_name(dir: &Path, jpeg: bool) -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let ext = if jpeg { "jpg" } else { "png" };
    let name = format!("OY Shot {}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let first = dir.join(format!("{name}.{ext}"));
    std::iter::once(first).chain((2..).map(|n| dir.join(format!("{name} ({n}).{ext}")))).find(|p| !p.exists()).unwrap()
}

/// The clipboard, opened for us; another program may be holding it for a moment.
struct Clip;
impl Clip {
    fn open(owner: HWND) -> Result<Clip> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Clip);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { OpenClipboard(Some(owner)).map(|_| Clip) }
    }
    fn put(&self, format: u32, parts: &[&[u8]]) -> Result<()> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, parts.iter().map(|p| p.len()).sum())?;
            let mut to = GlobalLock(h) as *mut u8;
            for p in parts {
                std::ptr::copy_nonoverlapping(p.as_ptr(), to, p.len());
                to = to.add(p.len());
            }
            _ = GlobalUnlock(h);
            SetClipboardData(format, Some(HANDLE(h.0)))?; // the clipboard owns it now
            Ok(())
        }
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        unsafe { _ = CloseClipboard() }
    }
}

fn bytes<T>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as _, size_of_val(v)) }
}

/// As PNG for those that know it, and as a plain bitmap for all the others.
pub fn copy_picture(owner: HWND, pic: &Pic) -> Result<()> {
    let png = pic.png();
    let mut head = header(pic.w, pic.h).bmiHeader;
    head.biHeight = pic.h; // the bottom row first: some programs know no other
    head.biSizeImage = (pic.px.len() * 4) as u32;
    let rows: Vec<&[u8]> = pic.px.chunks(pic.w as usize).rev().map(bytes).collect();
    let mut parts = vec![bytes(std::slice::from_ref(&head))];
    parts.extend(rows);
    unsafe {
        let clip = Clip::open(owner)?;
        EmptyClipboard()?;
        clip.put(RegisterClipboardFormatW(w!("PNG")), &[&png])?;
        clip.put(CF_DIB.0 as u32, &parts)
    }
}

pub fn copy_text(owner: HWND, text: &str) -> Result<()> {
    let s: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    unsafe {
        let clip = Clip::open(owner)?;
        EmptyClipboard()?;
        clip.put(CF_UNICODETEXT.0 as u32, &[bytes(&s)])
    }
}

pub fn clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        let _clip = Clip::open(owner).ok()?;
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
        let s = PCWSTR(p).to_string().ok();
        _ = GlobalUnlock(HGLOBAL(h.0));
        s
    }
}
