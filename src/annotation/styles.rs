use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use super::{Rgb, Style, Tool};
use crate::config;

const MAX_WIDTH: u32 = 99;

/// The last width and colours of every tool, kept between starts.
pub struct Styles {
    styles: BTreeMap<Tool, Style>,
    changed: bool,
}

impl Styles {
    pub fn load() -> Self {
        let text = path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        Self::parse(&text)
    }

    /// Anything missing or unusable gets Spectacle's defaults.
    fn parse(text: &str) -> Self {
        let mut styles: BTreeMap<Tool, Style> = toml::from_str(text).unwrap_or_default();
        for (tool, style) in &mut styles {
            style.width = style.width.clamp(min_width(*tool), MAX_WIDTH);
        }
        Self { styles, changed: false }
    }

    /// Writes the file if anything has changed.
    pub fn save(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.changed) {
            return Ok(());
        }
        let Some(path) = path() else { return Ok(()) };
        let text = toml::to_string(&self.styles).map_err(|e| e.to_string())?;
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, text))
            .map_err(|e| format!("{} could not be saved: {e}", path.display()))
    }

    pub fn get(&self, tool: Tool) -> Style {
        self.styles.get(&tool).copied().unwrap_or_else(|| default_style(tool))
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
        new.width = new.width.clamp(min_width(tool), MAX_WIDTH);
        if new != old {
            self.styles.insert(tool, new);
            self.changed = true;
        }
    }
}

fn path() -> Option<PathBuf> {
    config::folder().map(|d| d.join("tools.toml"))
}

/// Shapes with a fill can do without an outline.
fn min_width(tool: Tool) -> u32 {
    if tool.has_fill() { 0 } else { 1 }
}

fn default_style(tool: Tool) -> Style {
    const RED: Rgb = [255, 0, 0];
    let (width, color, fill) = match tool {
        Tool::Freehand | Tool::Line | Tool::Arrow => (4, RED, None),
        Tool::Highlighter => (20, [255, 255, 0], None),
        Tool::Rectangle => (2, [0, 0, 0], Some(RED)),
        Tool::Ellipse => (5, RED, None),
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
        let loaded = Styles::parse(&toml::to_string(&styles.styles).unwrap());
        assert_eq!(loaded.get(Tool::Rectangle).fill, None);
        assert_eq!(loaded.get(Tool::Arrow).width, MAX_WIDTH);
        assert_eq!(loaded.get(Tool::Ellipse), default_style(Tool::Ellipse));
    }

    #[test]
    fn an_unusable_file_gives_the_defaults() {
        assert_eq!(Styles::parse("arrow = 3").get(Tool::Arrow), default_style(Tool::Arrow));
    }
}
