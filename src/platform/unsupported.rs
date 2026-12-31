//! Placeholder until the Linux phase: compiles, but cannot capture.

use std::path::Path;

use super::Pixels;
use crate::geometry::{Point, Rect};
use slint::winit_030::winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use slint::winit_030::winit::window::Window;

pub struct InstanceGuard;

pub fn single_instance() -> Option<InstanceGuard> {
    Some(InstanceGuard)
}

pub fn cursor() -> Point {
    Point::default()
}

pub fn active_window() -> Option<Rect> {
    None
}

pub fn monitors() -> Vec<Rect> {
    Vec::new()
}

pub fn capture(_: &[Rect]) -> Result<Vec<Pixels>, String> {
    Err("Capturing is only supported on Windows so far.".into())
}

pub fn snipping_tool_uses_print_screen() -> bool {
    false
}

/// `None` where starting with the system is not supported.
pub fn autostart() -> Option<bool> {
    None
}

pub fn set_autostart(_: bool) -> Result<(), String> {
    Ok(())
}

pub fn wait_for_compositor() {}

pub fn allow_foreground() {}

pub fn open_with(_: &Path) -> Result<bool, String> {
    Err("\"Open with\" is only supported on Windows so far.".into())
}

pub fn choose_color(_: WindowId, _: [u8; 3]) -> Option<[u8; 3]> {
    None
}

#[derive(Clone, Copy)]
pub struct WindowId;

impl WindowId {
    pub fn new(_: &Window) -> Option<Self> {
        None
    }
}

impl HasWindowHandle for WindowId {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

impl HasDisplayHandle for WindowId {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

pub struct OverlayWindow;

impl OverlayWindow {
    pub fn new(_: &Window) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn cloak(&self, _: bool) {}

    pub fn id(&self) -> WindowId {
        WindowId
    }
}
