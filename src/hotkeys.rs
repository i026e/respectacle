use std::sync::Mutex;

use crate::app::Mode;
use crate::config::Hotkeys;
use crate::platform;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// The registered hotkeys. Shared because the event handler can only be set once.
static REGISTERED: Mutex<Vec<(u32, Mode)>> = Mutex::new(Vec::new());

/// Registers the global hotkeys. They stay active while the manager is alive.
/// An earlier manager has to be dropped first.
/// The second value describes the hotkeys that could not be registered.
pub fn register(config: &Hotkeys, on_press: fn(Mode)) -> (Option<GlobalHotKeyManager>, Option<String>) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => return (None, Some(format!("Global hotkeys are not available: {e}"))),
    };
    let keys: Vec<(Mode, &str, HotKey)> = [
        (Mode::Area, &config.capture_area),
        (Mode::Monitor, &config.capture_monitor),
        (Mode::Window, &config.capture_window),
    ]
    .into_iter()
    .filter_map(|(mode, name)| Some((mode, name.as_str(), name.parse().ok()?)))
    .collect();

    let failed: Vec<&str> =
        keys.iter().filter(|(_, _, key)| manager.register(*key).is_err()).map(|(_, name, _)| *name).collect();

    *REGISTERED.lock().unwrap_or_else(|e| e.into_inner()) =
        keys.iter().map(|(mode, _, key)| (key.id(), *mode)).collect();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        let registered = REGISTERED.lock().unwrap_or_else(|e| e.into_inner());
        if event.state == HotKeyState::Pressed
            && let Some((_, mode)) = registered.iter().copied().find(|(id, _)| *id == event.id)
        {
            let _ = slint::invoke_from_event_loop(move || on_press(mode));
        }
    }));

    let problem = (!failed.is_empty()).then(|| {
        let mut text = format!("Another program already uses: {}.", failed.join(", "));
        if platform::snipping_tool_uses_print_screen() {
            text.push_str(
                "\n\nWindows opens Snipping Tool with PrintScreen. You can turn this off in \
                 Settings > Accessibility > Keyboard.",
            );
        }
        text
    });
    (Some(manager), problem)
}
