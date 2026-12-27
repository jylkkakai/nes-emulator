//! The emulator in a window.

mod audio;
mod gamepads;
mod keys;
mod native;
mod pacing;
mod player;
mod session;

use gamepads::Gamepads;
use keys::Keys;
use minifb::{Key, ScaleMode, Window, WindowOptions};
use native::Native;
use nes_core::ppu::{HEIGHT, WIDTH};
use player::{Command, Controls, Player};
use session::Session;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "Usage: nes game.nes";
const SCALE: usize = 3;
/// The keys are read at least this often, so that the game gets them without delay.
const KEY_INTERVAL: Duration = Duration::from_millis(4);

fn run() -> Result<(), String> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [rom] = &args[..] else {
        return Err(USAGE.into());
    };
    let session = Session::start(rom)?;
    let options = WindowOptions {
        resize: true,
        scale_mode: ScaleMode::AspectRatioStretch,
        ..WindowOptions::default()
    };
    let mut window = Window::new("NES", WIDTH * SCALE, HEIGHT * SCALE, options)
        .map_err(|e| format!("can't open a window: {e}"))?;
    window.set_target_fps(0);
    let mut player = Player::start(session, true);
    let result = show(&mut window, &mut player);
    // Also after an error, the game must be saved.
    player.stop().and(result)
}

/// Shows the game until the window is closed.
fn show(window: &mut Window, player: &mut Player) -> Result<(), String> {
    let palette = nes_core::video::rgb_palette().map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
    let mut native = Native::new(window);
    let mut keys = Keys::default();
    let mut gamepads = Gamepads::new();
    let mut controls = Controls::default();
    let mut title = String::new();
    let mut picture = Vec::new();
    let mut pixels = vec![0; WIDTH * HEIGHT];

    while window.is_open() && player.is_running() {
        if player.next_picture(&mut picture, KEY_INTERVAL) {
            for (pixel, &value) in pixels.iter_mut().zip(&picture) {
                *pixel = palette[value as usize];
            }
            window
                .update_with_buffer(&pixels, WIDTH, HEIGHT)
                .map_err(|e| e.to_string())?;
        } else {
            window.update();
        }
        keys.update(window.get_keys());

        if let Some(rom) = native.dropped().into_iter().next() {
            player.send(Command::Open(rom));
            controls.paused = false;
        }
        let alt = native.alt(window);
        if alt && keys.pressed(Key::Enter) {
            let fullscreen = native.toggle_fullscreen();
            window.set_cursor_visibility(!fullscreen);
        }
        if keys.pressed(Key::F12) {
            player.send(Command::Reset);
        }
        if alt && keys.pressed(Key::S) {
            player.send(Command::SaveState);
        }
        if alt && keys.pressed(Key::L) {
            player.send(Command::LoadState);
        }
        controls.fast ^= alt && keys.pressed(Key::W);
        controls.paused ^= keys.pressed(Key::P);
        controls.muted ^= keys.pressed(Key::F11);
        controls.buttons = gamepads.buttons();
        if !alt {
            controls.buttons[0] |= keys.buttons();
        }
        controls.buttons = controls.buttons.map(keys::without_opposites);
        player.control(controls);

        let new_title = title_text(player.status(), controls);
        if new_title != title {
            title = new_title;
            window.set_title(&title);
        }
    }
    Ok(())
}

fn title_text((name, message): (String, Option<String>), controls: Controls) -> String {
    let state = match message {
        Some(message) => format!(" - {message}"),
        None if controls.paused => " [paused]".into(),
        None if controls.fast => " [full speed]".into(),
        None if controls.muted => " [no sound]".into(),
        None => String::new(),
    };
    name + &state
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
