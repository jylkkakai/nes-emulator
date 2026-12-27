//! The emulator in a window.

mod keys;
mod native;
mod pacing;
mod session;

use keys::Keys;
use minifb::{Key, ScaleMode, Window, WindowOptions};
use native::Native;
use nes_core::ppu::{HEIGHT, WIDTH};
use pacing::Pacing;
use session::Session;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const USAGE: &str = "Usage: nes game.nes";
const SCALE: usize = 3;
/// Battery RAM is written this often while a game changes it, in case the computer crashes.
const SAVE_INTERVAL: Duration = Duration::from_secs(5);

fn run() -> Result<(), String> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [rom] = &args[..] else {
        return Err(USAGE.into());
    };
    let mut session = Session::start(rom)?;
    let palette = nes_core::video::rgb_palette().map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));

    let options = WindowOptions {
        resize: true,
        scale_mode: ScaleMode::AspectRatioStretch,
        ..WindowOptions::default()
    };
    let mut window = Window::new("NES", WIDTH * SCALE, HEIGHT * SCALE, options)
        .map_err(|e| format!("can't open a window: {e}"))?;
    window.set_target_fps(0);
    let mut native = Native::new(&window);
    let mut keys = Keys::default();
    let mut pacing = Pacing::new();
    let mut title = String::new();
    let mut error = None;
    let (mut paused, mut fast) = (false, false);
    let mut last_save = Instant::now();
    let mut pixels = vec![0; WIDTH * HEIGHT];

    while window.is_open() {
        // Wait first and read the keys last, so that they are as fresh as possible.
        pacing.wait();
        window.update();
        keys.update(window.get_keys());

        if let Some(rom) = native.dropped().first() {
            // The old game's file must be complete first: it may be the same game.
            let result = session.write_save().and_then(|()| Session::start(rom));
            match result {
                Ok(new) => (session, error, paused) = (new, None, false),
                Err(e) => error = Some(e),
            }
        }
        let alt = native.alt(&window);
        if alt && keys.pressed(Key::Enter) {
            let fullscreen = native.toggle_fullscreen();
            window.set_cursor_visibility(!fullscreen);
        }
        fast ^= alt && keys.pressed(Key::W);
        paused ^= keys.pressed(Key::P);
        if keys.pressed(Key::F12) {
            session.machine.reset();
        }

        if !paused {
            let buttons = if alt { 0 } else { keys.buttons() };
            session.machine.set_buttons(0, buttons);
            let start = Instant::now();
            session.machine.run_frame();
            // As many as fit in the time of one.
            while fast && start.elapsed() < Pacing::frame_time().mul_f64(0.8) {
                session.machine.run_frame();
            }
        }
        for (pixel, &value) in pixels.iter_mut().zip(session.machine.ppu().picture()) {
            *pixel = palette[value as usize];
        }
        window
            .update_with_buffer(&pixels, WIDTH, HEIGHT)
            .map_err(|e| e.to_string())?;

        if last_save.elapsed() > SAVE_INTERVAL {
            last_save = Instant::now();
            if let Err(e) = session.write_save() {
                error = Some(e);
            }
        }
        let state = match (&error, paused, fast) {
            (Some(error), ..) => format!(" - {error}"),
            (_, true, _) => " [paused]".into(),
            (_, _, true) => " [full speed]".into(),
            _ => String::new(),
        };
        let new_title = format!("{}{state}", session.name());
        if new_title != title {
            title = new_title;
            window.set_title(&title);
        }
    }
    session.write_save()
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
