//! The text recogniser of Windows, and the panel of an item found in what it says (ADR-0022).
//!
//! It is a part of Windows and works on this computer: no picture leaves it.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixels of a screen: far below 2^24, and kept positive"
)]

use std::sync::{Mutex, PoisonError};

use poe2_lang::{PanelReading, SeenLine, read_panel};
use poe2_screen::Picture;
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::HSTRING,
};

/// Between two lines of a panel, as a share of the window's height: measured on real screenshots.
const PITCH: f32 = 0.0205;
/// Every line of a panel is centred. How far its middle can be from the others, in lines: a number
/// or a word that was not read moves it further.
const ASIDE: f32 = 0.16;
/// The same, for the first look, which only finds the panel.
const ABOUT: f32 = 0.6;
/// Longest step between two lines of the same panel, in lines.
const STEP: f32 = 3.4;
/// Longest space between two words of a line, in lines. A longer one: a word was not read.
const SPACE: f32 = 0.62;
/// Half of the widest panel, as a share of the window's height.
const HALF: f32 = 0.36;
/// The text of a panel is larger than usual when its lines are this far from each other, and its letters
/// this tall, in lines. Usual: 0.86 to 1.18, and 0.66 to 0.86.
const LARGE: (f32, f32) = (1.21, 0.84);
/// How a panel is read, as many times as it takes: at which size, for a window 1080 pixels high,
/// and whether as ink alone. What one way gets wrong, the others do not.
const WAYS: [[(f32, bool); 3]; 3] = [
    [(1.0, false), (1.35, true), (1.7, false)],
    [(1.0, true), (1.35, false), (1.7, true)],
    [(1.15, false), (1.5, true), (2.0, true)],
];

/// A word, or the words of a line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// What it says.
    pub text: String,
    /// Its place in the picture, in pixels.
    pub left: f32,
    /// See `left`.
    pub top: f32,
    /// See `left`.
    pub right: f32,
    /// See `left`.
    pub bottom: f32,
}

impl TextLine {
    fn middle(&self) -> (f32, f32) {
        (
            f32::midpoint(self.left, self.right),
            f32::midpoint(self.top, self.bottom),
        )
    }
}

/// The recogniser, for one language of the game.
pub struct TextReader(OcrEngine);

/// Held while Windows reads: it refuses to read two pictures at once, and the name of a tab is read
/// beside the panel of an item.
static ALONE: Mutex<()> = Mutex::new(());

/// Languages written with the Latin alphabet: the recogniser of any of them reads the others.
const LATIN: [&str; 6] = ["en", "fr", "de", "es", "pt-BR", "tr"];

/// Whether the recogniser of another such language reads this one.
pub fn is_latin(code: &str) -> bool {
    LATIN.contains(&code)
}

impl TextReader {
    /// `None`: Windows has no recogniser for the script of this language.
    pub fn new(code: &str) -> Option<Self> {
        let engine = |tag: &str| {
            let language = Language::CreateLanguage(&HSTRING::from(tag)).ok()?;
            OcrEngine::TryCreateFromLanguage(&language).ok()
        };
        let own = engine(code);
        if own.is_some() || !LATIN.contains(&code) {
            return own.map(Self);
        }
        let known = OcrEngine::AvailableRecognizerLanguages().ok()?;
        known
            .into_iter()
            .find_map(|language| {
                let tag = language.LanguageTag().ok()?.to_string();
                let is_same = |code: &str| tag.split('-').next() == code.split('-').next();
                LATIN
                    .iter()
                    .any(|code| is_same(code))
                    .then(|| engine(&tag))?
            })
            .map(Self)
    }

    /// The words of `picture`, enlarged `size` times for the recogniser, from top to bottom.
    pub fn read(&self, picture: &Picture, size: f32) -> windows::core::Result<Vec<TextLine>> {
        let enlarged = enlarged(picture, size);
        let (width, height) = (enlarged.width, enlarged.height);
        let mut bgra = enlarged.rgba;
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(&bgra)?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            i32::try_from(width).unwrap_or(0),
            i32::try_from(height).unwrap_or(0),
            BitmapAlphaMode::Ignore,
        )?;
        let read = {
            let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
            self.0.RecognizeAsync(&bitmap)?.join()?
        };
        let mut lines = Vec::new();
        for line in read.Lines()? {
            for word in line.Words()? {
                let at = word.BoundingRect()?;
                let (left, top) = (at.X / size, at.Y / size);
                lines.push(TextLine {
                    text: word.Text()?.to_string(),
                    left,
                    top,
                    right: left + at.Width / size,
                    bottom: top + at.Height / size,
                });
            }
        }
        lines.sort_by(|a, b| a.middle().1.total_cmp(&b.middle().1));
        Ok(lines)
    }
}

/// The picture `size` times as large, its pixels mixed with their neighbours.
fn enlarged(picture: &Picture, size: f32) -> Picture {
    if (size - 1.0).abs() < 0.01 || picture.width < 2 || picture.height < 2 {
        return picture.clone();
    }
    let side = |pixels: usize| ((pixels as f32 * size).round() as usize).max(1);
    let (width, height) = (side(picture.width), side(picture.height));
    // Where each new column or row falls, and how much of the next one it takes.
    let places = |new: usize, old: usize| -> Vec<(usize, u32)> {
        let place = |at: usize| {
            let exact = ((at as f32 + 0.5) / size - 0.5).clamp(0.0, (old - 1) as f32);
            let whole = (exact as usize).min(old - 2);
            (whole, ((exact - whole as f32) * 256.0) as u32)
        };
        (0..new).map(place).collect()
    };
    let columns = places(width, picture.width);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for (y, down) in places(height, picture.height) {
        let row = |y: usize| &picture.rgba[y * picture.width * 4..(y + 1) * picture.width * 4];
        let (upper, lower) = (row(y), row(y + 1));
        for (x, across) in &columns {
            for channel in 0..4 {
                let at = x * 4 + channel;
                let mix = |row: &[u8]| {
                    u32::from(row[at]) * (256 - across) + u32::from(row[at + 4]) * across
                };
                rgba.push(((mix(upper) * (256 - down) + mix(lower) * down) >> 16) as u8);
            }
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}

/// The panel of an item, read in a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// What it says.
    pub item: PanelReading,
    /// Its text in the picture: left, top, right, bottom, in pixels.
    pub place: [f32; 4],
}

/// The panel in `picture`, a part of a window `window` pixels high, when there is one.
///
/// # Errors
///
/// Windows could not read the picture.
pub fn find(
    reader: &TextReader,
    code: &str,
    picture: &Picture,
    window: usize,
) -> windows::core::Result<Option<Panel>> {
    let pitch = PITCH * window as f32;
    let whole = 1080.0 / window as f32;
    // The name stands on a band of its own colour: once it is read as it is, once as ink.
    for (at, seen) in [picture, &ink(picture)].into_iter().enumerate() {
        let size = [1.0, 1.35][at] * whole;
        let lines = lines_of(&reader.read(seen, size)?, pitch);
        for (at, first) in lines.iter().enumerate() {
            let near: Vec<SeenLine> = lines[at..]
                .iter()
                .filter(|line| (line.middle().0 - first.middle().0).abs() < ABOUT * pitch)
                .take(2)
                .map(|line| once(line, pitch))
                .collect();
            if read_panel(code, &near).is_none() {
                continue;
            }
            if let Some(panel) = read_below(reader, code, picture, first.middle(), window)? {
                return Ok(Some(panel));
            }
        }
    }
    Ok(None)
}

/// Words side by side, as lines from top to bottom.
fn lines_of(words: &[TextLine], pitch: f32) -> Vec<TextLine> {
    let mut words: Vec<&TextLine> = words.iter().collect();
    words.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut lines: Vec<TextLine> = Vec::new();
    for word in words {
        let follows = |line: &&mut TextLine| {
            (line.middle().1 - word.middle().1).abs() < 0.4 * pitch
                && (-0.3 * pitch..SPACE * pitch).contains(&(word.left - line.right))
        };
        match lines.iter_mut().find(follows) {
            Some(line) => {
                line.text = format!("{} {}", line.text, word.text);
                line.right = line.right.max(word.right);
                line.top = line.top.min(word.top);
                line.bottom = line.bottom.max(word.bottom);
            }
            None => lines.push(word.clone()),
        }
    }
    lines.sort_by(|a, b| a.middle().1.total_cmp(&b.middle().1));
    lines
}

/// The panel whose name is at `name`.
fn read_below(
    reader: &TextReader,
    code: &str,
    picture: &Picture,
    name: (f32, f32),
    window: usize,
) -> windows::core::Result<Option<Panel>> {
    let (pitch, whole) = (PITCH * window as f32, 1080.0 / window as f32);
    let half = HALF * window as f32;
    let (left, top) = ((name.0 - half).max(0.0), (name.1 - pitch).max(0.0));
    // Down to the bottom of the window: what is cut would be missing without a word.
    let reach = (name.0 + half - left, window as f32);
    let Some(near) = part(picture, (left, top), reach) else {
        return Ok(None);
    };
    let ink = ink(&near);
    let (mut read, mut inked, mut panel) = (Vec::new(), Vec::new(), None);
    for ways in WAYS {
        for (size, is_ink) in ways {
            let near = if is_ink { &ink } else { &near };
            let lines = lines_of(&reader.read(near, size * whole)?, pitch);
            if is_ink {
                inked.extend(lines.iter().cloned());
            }
            read.push(lines);
        }
        let (mut lines, place) = together(&read, name.0 - left, pitch);
        add_unread(&mut lines, &inked, place, pitch);
        let step = step_of(&lines, &read, place, pitch);
        for line in &mut lines {
            line.top /= step;
        }
        if lines.len() < 3 {
            break;
        }
        let place = [
            place[0] + left,
            place[1] + top,
            place[2] + left,
            place[3] + top,
        ];
        panel = read_panel(code, &lines).map(|item| Panel { item, place });
        if panel
            .as_ref()
            .is_none_or(|panel| panel.item.unread.is_empty())
        {
            break;
        }
    }
    Ok(panel)
}

/// The text alone, black on white: a panel lets what is behind it show through, but much darker.
fn ink(picture: &Picture) -> Picture {
    /// Brightness of what is surely not text, and of what surely is.
    const RANGE: (u32, u32) = (80, 170);
    let mut ink = picture.clone();
    for pixel in ink.rgba.chunks_exact_mut(4) {
        let bright = u32::from(pixel[0].max(pixel[1]).max(pixel[2]));
        let share = (bright.clamp(RANGE.0, RANGE.1) - RANGE.0) * 255 / (RANGE.1 - RANGE.0);
        pixel[..3].fill(255 - share as u8);
    }
    ink
}

fn once(line: &TextLine, pitch: f32) -> SeenLine {
    SeenLine {
        readings: vec![line.text.clone()],
        top: line.middle().1 / pitch,
    }
}

/// The lines of the same panel read several times, one with the others of its height, and their
/// place.
fn together(read: &[Vec<TextLine>], about: f32, pitch: f32) -> (Vec<SeenLine>, [f32; 4]) {
    let all = || read.iter().flatten();
    let middles = || all().map(|line| line.middle().0);
    // The middle most lines share.
    let beside = |x: f32| middles().filter(move |other| (other - x).abs() < ASIDE / 2.0 * pitch);
    let middle = middles()
        .filter(|x| (x - about).abs() < ABOUT * pitch)
        .max_by_key(|x| beside(*x).count())
        .unwrap_or(about);
    let shared = beside(middle).count().max(1) as f32;
    let middle = beside(middle).sum::<f32>() / shared;
    let mut column: Vec<&TextLine> = all()
        .filter(|line| (line.middle().0 - middle).abs() < ABOUT * pitch)
        .collect();
    column.sort_by(|a, b| a.middle().1.total_cmp(&b.middle().1));
    let mut rows: Vec<SeenLine> = Vec::new();
    let mut place = [
        middle,
        column.first().map_or(0.0, |line| line.top),
        middle,
        0.0,
    ];
    for line in column {
        let (x, y) = line.middle();
        if place[3] > 0.0 && y - place[3] > STEP * pitch {
            break;
        }
        place[3] = place[3].max(line.bottom);
        // Not centred: a word was missed, or this is something behind the panel.
        if (x - middle).abs() > ASIDE * pitch {
            continue;
        }
        place[0] = place[0].min(line.left);
        place[2] = place[2].max(line.right);
        match rows.last_mut() {
            Some(row) if y / pitch - row.top < 0.4 => row.readings.push(line.text.clone()),
            _ => rows.push(SeenLine {
                readings: vec![line.text.clone()],
                top: y / pitch,
            }),
        }
    }
    (rows, place)
}

/// From one line to the next, in lines of the usual size: another setting of the game writes larger.
fn step_of(lines: &[SeenLine], read: &[Vec<TextLine>], place: [f32; 4], pitch: f32) -> f32 {
    let steps = lines.windows(2).map(|pair| pair[1].top - pair[0].top);
    let least = steps.fold(f32::INFINITY, f32::min);
    let words = read.iter().flatten();
    let inside = words.filter(|line| (place[0]..place[2]).contains(&line.middle().0));
    let mut heights: Vec<f32> = inside.map(|line| line.bottom - line.top).collect();
    heights.sort_by(f32::total_cmp);
    let height = heights.get(heights.len() / 2).copied().unwrap_or_default();
    let is_large = least.is_finite() && least >= LARGE.0 && height >= LARGE.1 * pitch;
    if is_large { least } else { 1.0 }
}

/// Adds the lines of the panel that no reading has whole: what `inked` says there is not what
/// shows through the panel.
fn add_unread(lines: &mut Vec<SeenLine>, inked: &[TextLine], place: [f32; 4], pitch: f32) {
    for line in inked {
        let (x, y) = line.middle();
        let is_inside = (place[0]..place[2]).contains(&x)
            && (place[1]..place[3] + 1.3 * pitch).contains(&y)
            && line.text.chars().filter(|c| c.is_alphanumeric()).count() > 3;
        let top = y / pitch;
        if is_inside && !lines.iter().any(|one| (one.top - top).abs() < 0.6) {
            lines.push(SeenLine {
                readings: Vec::new(),
                top,
            });
        }
    }
    lines.sort_by(|a, b| a.top.total_cmp(&b.top));
}

/// A part of `picture`, from `corner` and as large as `reach`, as far as the picture goes.
pub fn part(picture: &Picture, corner: (f32, f32), reach: (f32, f32)) -> Option<Picture> {
    let from = |at: f32| at.max(0.0) as usize;
    let (left, top) = (from(corner.0), from(corner.1));
    let right = from(corner.0 + reach.0).min(picture.width);
    let bottom = from(corner.1 + reach.1).min(picture.height);
    if left >= right || top >= bottom {
        return None;
    }
    let rgba = (top..bottom)
        .flat_map(|y| {
            let row = y * picture.width;
            &picture.rgba[(row + left) * 4..(row + right) * 4]
        })
        .copied()
        .collect();
    Picture::new(right - left, bottom - top, rgba).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pictures_can_be_asked_for_at_once() {
        let Some(reader) = TextReader::new("en") else {
            return; // Windows reads no Latin letter on this computer
        };
        let picture = Picture::new(600, 400, vec![90; 600 * 400 * 4]).expect("a picture");
        std::thread::scope(|scope| {
            let read = || (0..5).all(|_| reader.read(&picture, 1.0).is_ok());
            let all: Vec<_> = (0..4).map(|_| scope.spawn(read)).collect();
            for one in all {
                assert!(one.join().expect("a reading"));
            }
        });
    }
}
