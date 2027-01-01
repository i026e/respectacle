use super::Item;
use crate::geometry::Rect;
use serde::{Deserialize, Serialize};

/// Everything drawn on a screenshot, as the steps that led to it. Undone steps can be redone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// How many of the steps are not undone.
    done: usize,
    steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Step {
    /// Numbered in the order in which the objects were drawn.
    object: u32,
    /// What the object looks like from now on, `None` if it is removed.
    item: Option<Item>,
}

impl Document {
    /// All visible objects with their numbers, oldest first.
    pub fn objects(&self) -> Vec<(u32, &Item)> {
        let mut objects: Vec<(u32, Option<&Item>)> = Vec::new();
        for step in &self.steps[..self.done] {
            match objects.binary_search_by_key(&step.object, |(object, _)| *object) {
                Ok(i) => objects[i].1 = step.item.as_ref(),
                Err(i) => objects.insert(i, (step.object, step.item.as_ref())),
            }
        }
        objects.into_iter().filter_map(|(object, item)| Some((object, item?))).collect()
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.objects().into_iter().map(|(_, item)| item)
    }

    pub fn can_undo(&self) -> bool {
        self.done > 0
    }

    pub fn can_redo(&self) -> bool {
        self.done < self.steps.len()
    }

    /// Forgets objects that were always completely outside of `area`.
    pub fn keep_only(&mut self, area: Rect) {
        let inside = |s: &Step| s.item.as_ref().is_some_and(|i| !i.bounds().intersection(&area).is_empty());
        let kept: Vec<u32> = self.steps.iter().filter(|s| inside(s)).map(|s| s.object).collect();
        let is_kept = |s: &Step| kept.contains(&s.object);
        self.done = self.steps[..self.done].iter().filter(|s| is_kept(s)).count();
        self.steps.retain(is_kept);
    }

    pub fn add(&mut self, item: Item) {
        self.steps.truncate(self.done);
        let object = self.steps.iter().map(|s| s.object + 1).max().unwrap_or(0);
        self.change(object, Some(item));
    }

    /// Replaces an object, or removes it.
    pub fn change(&mut self, object: u32, item: Option<Item>) {
        self.steps.truncate(self.done);
        self.steps.push(Step { object, item });
        self.done += 1;
    }

    /// Returns the area to draw again, if anything changed.
    pub fn undo(&mut self) -> Option<Rect> {
        self.done = self.done.checked_sub(1)?;
        Some(self.changed_by(self.done))
    }

    /// Returns the area to draw again, if anything changed.
    pub fn redo(&mut self) -> Option<Rect> {
        if !self.can_redo() {
            return None;
        }
        self.done += 1;
        Some(self.changed_by(self.done - 1))
    }

    /// The object before and after the step.
    fn changed_by(&self, step: usize) -> Rect {
        let after = &self.steps[step];
        let before = self.steps[..step].iter().rfind(|s| s.object == after.object);
        let items = before.into_iter().chain([after]).filter_map(|s| s.item.as_ref());
        items.fold(Rect::default(), |area, item| area.union(&item.bounds()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Style, Tool};
    use crate::geometry::Point;

    fn item(x: i32) -> Item {
        Item::new(Tool::Freehand, Style { width: 2, color: [0; 3], fill: None }, Point { x, y: 0 }, 1.0)
    }

    fn items(document: &Document) -> Vec<Item> {
        document.items().cloned().collect()
    }

    #[test]
    fn a_new_item_ends_the_redo_history() {
        let mut document = Document::default();
        document.add(item(1));
        document.add(item(2));
        assert_eq!(document.undo(), Some(item(2).bounds()));
        assert_eq!(document.redo(), Some(item(2).bounds()));
        document.undo();
        document.add(item(3));
        assert_eq!(document.redo(), None);
        assert_eq!(items(&document), [item(1), item(3)]);
    }

    #[test]
    fn changes_keep_the_order_and_can_be_undone() {
        let mut document = Document::default();
        document.add(item(1));
        document.add(item(2));
        document.change(0, Some(item(50)));
        assert_eq!(items(&document), [item(50), item(2)]);
        document.change(1, None);
        assert_eq!(items(&document), [item(50)]);
        document.undo();
        assert_eq!(document.undo(), Some(item(1).bounds().union(&item(50).bounds())));
        assert_eq!(items(&document), [item(1), item(2)]);
    }

    #[test]
    fn objects_outside_are_forgotten_with_their_history() {
        let mut document = Document::default();
        for x in [500, 1, 2] {
            document.add(item(x));
        }
        document.change(0, Some(item(600)));
        document.change(1, Some(item(700)));
        document.undo();
        document.keep_only(Rect::new(0, 0, 100, 100));
        assert_eq!(items(&document), [item(1), item(2)]);
        document.redo();
        assert_eq!(items(&document), [item(700), item(2)]);
        document.add(item(3));
        assert_eq!(items(&document), [item(700), item(2), item(3)]);
    }
}
