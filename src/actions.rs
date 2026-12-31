//! What can be done with a finished screenshot. Shared by every window that offers it.

use std::path::PathBuf;
use std::time::Duration;
use std::{fs, thread};

use crate::config::{Config, Format};
use crate::platform::WindowId;
use crate::ui::Action;
use crate::{export, platform};
use image::RgbaImage;

const CLIPBOARD_ATTEMPTS: u32 = 10;
const KEEP_TEMPORARY_FILES: Duration = Duration::from_secs(24 * 60 * 60);

/// Blocks until the action is complete, including its dialog.
/// Returns what to tell the user, or `None` if they cancelled the dialog.
/// `name` is the file name without extension. `owner` is the window that the dialog belongs to and blocks.
pub fn perform(
    action: Action,
    image: &RgbaImage,
    name: &str,
    config: &Config,
    owner: Option<WindowId>,
) -> Result<Option<String>, String> {
    let saved = |path: PathBuf| Some(format!("Saved as {}", path.display()));
    match action {
        Action::Save => export::save_new(image, &config.save_folder(), name, config.format).map(saved),
        Action::SaveAs => {
            // Windows preselects the first type
            let mut types = [("PNG image", &["png"][..]), ("JPEG image", &["jpg", "jpeg"])];
            if config.format == Format::Jpeg {
                types.reverse();
            }
            let mut dialog = rfd::FileDialog::new()
                .set_title("Save screenshot as")
                .set_directory(config.save_folder())
                .set_file_name(format!("{name}.{}", export::extension(config.format)));
            for (label, extensions) in types {
                dialog = dialog.add_filter(label, extensions);
            }
            if let Some(owner) = &owner {
                dialog = dialog.set_parent(owner);
            }
            match dialog.save_file() {
                Some(path) => export::save_to(image, &path).map(|()| saved(path)),
                None => Ok(None),
            }
        }
        Action::Copy => copy(image).map(|()| Some("Copied".into())),
        Action::OpenWith => {
            let opened = platform::open_with(&export::save_new(image, &temporary_folder(), name, Format::Png)?)?;
            Ok(opened.then(|| "Opened".into()))
        }
        // Handled by the window itself
        Action::Edit | Action::Cancel | Action::Undo | Action::Redo => Ok(None),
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
