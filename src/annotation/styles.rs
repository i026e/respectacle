use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use super::{Font, Rgb, Style, Tool};
use crate::config;
use serde::{Deserialize, Serialize};

/// The last width and colours of every tool, kept between starts.
pub struct Styles {
    saved: Saved,
    changed: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    font: Font,
    #[serde(flatten)]
    styles: BTreeMap<Tool, Style>,
}

impl Styles {
    pub fn load() -> Self {
        let text = path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        Self::parse(&text)
    }

    /// Anything missing or unusable gets Spectacle's defaults.
    fn parse(text: &str) -> Self {
        let mut saved: Saved = toml::from_str(text).unwrap_or_default();
        for (tool, style) in &mut saved.styles {
            style.width = valid_width(*tool, style.width);
        }
        Self { saved, changed: false }
    }

    /// Writes the file if anything has changed.
    pub fn save(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.changed) {
            return Ok(());
        }
        let Some(path) = path() else { return Ok(()) };
        let text = toml::to_string(&self.saved).map_err(|e| e.to_string())?;
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, text))
            .map_err(|e| format!("{} could not be saved: {e}", path.display()))
    }

    pub fn get(&self, tool: Tool) -> Style {
        self.saved.styles.get(&tool).copied().unwrap_or_else(|| default_style(tool))
    }

    pub fn font(&self) -> &Font {
        &self.saved.font
    }

    pub fn set_font(&mut self, font: Font) {
        if self.saved.font != font {
            self.saved.font = font;
            self.changed = true;
        }
    }

    /// Large text changes in larger steps.
    pub fn step_width(&mut self, tool: Tool, direction: i32) {
        self.change(tool, |style| {
            let step = match style.width {
                24..48 if tool == Tool::Text => 2,
                48..100 if tool == Tool::Text => 4,
                100.. if tool == Tool::Text => 10,
                _ => 1,
            };
            style.width = style.width.saturating_add_signed(direction * step);
        });
    }

    pub fn set_color(&mut self, tool: Tool, fill: bool, color: Rgb) {
        self.change(tool, |style| if fill { style.fill = Some(color) } else { style.color = color });
    }

    /// The colour that the dialog for other colours starts with.
    pub fn color(&self, tool: Tool, fill: bool) -> Rgb {
        let style = self.get(tool);
        style.fill.filter(|_| fill).unwrap_or(style.color)
    }

    pub fn change(&mut self, tool: Tool, change: impl FnOnce(&mut Style)) {
        let old = self.get(tool);
        let mut new = old;
        change(&mut new);
        new.width = valid_width(tool, new.width);
        if new != old {
            self.saved.styles.insert(tool, new);
            self.changed = true;
        }
    }
}

fn path() -> Option<PathBuf> {
    config::folder().map(|d| d.join("tools.toml"))
}

fn valid_width(tool: Tool, width: u32) -> u32 {
    match tool {
        Tool::Text => width.clamp(6, 400),
        // Shapes with a fill can do without an outline
        _ => width.clamp(if tool.has_fill() { 0 } else { 1 }, 99),
    }
}

fn default_style(tool: Tool) -> Style {
    const RED: Rgb = [255, 0, 0];
    let (width, color, fill) = match tool {
        Tool::Freehand | Tool::Line | Tool::Arrow => (4, RED, None),
        Tool::Highlighter => (20, [255, 255, 0], None),
        Tool::Rectangle => (2, [0, 0, 0], Some(RED)),
        Tool::Ellipse => (5, RED, None),
        Tool::Text => (18, RED, None),
    };
    Style { width, color, fill }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_survive_a_restart() {
        let mut styles = Styles::parse("");
        styles.change(Tool::Rectangle, |s| s.fill = None);
        styles.change(Tool::Arrow, |s| s.width = 500);
        let font = Font { family: "Courier New".into(), bold: true, italic: false };
        styles.set_font(font.clone());
        let loaded = Styles::parse(&toml::to_string(&styles.saved).unwrap());
        assert_eq!(*loaded.font(), font);
        assert_eq!(loaded.get(Tool::Rectangle).fill, None);
        assert_eq!(loaded.get(Tool::Arrow).width, 99);
        assert_eq!(loaded.get(Tool::Ellipse), default_style(Tool::Ellipse));
    }

    #[test]
    fn files_from_before_the_text_tool_still_work() {
        let styles = Styles::parse("[arrow]\nwidth = 7\ncolor = [1, 2, 3]");
        assert_eq!(styles.get(Tool::Arrow), Style { width: 7, color: [1, 2, 3], fill: None });
        assert_eq!(*styles.font(), Font::default());
    }

    #[test]
    fn an_unusable_file_gives_the_defaults() {
        assert_eq!(Styles::parse("arrow = 3").get(Tool::Arrow), default_style(Tool::Arrow));
    }
}
