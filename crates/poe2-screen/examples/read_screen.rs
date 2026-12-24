//! Tries the reader on a screenshot: `read_screen <folder of .webp pictures> <screen.bmp>...`, or
//! the reader of troops with `CARDS=1` and a folder of portraits. `SIZE=0.5`: the items of a tab that
//! draws them at half their size.

use std::{env, error::Error, fs, path::Path, time::Instant};

use poe2_screen::{Cards, Finder, Known, Part, Picture, Written, read_count, read_version};

/// A 24-bit BMP file.
fn read_bmp(path: &Path) -> Result<Picture, Box<dyn Error>> {
    let bytes = fs::read(path)?;
    let number = |at: usize| -> Result<i32, Box<dyn Error>> {
        Ok(i32::from_le_bytes(
            bytes.get(at..at + 4).ok_or("too short")?.try_into()?,
        ))
    };
    let (start, width, height) = (
        usize::try_from(number(10)?)?,
        usize::try_from(number(18)?)?,
        usize::try_from(number(22)?)?,
    );
    let row = (width * 3).next_multiple_of(4);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in (0..height).rev() {
        let line = bytes.get(start + y * row..).ok_or("too short")?;
        for pixel in line.get(..width * 3).ok_or("too short")?.chunks_exact(3) {
            rgba.extend([pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    Ok(Picture::new(width, height, rgba)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    let [_, folder, screens @ ..] = args.as_slice() else {
        return Err("usage: read_screen <folder of .webp pictures> <screen.bmp>...".into());
    };
    let (mut names, mut known) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let Ok(picture) = Picture::from_webp(&fs::read(&path)?) else {
            continue;
        };
        let cases = |pixels: usize| u8::try_from((pixels / 104).max(1));
        known.push(Known {
            id: names.len(),
            cases: (cases(picture.width)?, cases(picture.height)?),
            picture,
        });
        names.push(
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
    }
    if env::var_os("CARDS").is_some() {
        let portraits: Vec<_> = known.into_iter().map(|one| (one.id, one.picture)).collect();
        let cards = Cards::new(&portraits);
        for screen in screens {
            let picture = read_bmp(Path::new(screen))?;
            let start = Instant::now();
            let found = cards.find(&Part {
                window: picture.height,
                picture,
                left: 0.0,
                top: 0.0,
            });
            println!("{screen}: {} cards in {:?}", found.len(), start.elapsed());
            for one in found {
                let place = (one.left.round(), one.top.round());
                println!(
                    "{place:?} {:.2} {:?} {:?} {}",
                    one.alike, one.count, one.side, names[one.id]
                );
            }
        }
        return Ok(());
    }
    let start = Instant::now();
    let finder = Finder::new(&known);
    println!("{} pictures ready in {:?}", names.len(), start.elapsed());
    let size = env::var("SIZE").map_or(Ok(1.0), |size| size.parse())?;
    for screen in screens {
        println!("{screen}");
        show(&finder, &read_bmp(Path::new(screen))?, size, &names);
    }
    Ok(())
}

fn show(finder: &Finder, screen: &Picture, size: f32, names: &[String]) {
    let start = Instant::now();
    let found = finder.find(screen, size);
    println!("{} found in {:?}", found.len(), start.elapsed());
    let case = Finder::case(screen.height) * size;
    for one in found {
        let corner = (one.left, one.top);
        println!(
            "{:6.0} {:6.0} {:.3} +{:.3} {} {} {}",
            one.left,
            one.top,
            one.alike,
            one.ahead,
            match read_count(screen, corner, case) {
                Written::Nothing => "-".to_owned(),
                Written::Unclear => "?".to_owned(),
                Written::Count(count) => count.to_string(),
            },
            read_version(screen, corner, case),
            names[one.id]
        );
    }
}
