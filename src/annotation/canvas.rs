use super::{Document, Item, Modifiers, Style, Tool, draw, layer, redraw};
use crate::geometry::{Point, Rect};
use crate::platform::Pixels;

/// Pictures that are being drawn on: one per monitor in the overlay, a single one in the editor.
pub struct Canvas {
    /// Where the pictures are on the virtual desktop.
    areas: Vec<Rect>,
    originals: Vec<Pixels>,
    /// The originals with all finished drawings: what is shown and what is exported.
    annotated: Vec<Pixels>,
    /// Where `annotated` has changed since the last call of `take_changed`.
    changed: Rect,
    document: Document,
    /// The drawings when the picture was last saved or copied, if it ever was.
    kept: Option<Vec<Item>>,
    pub tool: Option<Tool>,
    drawing: Option<Item>,
    modifiers: Modifiers,
}

impl Canvas {
    pub fn new(areas: Vec<Rect>, originals: Vec<Pixels>, document: Document) -> Self {
        let annotated = areas.iter().zip(&originals).map(|(a, o)| redraw(document.items(), o, *a)).collect();
        Self {
            areas,
            originals,
            annotated,
            changed: Rect::default(),
            document,
            kept: None,
            tool: None,
            drawing: None,
            modifiers: Modifiers::default(),
        }
    }

    pub fn originals(&self) -> &[Pixels] {
        &self.originals
    }

    pub fn annotated(&self) -> &[Pixels] {
        &self.annotated
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// `items` are now in a file or on the clipboard.
    pub fn keep(&mut self, items: Vec<Item>) {
        self.kept = Some(items);
    }

    pub fn is_unsaved(&self) -> bool {
        self.kept.as_deref() != Some(self.document.items())
    }

    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
    }

    /// Chooses a tool, or none if it was active already.
    pub fn toggle_tool(&mut self, index: i32) {
        let clicked = Tool::ALL.get(index as usize).copied();
        self.tool = if self.tool == clicked { None } else { clicked };
    }

    /// Starts a drawing. `scale` is the size of a logical pixel.
    pub fn press(&mut self, tool: Tool, style: Style, p: Point, scale: f32) {
        self.finish();
        self.drawing = Some(Item::new(tool, style, p, scale));
    }

    pub fn continue_to(&mut self, p: Point) {
        if let Some(item) = &mut self.drawing {
            item.continue_to(p, self.modifiers);
        }
    }

    /// `p` is where the pointer is.
    pub fn set_modifiers(&mut self, modifiers: Modifiers, p: Point) {
        self.modifiers = modifiers;
        if let Some(item) = &mut self.drawing {
            item.change_modifiers(p, modifiers);
        }
    }

    pub fn finish(&mut self) {
        let Some(item) = self.drawing.take().filter(Item::is_visible) else { return };
        let bounds = item.bounds();
        for (area, image) in self.areas.iter().zip(&mut self.annotated) {
            if !area.intersection(&bounds).is_empty() {
                draw(&item, image, *area);
            }
        }
        self.document.add(item);
        self.changed = self.changed.union(&bounds);
    }

    pub fn undo(&mut self) {
        self.finish();
        let changed = self.document.undo();
        self.redraw(changed);
    }

    pub fn redo(&mut self) {
        self.finish();
        let changed = self.document.redo();
        self.redraw(changed);
    }

    fn redraw(&mut self, changed: Option<Rect>) {
        let Some(changed) = changed else { return };
        for (i, area) in self.areas.iter().enumerate() {
            if !area.intersection(&changed).is_empty() {
                self.annotated[i] = redraw(self.document.items(), &self.originals[i], *area);
            }
        }
        self.changed = self.changed.union(&changed);
    }

    pub fn take_changed(&mut self) -> Rect {
        std::mem::take(&mut self.changed)
    }

    /// The part of a picture that the drawing in progress changes.
    pub fn layer_area(&self, index: usize) -> Option<Rect> {
        let item = self.drawing.as_ref().filter(|d| d.is_visible())?;
        Some(item.bounds().intersection(&self.areas[index])).filter(|r| !r.is_empty())
    }

    /// `part` of a picture with the drawing in progress. Shown above the picture, so that
    /// the picture itself stays as it is.
    pub fn layer(&self, index: usize, part: Rect) -> Option<Pixels> {
        Some(layer(self.drawing.as_ref()?, &self.annotated[index], self.areas[index], part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_unsaved_unless_it_matches_what_was_kept() {
        let area = Rect::new(0, 0, 20, 20);
        let mut canvas = Canvas::new(vec![area], vec![Pixels::new(20, 20)], Document::default());
        let draw = |canvas: &mut Canvas| {
            let style = Style { width: 2, color: [0; 3], fill: None };
            canvas.press(Tool::Freehand, style, Point { x: 5, y: 5 }, 1.0);
            canvas.finish();
        };
        assert!(canvas.is_unsaved(), "never saved, even without drawings");
        canvas.keep(Vec::new());
        assert!(!canvas.is_unsaved());
        draw(&mut canvas);
        assert!(canvas.is_unsaved());
        canvas.undo();
        assert!(!canvas.is_unsaved());

        canvas.redo();
        canvas.keep(canvas.document().items().to_vec());
        assert!(!canvas.is_unsaved());
        canvas.undo();
        assert!(canvas.is_unsaved());
        draw(&mut canvas);
        assert!(!canvas.is_unsaved(), "the same drawing again");
    }
}
