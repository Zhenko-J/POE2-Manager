//! Pixels in memory, and the smaller copies the search works on.

use std::io::Cursor;

/// Why a picture cannot be used.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ScreenError {
    /// The number of bytes is not the one of this size.
    #[error("a picture of {width} x {height} does not have {bytes} bytes")]
    Size {
        /// Pixels in a row.
        width: usize,
        /// Rows.
        height: usize,
        /// Bytes received.
        bytes: usize,
    },
    /// The file is not a WebP picture.
    #[error("not a picture: {0}")]
    Webp(String),
}

/// Largest side of a picture read from a file.
const MAX_SIDE: u32 = 4096;

/// A picture: red, green, blue and opacity of each pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Pixels in a row.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// Four bytes a pixel.
    pub rgba: Vec<u8>,
}

impl Picture {
    /// # Errors
    ///
    /// [`ScreenError::Size`] when `rgba` does not hold `width` x `height` pixels.
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Result<Self, ScreenError> {
        let wanted = width.checked_mul(height).and_then(|n| n.checked_mul(4));
        if wanted != Some(rgba.len()) || rgba.is_empty() {
            return Err(ScreenError::Size {
                width,
                height,
                bytes: rgba.len(),
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Reads a WebP file.
    ///
    /// # Errors
    ///
    /// [`ScreenError::Webp`] when it is not one, or is unreasonably large.
    pub fn from_webp(bytes: &[u8]) -> Result<Self, ScreenError> {
        let bad = |error: &dyn std::fmt::Display| ScreenError::Webp(error.to_string());
        let mut decoder =
            image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|error| bad(&error))?;
        let (width, height) = decoder.dimensions();
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(bad(&"too large"));
        }
        let size = decoder
            .output_buffer_size()
            .ok_or_else(|| bad(&"too large"))?;
        let mut pixels = vec![0; size];
        decoder
            .read_image(&mut pixels)
            .map_err(|error| bad(&error))?;
        let rgba = if decoder.has_alpha() {
            pixels
        } else {
            pixels
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect()
        };
        Self::new(width as usize, height as usize, rgba)
    }
}

/// Red, green and blue as numbers, one row after the other.
#[derive(Debug, Clone)]
pub(crate) struct Plane {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<f32>,
}

impl Plane {
    /// A copy where `scale` pixels of the picture make one, averaged; `left` and `top` are
    /// where it starts in the picture.
    pub fn of(
        picture: &Picture,
        (left, top): (f32, f32),
        scale: f32,
        width: usize,
        height: usize,
    ) -> Self {
        let columns = spans(left, scale, width, picture.width);
        let rows = spans(top, scale, height, picture.height);
        // Columns first: each row of the picture is read once.
        let mut wide = vec![0.0_f32; width * picture.height * 3];
        for (y, line) in picture.rgba.chunks_exact(picture.width * 4).enumerate() {
            for (x, span) in columns.iter().enumerate() {
                let mut sum = [0.0_f32; 3];
                for (at, weight) in span {
                    let pixel = &line[at * 4..at * 4 + 3];
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += f32::from(*value) * weight;
                    }
                }
                wide[(y * width + x) * 3..][..3].copy_from_slice(&sum);
            }
        }
        let mut rgb = vec![0.0_f32; width * height * 3];
        for (line, span) in rgb.chunks_exact_mut(width * 3).zip(&rows) {
            for (at, weight) in span {
                let from = &wide[at * width * 3..][..width * 3];
                for (total, value) in line.iter_mut().zip(from) {
                    *total += value * weight;
                }
            }
        }
        Self { width, height, rgb }
    }
}

impl Plane {
    /// Same as [`Plane::of`], for a small part of a large picture.
    pub fn of_part(
        picture: &Picture,
        (left, top): (f32, f32),
        scale: f32,
        width: usize,
        height: usize,
    ) -> Self {
        let around = |from: f32, count: usize, available: usize| {
            let first = (from.max(0.0) as usize).min(available - 1);
            let last = (from + count as f32 * scale).max(0.0) as usize + 2;
            first..last.clamp(first + 1, available)
        };
        let columns = around(left, width, picture.width);
        let rows = around(top, height, picture.height);
        let (first_column, first_row) = (columns.start as f32, rows.start as f32);
        let part = Picture {
            width: columns.len(),
            height: rows.len(),
            rgba: rows
                .flat_map(|y| {
                    let line = y * picture.width;
                    &picture.rgba[(line + columns.start) * 4..(line + columns.end) * 4]
                })
                .copied()
                .collect(),
        };
        let corner = (left - first_column, top - first_row);
        Self::of(&part, corner, scale, width, height)
    }
}

/// For each pixel of the copy, the pixels it covers and how much of each.
fn spans(start: f32, scale: f32, count: usize, available: usize) -> Vec<Vec<(usize, f32)>> {
    let last = available.saturating_sub(1);
    (0..count)
        .map(|index| {
            let from = start + index as f32 * scale;
            // Enlarged: the pixel under its middle and the next one, in proportion.
            if scale < 1.0 {
                let middle = (from + scale / 2.0 - 0.5).max(0.0);
                let at = (middle as usize).min(last);
                let part = (middle - at as f32).clamp(0.0, 1.0);
                return vec![(at, 1.0 - part), ((at + 1).min(last), part)];
            }
            let to = from + scale;
            let first = from.max(0.0) as usize;
            let covered: Vec<(usize, f32)> = (first..=last)
                .take_while(|at| (*at as f32) < to)
                .map(|at| {
                    let (a, b) = (at as f32, at as f32 + 1.0);
                    (at, (b.min(to) - a.max(from)).max(0.0) / scale)
                })
                .collect();
            if covered.is_empty() {
                vec![(last, 1.0)]
            } else {
                covered
            }
        })
        .collect()
}
