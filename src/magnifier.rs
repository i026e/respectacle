use crate::geometry::{Point, Rect};
use crate::platform::Pixels;
use slint::Rgba8Pixel;

/// Source pixels shown per axis; odd, so that one pixel is in the centre.
const SIZE: i32 = 21;

/// The pixels around `center`. Anything outside the monitor is black.
pub fn magnify(shot: &Pixels, monitor: Rect, center: Point) -> Pixels {
    let mut out = Pixels::new(SIZE as u32, SIZE as u32);
    let source = shot.as_slice();
    for (i, pixel) in out.make_mut_slice().iter_mut().enumerate() {
        let i = i as i32;
        let p = Point { x: center.x - SIZE / 2 + i % SIZE, y: center.y - SIZE / 2 + i / SIZE };
        *pixel = if monitor.contains(p) {
            source[(p.y - monitor.y) as usize * monitor.w as usize + (p.x - monitor.x) as usize]
        } else {
            Rgba8Pixel { r: 0, g: 0, b: 0, a: 255 }
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centre_pixel_is_exact_and_outside_is_black() {
        let monitor = Rect::new(-40, 10, 40, 30);
        let mut shot = Pixels::new(40, 30);
        for (i, p) in shot.make_mut_slice().iter_mut().enumerate() {
            *p = Rgba8Pixel { r: (i % 40) as u8, g: (i / 40) as u8, b: 7, a: 255 };
        }
        let out = magnify(&shot, monitor, Point { x: -40, y: 12 });
        let row = &out.as_slice()[10 * 21..11 * 21];
        assert_eq!(row[10], Rgba8Pixel { r: 0, g: 2, b: 7, a: 255 });
        assert_eq!(row[11], Rgba8Pixel { r: 1, g: 2, b: 7, a: 255 });
        assert_eq!(row[9], Rgba8Pixel { r: 0, g: 0, b: 0, a: 255 });
    }
}
