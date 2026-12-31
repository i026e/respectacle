//! Zooming in the editor. Slint's software renderer does not smooth scaled pictures,
//! so pictures are reduced here.

use crate::geometry::Rect;
use crate::platform::Pixels;
use slint::Rgba8Pixel;

const MAX_ZOOM: f32 = 8.0;
/// Slint's software renderer counts pixels in 16 bits.
const MAX_SIZE: f32 = 32000.0;

/// The next zoom level, with the steps of Spectacle. `fit` shows the whole picture.
pub fn step(zoom: f32, zoom_in: bool, fit: f32, longest_side: i32) -> f32 {
    let new = if zoom_in {
        let step = if zoom < 1.0 { 0.25 } else if zoom < 2.0 { 0.5 } else { 1.0 };
        zoom - zoom % step + step
    } else {
        let step = if zoom <= 1.0 { 0.25 } else if zoom <= 2.0 { 0.5 } else { 1.0 };
        zoom + (1.0 - zoom % 1.0) % step - step
    };
    let max = MAX_ZOOM.min((MAX_SIZE / longest_side as f32).floor()).max(1.0);
    new.clamp(fit.min(1.0), max)
}

/// Where the content has to be scrolled to, so that the same spot of the picture stays at
/// `pointer` when its size changes. The picture is in the middle if it is smaller than the view.
pub fn scroll(pointer: f32, scrolled: f32, view: f32, old_size: f32, new_size: f32) -> f32 {
    let margin = |size: f32| (view - size).max(0.0) / 2.0;
    let spot = (pointer - scrolled - margin(old_size)) / old_size;
    (pointer - margin(new_size) - spot * new_size).clamp((view - new_size).min(0.0), 0.0)
}

/// The pixels of the reduced picture that show `part`, and all pixels of the picture
/// that they are made of.
pub fn reduced_area(part: Rect, zoom: f32, size: Rect) -> (Rect, Rect) {
    let down = |v: i32| (v as f32 * zoom).floor() as i32;
    let up = |v: i32| (v as f32 * zoom).ceil() as i32;
    let whole = zoomed_size(size, zoom);
    let shown = Rect::from_edges(down(part.x) - 1, down(part.y) - 1, up(part.right()) + 1, up(part.bottom()) + 1)
        .intersection(&whole);
    let source = Rect::from_edges(
        source(shown.x, zoom).0,
        source(shown.y, zoom).0,
        source(shown.right() - 1, zoom).1,
        source(shown.bottom() - 1, zoom).1,
    );
    (shown, source.intersection(&size))
}

/// `part` widened to even positions, which are whole pixels on the screen at 150% as well.
pub fn enlarged_area(part: Rect, size: Rect) -> Rect {
    let even = |v: i32| v.div_euclid(2) * 2;
    Rect::from_edges(even(part.x), even(part.y), even(part.right() + 1), even(part.bottom() + 1)).intersection(&size)
}

/// The size at any zoom, also above 100%.
pub fn zoomed_size(size: Rect, zoom: f32) -> Rect {
    let scaled = |v: i32| ((v as f32 * zoom).round() as i32).max(1);
    Rect::new(0, 0, scaled(size.w), scaled(size.h))
}

/// First and last pixel (exclusive) behind one pixel of the reduced picture.
fn source(pixel: i32, zoom: f32) -> (i32, i32) {
    let start = (pixel as f32 / zoom).floor() as i32;
    (start, ((pixel + 1) as f32 / zoom).ceil() as i32)
}

/// Draws the `shown` part of the reduced picture. `image` has the pixels at `area`.
pub fn reduce(image: &Pixels, area: Rect, shown: Rect, zoom: f32) -> Pixels {
    let mut out = Pixels::new(shown.w as u32, shown.h as u32);
    let pixels = image.as_slice();
    let range = |pixel: i32, start: i32, length: i32| {
        let (from, to) = source(pixel, zoom);
        let from = (from - start).clamp(0, length - 1);
        from as usize..(to - start).clamp(from + 1, length) as usize
    };
    let columns: Vec<_> = (shown.x..shown.right()).map(|x| range(x, area.x, area.w)).collect();
    for (row, y) in out.make_mut_slice().chunks_exact_mut(shown.w as usize).zip(shown.y..) {
        let rows = range(y, area.y, area.h);
        for (pixel, columns) in row.iter_mut().zip(&columns) {
            let mut sum = [0u32; 4];
            for y in rows.clone() {
                let line = &pixels[y * area.w as usize..][..area.w as usize];
                for p in &line[columns.clone()] {
                    let a = u32::from(p.a);
                    sum[0] += u32::from(p.r) * a;
                    sum[1] += u32::from(p.g) * a;
                    sum[2] += u32::from(p.b) * a;
                    sum[3] += a;
                }
            }
            let count = (rows.len() * columns.len()) as u32;
            let color = |v: u32| ((v + sum[3] / 2) / sum[3].max(1)) as u8;
            *pixel = Rgba8Pixel {
                r: color(sum[0]),
                g: color(sum[1]),
                b: color(sum[2]),
                a: ((sum[3] + count / 2) / count) as u8,
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_match_spectacle() {
        let zooms = |mut zoom, zoom_in, count| {
            (0..count)
                .map(|_| {
                    zoom = step(zoom, zoom_in, 0.4, 1920);
                    zoom
                })
                .collect::<Vec<f32>>()
        };
        assert_eq!(zooms(0.4, true, 8), [0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(zooms(3.0, false, 7), [2.0, 1.5, 1.0, 0.75, 0.5, 0.4, 0.4]);
        assert_eq!(step(8.0, true, 0.4, 1920), 8.0);
        // A small picture is never shown smaller than it is just because it fits
        assert_eq!(step(1.0, false, 5.0, 100), 1.0);
        assert!(step(4.0, true, 0.1, 7680) * 7680.0 <= MAX_SIZE);
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        // 1000 px picture in a 500 px view, scrolled by 200: the pointer at 100 is on pixel 300
        assert_eq!(scroll(100.0, -200.0, 500.0, 1000.0, 2000.0), -500.0);
        assert_eq!(scroll(100.0, 0.0, 500.0, 1000.0, 400.0), 0.0);
        // From centred with a margin of 150 to larger than the view, never beyond its edge
        assert_eq!(scroll(250.0, 0.0, 500.0, 200.0, 1000.0), -250.0);
        assert_eq!(scroll(150.0, 0.0, 500.0, 200.0, 1000.0), 0.0);
    }

    #[test]
    fn a_reduced_part_equals_the_same_part_of_the_reduced_picture() {
        let size = Rect::new(0, 0, 101, 67);
        let mut image = Pixels::new(101, 67);
        for (i, p) in image.make_mut_slice().iter_mut().enumerate() {
            *p = Rgba8Pixel { r: (i * 7 % 256) as u8, g: (i % 256) as u8, b: 3, a: 255 };
        }
        for zoom in [0.25, 0.37, 0.75] {
            let all = zoomed_size(size, zoom);
            let whole = reduce(&image, size, all, zoom);
            let (shown, source) = reduced_area(Rect::new(20, 11, 30, 40), zoom, size);
            let mut cut = Pixels::new(source.w as u32, source.h as u32);
            for (i, p) in cut.make_mut_slice().iter_mut().enumerate() {
                let (x, y) = (source.x + i as i32 % source.w, source.y + i as i32 / source.w);
                *p = image.as_slice()[(y * 101 + x) as usize];
            }
            let part = reduce(&cut, source, shown, zoom);
            for (i, p) in part.as_slice().iter().enumerate() {
                let (x, y) = (shown.x + i as i32 % shown.w, shown.y + i as i32 / shown.w);
                assert_eq!(*p, whole.as_slice()[(y * all.w + x) as usize], "{zoom} {x} {y}");
            }
        }
    }
}
