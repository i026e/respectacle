use super::item::Segment;
use super::text::{self, Typing};
use super::{Item, Rgb, Tool};
use crate::geometry::Rect;
use crate::platform::Pixels;
use slint::Rgba8Pixel;
use tiny_skia::{
    BlendMode, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, PixmapMut, Stroke, StrokeDash,
    Transform,
};

const ACCENT: Rgb = [61, 174, 233];

/// Draws the item on the image that shows `area`.
pub fn draw(item: &Item, image: &mut Pixels, area: Rect) {
    // Screenshots are opaque except for gaps between monitors
    let part = item.bounds().intersection(&area);
    let translucent = !part.is_empty() && pixels_of(image, part, area).any(|p| p.a < 255);
    if translucent {
        for p in pixels_of(image, part, area) {
            let multiply = |c: u8| ((u32::from(c) * u32::from(p.a) + 127) / 255) as u8;
            (p.r, p.g, p.b) = (multiply(p.r), multiply(p.g), multiply(p.b));
        }
    }
    draw_premultiplied(item, image, area);
    if translucent {
        for p in pixels_of(image, part, area).filter(|p| p.a > 0) {
            let a = u32::from(p.a);
            let divide = |c: u8| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8;
            (p.r, p.g, p.b) = (divide(p.r), divide(p.g), divide(p.b));
        }
    }
}

fn pixels_of(image: &mut Pixels, part: Rect, area: Rect) -> impl Iterator<Item = &mut Rgba8Pixel> {
    let left = (part.x - area.x) as usize;
    let rows = image.make_mut_slice().chunks_exact_mut(area.w as usize);
    rows.skip((part.y - area.y) as usize)
        .take(part.h as usize)
        .flat_map(move |row| &mut row[left..left + part.w as usize])
}

fn draw_premultiplied(item: &Item, image: &mut Pixels, area: Rect) {
    let (width, height) = (image.width(), image.height());
    let Some(mut target) = PixmapMut::from_bytes(image.make_mut_bytes(), width, height) else { return };
    let transform = Transform::from_translate(-area.x as f32, -area.y as f32);
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    if item.tool == Tool::Highlighter {
        // Keeps dark text readable
        paint.blend_mode = BlendMode::Darken;
    }
    let stroke = Stroke {
        width: item.width,
        line_cap: if item.has_flat_ends() { LineCap::Butt } else { LineCap::Round },
        line_join: LineJoin::Round,
        ..Default::default()
    };

    if item.tool == Tool::Text {
        set_color(&mut paint, item.color);
        let outlines = text::outlines(item);
        if let Some(path) = outlines.letters {
            target.fill_path(&path, &paint, FillRule::Winding, transform, None);
        }
        if let Some(path) = outlines.thickened {
            let stroke = Stroke { width: item.width / 24.0, line_join: LineJoin::Round, ..Default::default() };
            target.stroke_path(&path, &paint, &stroke, transform, None);
        }
        return;
    }
    let Some(path) = outline(item) else { return };
    if let Some(fill) = item.fill {
        set_color(&mut paint, fill);
        target.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }
    if item.width > 0.0 {
        set_color(&mut paint, item.color);
        target.stroke_path(&path, &paint, &stroke, transform, None);
        if let Some(head) = arrow_head(item) {
            target.stroke_path(&head, &paint, &stroke, transform, None);
        }
    }
}

/// `part` of the image that shows `area`, with the item on it.
pub fn layer(item: &Item, image: &Pixels, area: Rect, part: Rect) -> Pixels {
    let mut pixels = crop(image, area, part);
    draw(item, &mut pixels, part);
    pixels
}

/// Like `layer`, for a text that is being entered: also shows the cursor, the selection and a frame.
pub(super) fn typing_layer(typing: &Typing, image: &Pixels, area: Rect, part: Rect) -> Pixels {
    let mut pixels = crop(image, area, part);
    for selected in typing.selection() {
        fill(&mut pixels, part, selected, ACCENT, 128);
    }
    draw(&typing.item, &mut pixels, part);
    if let Some(cursor) = typing.cursor() {
        fill(&mut pixels, part, cursor, typing.item.color, 255);
    }
    frame(&mut pixels, part, typing.frame(), typing.item.scale);
    pixels
}

fn fill(image: &mut Pixels, area: Rect, rect: Rect, [r, g, b]: Rgb, opacity: u8) {
    let (width, height) = (image.width(), image.height());
    let Some(mut target) = PixmapMut::from_bytes(image.make_mut_bytes(), width, height) else { return };
    let (x, y) = ((rect.x - area.x) as f32, (rect.y - area.y) as f32);
    let Some(rect) = tiny_skia::Rect::from_xywh(x, y, rect.w as f32, rect.h as f32) else { return };
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, opacity);
    target.fill_rect(rect, &paint, Transform::identity(), None);
}

fn frame(image: &mut Pixels, area: Rect, rect: Rect, scale: f32) {
    let (width, height) = (image.width(), image.height());
    let Some(mut target) = PixmapMut::from_bytes(image.make_mut_bytes(), width, height) else { return };
    let line = scale.round().max(1.0);
    let (x, y) = ((rect.x - area.x) as f32 + line / 2.0, (rect.y - area.y) as f32 + line / 2.0);
    let Some(rect) = tiny_skia::Rect::from_xywh(x, y, rect.w as f32 - line, rect.h as f32 - line) else { return };
    let mut paint = Paint::default();
    set_color(&mut paint, ACCENT);
    let dash = StrokeDash::new(vec![4.0 * line, 3.0 * line], 0.0);
    let stroke = Stroke { width: line, dash, ..Default::default() };
    target.stroke_path(&PathBuilder::from_rect(rect), &paint, &stroke, Transform::identity(), None);
}

fn crop(image: &Pixels, area: Rect, part: Rect) -> Pixels {
    let mut pixels = Pixels::new(part.w as u32, part.h as u32);
    let left = (part.x - area.x) as usize;
    let rows = image.as_slice().chunks_exact(area.w as usize).skip((part.y - area.y) as usize);
    for (to, from) in pixels.make_mut_slice().chunks_exact_mut(part.w as usize).zip(rows) {
        to.copy_from_slice(&from[left..left + part.w as usize]);
    }
    pixels
}

/// The original image with all items on it.
pub fn redraw<'a>(items: impl IntoIterator<Item = &'a Item>, original: &Pixels, area: Rect) -> Pixels {
    let mut image = original.clone();
    for item in items.into_iter().filter(|i| !i.bounds().intersection(&area).is_empty()) {
        draw(item, &mut image, area);
    }
    image
}

fn set_color(paint: &mut Paint, [r, g, b]: Rgb) {
    paint.set_color_rgba8(r, g, b, 255);
}

fn outline(item: &Item) -> Option<Path> {
    let mut path = PathBuilder::new();
    let (from, to) = (item.from, item.to);
    match item.tool {
        Tool::Freehand | Tool::Highlighter => {
            path.move_to(from.0, from.1);
            for segment in &item.segments {
                match *segment {
                    Segment::Line(p) => path.line_to(p.0, p.1),
                    Segment::Curve { control, end } => path.quad_to(control.0, control.1, end.0, end.1),
                }
            }
            if item.segments.is_empty() {
                // A click makes a dot
                path.line_to(from.0 + 0.01, from.1);
            }
        }
        Tool::Line | Tool::Arrow => {
            path.move_to(from.0, from.1);
            path.line_to(to.0, to.1);
        }
        Tool::Rectangle | Tool::Ellipse => {
            let rect = tiny_skia::Rect::from_ltrb(
                from.0.min(to.0),
                from.1.min(to.1),
                from.0.max(to.0),
                from.1.max(to.1),
            )?;
            if item.tool == Tool::Ellipse {
                path.push_oval(rect);
            } else {
                path.push_rect(rect);
            }
        }
        Tool::Text => return None,
    }
    path.finish()
}

fn arrow_head(item: &Item) -> Option<Path> {
    if item.tool != Tool::Arrow {
        return None;
    }
    let (end, length) = (item.to, item.arrow_head_length());
    let back = (item.from.1 - end.1).atan2(item.from.0 - end.0);
    let side = |degrees: f32| {
        let angle = back + degrees.to_radians();
        (end.0 + length * angle.cos(), end.1 + length * angle.sin())
    };
    let (a, b) = (side(30.0), side(-30.0));
    let mut path = PathBuilder::new();
    path.move_to(a.0, a.1);
    path.line_to(end.0, end.1);
    path.line_to(b.0, b.1);
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Font, Modifiers, Style, TextKey};
    use crate::geometry::Point;

    const AREA: Rect = Rect::new(-50, 10, 120, 90);

    fn background() -> Pixels {
        let mut image = Pixels::new(AREA.w as u32, AREA.h as u32);
        for (i, p) in image.make_mut_slice().iter_mut().enumerate() {
            *p = Rgba8Pixel { r: (i % 251) as u8, g: (i / 97) as u8, b: 180, a: 255 };
        }
        image
    }

    fn item(tool: Tool, fill: Option<Rgb>, points: &[(i32, i32)]) -> Item {
        let style = Style { width: if tool == Tool::Text { 30 } else { 5 }, color: [255, 0, 0], fill };
        let point = |&(x, y)| Point { x, y };
        let mut item = Item::new(tool, style, point(&points[0]), 1.0);
        for p in &points[1..] {
            item.continue_to(point(p), Modifiers::default());
        }
        if tool == Tool::Text {
            let mut typing = Typing::new(style, Font { bold: true, italic: true, ..Font::default() }, point(&points[0]), 1.0);
            typing.key(&TextKey::Insert("Words on\nseveral lines, some outside".into()));
            return typing.item;
        }
        item
    }

    /// What is seen while drawing must be what is saved, including at the edges of a monitor.
    #[test]
    fn layer_matches_the_final_image() {
        for tool in Tool::ALL {
            for points in [&[(-20, 30), (0, 60), (30, 45)][..], &[(-60, 0), (10, 50), (90, 120)]] {
                let item = item(tool, Some([0, 90, 255]), points);
                let before = background();
                let rect = item.bounds().intersection(&AREA);
                let part = layer(&item, &before, AREA, rect);
                let after = redraw(std::slice::from_ref(&item), &before, AREA);
                assert_ne!(after.as_bytes(), before.as_bytes(), "{tool:?} draws nothing");

                for y in 0..AREA.h {
                    for x in 0..AREA.w {
                        let at = Point { x: x + AREA.x, y: y + AREA.y };
                        let shown = if rect.contains(at) {
                            part.as_slice()[((at.y - rect.y) * rect.w + at.x - rect.x) as usize]
                        } else {
                            before.as_slice()[(y * AREA.w + x) as usize]
                        };
                        assert_eq!(shown, after.as_slice()[(y * AREA.w + x) as usize], "{tool:?} at {at:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn highlighter_keeps_dark_pixels() {
        let mut image = Pixels::new(20, 20);
        image.make_mut_slice().fill(Rgba8Pixel { r: 255, g: 255, b: 255, a: 255 });
        image.make_mut_slice()[10 * 20 + 10] = Rgba8Pixel { r: 0, g: 0, b: 0, a: 255 };
        let style = Style { width: 10, color: [255, 255, 0], fill: None };
        let mut item = Item::new(Tool::Highlighter, style, Point { x: 2, y: 10 }, 1.0);
        item.continue_to(Point { x: 18, y: 10 }, Modifiers { snap: true, center: false });
        draw(&item, &mut image, Rect::new(0, 0, 20, 20));
        assert_eq!(image.as_slice()[10 * 20 + 10], Rgba8Pixel { r: 0, g: 0, b: 0, a: 255 });
        assert_eq!(image.as_slice()[10 * 20 + 5], Rgba8Pixel { r: 255, g: 255, b: 0, a: 255 });
    }

    #[test]
    fn a_click_draws_a_dot() {
        let image = redraw(&[item(Tool::Freehand, None, &[(0, 50)])], &background(), AREA);
        assert_eq!(image.as_slice()[(40 * AREA.w + 50) as usize], Rgba8Pixel { r: 255, g: 0, b: 0, a: 255 });
    }

    #[test]
    fn drawings_in_a_gap_between_monitors_keep_their_colour() {
        let image = redraw(&[item(Tool::Arrow, None, &[(-30, 20), (30, 80)])], &Pixels::new(120, 90), AREA);
        let drawn: Vec<_> = image.as_slice().iter().filter(|p| p.a > 0).collect();
        assert!(drawn.iter().any(|p| p.a < 255), "the edges are smooth");
        assert!(drawn.iter().all(|p| (p.r, p.g, p.b) == (255, 0, 0)));
    }
}
