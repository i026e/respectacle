//! Drawings on a screenshot. Does not depend on the user interface.
//!
//! The tools behave like those of KQuickImageEditor, which Spectacle uses
//! (`annotationdocument.cpp` and `traits.cpp`, LGPL-2.0-or-later,
//! © Marco Martin, Noah Davis).

mod canvas;
mod document;
mod item;
mod render;
mod styles;

pub use canvas::Canvas;
pub use document::Document;
pub use item::{Item, Modifiers, Rgb, Style, Tool};
use render::{draw, layer, redraw};
pub use styles::Styles;
