use crate::app::Mode;
use crate::platform;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// Registers the global hotkeys. They stay active while the manager is alive.
/// The second value describes the hotkeys that could not be registered.
pub fn register(on_press: fn(Mode)) -> (Option<GlobalHotKeyManager>, Option<String>) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => return (None, Some(format!("Global hotkeys are not available: {e}"))),
    };
    let keys = [
        (Mode::Area, "PrintScreen", None),
        (Mode::Monitor, "Alt+PrintScreen", Some(Modifiers::ALT)),
        (Mode::Window, "Ctrl+PrintScreen", Some(Modifiers::CONTROL)),
    ]
    .map(|(mode, name, modifiers)| (mode, name, HotKey::new(modifiers, Code::PrintScreen)));

    let failed: Vec<&str> =
        keys.iter().filter(|(_, _, key)| manager.register(*key).is_err()).map(|(_, name, _)| *name).collect();

    let ids = keys.map(|(mode, _, key)| (key.id(), mode));
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed
            && let Some((_, mode)) = ids.iter().copied().find(|(id, _)| *id == event.id)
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
