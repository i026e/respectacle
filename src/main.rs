#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod annotation;
mod app;
mod config;
mod export;
mod geometry;
mod hotkeys;
mod keymap;
mod magnifier;
mod platform;
mod selection;

mod ui {
    slint::include_modules!();
}

fn main() -> Result<(), slint::PlatformError> {
    let Some(_guard) = platform::single_instance() else {
        return Ok(());
    };
    app::run()
}
