//! Turns a capture into an image file.

use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::config::Format;
use crate::geometry::Rect;
use crate::platform::Pixels;
use chrono::{DateTime, Local};
use image::{DynamicImage, ImageFormat, ImageResult, RgbaImage};

/// Joins the parts of all monitors inside `area`. Gaps between monitors are transparent.
pub fn crop(monitors: &[Rect], shots: &[Pixels], area: Rect) -> RgbaImage {
    let mut image = RgbaImage::new(area.w as u32, area.h as u32);
    let stride = area.w as usize * 4;
    for (monitor, shot) in monitors.iter().zip(shots) {
        let part = monitor.intersection(&area);
        let source = shot.as_bytes();
        for y in part.y..part.bottom() {
            let from = ((y - monitor.y) as usize * monitor.w as usize + (part.x - monitor.x) as usize) * 4;
            let to = (y - area.y) as usize * stride + (part.x - area.x) as usize * 4;
            let length = part.w as usize * 4;
            image.as_mut()[to..to + length].copy_from_slice(&source[from..from + length]);
        }
    }
    image
}

/// Fills in the pattern's placeholders and removes characters Windows does not allow.
pub fn file_name(pattern: &str, time: DateTime<Local>) -> String {
    let mut name = pattern.to_owned();
    for (placeholder, format) in
        [("<yyyy>", "%Y"), ("<MM>", "%m"), ("<dd>", "%d"), ("<HH>", "%H"), ("<mm>", "%M"), ("<ss>", "%S")]
    {
        name = name.replace(placeholder, &time.format(format).to_string());
    }
    let name: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { "Screenshot".into() } else { name.into() }
}

pub fn extension(format: Format) -> &'static str {
    match format {
        Format::Png => "png",
        Format::Jpeg => "jpg",
    }
}

/// Saves in `folder` without replacing an existing file.
pub fn save_new(image: &RgbaImage, folder: &Path, name: &str, format: Format) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| cannot_save(folder, e))?;
    let extension = extension(format);
    let format = match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
    };
    let mut number = 1;
    loop {
        let suffix = if number == 1 { String::new() } else { format!("-{number}") };
        let path = folder.join(format!("{name}{suffix}.{extension}"));
        match File::create_new(&path) {
            Ok(file) => {
                return match write(image, file, format) {
                    Ok(()) => Ok(path),
                    Err(e) => {
                        let _ = fs::remove_file(&path);
                        Err(cannot_save(&path, e))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(cannot_save(&path, e)),
        }
    }
}

/// Saves as JPEG if the extension asks for it, otherwise as PNG.
pub fn save_to(image: &RgbaImage, path: &Path) -> Result<(), String> {
    let jpeg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
    let format = if jpeg { ImageFormat::Jpeg } else { ImageFormat::Png };
    let file = File::create(path).map_err(|e| cannot_save(path, e))?;
    write(image, file, format).map_err(|e| cannot_save(path, e))
}

fn write(image: &RgbaImage, file: File, format: ImageFormat) -> ImageResult<()> {
    let mut file = BufWriter::new(file);
    if format == ImageFormat::Jpeg {
        // JPEG has no transparency
        let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
        rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 90))?;
    } else {
        image.write_with_encoder(image::codecs::png::PngEncoder::new(&mut file))?;
    }
    file.flush()?;
    Ok(())
}

fn cannot_save(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{} could not be saved: {error}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use slint::Rgba8Pixel;

    #[test]
    fn crop_joins_monitors_and_leaves_gaps_transparent() {
        let monitors = [Rect::new(0, 0, 4, 4), Rect::new(-3, 1, 3, 2)];
        let shots = [(4, 4, 100), (3, 2, 200)].map(|(w, h, base)| {
            let mut p = Pixels::new(w, h);
            for (i, pixel) in p.make_mut_slice().iter_mut().enumerate() {
                *pixel = Rgba8Pixel { r: base + i as u8, g: 0, b: 0, a: 255 };
            }
            p
        });
        let image = crop(&monitors, &shots, Rect::new(-1, 0, 3, 3));
        let red: Vec<_> = image.pixels().map(|p| (p[3] > 0).then_some(p[0])).collect();
        assert_eq!(
            red,
            [None, Some(100), Some(101), Some(202), Some(104), Some(105), Some(205), Some(108), Some(109)]
        );
    }

    #[test]
    fn file_name_fills_placeholders_and_is_always_valid() {
        let time = Local.with_ymd_and_hms(2026, 3, 9, 8, 5, 7).unwrap();
        assert_eq!(file_name("Screenshot_<yyyy><MM><dd>_<HH><mm><ss>", time), "Screenshot_20260309_080507");
        assert_eq!(file_name("a/b:<x>.", time), "a_b__x_");
        assert_eq!(file_name(" . ", time), "Screenshot");
    }

    #[test]
    fn saving_keeps_existing_files_and_follows_the_extension() {
        let folder = std::env::temp_dir().join(format!("screenshooter-test-{}", std::process::id()));
        let image = RgbaImage::from_pixel(8, 8, image::Rgba([10, 200, 30, 255]));

        let first = save_new(&image, &folder, "shot", Format::Png).unwrap();
        let second = save_new(&image, &folder, "shot", Format::Png).unwrap();
        assert_eq!((first.file_name(), second.file_name()), (Some("shot.png".as_ref()), Some("shot-2.png".as_ref())));
        assert_eq!(image::load_from_memory(&fs::read(&first).unwrap()).unwrap().into_rgba8(), image);

        let new_jpeg = save_new(&image, &folder, "shot", Format::Jpeg).unwrap();
        assert_eq!(new_jpeg.file_name(), Some("shot.jpg".as_ref()));
        assert_eq!(image::guess_format(&fs::read(&new_jpeg).unwrap()).unwrap(), ImageFormat::Jpeg);

        let jpeg = folder.join("other.JPG");
        save_to(&image, &jpeg).unwrap();
        assert_eq!(image::guess_format(&fs::read(&jpeg).unwrap()).unwrap(), ImageFormat::Jpeg);
        fs::remove_dir_all(&folder).unwrap();
    }
}
