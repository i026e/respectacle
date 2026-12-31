use super::Item;
use crate::geometry::Rect;
use serde::{Deserialize, Serialize};

/// All drawings on a screenshot, oldest first, with those that can be redone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    items: Vec<Item>,
    undone: Vec<Item>,
}

impl Document {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn can_undo(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Forgets drawings that are completely outside of `area`.
    pub fn keep_only(&mut self, area: Rect) {
        for items in [&mut self.items, &mut self.undone] {
            items.retain(|item| !item.bounds().intersection(&area).is_empty());
        }
    }

    pub fn add(&mut self, item: Item) {
        self.items.push(item);
        self.undone.clear();
    }

    /// Returns the area to draw again, if anything changed.
    pub fn undo(&mut self) -> Option<Rect> {
        let item = self.items.pop()?;
        let bounds = item.bounds();
        self.undone.push(item);
        Some(bounds)
    }

    /// Returns the area to draw again, if anything changed.
    pub fn redo(&mut self) -> Option<Rect> {
        let item = self.undone.pop()?;
        let bounds = item.bounds();
        self.items.push(item);
        Some(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Style, Tool};
    use crate::geometry::Point;

    #[test]
    fn a_new_item_ends_the_redo_history() {
        let item = |x| Item::new(Tool::Freehand, Style { width: 2, color: [0; 3], fill: None }, Point { x, y: 0 }, 1.0);
        let mut document = Document::default();
        document.add(item(1));
        document.add(item(2));
        assert_eq!(document.undo(), Some(item(2).bounds()));
        assert_eq!(document.redo(), Some(item(2).bounds()));
        document.undo();
        document.add(item(3));
        assert_eq!(document.redo(), None);
        assert_eq!(document.items(), [item(1), item(3)]);
    }
}
