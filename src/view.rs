//! Turns state into the values that the overlay and the editor both show.

use crate::annotation::{Canvas, Rgb, Styles};
use crate::config::Hotkeys;
use crate::geometry::Rect;
use crate::platform::Pixels;
use crate::ui;
use slint::{Color, Image};

pub fn shortcuts(keys: &Hotkeys) -> ui::Shortcuts {
    ui::Shortcuts {
        save: (&keys.save).into(),
        save_as: (&keys.save_as).into(),
        copy: (&keys.copy).into(),
        edit: (&keys.edit).into(),
        open_with: (&keys.open_with).into(),
        cancel: (&keys.cancel).into(),
        undo: (&keys.undo).into(),
        redo: (&keys.redo).into(),
    }
}

pub fn tools(canvas: &Canvas, styles: &Styles) -> ui::ToolState {
    let state = ui::ToolState {
        tool: canvas.tool.map_or(-1, |t| t as i32),
        can_undo: canvas.document().can_undo(),
        can_redo: canvas.document().can_redo(),
        ..Default::default()
    };
    let Some(tool) = canvas.tool else { return state };
    let style = styles.get(tool);
    ui::ToolState {
        line_width: style.width as i32,
        line_color: color(style.color),
        can_fill: tool.has_fill(),
        has_fill: style.fill.is_some(),
        fill_color: color(style.fill.unwrap_or_default()),
        ..state
    }
}

/// `place` is relative to the picture that the layer covers.
pub fn layer(picture: Pixels, place: Rect) -> ui::Layer {
    ui::Layer { picture: Image::from_rgba8(picture), x: place.x, y: place.y, width: place.w, height: place.h }
}

fn color([r, g, b]: Rgb) -> Color {
    Color::from_rgb_u8(r, g, b)
}
