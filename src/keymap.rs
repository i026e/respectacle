//! Maps key presses in a window to actions. Shared by every window that offers them.

use crate::config::Hotkeys;
use crate::ui::Action;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use slint::winit_030::winit::keyboard::{Key, ModifiersState, PhysicalKey};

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
        let modifiers = [
            (modifiers.control_key(), Modifiers::CONTROL),
            (modifiers.shift_key(), Modifiers::SHIFT),
            (modifiers.alt_key(), Modifiers::ALT),
            (modifiers.super_key(), Modifiers::META),
        ]
        .into_iter()
        .filter_map(|(held, modifier)| held.then_some(modifier))
        .collect::<Modifiers>();
        self.0.iter().find(|(key, _)| key.matches(modifiers, code)).map(|(_, action)| *action)
    }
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
}
