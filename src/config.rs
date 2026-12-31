//! Settings, stored as TOML next to the program or in the user's configuration folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use global_hotkey::hotkey::HotKey;
use serde::Deserialize;
use toml_edit::{DocumentMut, Item, TableLike, Value};

const FILE: &str = "config.toml";
const TEMPLATE: &str = include_str!("default_config.toml");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    save_folder: Option<PathBuf>,
    pub file_name: String,
    pub format: Format,
    pub hotkeys: Hotkeys,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Png,
    Jpeg,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    pub capture_area: String,
    pub capture_monitor: String,
    pub capture_window: String,
    pub save: String,
    pub save_as: String,
    pub copy: String,
    pub edit: String,
    pub open_with: String,
    pub cancel: String,
    pub undo: String,
    pub redo: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            save_folder: None,
            file_name: "Screenshot_<yyyy><MM><dd>_<HH><mm><ss>".into(),
            format: Format::default(),
            hotkeys: Hotkeys::default(),
        }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            capture_area: "PrintScreen".into(),
            capture_monitor: "Alt+PrintScreen".into(),
            capture_window: "Ctrl+PrintScreen".into(),
            save: "Ctrl+S".into(),
            save_as: "Ctrl+Shift+S".into(),
            copy: "Ctrl+C".into(),
            edit: "Ctrl+E".into(),
            open_with: "Ctrl+O".into(),
            cancel: "Esc".into(),
            undo: "Ctrl+Z".into(),
            redo: "Ctrl+Shift+Z".into(),
        }
    }
}

impl Config {
    /// Reads the settings file, creating it on the first start.
    /// If it is not usable, the defaults are returned with a description of the problem.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = folder().map(|d| d.join(FILE)) else {
            return (Self::default(), None);
        };
        let result = match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == ErrorKind::NotFound => write(&path, TEMPLATE).map(|()| Self::default()),
            Err(e) => Err(e.to_string()),
        };
        match result {
            Ok(config) => (config, None),
            Err(e) => {
                let problem = format!("The default settings are used because of a problem with {}:\n\n{e}", path.display());
                (Self::default(), Some(problem))
            }
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        config.hotkeys.check()?;
        Ok(config)
    }

    pub fn save_folder(&self) -> PathBuf {
        self.save_folder.clone().unwrap_or_else(|| {
            let pictures = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_default();
            pictures.join("Screenshots")
        })
    }

    pub fn set_save_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        if folder != self.save_folder() {
            if !folder.is_absolute() {
                return Err("Enter the full path of the save folder.".into());
            }
            self.save_folder = Some(folder);
        }
        Ok(())
    }

    /// Changes the settings file, keeping its comments. An unusable file is kept as a backup.
    pub fn save(&self) -> Result<(), String> {
        let path = folder().ok_or("There is no folder for the settings.")?.join(FILE);
        self.save_to(&path).map_err(|e| format!("{} could not be saved: {e}", path.display()))
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        let text = match fs::read_to_string(path) {
            Ok(text) if Self::parse(&text).is_ok() => text,
            Err(e) if e.kind() == ErrorKind::NotFound => TEMPLATE.into(),
            _ => {
                fs::copy(path, path.with_extension("toml.bak")).map_err(|e| e.to_string())?;
                TEMPLATE.into()
            }
        };
        let text = self.written_into(&text)?;
        // Replaced in one step, so that a failure never leaves half a file
        let new = path.with_extension("toml.new");
        write(&new, &text)?;
        fs::rename(&new, path).map_err(|e| e.to_string())
    }

    /// Puts the settings that differ into the text of a valid settings file.
    fn written_into(&self, text: &str) -> Result<String, String> {
        let (mut old, mut new) = (Self::parse(text)?, self.clone());
        let mut document: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
        if let Some(folder) = &new.save_folder
            && new.save_folder != old.save_folder
        {
            let folder = folder.to_str().ok_or("The save folder has an unsupported name.")?;
            set(document.as_table_mut(), "save_folder", folder);
        }
        if new.file_name != old.file_name {
            set(document.as_table_mut(), "file_name", &new.file_name);
        }
        if new.format != old.format {
            set(document.as_table_mut(), "format", if new.format == Format::Png { "png" } else { "jpeg" });
        }
        let hotkeys = document.entry("hotkeys").or_insert(toml_edit::table());
        let hotkeys = hotkeys.as_table_like_mut().ok_or("The hotkeys are not a table.")?;
        for ((name, new), (_, old)) in new.hotkeys.entries().into_iter().zip(old.hotkeys.entries()) {
            if new != old {
                set(hotkeys, name, new);
            }
        }
        let text = document.to_string();
        Self::parse(&text)?;
        Ok(text)
    }
}

fn set(table: &mut dyn TableLike, key: &str, text: &str) {
    let mut value = Value::from(text);
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            // Holds the comment after the value
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}

impl Hotkeys {
    /// So many of the first entries are global hotkeys.
    pub const GLOBAL: usize = 3;

    /// All hotkeys with their names in the settings file.
    pub fn entries(&mut self) -> [(&'static str, &mut String); 11] {
        [
            ("capture_area", &mut self.capture_area),
            ("capture_monitor", &mut self.capture_monitor),
            ("capture_window", &mut self.capture_window),
            ("save", &mut self.save),
            ("save_as", &mut self.save_as),
            ("copy", &mut self.copy),
            ("edit", &mut self.edit),
            ("open_with", &mut self.open_with),
            ("cancel", &mut self.cancel),
            ("undo", &mut self.undo),
            ("redo", &mut self.redo),
        ]
    }

    pub fn check(&self) -> Result<(), String> {
        let global = [&self.capture_area, &self.capture_monitor, &self.capture_window];
        let local = [
            &self.save,
            &self.save_as,
            &self.copy,
            &self.edit,
            &self.open_with,
            &self.cancel,
            &self.undo,
            &self.redo,
        ];
        for group in [&global[..], &local[..]] {
            let mut seen: Vec<HotKey> = Vec::new();
            for text in group {
                let key: HotKey = text.parse().map_err(|_| format!("\"{text}\" is not a valid hotkey."))?;
                if seen.contains(&key) {
                    return Err(format!("The hotkey \"{text}\" is used twice."));
                }
                seen.push(key);
            }
        }
        Ok(())
    }
}

/// Where all settings files are.
pub fn folder() -> Option<PathBuf> {
    choose_folder(program_folder(), dirs::config_dir().map(|d| d.join("Screenshooter")))
}

pub fn is_portable() -> bool {
    choose_folder(program_folder(), None).is_some()
}

fn program_folder() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Portable mode: a settings file next to the program wins over the user's folder.
fn choose_folder(program: Option<PathBuf>, user: Option<PathBuf>) -> Option<PathBuf> {
    program.filter(|p| p.join(FILE).is_file()).or(user)
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let write = || {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        fs::write(path, text)
    };
    write().map_err(|e: std::io::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_matches_the_defaults() {
        assert_eq!(Config::parse(TEMPLATE), Ok(Config::default()));
    }

    #[test]
    fn missing_settings_use_the_defaults() {
        let config = Config::parse("[hotkeys]\nsave = \"F2\"").unwrap();
        assert_eq!(config.hotkeys.save, "F2");
        assert_eq!(config.hotkeys.copy, "Ctrl+C");
    }

    #[test]
    fn a_settings_file_next_to_the_program_makes_it_portable() {
        let program = std::env::temp_dir().join(format!("screenshooter-portable-{}", std::process::id()));
        fs::create_dir_all(&program).unwrap();
        let user = PathBuf::from("user");
        let choose = || choose_folder(Some(program.clone()), Some(user.clone()));
        let installed = choose();
        fs::write(program.join(FILE), "").unwrap();
        let portable = choose();
        fs::remove_dir_all(&program).unwrap();
        assert_eq!((installed, portable), (Some(user), Some(program)));
    }

    #[test]
    fn changed_settings_are_saved_with_the_comments_kept() {
        let mut config =
            Config { save_folder: Some(r"D:\Shots".into()), format: Format::Jpeg, ..Config::default() };
        config.hotkeys.save = "F2".into();
        let written = config.written_into(TEMPLATE).unwrap();
        assert_eq!(Config::parse(&written), Ok(config.clone()));
        let comments = |text: &str| text.lines().filter(|l| l.starts_with('#')).count();
        assert_eq!(comments(&written), comments(TEMPLATE));

        // Written by hand: no table, comments after values
        let written = config.written_into("format = \"png\" # small\n").unwrap();
        assert_eq!(Config::parse(&written), Ok(config));
        assert!(written.starts_with("format = \"jpeg\" # small\n"), "{written}");
    }

    #[test]
    fn an_unusable_settings_file_is_kept_as_a_backup() {
        let folder = std::env::temp_dir().join(format!("screenshooter-backup-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE);
        fs::write(&path, "nonsense").unwrap();
        let mut config = Config::default();
        config.hotkeys.copy = "F3".into();
        let saved = config.save_to(&path);
        let (new, old) = (fs::read_to_string(&path).unwrap(), fs::read_to_string(folder.join("config.toml.bak")));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!((saved, Config::parse(&new)), (Ok(()), Ok(config)));
        assert_eq!(old.unwrap(), "nonsense");
    }

    #[test]
    fn mistakes_are_reported() {
        for (text, expected) in [
            ("[hotkeys]\nsave = \"Ctrl+Nope\"", "Ctrl+Nope"),
            ("[hotkeys]\nsave = \"Shift+Ctrl+C\"\ncopy = \"Ctrl+Shift+C\"", "used twice"),
            ("save_foldr = \"x\"", "save_foldr"),
        ] {
            let error = Config::parse(text).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}
