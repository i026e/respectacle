//! Everything the two programs share. They only contain a call into this library.
//!
//! On Windows it is a DLL with a C interface: a Rust one would also need Rust's own
//! runtime as separate DLLs. The functions return the exit code of the program.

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

use slint::{ComponentHandle, PlatformError};

/// The program in the tray: captures the screen and shows the overlay.
#[unsafe(no_mangle)]
pub extern "C" fn screenshooter_run_capture() -> i32 {
    let Some(_guard) = platform::single_instance() else { return 0 };
    exit_code(app::run())
}

/// The editor window. A separate program, so that it only uses memory while it is open.
#[unsafe(no_mangle)]
pub extern "C" fn screenshooter_run_editor() -> i32 {
    exit_code(run_editor())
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

fn run_editor() -> Result<(), PlatformError> {
    let window = ui::Notice::new()?;
    window.set_message("The editor starts. Its window comes next.".into());
    let weak = window.as_weak();
    window.on_dismiss(move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    });
    window.run()
}
