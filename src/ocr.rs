//! Text out of a picture, by the recogniser that is in Windows itself. Nothing leaves the computer.
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::*;

use crate::output::Pic;

/// Read in every language Windows can read here, and the most sensible of the results.
pub fn read(pic: &Pic) -> Result<String> {
    let max = OcrEngine::MaxImageDimension()? as i32;
    let small = (pic.w.max(pic.h) * 2 <= max).then(|| twice(pic));
    let pic = small.as_ref().unwrap_or(pic);
    let bytes: Vec<u8> = pic.px.iter().flat_map(|p| p.to_le_bytes()).collect();
    let w = DataWriter::new()?;
    w.WriteBytes(&bytes)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, pic.w, pic.h)?;
    let mut best = (f32::MIN, String::new());
    for lang in OcrEngine::AvailableRecognizerLanguages()? {
        let text = one(&bmp, &lang)?;
        let mark = sense(&text, &lang.LanguageTag()?.to_string_lossy());
        if mark > best.0 {
            best = (mark, text);
        }
    }
    Ok(best.1)
}

fn one(bmp: &SoftwareBitmap, lang: &Language) -> Result<String> {
    let found = OcrEngine::TryCreateFromLanguage(lang)?.RecognizeAsync(bmp)?.join()?;
    let lines: Result<Vec<String>> = found.Lines()?.into_iter().map(|l| Ok(l.Text()?.to_string_lossy())).collect();
    Ok(lines?.join("\n"))
}

/// The recogniser is made for scans: letters of a screen are small for it, twice as big is better.
fn twice(p: &Pic) -> Pic {
    let (w, h) = (p.w * 2, p.h * 2);
    let at = |x: i32, y: i32| p.px[(y.clamp(0, p.h - 1) * p.w + x.clamp(0, p.w - 1)) as usize];
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            // each new pixel lies between four old ones, three parts to one
            let (a, b) = ((x - 1).div_euclid(2), (y - 1).div_euclid(2));
            let (kx, ky) = (if x % 2 == 1 { 1 } else { 3 }, if y % 2 == 1 { 1 } else { 3 });
            let four = [(at(a, b), (4 - kx) * (4 - ky)), (at(a + 1, b), kx * (4 - ky)), (at(a, b + 1), (4 - kx) * ky), (at(a + 1, b + 1), kx * ky)];
            let mix = |s: u32| four.iter().map(|(p, k)| (p >> s & 255) * k).sum::<u32>() / 16 << s;
            px.push(0xFF000000 | mix(0) | mix(8) | mix(16));
        }
    }
    Pic { px, w, h }
}

/// Letters that only a Cyrillic recogniser can give prove the text Cyrillic; without them its
/// reading of Latin words is worse than the others'.
fn sense(text: &str, tag: &str) -> f32 {
    let letters = text.chars().filter(|c| c.is_alphanumeric()).count() as f32;
    let own = text.to_lowercase().chars().filter(|c| ('\u{400}'..='\u{52F}').contains(c) && !"авекмнорстух".contains(*c)).count() as f32;
    let cyrillic = ["ru", "uk", "be", "bg", "sr-cyrl", "kk", "mk"].iter().any(|t| tag.to_lowercase().starts_with(t));
    match (cyrillic, own > letters * 0.12) {
        (true, true) => letters * 2.0,
        (true, false) => letters * 0.5,
        _ => letters,
    }
}
