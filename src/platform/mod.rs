//! Everything that depends on the operating system.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "unsupported.rs")]
mod imp;

pub use imp::*;

pub type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;
