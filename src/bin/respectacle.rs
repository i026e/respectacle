#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
#[link(name = "respectacle_core", kind = "raw-dylib")]
unsafe extern "C" {
    safe fn respectacle_run_capture() -> i32;
}

#[cfg(not(windows))]
use respectacle_core::respectacle_run_capture;

fn main() {
    std::process::exit(respectacle_run_capture());
}
