//! Turns state into the values that the overlay and the editor both show.

use crate::annotation::{Canvas, Hover, Rgb, Styles, Tool, font_families};
use crate::config::Hotkeys;
use crate::geometry::{Point, Rect};
use crate::platform::Pixels;
use crate::ui;
use slint::{Color, Image, Model, ModelRc, SharedString, VecModel};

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
        can_undo: canvas.can_undo(),
        can_redo: canvas.can_redo(),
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
        is_text: tool == Tool::Text,
        font: (&styles.font().family).into(),
        bold: styles.font().bold,
        italic: styles.font().italic,
        ..state
    }
}

/// Fills the list of fonts when the text tool is used for the first time.
pub fn load_fonts(canvas: &Canvas, fonts: &ui::Fonts) {
    if canvas.tool != Some(Tool::Text) || fonts.get_names().row_count() > 0 {
        return;
    }
    let names: Vec<SharedString> = font_families().into_iter().map(Into::into).collect();
    fonts.on_position({
        let names = names.clone();
        move |name| names.iter().position(|n| *n == name).unwrap_or(0) as i32
    });
    fonts.set_names(ModelRc::new(VecModel::from(names)));
}

/// Numbers used by `cursor-shape` in overlay.slint and editor.slint, while a tool is active.
pub fn cursor_shape(canvas: &Canvas, p: Point) -> i32 {
    match canvas.hover(p) {
        Hover::Nothing => 0,
        Hover::Typing => 6,
        Hover::Text => 7,
    }
}

/// `place` is relative to the picture that the layer covers.
pub fn layer(picture: Pixels, place: Rect) -> ui::Layer {
    ui::Layer { picture: Image::from_rgba8(picture), x: place.x, y: place.y, width: place.w, height: place.h }
}

fn color([r, g, b]: Rgb) -> Color {
    Color::from_rgb_u8(r, g, b)
}
