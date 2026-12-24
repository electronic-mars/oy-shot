//! Text out of a picture, by the recogniser that is in Windows itself. Nothing leaves the computer.
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrWord};
use windows::Storage::Streams::DataWriter;
use windows::core::*;

use crate::gfx::R;
use crate::output::Pic;

/// A word and its place in the picture.
#[derive(Clone, PartialEq, Debug)]
pub struct Word {
    pub text: String,
    pub r: R,
}

pub type Lines = Vec<Vec<Word>>;

/// The place all the words take together.
pub fn bounds(words: &[Word]) -> R {
    words.iter().map(|w| w.r).reduce(|a, b| a.or(&b)).unwrap_or_default()
}

pub fn joined(lines: &Lines) -> String {
    lines.iter().map(|l| l.iter().map(|w| &*w.text).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

/// Read in every language Windows can read here, and the most sensible of the results.
pub fn read(pic: &Pic) -> Result<Lines> {
    let max = OcrEngine::MaxImageDimension()? as i32;
    let small = (pic.w.max(pic.h) * 2 <= max).then(|| twice(pic));
    let k = if small.is_some() { 2.0 } else { 1.0 };
    let pic = small.as_ref().unwrap_or(pic);
    let bytes: Vec<u8> = pic.px.iter().flat_map(|p| p.to_le_bytes()).collect();
    let w = DataWriter::new()?;
    w.WriteBytes(&bytes)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, pic.w, pic.h)?;
    let mut best = (f32::MIN, vec![]);
    for lang in OcrEngine::AvailableRecognizerLanguages()? {
        let lines = one(&bmp, &lang, k)?;
        let mark = sense(&joined(&lines), &lang.LanguageTag()?.to_string_lossy());
        if mark > best.0 {
            best = (mark, lines);
        }
    }
    Ok(rows(best.1))
}

/// Windows cuts a line at every wide space; the pieces that stand near are one line again.
fn rows(lines: Lines) -> Lines {
    let mut pieces: Vec<_> = lines.into_iter().enumerate().filter(|l| !l.1.is_empty()).collect();
    pieces.sort_by_key(|l| bounds(&l.1).l);
    let mut rows: Vec<(usize, Vec<Word>)> = vec![];
    for (i, piece) in pieces {
        let b = bounds(&piece);
        let near = rows.iter_mut().find(|r| {
            let a = bounds(&r.1);
            let h = a.h().min(b.h());
            a.b.min(b.b) - a.t.max(b.t) > h / 2 && (-h..2 * h).contains(&(b.l - a.r))
        });
        match near {
            Some(r) => {
                r.0 = r.0.min(i);
                r.1.extend(piece);
            }
            None => rows.push((i, piece)),
        }
    }
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}

/// `k`: how many times the picture was enlarged.
fn one(bmp: &SoftwareBitmap, lang: &Language, k: f32) -> Result<Lines> {
    let found = OcrEngine::TryCreateFromLanguage(lang)?.RecognizeAsync(bmp)?.join()?;
    let word = |w: OcrWord| {
        let b = w.BoundingRect()?;
        let r = R::new((b.X / k).floor() as i32, (b.Y / k).floor() as i32, ((b.X + b.Width) / k).ceil() as i32, ((b.Y + b.Height) / k).ceil() as i32);
        Ok(Word { text: w.Text()?.to_string_lossy(), r })
    };
    found.Lines()?.into_iter().map(|l| l.Words()?.into_iter().map(word).collect()).collect()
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
