//! The few DDS formats PoB2's tree uses: BC1, BC7 and plain RGBA texture arrays.

use crate::{ArtError, Wanted};

/// Bytes before the pixels: magic number, header and DX10 header.
const HEADER_BYTES: usize = 148;
/// Largest side accepted, so that a damaged file cannot ask for absurd amounts of memory.
const MAX_SIDE: u32 = 8192;

/// Decoded pixels, four bytes each (red, green, blue, alpha).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixels, line by line.
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    Bc1,
    Bc7,
    Rgba,
}

impl Format {
    fn bytes(self, width: u32, height: u32) -> usize {
        let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
        match self {
            Self::Bc1 => blocks * 8,
            Self::Bc7 => blocks * 16,
            Self::Rgba => width as usize * height as usize * 4,
        }
    }
}

fn unsupported(what: impl Into<String>) -> ArtError {
    ArtError::Unsupported(what.into())
}

/// One layer of `texture`, at the largest stored size that fits in `max_size`.
pub fn picture(texture: &[u8], wanted: &Wanted, max_size: u32) -> Result<Picture, ArtError> {
    let number = |at: usize| {
        texture
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| unsupported("file too short"))
    };
    if texture.get(..4) != Some(b"DDS ") || texture.get(84..88) != Some(b"DX10") {
        return Err(unsupported("not a DX10 texture"));
    }
    let (height, width) = (number(12)?, number(16)?);
    let (sizes, layers) = (number(28)?.max(1), number(140)?);
    let format = match number(128)? {
        71 | 72 => Format::Bc1,
        98 | 99 => Format::Bc7,
        28 | 29 => Format::Rgba,
        other => return Err(unsupported(format!("pixel format {other}"))),
    };
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || sizes > 14 {
        return Err(unsupported(format!("size {width} x {height}")));
    }
    if wanted.layer == 0 || wanted.layer > layers {
        return Err(unsupported(format!("layer {} of {layers}", wanted.layer)));
    }

    let side = |full: u32, size: u32| (full >> size).max(1);
    let bytes_of = |size: u32| format.bytes(side(width, size), side(height, size));
    let layer_bytes: usize = (0..sizes).map(bytes_of).sum();
    // The first stored size that is small enough, else the smallest one.
    let chosen = (0..sizes)
        .find(|&size| side(width, size).max(side(height, size)) <= max_size)
        .unwrap_or(sizes - 1);
    let start = HEADER_BYTES
        + layer_bytes * (wanted.layer as usize - 1)
        + (0..chosen).map(bytes_of).sum::<usize>();
    let data = texture
        .get(start..start + bytes_of(chosen))
        .ok_or_else(|| unsupported("file too short"))?;
    let (full_width, full_height) = (side(width, chosen), side(height, chosen));
    let pixels = decode(format, data, full_width, full_height);

    // Only the part in use: the rest of the layer is padding.
    let part = |used: u32, full: u32| match used {
        0 => full,
        used => side(used, chosen).min(full),
    };
    let (width, height) = (
        part(wanted.width, full_width),
        part(wanted.height, full_height),
    );
    let rgba = pixels
        .chunks_exact(full_width as usize * 4)
        .take(height as usize)
        .flat_map(|line| &line[..width as usize * 4])
        .copied()
        .collect();
    Ok(Picture {
        width,
        height,
        rgba,
    })
}

fn decode(format: Format, data: &[u8], width: u32, height: u32) -> Vec<u8> {
    if format == Format::Rgba {
        return data.to_vec();
    }
    let (width, height) = (width as usize, height as usize);
    let block_bytes = if format == Format::Bc1 { 8 } else { 16 };
    let mut pixels = vec![0; width * height * 4];
    for (index, block) in data.chunks_exact(block_bytes).enumerate() {
        let mut square = [0; 64];
        match format {
            Format::Bc1 => bcdec_rs::bc1(block, &mut square, 16),
            _ => bcdec_rs::bc7(block, &mut square, 16),
        }
        let blocks_wide = width.div_ceil(4);
        let (left, top) = (index % blocks_wide * 4, index / blocks_wide * 4);
        for (line, colours) in square.chunks_exact(16).enumerate() {
            if top + line < height {
                let used = (width - left).min(4) * 4;
                let at = ((top + line) * width + left) * 4;
                pixels[at..at + used].copy_from_slice(&colours[..used]);
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A texture array of plain colours: `layers` layers of 4 x 4 pixels, then 2 x 2 and
    /// 1 x 1. Each pixel's red says its layer, its green says its size.
    fn texture(layers: u8) -> Vec<u8> {
        let mut bytes = vec![0; HEADER_BYTES];
        bytes[..4].copy_from_slice(b"DDS ");
        bytes[84..88].copy_from_slice(b"DX10");
        for (at, value) in [(12, 4), (16, 4), (28, 3), (128, 28), (140, layers)] {
            bytes[at] = value;
        }
        for layer in 1..=layers {
            for side in [4_u8, 2, 1] {
                for _ in 0..side * side {
                    bytes.extend([layer, side, 0, 255]);
                }
            }
        }
        bytes
    }

    fn wanted(layer: u32, width: u32, height: u32) -> Wanted {
        Wanted {
            file: String::new(),
            layer,
            width,
            height,
        }
    }

    #[test]
    fn picks_the_layer_and_the_size_that_fits() {
        let read = |layer, max| picture(&texture(3), &wanted(layer, 0, 0), max).expect("picture");

        assert_eq!(read(2, 4).rgba[..2], [2, 4]);
        assert_eq!(read(2, 3).rgba[..2], [2, 2]);
        assert_eq!(read(3, 3).width, 2);
    }

    #[test]
    fn cuts_the_padding_off() {
        let cut = picture(&texture(1), &wanted(1, 3, 2), 4).expect("picture");
        assert_eq!((cut.width, cut.height, cut.rgba.len()), (3, 2, 24));
    }

    #[test]
    fn decodes_a_block_of_one_colour() {
        // BC1: both colours pure red, every pixel uses the first.
        let red = [0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0];
        let pixels = decode(Format::Bc1, &red, 3, 2);
        assert_eq!(pixels, [255, 0, 0, 255].repeat(6));
    }

    #[test]
    fn damaged_files_are_errors() {
        let good = texture(1);
        assert!(picture(&good, &wanted(0, 0, 0), 4).is_err(), "layer 0");
        assert!(
            picture(&good, &wanted(2, 0, 0), 4).is_err(),
            "no such layer"
        );
        assert!(picture(&good[..160], &wanted(1, 0, 0), 4).is_err(), "cut");
        assert!(picture(b"DDS ", &wanted(1, 0, 0), 4).is_err(), "header");
        let mut other = good;
        other[128] = 2;
        assert!(picture(&other, &wanted(1, 0, 0), 4).is_err(), "format");
    }
}
