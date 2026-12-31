//! Selection behaviour, following Spectacle's `SelectionEditor.cpp`
//! (SPDX-FileCopyrightText: 2022 Noah Davis, LGPL-2.0-or-later).

use crate::geometry::{Point, Rect};

const HANDLE_RADIUS: f32 = 9.0;
const MIN_SPACING_BETWEEN_HANDLES: f32 = 20.0;

/// Side of the selection a handle belongs to: -1 left/top, 0 middle, 1 right/bottom.
pub type Side = (i32, i32);

/// Corners come first so that they win where handles overlap.
const HANDLES: [Side; 8] = [(-1, -1), (1, -1), (1, 1), (-1, 1), (0, -1), (1, 0), (0, 1), (-1, 0)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Outside,
    Inside,
    Handle(Side),
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    New { anchor: Point },
    Move { from: Point, original: Rect },
    Resize { side: Side, from: Point, original: Rect },
}

/// Handle centres: every handle lies on one of three columns and one of three rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandleLines {
    pub columns: [i32; 3],
    pub rows: [i32; 3],
}

#[derive(Debug)]
pub struct Selection {
    rect: Rect,
    bounds: Rect,
    drag: Option<Drag>,
    /// Monitors to select under the pointer; empty once the user has adjusted the selection.
    follow: Vec<Rect>,
}

impl Selection {
    pub fn new(bounds: Rect, rect: Rect) -> Self {
        Self { rect: rect.intersection(&bounds), bounds, drag: None, follow: Vec::new() }
    }

    /// Selects whichever monitor the pointer is on until the first click or arrow key.
    pub fn follow_monitors(&mut self, monitors: Vec<Rect>) {
        self.follow = monitors;
    }

    pub fn stop_following(&mut self) {
        self.follow.clear();
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// What an action applies to: everything if nothing is selected.
    pub fn area(&self) -> Rect {
        if self.rect.is_empty() { self.bounds } else { self.rect }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The handle being dragged, if any.
    pub fn dragged_side(&self) -> Option<Side> {
        match self.drag {
            Some(Drag::Resize { side, .. }) => Some(side),
            _ => None,
        }
    }

    pub fn handle_lines(&self, scale: f32) -> HandleLines {
        let r = self.rect;
        let b = self.bounds;
        let radius = (HANDLE_RADIUS * scale).round() as i32;
        let needed = ((4.0 * HANDLE_RADIUS + 2.0 * MIN_SPACING_BETWEEN_HANDLES) * scale).round() as i32;
        let shortest = r.w.min(r.h);
        let (left, top, right, bottom) = if shortest < needed {
            // Too small: the handles float around the selection
            let offset = (needed - shortest) / 2;
            (r.x - offset, r.y - offset, r.right() + offset, r.bottom() + offset)
        } else {
            // At a screen edge: the handles move inside so they stay visible
            (
                r.x.max(b.x + radius),
                r.y.max(b.y + radius),
                r.right().min(b.right() - radius),
                r.bottom().min(b.bottom() - radius),
            )
        };
        HandleLines { columns: [left, r.x + r.w / 2, right], rows: [top, r.y + r.h / 2, bottom] }
    }

    pub fn hit(&self, p: Point, scale: f32) -> Hit {
        if self.rect.is_empty() {
            return Hit::Outside;
        }
        let lines = self.handle_lines(scale);
        let radius = f64::from(HANDLE_RADIUS * scale);
        for (sx, sy) in HANDLES {
            let dx = f64::from(p.x - lines.columns[(sx + 1) as usize]);
            let dy = f64::from(p.y - lines.rows[(sy + 1) as usize]);
            if dx * dx + dy * dy <= radius * radius {
                return Hit::Handle((sx, sy));
            }
        }
        if self.rect.contains(p) { Hit::Inside } else { Hit::Outside }
    }

    pub fn clear(&mut self) {
        self.rect = Rect::default();
        self.drag = None;
    }

    pub fn press(&mut self, p: Point, scale: f32) {
        self.follow.clear();
        self.drag = Some(match self.hit(p, scale) {
            Hit::Outside => Drag::New { anchor: self.clamp(p) },
            Hit::Inside => Drag::Move { from: p, original: self.rect },
            Hit::Handle(side) => Drag::Resize { side, from: p, original: self.rect },
        });
    }

    pub fn drag_to(&mut self, p: Point) {
        let p = self.clamp(p);
        let b = self.bounds;
        match self.drag {
            None => {
                if let Some(monitor) = self.follow.iter().find(|m| m.contains(p)) {
                    self.rect = *monitor;
                }
            }
            // Both end pixels are part of the selection
            Some(Drag::New { anchor }) => {
                self.rect = Rect::from_edges(
                    anchor.x.min(p.x),
                    anchor.y.min(p.y),
                    anchor.x.max(p.x) + 1,
                    anchor.y.max(p.y) + 1,
                );
            }
            Some(Drag::Move { from, original }) => {
                self.rect = self.moved(original, p.x - from.x, p.y - from.y);
            }
            Some(Drag::Resize { side, from, original }) => {
                let (left, right) =
                    resize_axis(side.0, original.x, original.right(), p.x, from.x, b.x, b.right());
                let (top, bottom) =
                    resize_axis(side.1, original.y, original.bottom(), p.y, from.y, b.y, b.bottom());
                self.rect = Rect::from_edges(left, top, right, bottom);
            }
        }
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    /// Moves the selection with the keyboard, or moves its bottom-right corner.
    pub fn nudge(&mut self, dx: i32, dy: i32, resize: bool) {
        if self.rect.is_empty() || self.drag.is_some() {
            return;
        }
        self.follow.clear();
        if resize {
            self.rect.w = (self.rect.w + dx).clamp(1, self.bounds.right() - self.rect.x);
            self.rect.h = (self.rect.h + dy).clamp(1, self.bounds.bottom() - self.rect.y);
        } else {
            self.rect = self.moved(self.rect, dx, dy);
        }
    }

    /// The selected pixel at a side or corner.
    pub fn pixel_at(&self, side: Side) -> Point {
        let pick = |s: i32, start: i32, len: i32| match s {
            -1 => start,
            0 => start + len / 2,
            _ => start + len - 1,
        };
        Point { x: pick(side.0, self.rect.x, self.rect.w), y: pick(side.1, self.rect.y, self.rect.h) }
    }

    fn moved(&self, r: Rect, dx: i32, dy: i32) -> Rect {
        let b = self.bounds;
        Rect {
            x: (r.x + dx).clamp(b.x, b.right() - r.w),
            y: (r.y + dy).clamp(b.y, b.bottom() - r.h),
            ..r
        }
    }

    fn clamp(&self, p: Point) -> Point {
        let b = self.bounds;
        Point { x: p.x.clamp(b.x, b.right() - 1), y: p.y.clamp(b.y, b.bottom() - 1) }
    }
}

/// New start and end of one axis when the edge on `side` follows the pointer.
/// Crossing the opposite edge flips the selection.
fn resize_axis(side: i32, start: i32, end: i32, to: i32, from: i32, min: i32, max: i32) -> (i32, i32) {
    if side == 0 {
        return (start, end);
    }
    let (fixed, edge) = if side < 0 { (end, start) } else { (start, end) };
    // The pointer cannot leave the screen, so its last pixel stands for the screen edge
    let edge = if to == min {
        min
    } else if to == max - 1 {
        max
    } else {
        (edge + to - from).clamp(min, max)
    };
    match edge.cmp(&fixed) {
        std::cmp::Ordering::Less => (edge, fixed),
        std::cmp::Ordering::Greater => (fixed, edge),
        std::cmp::Ordering::Equal if fixed < max => (fixed, fixed + 1),
        std::cmp::Ordering::Equal => (fixed - 1, fixed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two 1920x1080 monitors, one left of the primary.
    const BOUNDS: Rect = Rect::new(-1920, 0, 3840, 1080);

    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    fn drag(s: &mut Selection, from: Point, to: Point) {
        s.press(from, 1.0);
        s.drag_to(to);
        s.release();
    }

    #[test]
    fn new_selection_works_backwards_and_across_monitors() {
        let mut s = Selection::new(BOUNDS, Rect::default());
        drag(&mut s, p(99, 199), p(-100, 50));
        assert_eq!(s.rect(), Rect::new(-100, 50, 200, 150));
    }

    #[test]
    fn new_selection_can_reach_every_screen_edge() {
        let mut s = Selection::new(BOUNDS, Rect::default());
        drag(&mut s, p(-1920, 0), p(5000, 5000));
        assert_eq!(s.rect(), BOUNDS);
    }

    #[test]
    fn click_outside_keeps_the_selection() {
        let r = Rect::new(100, 100, 300, 300);
        let mut s = Selection::new(BOUNDS, r);
        s.press(p(900, 900), 1.0);
        s.release();
        assert_eq!(s.rect(), r);
    }

    #[test]
    fn move_stops_at_the_bounds() {
        let mut s = Selection::new(BOUNDS, Rect::new(100, 100, 300, 300));
        drag(&mut s, p(200, 200), p(-1900, 1079));
        assert_eq!(s.rect(), Rect::new(-1920, 780, 300, 300));
    }

    #[test]
    fn resize_follows_the_grab_point_and_flips() {
        let r = Rect::new(100, 100, 300, 300);
        let mut s = Selection::new(BOUNDS, r);
        drag(&mut s, p(403, 250), p(453, 900));
        assert_eq!(s.rect(), Rect::new(100, 100, 350, 300));

        let mut s = Selection::new(BOUNDS, r);
        drag(&mut s, p(400, 400), p(50, 60));
        assert_eq!(s.rect(), Rect::new(50, 60, 50, 40));
    }

    #[test]
    fn resize_never_becomes_empty() {
        let mut s = Selection::new(BOUNDS, Rect::new(100, 100, 300, 300));
        drag(&mut s, p(400, 250), p(100, 250));
        assert_eq!(s.rect(), Rect::new(100, 100, 1, 300));
    }

    #[test]
    fn resize_reaches_the_screen_edge_from_an_inset_handle() {
        let mut s = Selection::new(BOUNDS, Rect::new(0, 0, 1920, 1080));
        let grab = p(1911, 540);
        assert_eq!(s.hit(grab, 1.0), Hit::Handle((1, 0)));
        drag(&mut s, grab, p(1500, 540));
        drag(&mut s, p(1509, 540), p(1919, 540));
        assert_eq!(s.rect(), Rect::new(0, 0, 1920, 1080));
    }

    #[test]
    fn small_selection_can_still_be_moved() {
        let s = Selection::new(BOUNDS, Rect::new(500, 500, 10, 10));
        assert_eq!(s.hit(p(505, 505), 1.0), Hit::Inside);
        assert_eq!(s.hit(p(505, 505), 1.75), Hit::Inside);
    }

    #[test]
    fn monitor_selection_follows_the_pointer_until_adjusted() {
        let left = Rect::new(-1920, 0, 1920, 1080);
        let right = Rect::new(0, 0, 1920, 1080);
        let following = || {
            let mut s = Selection::new(BOUNDS, right);
            s.follow_monitors(vec![left, right]);
            s.drag_to(p(-500, 500));
            assert_eq!(s.rect(), left);
            s
        };

        let mut clicked = following();
        clicked.press(p(-500, 500), 1.0);
        clicked.release();
        clicked.drag_to(p(500, 500));
        assert_eq!(clicked.rect(), left);

        let mut nudged = following();
        nudged.nudge(-15, 0, true);
        nudged.drag_to(p(500, 500));
        assert_eq!(nudged.rect(), Rect::new(-1920, 0, 1905, 1080));
    }

    #[test]
    fn nudge_moves_or_resizes_within_bounds() {
        let mut s = Selection::new(BOUNDS, Rect::new(-1915, 100, 300, 300));
        s.nudge(-15, 0, false);
        assert_eq!(s.rect(), Rect::new(-1920, 100, 300, 300));
        s.nudge(-400, 5000, true);
        assert_eq!(s.rect(), Rect::new(-1920, 100, 1, 980));
    }
}
