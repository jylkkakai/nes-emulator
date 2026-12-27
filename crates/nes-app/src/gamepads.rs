//! Gamepads as controllers.

use gilrs::{Axis, Button, Gamepad, Gilrs};
use nes_core::controller::button;

/// Named after their places: the lower of the four buttons on the right is A and the left one B,
/// so that a thumb can hold B and press A, as on the original controller.
const BUTTONS: [(Button, u8); 10] = [
    (Button::South, button::A),
    (Button::East, button::A),
    (Button::West, button::B),
    (Button::North, button::B),
    (Button::Select, button::SELECT),
    (Button::Start, button::START),
    (Button::DPadUp, button::UP),
    (Button::DPadDown, button::DOWN),
    (Button::DPadLeft, button::LEFT),
    (Button::DPadRight, button::RIGHT),
];

/// How far the left stick must be moved, where 1 is all the way.
const THRESHOLD: f32 = 0.5;

pub struct Gamepads(Option<Gilrs>);

impl Gamepads {
    pub fn new() -> Self {
        Gamepads(match Gilrs::new() {
            Ok(gilrs) => Some(gilrs),
            Err(e) => {
                eprintln!("No gamepads: {e}");
                None
            }
        })
    }

    /// The buttons of the first two connected gamepads.
    pub fn buttons(&mut self) -> [u8; 2] {
        let Some(gilrs) = &mut self.0 else {
            return [0; 2];
        };
        // This also notices gamepads that come and go.
        while gilrs.next_event().is_some() {}
        let mut pads = gilrs.gamepads().map(|(_, pad)| read(&pad));
        [(); 2].map(|_| pads.next().unwrap_or(0))
    }
}

fn read(pad: &Gamepad) -> u8 {
    BUTTONS
        .iter()
        .filter(|(from, _)| pad.is_pressed(*from))
        .fold(0, |bits, (_, to)| bits | to)
        | stick(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY))
}

/// The directions of a stick, where up and right are positive.
fn stick(x: f32, y: f32) -> u8 {
    let mut buttons = 0;
    for (value, negative, positive) in [
        (x, button::LEFT, button::RIGHT),
        (y, button::DOWN, button::UP),
    ] {
        if value < -THRESHOLD {
            buttons |= negative;
        } else if value > THRESHOLD {
            buttons |= positive;
        }
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_directions() {
        assert_eq!(stick(0.0, 0.0), 0);
        assert_eq!(stick(0.3, -0.3), 0);
        assert_eq!(stick(1.0, 0.0), button::RIGHT);
        assert_eq!(stick(-1.0, 0.2), button::LEFT);
        assert_eq!(stick(0.0, 1.0), button::UP);
        assert_eq!(stick(0.7, -0.7), button::RIGHT | button::DOWN);
    }
}
