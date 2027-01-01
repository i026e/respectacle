//! Maps key presses in a window to actions. Shared by every window that offers them.

use crate::annotation::{Canvas, Direction, TextKey};
use crate::config::Hotkeys;
use crate::ui::Action;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use slint::winit_030::winit::event::KeyEvent;
use slint::winit_030::winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};

pub struct Keymap(Vec<(HotKey, Action)>);

impl Keymap {
    pub fn new(keys: &Hotkeys) -> Self {
        let keys = [
            (&keys.save, Action::Save),
            (&keys.save_as, Action::SaveAs),
            (&keys.copy, Action::Copy),
            (&keys.edit, Action::Edit),
            (&keys.open_with, Action::OpenWith),
            (&keys.cancel, Action::Cancel),
            (&keys.undo, Action::Undo),
            (&keys.redo, Action::Redo),
        ];
        Self(keys.into_iter().filter_map(|(text, action)| Some((text.parse().ok()?, action))).collect())
    }

    pub fn action(&self, modifiers: ModifiersState, logical: &Key, physical: PhysicalKey) -> Option<Action> {
        let code = code(logical, physical)?;
        let modifiers = held(modifiers).map(|(_, modifier)| modifier).collect::<Modifiers>();
        self.0.iter().find(|(key, _)| key.matches(modifiers, code)).map(|(_, action)| *action)
    }
}

/// What a pressed key does to the text that is being entered on `canvas`. `None` if it is
/// not for the text.
pub fn typing_key(keymap: &Keymap, canvas: &Canvas, modifiers: ModifiersState, event: &KeyEvent) -> Option<TextKey> {
    if !canvas.is_typing() {
        return None;
    }
    // Windows reports AltGr as Ctrl+Alt, so these can be hotkeys as well as text
    let maybe_alt_gr = modifiers.control_key() && modifiers.alt_key();
    if maybe_alt_gr && keymap.action(modifiers, &event.logical_key, event.physical_key).is_some() {
        return None;
    }
    let key = text_key(modifiers, &event.logical_key, event.physical_key, event.text.as_deref())?;
    // Without selected text, the picture is copied
    (key != TextKey::Copy || canvas.selected_text().is_some()).then_some(key)
}

fn text_key(
    modifiers: ModifiersState,
    logical: &Key,
    physical: PhysicalKey,
    text: Option<&str>,
) -> Option<TextKey> {
    let (ctrl, alt, shift) = (modifiers.control_key(), modifiers.alt_key(), modifiers.shift_key());
    if modifiers.super_key() || (alt && !ctrl) {
        return None;
    }
    if !alt {
        let to = |direction| Some(TextKey::Move { direction, far: ctrl, select: shift });
        match logical {
            Key::Named(NamedKey::ArrowLeft) => return to(Direction::Left),
            Key::Named(NamedKey::ArrowRight) => return to(Direction::Right),
            Key::Named(NamedKey::ArrowUp) => return to(Direction::Up),
            Key::Named(NamedKey::ArrowDown) => return to(Direction::Down),
            Key::Named(NamedKey::Home) => return to(Direction::Home),
            Key::Named(NamedKey::End) => return to(Direction::End),
            Key::Named(NamedKey::Backspace) => return Some(TextKey::DeleteBack { word: ctrl }),
            Key::Named(NamedKey::Delete) => return Some(TextKey::Delete { word: ctrl }),
            Key::Named(NamedKey::Enter) if !ctrl => return Some(TextKey::Insert("\n".into())),
            Key::Named(NamedKey::Escape) if !ctrl && !shift => return Some(TextKey::Finish),
            _ => {}
        }
    }
    if ctrl && !alt {
        return match code(logical, physical)? {
            Code::KeyA if !shift => Some(TextKey::SelectAll),
            Code::KeyC if !shift => Some(TextKey::Copy),
            Code::KeyX if !shift => Some(TextKey::Cut),
            Code::KeyV if !shift => Some(TextKey::Paste),
            _ => None,
        };
    }
    let text: String = text?.chars().filter(|c| !c.is_control()).collect();
    (!text.is_empty()).then_some(TextKey::Insert(text))
}

/// The held modifiers, in the order in which hotkeys are written.
fn held(modifiers: ModifiersState) -> impl Iterator<Item = (&'static str, Modifiers)> {
    [
        (modifiers.control_key(), "Ctrl", Modifiers::CONTROL),
        (modifiers.alt_key(), "Alt", Modifiers::ALT),
        (modifiers.shift_key(), "Shift", Modifiers::SHIFT),
        (modifiers.super_key(), "Super", Modifiers::META),
    ]
    .into_iter()
    .filter_map(|(held, name, modifier)| held.then_some((name, modifier)))
}

/// The pressed keys as they are written in the settings. `None` if they are no hotkey, such as
/// `Ctrl` alone.
pub fn text(modifiers: ModifiersState, logical: &Key, physical: PhysicalKey) -> Option<String> {
    use Code::*;
    let code = code(logical, physical)?;
    if matches!(
        code,
        ControlLeft | ControlRight | ShiftLeft | ShiftRight | AltLeft | AltRight | MetaLeft | MetaRight | CapsLock
    ) {
        return None;
    }
    let name = match code {
        Escape => "Esc".into(),
        code => {
            let name = code.to_string();
            ["Key", "Digit", "Arrow"].iter().find_map(|p| name.strip_prefix(p)).unwrap_or(&name).to_owned()
        }
    };
    let text: String = held(modifiers).map(|(modifier, _)| format!("{modifier}+")).chain([name]).collect();
    text.parse::<HotKey>().is_ok().then_some(text)
}

/// Latin letters follow the keyboard layout. Everything else goes by position,
/// so that Ctrl+S also works while a Cyrillic layout is active.
fn code(logical: &Key, physical: PhysicalKey) -> Option<Code> {
    let name = match (logical, physical) {
        (Key::Character(c), _) if c.len() == 1 && c.as_bytes()[0].is_ascii_alphabetic() => {
            format!("Key{}", c.to_ascii_uppercase())
        }
        (_, PhysicalKey::Code(c)) => format!("{c:?}"),
        _ => return None,
    };
    name.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::winit_030::winit::keyboard::{KeyCode, NamedKey};

    #[test]
    fn keys_match_in_any_layout_and_need_exact_modifiers() {
        let map = Keymap::new(&Hotkeys::default());
        let ctrl = ModifiersState::CONTROL;
        let press = |m, text: &str, code| map.action(m, &Key::Character(text.into()), PhysicalKey::Code(code));

        assert_eq!(press(ctrl, "s", KeyCode::KeyS), Some(Action::Save));
        assert_eq!(press(ctrl | ModifiersState::SHIFT, "S", KeyCode::KeyS), Some(Action::SaveAs));
        assert_eq!(press(ctrl, "ы", KeyCode::KeyS), Some(Action::Save));
        // Dvorak: the key labelled C is where I is on QWERTY
        assert_eq!(press(ctrl, "c", KeyCode::KeyI), Some(Action::Copy));
        assert_eq!(press(ModifiersState::empty(), "s", KeyCode::KeyS), None);
        assert_eq!(press(ctrl | ModifiersState::ALT, "s", KeyCode::KeyS), None);

        let escape = map.action(
            ModifiersState::empty(),
            &Key::Named(NamedKey::Escape),
            PhysicalKey::Code(KeyCode::Escape),
        );
        assert_eq!(escape, Some(Action::Cancel));
    }

    #[test]
    fn keys_enter_text_unless_they_are_shortcuts() {
        let (none, ctrl, alt) = (ModifiersState::empty(), ModifiersState::CONTROL, ModifiersState::ALT);
        let press = |m, c: &str, code| text_key(m, &Key::Character(c.into()), PhysicalKey::Code(code), Some(c));
        assert_eq!(press(none, "s", KeyCode::KeyS), Some(TextKey::Insert("s".into())));
        assert_eq!(press(ModifiersState::SHIFT, "Ы", KeyCode::KeyS), Some(TextKey::Insert("Ы".into())));
        assert_eq!(press(ctrl | alt, "@", KeyCode::KeyQ), Some(TextKey::Insert("@".into())), "AltGr");
        assert_eq!(press(ctrl, "s", KeyCode::KeyS), None);
        assert_eq!(press(ctrl, "м", KeyCode::KeyV), Some(TextKey::Paste));
        assert_eq!(press(alt, "s", KeyCode::KeyS), None);

        let named = |m, key, text| text_key(m, &Key::Named(key), PhysicalKey::Code(KeyCode::F1), text);
        assert_eq!(named(none, NamedKey::Enter, Some("\r")), Some(TextKey::Insert("\n".into())));
        assert_eq!(named(none, NamedKey::Space, Some(" ")), Some(TextKey::Insert(" ".into())));
        assert_eq!(named(none, NamedKey::Tab, Some("\t")), None);
        assert_eq!(
            named(ctrl | ModifiersState::SHIFT, NamedKey::ArrowLeft, None),
            Some(TextKey::Move { direction: Direction::Left, far: true, select: true })
        );
    }

    #[test]
    fn pressed_keys_become_text_that_means_the_same_keys() {
        let all = ModifiersState::CONTROL | ModifiersState::SHIFT | ModifiersState::ALT | ModifiersState::SUPER;
        for (key, expected) in [
            (KeyCode::KeyS, "S"),
            (KeyCode::Digit4, "4"),
            (KeyCode::Numpad4, "Numpad4"),
            (KeyCode::ArrowUp, "Up"),
            (KeyCode::F12, "F12"),
            (KeyCode::PrintScreen, "PrintScreen"),
            (KeyCode::Escape, "Esc"),
            (KeyCode::Comma, "Comma"),
        ] {
            let press = |modifiers| text(modifiers, &Key::Dead(None), PhysicalKey::Code(key)).unwrap();
            assert_eq!(press(ModifiersState::empty()), expected);
            let with_modifiers = press(all);
            assert_eq!(with_modifiers, format!("Ctrl+Alt+Shift+Super+{expected}"));

            let keys = Hotkeys { save: with_modifiers, ..Hotkeys::default() };
            let action = Keymap::new(&keys).action(all, &Key::Dead(None), PhysicalKey::Code(key));
            assert_eq!(action, Some(Action::Save));
        }
        let ctrl = text(ModifiersState::CONTROL, &Key::Named(NamedKey::Control), PhysicalKey::Code(KeyCode::ControlLeft));
        assert_eq!(ctrl, None);
    }
}
