//! The keyboard as a controller.

use minifb::Key;
use nes_core::controller::button;

const BUTTONS: [(Key, u8); 10] = [
    (Key::X, button::A),
    (Key::Z, button::B),
    // The same key on German keyboards.
    (Key::Y, button::B),
    (Key::Enter, button::START),
    (Key::RightShift, button::SELECT),
    (Key::Backspace, button::SELECT),
    (Key::Up, button::UP),
    (Key::Down, button::DOWN),
    (Key::Left, button::LEFT),
    (Key::Right, button::RIGHT),
];

/// Which keys are down, and which have just gone down.
#[derive(Default)]
pub struct Keys {
    down: Vec<Key>,
    before: Vec<Key>,
}

impl Keys {
    pub fn update(&mut self, down: Vec<Key>) {
        self.before = std::mem::replace(&mut self.down, down);
    }

    pub fn pressed(&self, key: Key) -> bool {
        self.down.contains(&key) && !self.before.contains(&key)
    }

    /// The controller's buttons. A real one can't press opposite directions together, and some
    /// games go wrong if that happens, so then neither counts.
    pub fn buttons(&self) -> u8 {
        let mut buttons = BUTTONS
            .iter()
            .filter(|(key, _)| self.down.contains(key))
            .fold(0, |bits, (_, button)| bits | button);
        for opposite in [button::LEFT | button::RIGHT, button::UP | button::DOWN] {
            if buttons & opposite == opposite {
                buttons &= !opposite;
            }
        }
        buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_pressed_only_once() {
        let mut keys = Keys::default();
        keys.update(vec![Key::P]);
        assert!(keys.pressed(Key::P));
        keys.update(vec![Key::P]);
        assert!(!keys.pressed(Key::P));
        keys.update(vec![]);
        keys.update(vec![Key::P]);
        assert!(keys.pressed(Key::P));
    }

    #[test]
    fn opposite_directions_cancel() {
        let mut keys = Keys::default();
        keys.update(vec![Key::Left, Key::X, Key::Up]);
        assert_eq!(keys.buttons(), button::LEFT | button::A | button::UP);
        keys.update(vec![Key::Left, Key::Right, Key::X]);
        assert_eq!(keys.buttons(), button::A);
    }
}
