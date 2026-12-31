#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
#[link(name = "screenshooter_core", kind = "raw-dylib")]
unsafe extern "C" {
    safe fn screenshooter_run_editor() -> i32;
}

#[cfg(not(windows))]
use screenshooter_core::screenshooter_run_editor;

fn main() {
    std::process::exit(screenshooter_run_editor());
}
