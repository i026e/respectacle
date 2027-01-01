//! What can be done with a finished screenshot. Shared by every window that offers it.

use std::path::PathBuf;
use std::time::Duration;
use std::{fs, thread};

use crate::annotation::{Canvas, TextKey};
use crate::config::{Config, Format};
use crate::platform::WindowId;
use crate::ui::Action;
use crate::{export, platform};
use image::RgbaImage;

const CLIPBOARD_ATTEMPTS: u32 = 10;
/// Much more would not fit on a picture, and would block the window.
const MAX_PASTED_CHARACTERS: usize = 10_000;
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

/// Runs a key on the text that is being entered, including the keys that use the clipboard.
pub fn press_text_key(canvas: &mut Canvas, key: &TextKey) -> Result<(), String> {
    match key {
        TextKey::Copy | TextKey::Cut => {
            let Some(text) = canvas.selected_text() else { return Ok(()) };
            with_clipboard(|c| c.set_text(text)).map_err(|e| format!("The text could not be copied: {e}"))?;
            if *key == TextKey::Cut {
                canvas.press_text_key(key);
            }
        }
        TextKey::Paste => {
            // Without text on the clipboard there is nothing to do
            let text = with_clipboard(|c| c.get_text()).unwrap_or_default();
            let text = pasted(&text);
            if !text.is_empty() {
                canvas.press_text_key(&TextKey::Insert(text));
            }
        }
        _ => canvas.press_text_key(key),
    }
    Ok(())
}

fn pasted(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\t', "    ");
    text.chars().filter(|c| *c == '\n' || !c.is_control()).take(MAX_PASTED_CHARACTERS).collect()
}

fn copy(image: &RgbaImage) -> Result<(), String> {
    with_clipboard(|c| {
        c.set_image(arboard::ImageData {
            width: image.width() as usize,
            height: image.height() as usize,
            bytes: image.as_raw().into(),
        })
    })
    .map_err(|e| format!("The screenshot could not be copied: {e}"))
}

/// Tries again while another program uses the clipboard.
fn with_clipboard<T>(
    mut f: impl FnMut(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    let mut attempt = 1;
    loop {
        match arboard::Clipboard::new().and_then(|mut c| f(&mut c)) {
            Err(arboard::Error::ClipboardOccupied) if attempt < CLIPBOARD_ATTEMPTS => {
                attempt += 1;
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// Holds the files given to other programs by "Open with".
fn temporary_folder() -> PathBuf {
    std::env::temp_dir().join("Respectacle")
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
