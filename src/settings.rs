//! The settings window. It only exists while it is open.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;

use crate::config::{self, Config, Format, Hotkeys};
use crate::platform::{self, WindowId};
use crate::{app, export, keymap, ui};
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, PlatformError, VecModel};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};

/// Same order as `Hotkeys::entries`.
const LABELS: [&str; 11] = [
    "Area",
    "Full screen",
    "Window",
    "Save",
    "Save as",
    "Copy",
    "Edit",
    "Open with",
    "Cancel",
    "Undo",
    "Redo",
];

struct Settings {
    ui: ui::SettingsWindow,
    config: RefCell<Config>,
    /// The hotkey that gets the next pressed keys, as an index in all of them.
    recording: Cell<Option<usize>>,
}

thread_local! {
    static SETTINGS: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

fn with_settings(f: impl FnOnce(&Rc<Settings>)) {
    // Cloned first: `f` may trigger callbacks that get here again
    if let Some(settings) = SETTINGS.with_borrow(|s| s.clone()) {
        f(&settings);
    }
}

/// Runs `f` once the current event is handled, as it may close the window.
fn post(f: impl FnOnce(&Rc<Settings>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_settings(f));
}

/// Shows the settings. `current` is only used if the settings file is not usable.
pub fn open(current: &Config) {
    if SETTINGS.with_borrow(Option::is_some) {
        return with_settings(|s| {
            s.ui.window().with_winit_window(|w| {
                w.set_minimized(false);
                w.focus_window();
            });
        });
    }
    // Read again, so that changes made by hand are not lost
    let config = match Config::load() {
        (config, None) => config,
        _ => current.clone(),
    };
    if let Err(e) = Settings::show(config) {
        eprintln!("{e}");
        close();
    }
}

pub fn close() {
    if let Some(settings) = SETTINGS.take() {
        settings.record(None);
        let _ = settings.ui.hide();
    }
}

impl Settings {
    fn show(config: Config) -> Result<(), PlatformError> {
        let ui = ui::SettingsWindow::new()?;
        ui.set_folder(config.save_folder().display().to_string().into());
        ui.set_file_name((&config.file_name).into());
        ui.set_format(if config.format == Format::Png { 0 } else { 1 });
        let autostart = platform::autostart().filter(|_| !config::is_portable());
        ui.set_has_autostart(autostart.is_some());
        ui.set_autostart(autostart == Some(true));

        let settings = Rc::new(Self { ui, config: RefCell::new(config), recording: Cell::default() });
        settings.show_hotkeys();
        settings.show_example();
        settings.connect();
        SETTINGS.set(Some(settings.clone()));
        settings.ui.show()
    }

    fn connect(&self) {
        let ui = &self.ui;
        ui.on_browse(|| post(|s| s.browse()));
        ui.on_example_changed(|| with_settings(|s| s.show_example()));
        ui.on_record(|index| post(move |s| s.record(Some(index as usize))));
        ui.on_accepted(|| post(|s| s.accept()));
        ui.on_canceled(|| post(|_| close()));
        ui.window().on_close_requested(|| {
            post(|_| close());
            CloseRequestResponse::KeepWindowShown
        });

        let modifiers = Cell::new(ModifiersState::empty());
        // Recorded and still held: its repeats must not type or click anything
        let held: Cell<Option<PhysicalKey>> = Cell::new(None);
        ui.window().on_winit_window_event(move |_, event| {
            match event {
                WindowEvent::ModifiersChanged(m) => modifiers.set(m.state()),
                WindowEvent::MouseInput { state: ElementState::Pressed, .. } => post(|s| s.record(None)),
                WindowEvent::Focused(false) => {
                    held.set(None);
                    post(|s| s.record(None));
                }
                WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                    let pressed = event.state == ElementState::Pressed;
                    if held.get() == Some(event.physical_key) {
                        if !pressed {
                            held.set(None);
                        }
                        return EventResult::PreventDefault;
                    }
                    let mut recording = false;
                    with_settings(|s| recording = s.recording.get().is_some());
                    if !recording {
                        return EventResult::Propagate;
                    }
                    // Windows only reports the release of this key
                    if (pressed || event.logical_key == Key::Named(NamedKey::PrintScreen))
                        && let Some(text) = keymap::text(modifiers.get(), &event.logical_key, event.physical_key)
                    {
                        let types = event.text.is_some() && (modifiers.get() - ModifiersState::SHIFT).is_empty();
                        if pressed {
                            held.set(Some(event.physical_key));
                        }
                        post(move |s| s.recorded(text, types));
                    }
                    return EventResult::PreventDefault;
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    /// Starts recording a hotkey, or stops. Global hotkeys are off meanwhile, as this window
    /// would not get their keys.
    fn record(&self, index: Option<usize>) {
        let before = self.recording.replace(index);
        if before.is_some() != index.is_some() {
            app::set_hotkeys_active(index.is_none());
        }
        self.ui.set_recording(index.map_or(-1, |i| i as i32));
        if index.is_some() {
            self.ui.set_problem("".into());
        }
    }

    /// `types` tells that the keys are needed for typing.
    fn recorded(&self, text: String, types: bool) {
        let Some(index) = self.recording.get() else { return };
        self.record(None);
        if types && index < Hotkeys::GLOBAL {
            let problem = format!("\"{text}\" is needed for typing. Add Ctrl or Alt.");
            return self.ui.set_problem(problem.into());
        }
        let mut hotkeys = self.config.borrow().hotkeys.clone();
        *hotkeys.entries()[index].1 = text;
        match hotkeys.check() {
            Ok(()) => {
                self.config.borrow_mut().hotkeys = hotkeys;
                self.show_hotkeys();
            }
            Err(e) => self.ui.set_problem(e.into()),
        }
    }

    fn show_hotkeys(&self) {
        let mut hotkeys = self.config.borrow().hotkeys.clone();
        let mut rows: Vec<ui::HotkeyRow> = LABELS
            .iter()
            .zip(hotkeys.entries())
            .map(|(label, (_, key))| ui::HotkeyRow { label: (*label).into(), key: key.as_str().into() })
            .collect();
        let local = rows.split_off(Hotkeys::GLOBAL);
        self.ui.set_global_hotkeys(ModelRc::new(VecModel::from(rows)));
        self.ui.set_local_hotkeys(ModelRc::new(VecModel::from(local)));
    }

    fn format(&self) -> Format {
        if self.ui.get_format() == 1 { Format::Jpeg } else { Format::Png }
    }

    fn show_example(&self) {
        let name = export::file_name(&self.ui.get_file_name(), chrono::Local::now());
        self.ui.set_example(format!("{name}.{}", export::extension(self.format())).into());
    }

    fn browse(&self) {
        let mut dialog = rfd::FileDialog::new().set_title("Save folder").set_directory(self.ui.get_folder().as_str());
        if let Some(owner) = self.ui.window().with_winit_window(WindowId::new).flatten() {
            dialog = dialog.set_parent(&owner);
        }
        thread::spawn(move || {
            if let Some(folder) = dialog.pick_folder() {
                post(move |s| s.ui.set_folder(folder.display().to_string().into()));
            }
        });
    }

    fn accept(&self) {
        self.record(None);
        match self.save() {
            Ok(config) => {
                close();
                app::apply(config);
            }
            Err(e) => self.ui.set_problem(e.into()),
        }
    }

    fn save(&self) -> Result<Config, String> {
        let mut config = self.config.borrow().clone();
        config.set_save_folder(PathBuf::from(self.ui.get_folder().trim()))?;
        config.file_name = self.ui.get_file_name().into();
        config.format = self.format();
        config.save()?;
        let autostart = self.ui.get_autostart();
        if self.ui.get_has_autostart() && platform::autostart() != Some(autostart) {
            platform::set_autostart(autostart)?;
        }
        Ok(config)
    }
}
