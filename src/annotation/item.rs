use super::text::Text;
use crate::geometry::{Point, Rect};
use serde::{Deserialize, Serialize};

pub type Rgb = [u8; 3];

/// Same order as the buttons in tools.slint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Freehand,
    Highlighter,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Freehand,
        Tool::Highlighter,
        Tool::Line,
        Tool::Arrow,
        Tool::Rectangle,
        Tool::Ellipse,
        Tool::Text,
    ];

    pub fn has_fill(self) -> bool {
        matches!(self, Tool::Rectangle | Tool::Ellipse)
    }

    fn is_freehand(self) -> bool {
        matches!(self, Tool::Freehand | Tool::Highlighter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    /// Logical pixels. For text, the size of the letters.
    pub width: u32,
    pub color: Rgb,
    #[serde(default)]
    pub fill: Option<Rgb>,
}

/// Keys held while drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift: straight lines, 45 degree steps, squares and circles.
    pub snap: bool,
    /// Ctrl: the start point becomes the centre of a rectangle or ellipse.
    pub center: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Segment {
    Line(Point2),
    Curve { control: Point2, end: Point2 },
}

pub(super) type Point2 = (f32, f32);

/// One drawing, in physical pixels on the virtual desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub(super) tool: Tool,
    pub(super) width: f32,
    pub(super) color: Rgb,
    pub(super) fill: Option<Rgb>,
    pub(super) scale: f32,
    /// Where the mouse button was pressed.
    start: Point2,
    /// One end or corner; differs from `start` when drawing from the centre.
    pub(super) from: Point2,
    pub(super) to: Point2,
    pub(super) segments: Vec<Segment>,
    /// Only for the text tool; it reaches from `from` to `to`.
    pub(super) text: Option<Text>,
}

impl Item {
    pub fn new(tool: Tool, style: Style, start: Point, scale: f32) -> Self {
        let start = (start.x as f32, start.y as f32);
        Self {
            tool,
            width: style.width as f32 * scale,
            color: style.color,
            fill: style.fill.filter(|_| tool.has_fill()),
            scale,
            start,
            from: start,
            to: start,
            segments: Vec::new(),
            text: None,
        }
    }

    pub fn continue_to(&mut self, p: Point, modifiers: Modifiers) {
        let p = (p.x as f32, p.y as f32);
        let (dx, dy) = (p.0 - self.start.0, p.1 - self.start.1);
        match self.tool {
            Tool::Freehand | Tool::Highlighter => {
                if !modifiers.snap {
                    // Smooths the path while drawing
                    let control = self.to;
                    self.to = ((control.0 + p.0) / 2.0, (control.1 + p.1) / 2.0);
                    self.segments.push(Segment::Curve { control, end: self.to });
                    return;
                }
                if matches!(self.segments.last(), Some(Segment::Line(_))) {
                    self.segments.pop();
                }
                self.segments.push(Segment::Line(p));
                self.to = p;
            }
            Tool::Line | Tool::Arrow => {
                self.to = p;
                if modifiers.snap {
                    let longest = dx.abs().max(dy.abs());
                    self.to = if dx.abs() / 1.5 > dy.abs() {
                        (p.0, self.start.1)
                    } else if dx.abs() < dy.abs() / 1.5 {
                        (self.start.0, p.1)
                    } else {
                        (self.start.0 + longest.copysign(dx), self.start.1 + longest.copysign(dy))
                    };
                }
            }
            Tool::Rectangle | Tool::Ellipse => {
                let longest = dx.abs().max(dy.abs());
                let (dx, dy) =
                    if modifiers.snap { (longest.copysign(dx), longest.copysign(dy)) } else { (dx, dy) };
                self.to = (self.start.0 + dx, self.start.1 + dy);
                self.from =
                    if modifiers.center { (self.start.0 - dx, self.start.1 - dy) } else { self.start };
            }
            Tool::Text => {}
        }
    }

    /// Moves a text.
    pub(super) fn translate(&mut self, dx: f32, dy: f32) {
        for p in [&mut self.start, &mut self.from, &mut self.to] {
            *p = (p.0 + dx, p.1 + dy);
        }
    }

    /// Applies keys pressed or released while the mouse is still.
    pub fn change_modifiers(&mut self, p: Point, modifiers: Modifiers) {
        // A freehand path would get an extra point
        if !self.tool.is_freehand() {
            self.continue_to(p, modifiers);
        }
    }

    /// `false` for items that show nothing, such as a line without a length.
    pub fn is_visible(&self) -> bool {
        match self.tool {
            Tool::Freehand | Tool::Highlighter => true,
            Tool::Line | Tool::Arrow => self.from != self.to,
            Tool::Rectangle | Tool::Ellipse => {
                self.from.0 != self.to.0 && self.from.1 != self.to.1 && (self.width > 0.0 || self.fill.is_some())
            }
            Tool::Text => self.text.as_ref().is_some_and(|t| !t.content.trim().is_empty()),
        }
    }

    /// Everything the item can change, including the thickness of its lines and letters that
    /// reach over their edges.
    pub fn bounds(&self) -> Rect {
        let (mut left, mut top) = self.from;
        let (mut right, mut bottom) = self.from;
        let mut add = |p: Point2| {
            left = left.min(p.0);
            top = top.min(p.1);
            right = right.max(p.0);
            bottom = bottom.max(p.1);
        };
        add(self.to);
        for segment in &self.segments {
            match *segment {
                Segment::Line(p) => add(p),
                Segment::Curve { control, end } => {
                    add(control);
                    add(end);
                }
            }
        }
        let head = if self.tool == Tool::Arrow { self.arrow_head_length() } else { 0.0 };
        let margin = self.width / 2.0 + head + 1.0;
        Rect::from_edges(
            (left - margin).floor() as i32,
            (top - margin).floor() as i32,
            (right + margin).ceil() as i32,
            (bottom + margin).ceil() as i32,
        )
    }

    pub(super) fn arrow_head_length(&self) -> f32 {
        (8.0 * self.scale).max(self.width * 3.0)
    }

    /// A highlighter line drawn with Shift ends flat, like a real marker.
    pub(super) fn has_flat_ends(&self) -> bool {
        self.tool == Tool::Highlighter && matches!(self.segments[..], [Segment::Line(_)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style = Style { width: 4, color: [255, 0, 0], fill: None };

    fn drawn(tool: Tool, to: (i32, i32), snap: bool, center: bool) -> Item {
        let mut item = Item::new(tool, STYLE, Point { x: 100, y: 100 }, 1.0);
        item.continue_to(Point { x: to.0, y: to.1 }, Modifiers { snap, center });
        item
    }

    #[test]
    fn shift_snaps_lines_to_45_degree_steps() {
        for (to, expected) in [
            ((160, 110), (160.0, 100.0)),
            ((95, 30), (100.0, 30.0)),
            ((150, 60), (150.0, 50.0)),
            ((60, 145), (55.0, 145.0)),
        ] {
            assert_eq!(drawn(Tool::Arrow, to, true, false).to, expected, "{to:?}");
        }
    }

    #[test]
    fn shapes_can_be_square_and_drawn_from_the_centre() {
        let corners = |i: Item| (i.from, i.to);
        assert_eq!(corners(drawn(Tool::Rectangle, (90, 130), true, false)), ((100.0, 100.0), (70.0, 130.0)));
        assert_eq!(corners(drawn(Tool::Ellipse, (120, 110), false, true)), ((80.0, 90.0), (120.0, 110.0)));

        // Releasing Ctrl brings the corner back to where the drawing began
        let mut item = drawn(Tool::Rectangle, (120, 110), false, true);
        item.change_modifiers(Point { x: 120, y: 110 }, Modifiers::default());
        assert_eq!(corners(item), ((100.0, 100.0), (120.0, 110.0)));
    }

    #[test]
    fn only_items_that_show_something_are_visible() {
        assert!(drawn(Tool::Freehand, (100, 100), false, false).is_visible());
        assert!(!drawn(Tool::Line, (100, 100), false, false).is_visible());
        assert!(!drawn(Tool::Rectangle, (150, 100), false, false).is_visible());

        let mut item = drawn(Tool::Rectangle, (150, 150), false, false);
        item.width = 0.0;
        assert!(!item.is_visible());
        item.fill = Some([0, 0, 0]);
        assert!(item.is_visible());
    }

    #[test]
    fn freehand_with_shift_draws_one_straight_line() {
        let mut item = Item::new(Tool::Highlighter, STYLE, Point { x: 0, y: 0 }, 1.0);
        for x in [10, 20, 30] {
            item.continue_to(Point { x, y: 5 }, Modifiers { snap: true, center: false });
        }
        assert_eq!(item.segments, [Segment::Line((30.0, 5.0))]);
        assert!(item.has_flat_ends());
    }
}
