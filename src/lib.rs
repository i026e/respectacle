//! Everything the two programs share. They only contain a call into this library.
//!
//! On Windows it is a DLL with a C interface: a Rust one would also need Rust's own
//! runtime as separate DLLs. The functions return the exit code of the program.

mod actions;
mod annotation;
mod app;
mod config;
mod editor;
mod export;
mod geometry;
mod handoff;
mod hotkeys;
mod keymap;
mod magnifier;
mod platform;
mod selection;
mod settings;
mod view;
mod zoom;

mod ui {
    slint::include_modules!();
}

use slint::PlatformError;

/// The program in the tray: captures the screen and shows the overlay.
#[unsafe(no_mangle)]
pub extern "C" fn screenshooter_run_capture() -> i32 {
    let Some(_guard) = platform::single_instance() else { return 0 };
    exit_code(app::run())
}

/// The editor window. A separate program, so that it only uses memory while it is open.
#[unsafe(no_mangle)]
pub extern "C" fn screenshooter_run_editor() -> i32 {
    exit_code(editor::run())
}

fn exit_code(result: Result<(), PlatformError>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
