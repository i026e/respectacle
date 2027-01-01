//! Text on a screenshot: its layout, and entering it.

use std::borrow::Cow;
use std::cell::RefCell;

use super::item::{Item, Point2};
use super::{Style, Tool};
use crate::geometry::{Point, Rect};
use parley::{
    FontContext, FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily, LayoutContext, PlainEditor,
    PlainEditorDriver, PositionedLayoutItem, StyleProperty,
};
use serde::{Deserialize, Serialize};
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{Path, PathBuilder};

/// Space between the text and the frame that is shown while entering it, in logical pixels.
const FRAME_PADDING: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Font {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

impl Default for Font {
    fn default() -> Self {
        let family = if cfg!(windows) { "Segoe UI" } else { "Noto Sans" };
        Self { family: family.into(), bold: false, italic: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Text {
    pub content: String,
    pub font: Font,
}

thread_local! {
    /// Created when text is used for the first time, because it reads the list of installed fonts.
    static FONTS: RefCell<(FontContext, LayoutContext<()>)> = RefCell::default();
}

/// All installed fonts, sorted by name.
pub fn font_families() -> Vec<String> {
    FONTS.with_borrow_mut(|(fonts, _)| {
        let mut names: Vec<String> =
            fonts.collection.family_names().filter(|n| !n.starts_with(['.', '@'])).map(Into::into).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    })
}

fn drive<R>(editor: &mut PlainEditor<()>, f: impl FnOnce(&mut PlainEditorDriver<'_, ()>) -> R) -> R {
    FONTS.with_borrow_mut(|(fonts, layouts)| {
        let mut driver = editor.driver(fonts, layouts);
        let result = f(&mut driver);
        driver.refresh_layout();
        result
    })
}

fn set_style(editor: &mut PlainEditor<()>, size: f32, font: &Font) {
    let families =
        vec![FontFamilyName::Named(font.family.clone().into()), FontFamilyName::Generic(GenericFamily::SansSerif)];
    let styles = editor.edit_styles();
    styles.insert(StyleProperty::FontSize(size));
    styles.insert(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(families))));
    styles.insert(StyleProperty::FontWeight(if font.bold { FontWeight::BOLD } else { FontWeight::NORMAL }));
    styles.insert(StyleProperty::FontStyle(if font.italic { FontStyle::Italic } else { FontStyle::Normal }));
}

/// The same layout is used while entering a text and for the finished one.
fn editor(item: &Item) -> PlainEditor<()> {
    let mut editor = PlainEditor::new(item.width);
    if let Some(text) = &item.text {
        set_style(&mut editor, item.width, &text.font);
        editor.set_text(&text.content);
    }
    drive(&mut editor, |_| ());
    editor
}

/// The shapes of all letters.
pub(super) struct Outlines {
    pub letters: Option<Path>,
    /// Letters of fonts without a bold variant. They also need an outline.
    pub thickened: Option<Path>,
}

pub(super) fn outlines(item: &Item) -> Outlines {
    let editor = editor(item);
    let (mut letters, mut thickened) = (PathBuilder::new(), PathBuilder::new());
    let lines = editor.try_layout().into_iter().flat_map(|layout| layout.lines());
    for part in lines.flat_map(|line| line.items()) {
        let PositionedLayoutItem::GlyphRun(glyphs) = part else { continue };
        let run = glyphs.run();
        let Ok(font) = FontRef::from_index(run.font().data.as_ref(), run.font().index) else { continue };
        let outlines = font.outline_glyphs();
        let skew = run.synthesis().skew().map_or(0.0, |degrees| degrees.to_radians().tan());
        let variation: Vec<_> = run.normalized_coords().iter().map(|c| NormalizedCoord::from_bits(c.to_bits())).collect();
        for glyph in glyphs.positioned_glyphs() {
            let Some(outline) = outlines.get(GlyphId::new(glyph.id)) else { continue };
            let location = LocationRef::new(&variation);
            let origin = (item.from.0 + glyph.x, item.from.1 + glyph.y);
            let draw = |path: &mut PathBuilder| {
                let settings = DrawSettings::unhinted(Size::new(run.font_size()), location);
                let _ = outline.draw(settings, &mut Pen { path, origin, skew });
            };
            draw(&mut letters);
            if run.synthesis().embolden() {
                draw(&mut thickened);
            }
        }
    }
    Outlines { letters: letters.finish(), thickened: thickened.finish() }
}

/// Fonts have the y axis pointing up, pictures down.
struct Pen<'a> {
    path: &'a mut PathBuilder,
    origin: Point2,
    skew: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Point2 {
        (self.origin.0 + x + y * self.skew, self.origin.1 - y)
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p.0, p.1);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p.0, p.1);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (self.at(cx, cy), self.at(x, y));
        self.path.quad_to(c.0, c.1, p.0, p.1);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
    /// Start and end of the line.
    Home,
    End,
}

/// What a key does while entering a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextKey {
    Insert(String),
    /// `far` is with Ctrl: whole words, or to the start or end of the text.
    Move { direction: Direction, far: bool, select: bool },
    DeleteBack { word: bool },
    Delete { word: bool },
    SelectAll,
    Copy,
    Cut,
    Paste,
    Finish,
}

/// The text before a change, and its selection.
struct Snapshot {
    content: String,
    anchor: usize,
    focus: usize,
}

/// A text that is being entered.
pub(super) struct Typing {
    editor: PlainEditor<()>,
    pub item: Item,
    /// The finished text that is being changed, with its number in the document.
    pub original: Option<(u32, Item)>,
    /// The mouse button is held.
    pub selecting: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Letters typed one after the other are undone together.
    in_word: bool,
}

impl Typing {
    /// The first line is centred on `p`.
    pub fn new(style: Style, font: Font, p: Point, scale: f32) -> Self {
        let mut item = Item::new(Tool::Text, style, p, scale);
        item.text = Some(Text { content: String::new(), font });
        let mut typing = Self::with(item, None);
        let height = typing.item.to.1 - typing.item.from.1;
        typing.item.translate(0.0, -(height / 2.0).round());
        typing
    }

    /// Changes a finished text. The cursor goes to `p`.
    pub fn change(object: u32, item: Item, p: Point) -> Self {
        let mut typing = Self::with(item.clone(), Some((object, item)));
        typing.point(p, false);
        typing
    }

    fn with(item: Item, original: Option<(u32, Item)>) -> Self {
        let editor = editor(&item);
        let mut typing =
            Self { editor, item, original, selecting: false, undo: Vec::new(), redo: Vec::new(), in_word: false };
        typing.sync();
        typing
    }

    /// Brings the item up to date with the editor.
    fn sync(&mut self) {
        if let Some(text) = &mut self.item.text {
            text.content = self.editor.raw_text().into();
        }
        if let Some(layout) = self.editor.try_layout() {
            self.item.to = (self.item.from.0 + layout.full_width(), self.item.from.1 + layout.height());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.editor.raw_text().trim().is_empty()
    }

    pub fn is_changed(&self) -> bool {
        self.original.as_ref().map_or(!self.is_empty(), |(_, original)| *original != self.item)
    }

    pub fn selected(&self) -> Option<&str> {
        self.editor.selected_text()
    }

    /// Moves the cursor to a place on the picture, or selects up to there.
    pub fn point(&mut self, p: Point, select: bool) {
        let (x, y) = (p.x as f32 - self.item.from.0, p.y as f32 - self.item.from.1);
        drive(&mut self.editor, |d| if select { d.extend_selection_to_point(x, y) } else { d.move_to_point(x, y) });
        self.in_word = false;
    }

    pub fn set_style(&mut self, style: Style, font: &Font) {
        self.item.width = style.width as f32 * self.item.scale;
        self.item.color = style.color;
        if let Some(text) = &mut self.item.text {
            text.font = font.clone();
        }
        set_style(&mut self.editor, self.item.width, font);
        drive(&mut self.editor, |_| ());
        self.sync();
    }

    /// Clipboard keys and `Finish` are handled elsewhere.
    pub fn key(&mut self, key: &TextKey) {
        let word = matches!(key, TextKey::Insert(text) if !text.contains(char::is_whitespace));
        if let TextKey::Move { direction, far, select } = *key {
            drive(&mut self.editor, |d| move_cursor(d, direction, far, select));
            self.in_word = false;
            return;
        }
        let before = self.snapshot();
        drive(&mut self.editor, |d| match key {
            TextKey::Insert(text) => d.insert_or_replace_selection(text),
            TextKey::DeleteBack { word: false } => d.backdelete(),
            TextKey::DeleteBack { word: true } => match last_letter(d) {
                Some(start) if d.editor.raw_selection().is_collapsed() => {
                    d.extend_selection_to_byte(start);
                    d.delete_selection();
                }
                _ => d.backdelete_word(),
            },
            TextKey::Delete { word: false } => d.delete(),
            TextKey::Delete { word: true } => d.delete_word(),
            TextKey::Cut => d.delete_selection(),
            TextKey::SelectAll => d.select_all(),
            _ => {}
        });
        if before.content != self.editor.raw_text() {
            if !(word && self.in_word) {
                self.undo.push(before);
            }
            self.redo.clear();
        }
        self.in_word = word;
        self.sync();
    }

    fn snapshot(&self) -> Snapshot {
        let selection = self.editor.raw_selection();
        Snapshot {
            content: self.editor.raw_text().into(),
            anchor: selection.anchor().index(),
            focus: selection.focus().index(),
        }
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// `false` if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else { return false };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    pub fn redo(&mut self) {
        let Some(snapshot) = self.redo.pop() else { return };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.editor.set_text(&snapshot.content);
        drive(&mut self.editor, |d| {
            d.move_to_byte(snapshot.anchor);
            d.extend_selection_to_byte(snapshot.focus);
        });
        self.in_word = false;
        self.sync();
    }

    /// Shown around the text while it is being entered.
    pub fn frame(&self) -> Rect {
        let padding = FRAME_PADDING * self.item.scale;
        let (from, to) = (self.item.from, self.item.to);
        Rect::from_edges(
            (from.0 - padding).floor() as i32,
            (from.1 - padding).floor() as i32,
            (to.0 + padding).ceil() as i32,
            (to.1 + padding).ceil() as i32,
        )
    }

    /// Everything that is shown.
    pub fn bounds(&self) -> Rect {
        self.item.bounds().union(&self.frame())
    }

    pub fn cursor(&self) -> Option<Rect> {
        let width = (1.5 * self.item.scale).round().max(1.0);
        self.editor.cursor_geometry(width).map(|b| self.on_picture(b))
    }

    pub fn selection(&self) -> Vec<Rect> {
        self.editor.selection_geometry().into_iter().map(|(b, _)| self.on_picture(b)).collect()
    }

    fn on_picture(&self, b: parley::BoundingBox) -> Rect {
        let (x, y) = self.item.from;
        Rect::from_edges(
            (x + b.x0 as f32).round() as i32,
            (y + b.y0 as f32).round() as i32,
            (x + b.x1 as f32).round() as i32,
            (y + b.y1 as f32).round() as i32,
        )
    }
}

/// Where the last word starts if it has one letter and the cursor is behind it. Parley would skip
/// it and go to the word before.
fn last_letter(d: &PlainEditorDriver<'_, ()>) -> Option<usize> {
    let text = d.editor.raw_text();
    let (start, letter) = text.char_indices().next_back()?;
    let alone = !letter.is_whitespace() && text[..start].ends_with(char::is_whitespace);
    (alone && d.editor.raw_selection().focus().index() == text.len()).then_some(start)
}

fn move_cursor(d: &mut PlainEditorDriver<'_, ()>, direction: Direction, far: bool, select: bool) {
    use Direction::*;
    match (direction, far, select) {
        (Left, false, false) => d.move_left(),
        (Left, false, true) => d.select_left(),
        (Left, true, false) => match last_letter(d) {
            Some(start) => d.move_to_byte(start),
            None => d.move_word_left(),
        },
        (Left, true, true) => match last_letter(d) {
            Some(start) => d.extend_selection_to_byte(start),
            None => d.select_word_left(),
        },
        (Right, false, false) => d.move_right(),
        (Right, false, true) => d.select_right(),
        (Right, true, false) => d.move_word_right(),
        (Right, true, true) => d.select_word_right(),
        (Up, _, false) => d.move_up(),
        (Up, _, true) => d.select_up(),
        (Down, _, false) => d.move_down(),
        (Down, _, true) => d.select_down(),
        (Home, false, false) => d.move_to_line_start(),
        (Home, false, true) => d.select_to_line_start(),
        (Home, true, false) => d.move_to_text_start(),
        (Home, true, true) => d.select_to_text_start(),
        (End, false, false) => d.move_to_line_end(),
        (End, false, true) => d.select_to_line_end(),
        (End, true, false) => d.move_to_text_end(),
        (End, true, true) => d.select_to_text_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style = Style { width: 20, color: [255, 0, 0], fill: None };

    fn typing(keys: &[TextKey]) -> Typing {
        let mut typing = Typing::new(STYLE, Font::default(), Point { x: 100, y: 100 }, 1.0);
        keys.iter().for_each(|k| typing.key(k));
        typing
    }

    fn insert(text: &str) -> TextKey {
        TextKey::Insert(text.into())
    }

    #[test]
    fn typing_is_undone_word_by_word() {
        let mut t = typing(&["a", "b", " ", "c", "d"].map(insert));
        let mut seen = vec![t.editor.raw_text().to_owned()];
        while t.undo() {
            seen.push(t.editor.raw_text().to_owned());
        }
        assert_eq!(seen, ["ab cd", "ab ", "ab", ""]);
        (0..3).for_each(|_| t.redo());
        assert_eq!(t.editor.raw_text(), "ab cd");
        assert!(!t.can_redo());
        t.key(&insert("e"));
        assert_eq!(t.editor.raw_text(), "ab cde", "the cursor is back at the end");
    }

    #[test]
    fn keys_select_and_replace_text() {
        let back = TextKey::Move { direction: Direction::Left, far: true, select: true };
        let mut t = typing(&[insert("Größe 日本"), insert("\n"), insert("second line"), back]);
        assert_eq!(t.selected(), Some("line"));
        t.key(&insert("x"));
        assert_eq!(t.editor.raw_text(), "Größe 日本\nsecond x");
        t.key(&TextKey::DeleteBack { word: true });
        t.key(&TextKey::SelectAll);
        assert_eq!(t.selected(), Some("Größe 日本\nsecond "));
    }

    #[test]
    fn the_box_follows_the_text() {
        let size = |t: &Typing| (t.item.to.0 - t.item.from.0, t.item.to.1 - t.item.from.1);
        let empty = size(&typing(&[]));
        assert!(empty.1 >= 15.0, "an empty text has room for a line: {empty:?}");
        let (one, two) = (size(&typing(&[insert("word")])), size(&typing(&[insert("word\nword")])));
        assert!(one.0 > empty.0 && one.1 == empty.1, "{one:?}");
        assert_eq!(two, (one.0, one.1 * 2.0));
        let t = typing(&[insert("word")]);
        assert!(t.frame().contains(Point { x: 100, y: 100 }));
        assert_eq!(t.cursor().unwrap().x, t.item.to.0.round() as i32);
    }
}
