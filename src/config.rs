//! Settings, stored as TOML in the user's configuration folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use global_hotkey::hotkey::HotKey;
use serde::Deserialize;

const TEMPLATE: &str = include_str!("default_config.toml");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    save_folder: Option<PathBuf>,
    pub file_name: String,
    pub hotkeys: Hotkeys,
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
    pub open_with: String,
    pub cancel: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            save_folder: None,
            file_name: "Screenshot_<yyyy><MM><dd>_<HH><mm><ss>".into(),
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
            open_with: "Ctrl+O".into(),
            cancel: "Esc".into(),
        }
    }
}

impl Config {
    /// Reads the settings file, creating it on the first start.
    /// If it is not usable, the defaults are returned with a description of the problem.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = dirs::config_dir().map(|d| d.join("Screenshooter").join("config.toml")) else {
            return (Self::default(), None);
        };
        let result = match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == ErrorKind::NotFound => create(&path).map(|()| Self::default()),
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
}

impl Hotkeys {
    fn check(&self) -> Result<(), String> {
        let global = [&self.capture_area, &self.capture_monitor, &self.capture_window];
        let local = [&self.save, &self.save_as, &self.copy, &self.open_with, &self.cancel];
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

fn create(path: &Path) -> Result<(), String> {
    let write = || {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        fs::write(path, TEMPLATE)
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
