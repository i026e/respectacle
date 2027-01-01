use super::render::typing_layer;
use super::text::{Font, TextKey, Typing};
use super::{Document, Item, Modifiers, Style, Tool, draw, layer, redraw};
use crate::geometry::{Point, Rect};
use crate::platform::Pixels;

/// How far the mouse moves a text before it counts as dragging, in logical pixels.
const DRAG_DISTANCE: f32 = 3.0;
/// How close to a text a click still hits it, in logical pixels.
const HIT_DISTANCE: f32 = 4.0;

/// Pictures that are being drawn on: one per monitor in the overlay, a single one in the editor.
pub struct Canvas {
    /// Where the pictures are on the virtual desktop.
    areas: Vec<Rect>,
    originals: Vec<Pixels>,
    /// The originals with all finished drawings: what is shown and what is exported.
    /// A finished text that is being changed or moved is missing.
    annotated: Vec<Pixels>,
    /// Where `annotated` has changed since the last call of `take_changed`.
    changed: Rect,
    document: Document,
    /// The drawings when the picture was last saved or copied, if it ever was.
    kept: Option<Vec<Item>>,
    pub tool: Option<Tool>,
    active: Option<Active>,
    modifiers: Modifiers,
}

/// What is not in the document yet.
enum Active {
    Drawing(Item),
    Typing(Box<Typing>),
    /// The mouse button is held on a finished text.
    Moving(Box<Moving>),
}

struct Moving {
    object: u32,
    original: Item,
    item: Item,
    start: Point,
    moved: bool,
}

/// What a click with the text tool would reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Nothing,
    /// The text that is being entered.
    Typing,
    /// A finished text.
    Text,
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
            active: None,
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
        let typed = matches!(&self.active, Some(Active::Typing(t)) if t.is_changed());
        typed || !self.kept.as_ref().is_some_and(|kept| self.document.items().eq(kept))
    }

    pub fn is_drawing(&self) -> bool {
        match &self.active {
            Some(Active::Drawing(_)) => true,
            Some(Active::Moving(m)) => m.moved,
            _ => false,
        }
    }

    pub fn is_typing(&self) -> bool {
        matches!(self.active, Some(Active::Typing(_)))
    }

    /// The selected part of the text that is being entered.
    pub fn selected_text(&self) -> Option<&str> {
        match &self.active {
            Some(Active::Typing(typing)) => typing.selected(),
            _ => None,
        }
    }

    pub fn hover(&self, p: Point) -> Hover {
        match &self.active {
            Some(Active::Typing(typing)) if typing.frame().contains(p) => Hover::Typing,
            Some(Active::Moving(_)) => Hover::Text,
            _ if self.tool == Some(Tool::Text) && self.text_at(p).is_some() => Hover::Text,
            _ => Hover::Nothing,
        }
    }

    /// Chooses a tool, or none if it was active already.
    pub fn toggle_tool(&mut self, index: i32) {
        self.finish();
        let clicked = Tool::ALL.get(index as usize).copied();
        self.tool = if self.tool == clicked { None } else { clicked };
    }

    /// Starts a drawing. `scale` is the size of a logical pixel.
    pub fn press(&mut self, tool: Tool, style: Style, font: &Font, p: Point, scale: f32) {
        if tool == Tool::Text {
            return self.press_text(style, font, p, scale);
        }
        self.finish();
        self.active = Some(Active::Drawing(Item::new(tool, style, p, scale)));
    }

    fn press_text(&mut self, style: Style, font: &Font, p: Point, scale: f32) {
        let mut only_finish = false;
        if let Some(Active::Typing(typing)) = &mut self.active {
            if typing.frame().contains(p) {
                typing.point(p, self.modifiers.snap);
                typing.selecting = true;
                return;
            }
            only_finish = typing.original.is_some() || !typing.is_empty();
        }
        self.finish();
        if let Some((object, item)) = self.text_at(p) {
            let (original, item) = (item.clone(), item.clone());
            let bounds = original.bounds();
            self.active = Some(Active::Moving(Box::new(Moving { object, original, item, start: p, moved: false })));
            self.redraw(Some(bounds));
        } else if !only_finish {
            self.active = Some(Active::Typing(Box::new(Typing::new(style, font.clone(), p, scale))));
        }
    }

    /// The topmost finished text at a place.
    fn text_at(&self, p: Point) -> Option<(u32, &Item)> {
        let (x, y) = (p.x as f32, p.y as f32);
        self.document.objects().into_iter().rfind(|(_, item)| {
            let margin = HIT_DISTANCE * item.scale;
            item.tool == Tool::Text
                && (item.from.0 - margin..=item.to.0 + margin).contains(&x)
                && (item.from.1 - margin..=item.to.1 + margin).contains(&y)
        })
    }

    pub fn continue_to(&mut self, p: Point) {
        match &mut self.active {
            Some(Active::Drawing(item)) => item.continue_to(p, self.modifiers),
            Some(Active::Typing(typing)) if typing.selecting => typing.point(p, true),
            Some(Active::Moving(m)) => {
                let (dx, dy) = ((p.x - m.start.x) as f32, (p.y - m.start.y) as f32);
                m.moved |= dx.hypot(dy) > DRAG_DISTANCE * m.item.scale;
                if m.moved {
                    m.item = m.original.clone();
                    m.item.translate(dx, dy);
                }
            }
            _ => {}
        }
    }

    /// The mouse button was released. If a click starts changing a finished text, returns its
    /// options for the toolbar.
    pub fn release(&mut self) -> Option<(Style, Font)> {
        match self.active.take() {
            Some(Active::Typing(mut typing)) => {
                typing.selecting = false;
                self.active = Some(Active::Typing(typing));
            }
            Some(Active::Moving(m)) if !m.moved => {
                let width = (m.item.width / m.item.scale).round() as u32;
                let style = Style { width, color: m.item.color, fill: None };
                let font = m.item.text.as_ref().map(|t| t.font.clone());
                self.active = Some(Active::Typing(Box::new(Typing::change(m.object, m.original, m.start))));
                return Some((style, font?));
            }
            other => {
                self.active = other;
                self.finish();
            }
        }
        None
    }

    /// `p` is where the pointer is.
    pub fn set_modifiers(&mut self, modifiers: Modifiers, p: Point) {
        self.modifiers = modifiers;
        if let Some(Active::Drawing(item)) = &mut self.active {
            item.change_modifiers(p, modifiers);
        }
    }

    /// Changes the text that is being entered, if any.
    pub fn set_text_style(&mut self, style: Style, font: &Font) {
        if let Some(Active::Typing(typing)) = &mut self.active {
            typing.set_style(style, font);
        }
    }

    pub fn press_text_key(&mut self, key: &TextKey) {
        match &mut self.active {
            Some(Active::Typing(_)) if *key == TextKey::Finish => self.finish(),
            Some(Active::Typing(typing)) => typing.key(key),
            _ => {}
        }
    }

    pub fn finish(&mut self) {
        match self.active.take() {
            Some(Active::Drawing(item)) => self.add(item),
            Some(Active::Typing(typing)) => {
                let changed = typing.is_changed();
                let Typing { item, original, .. } = *typing;
                match original {
                    Some((object, original)) => self.change(object, &original, item, changed),
                    None => self.add(item),
                }
            }
            Some(Active::Moving(m)) => self.change(m.object, &m.original, m.item, m.moved),
            None => {}
        }
    }

    fn add(&mut self, item: Item) {
        if !item.is_visible() {
            return;
        }
        let bounds = item.bounds();
        for (area, image) in self.areas.iter().zip(&mut self.annotated) {
            if !area.intersection(&bounds).is_empty() {
                draw(&item, image, *area);
            }
        }
        self.document.add(item);
        self.changed = self.changed.union(&bounds);
    }

    /// Shows a finished text again that was being changed or moved.
    fn change(&mut self, object: u32, original: &Item, item: Item, changed: bool) {
        let bounds = original.bounds().union(&item.bounds());
        if changed {
            self.document.change(object, Some(item).filter(Item::is_visible));
        }
        self.redraw(Some(bounds));
    }

    pub fn can_undo(&self) -> bool {
        self.is_typing() || self.document.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        match &self.active {
            Some(Active::Typing(typing)) => typing.can_redo(),
            _ => self.document.can_redo(),
        }
    }

    pub fn undo(&mut self) {
        if let Some(Active::Typing(typing)) = &mut self.active {
            if !typing.undo() {
                self.finish();
            }
            return;
        }
        self.finish();
        let changed = self.document.undo();
        self.redraw(changed);
    }

    pub fn redo(&mut self) {
        if let Some(Active::Typing(typing)) = &mut self.active {
            return typing.redo();
        }
        self.finish();
        let changed = self.document.redo();
        self.redraw(changed);
    }

    fn redraw(&mut self, changed: Option<Rect>) {
        let Some(changed) = changed else { return };
        let hidden = match &self.active {
            Some(Active::Typing(typing)) => typing.original.as_ref().map(|(object, _)| *object),
            Some(Active::Moving(m)) => Some(m.object),
            _ => None,
        };
        let objects = self.document.objects();
        let items: Vec<&Item> = objects.into_iter().filter(|(o, _)| Some(*o) != hidden).map(|(_, i)| i).collect();
        for (i, area) in self.areas.iter().enumerate() {
            if !area.intersection(&changed).is_empty() {
                self.annotated[i] = redraw(items.iter().copied(), &self.originals[i], *area);
            }
        }
        self.changed = self.changed.union(&changed);
    }

    pub fn take_changed(&mut self) -> Rect {
        std::mem::take(&mut self.changed)
    }

    /// The part of a picture that the drawing in progress changes.
    pub fn layer_area(&self, index: usize) -> Option<Rect> {
        let bounds = match self.active.as_ref()? {
            Active::Drawing(item) => item.is_visible().then(|| item.bounds())?,
            Active::Typing(typing) => typing.bounds(),
            Active::Moving(m) => m.item.bounds(),
        };
        Some(bounds.intersection(&self.areas[index])).filter(|r| !r.is_empty())
    }

    /// `part` of a picture with the drawing in progress. Shown above the picture, so that
    /// the picture itself stays as it is.
    pub fn layer(&self, index: usize, part: Rect) -> Option<Pixels> {
        let (image, area) = (&self.annotated[index], self.areas[index]);
        Some(match self.active.as_ref()? {
            Active::Drawing(item) => layer(item, image, area, part),
            Active::Typing(typing) => typing_layer(typing, image, area, part),
            Active::Moving(m) => layer(&m.item, image, area, part),
        })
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
            canvas.press(Tool::Freehand, style, &Font::default(), Point { x: 5, y: 5 }, 1.0);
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
        canvas.keep(canvas.document().items().cloned().collect());
        assert!(!canvas.is_unsaved());
        canvas.undo();
        assert!(canvas.is_unsaved());
        draw(&mut canvas);
        assert!(!canvas.is_unsaved(), "the same drawing again");
    }

    const PLACE: Point = Point { x: 60, y: 60 };
    const OUTSIDE: Point = Point { x: 190, y: 190 };

    fn text_canvas() -> Canvas {
        let area = Rect::new(0, 0, 200, 200);
        let mut canvas = Canvas::new(vec![area], vec![Pixels::new(200, 200)], Document::default());
        canvas.toggle_tool(Tool::Text as i32);
        canvas
    }

    fn click(canvas: &mut Canvas, p: Point) -> Option<(Style, Font)> {
        let style = Style { width: 20, color: [255, 0, 0], fill: None };
        canvas.press(Tool::Text, style, &Font::default(), p, 1.0);
        canvas.release()
    }

    fn enter(canvas: &mut Canvas, text: &str) {
        canvas.press_text_key(&TextKey::Insert(text.into()));
    }

    fn texts(canvas: &Canvas) -> Vec<&str> {
        canvas.document().items().map(|i| i.text.as_ref().unwrap().content.as_str()).collect()
    }

    #[test]
    fn a_click_elsewhere_ends_typing_and_a_click_on_a_text_changes_it() {
        let mut canvas = text_canvas();
        click(&mut canvas, PLACE);
        enter(&mut canvas, "one");
        click(&mut canvas, OUTSIDE);
        assert!(!canvas.is_typing(), "the click only ends typing");
        assert_eq!(texts(&canvas), ["one"]);
        let finished = canvas.annotated()[0].clone();

        let (style, _) = click(&mut canvas, Point { x: PLACE.x + 3, y: PLACE.y }).expect("the options of the text");
        assert_eq!(style.width, 20);
        assert_ne!(canvas.annotated()[0].as_bytes(), finished.as_bytes(), "shown by the layer only");
        canvas.press_text_key(&TextKey::SelectAll);
        enter(&mut canvas, "two");
        assert!(canvas.is_unsaved());
        canvas.press_text_key(&TextKey::Finish);
        assert_eq!(texts(&canvas), ["two"]);

        canvas.undo();
        assert_eq!(texts(&canvas), ["one"]);
        assert_eq!(canvas.annotated()[0].as_bytes(), finished.as_bytes());
    }

    #[test]
    fn a_text_without_letters_leaves_nothing() {
        let mut canvas = text_canvas();
        click(&mut canvas, PLACE);
        enter(&mut canvas, " ");
        canvas.finish();
        assert!(!canvas.can_undo());

        click(&mut canvas, PLACE);
        click(&mut canvas, OUTSIDE);
        assert!(canvas.is_typing(), "an unused text just goes to another place");
        enter(&mut canvas, "x");
        canvas.finish();
        click(&mut canvas, OUTSIDE);
        canvas.press_text_key(&TextKey::SelectAll);
        canvas.press_text_key(&TextKey::Delete { word: false });
        canvas.finish();
        assert!(texts(&canvas).is_empty());
        canvas.undo();
        assert_eq!(texts(&canvas), ["x"]);
    }

    #[test]
    fn dragging_moves_a_text_in_one_step() {
        let mut canvas = text_canvas();
        click(&mut canvas, PLACE);
        enter(&mut canvas, "one");
        canvas.finish();
        let before = canvas.document().items().next().unwrap().from;

        let style = Style { width: 20, color: [255, 0, 0], fill: None };
        canvas.press(Tool::Text, style, &Font::default(), PLACE, 1.0);
        for x in [70, 80, 90] {
            canvas.continue_to(Point { x, y: 50 });
        }
        assert!(canvas.release().is_none());
        assert!(!canvas.is_typing());
        assert_eq!(canvas.document().items().next().unwrap().from, (before.0 + 30.0, before.1 - 10.0));
        canvas.undo();
        assert_eq!(canvas.document().items().next().unwrap().from, before);
    }

    #[test]
    fn undo_first_undoes_typing_and_then_ends_it() {
        let mut canvas = text_canvas();
        click(&mut canvas, PLACE);
        enter(&mut canvas, "one");
        canvas.undo();
        assert!(canvas.is_typing() && canvas.can_redo());
        canvas.redo();
        canvas.undo();
        canvas.undo();
        assert!(!canvas.is_typing());
        assert!(!canvas.can_undo());
    }
}
