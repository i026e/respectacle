//! What can be done with a finished screenshot. Shared by every window that offers it.

use std::path::PathBuf;
use std::time::Duration;
use std::{fs, thread};

use crate::config::Config;
use crate::ui::Action;
use crate::{export, platform};
use image::RgbaImage;

const CLIPBOARD_ATTEMPTS: u32 = 10;
const KEEP_TEMPORARY_FILES: Duration = Duration::from_secs(24 * 60 * 60);

/// Blocks until the action is complete, including its dialog.
/// `false` means that the user cancelled the dialog.
pub fn perform(action: Action, image: &RgbaImage, config: &Config) -> Result<bool, String> {
    let name = export::file_name(&config.file_name, chrono::Local::now());
    match action {
        Action::Save => export::save_new(image, &config.save_folder(), &name).map(|_| true),
        Action::SaveAs => {
            let path = rfd::FileDialog::new()
                .set_title("Save screenshot as")
                .set_directory(config.save_folder())
                .set_file_name(format!("{name}.png"))
                .add_filter("PNG image", &["png"])
                .add_filter("JPEG image", &["jpg", "jpeg"])
                .save_file();
            match path {
                Some(path) => export::save_to(image, &path).map(|()| true),
                None => Ok(false),
            }
        }
        Action::Copy => copy(image).map(|()| true),
        Action::OpenWith => platform::open_with(&export::save_new(image, &temporary_folder(), &name)?),
        // Handled by the window itself
        Action::Cancel | Action::Undo | Action::Redo => Ok(true),
    }
}

fn copy(image: &RgbaImage) -> Result<(), String> {
    let mut attempt = 1;
    loop {
        let data = arboard::ImageData {
            width: image.width() as usize,
            height: image.height() as usize,
            bytes: image.as_raw().into(),
        };
        match arboard::Clipboard::new().and_then(|mut c| c.set_image(data)) {
            Ok(()) => return Ok(()),
            Err(arboard::Error::ClipboardOccupied) if attempt < CLIPBOARD_ATTEMPTS => {
                attempt += 1;
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("The screenshot could not be copied: {e}")),
        }
    }
}

/// Holds the files given to other programs by "Open with".
fn temporary_folder() -> PathBuf {
    std::env::temp_dir().join("Screenshooter")
}

/// Other programs may still use recent files, so only old ones are removed.
pub fn remove_old_temporary_files() {
    let Ok(files) = fs::read_dir(temporary_folder()) else { return };
    for file in files.flatten() {
        let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|age| age > KEEP_TEMPORARY_FILES) {
            let _ = fs::remove_file(file.path());
        }
    }
}
