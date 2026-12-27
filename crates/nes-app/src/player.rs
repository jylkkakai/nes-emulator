//! Runs the game and its sound on a thread of their own. Windows sometimes takes a fifth of a
//! second to draw a window, and stops the window's thread while somebody drags it. That mustn't
//! interrupt the sound.

use crate::audio::Audio;
use crate::native;
use crate::pacing::Pacing;
use crate::session::Session;
use nes_core::machine::Machine;
use nes_core::ppu::{HEIGHT, WIDTH};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Battery RAM is written this often while a game changes it, in case the computer crashes.
const SAVE_INTERVAL: Duration = Duration::from_secs(5);
/// Longer than the above, so that the message stays while saving keeps failing.
const MESSAGE_TIME: Duration = Duration::from_secs(6);

pub enum Command {
    Reset,
    SaveState,
    LoadState,
    Open(PathBuf),
}

/// What the window tells the game.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Controls {
    /// For both controllers.
    pub buttons: [u8; 2],
    pub paused: bool,
    pub fast: bool,
    pub muted: bool,
}

/// What both threads can see.
struct Shared {
    controls: Controls,
    quit: bool,
    /// The last finished picture, and how many there were.
    picture: Vec<u16>,
    pictures: u64,
    name: String,
    /// What has just happened or gone wrong.
    message: Option<(String, Instant)>,
}

impl Shared {
    fn show(&mut self, machine: &Machine) {
        self.picture.copy_from_slice(machine.ppu().picture());
        self.pictures += 1;
    }

    fn tell(&mut self, message: String) {
        self.message = Some((message, Instant::now()));
    }
}

pub struct Player {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    commands: Sender<Command>,
    thread: JoinHandle<Result<(), String>>,
    seen: u64,
}

impl Player {
    pub fn start(session: Session, with_sound: bool) -> Self {
        let shared = Shared {
            controls: Controls::default(),
            quit: false,
            picture: vec![0x0F; WIDTH * HEIGHT],
            pictures: 0,
            name: session.name().into(),
            message: None,
        };
        let shared = Arc::new((Mutex::new(shared), Condvar::new()));
        let (commands, receiver) = channel();
        let thread = {
            let shared = shared.clone();
            std::thread::spawn(move || run(session, with_sound, &shared, &receiver))
        };
        Player {
            shared,
            commands,
            thread,
            seen: 0,
        }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.0.lock().unwrap()
    }

    pub fn control(&self, controls: Controls) {
        self.shared().controls = controls;
    }

    pub fn send(&self, command: Command) {
        // This only fails if the thread has ended, which `is_running` tells.
        let _ = self.commands.send(command);
    }

    pub fn is_running(&self) -> bool {
        !self.thread.is_finished()
    }

    /// Waits for a new picture, but not longer than `limit`. Returns whether there was one.
    pub fn next_picture(&mut self, picture: &mut Vec<u16>, limit: Duration) -> bool {
        let (shared, changed) = &*self.shared;
        let (shared, _) = changed
            .wait_timeout_while(shared.lock().unwrap(), limit, |s| s.pictures == self.seen)
            .unwrap();
        if shared.pictures == self.seen {
            return false;
        }
        self.seen = shared.pictures;
        picture.clone_from(&shared.picture);
        true
    }

    /// The game's name, and what has just happened or gone wrong.
    pub fn status(&self) -> (String, Option<String>) {
        let shared = self.shared();
        let message = shared
            .message
            .as_ref()
            .filter(|(_, time)| time.elapsed() < MESSAGE_TIME)
            .map(|(message, _)| message.clone());
        (shared.name.clone(), message)
    }

    /// Ends the game and writes its save file.
    pub fn stop(self) -> Result<(), String> {
        self.shared().quit = true;
        self.thread
            .join()
            .unwrap_or_else(|_| Err("the emulator has crashed".into()))
    }
}

fn run(
    mut session: Session,
    with_sound: bool,
    shared: &(Mutex<Shared>, Condvar),
    commands: &Receiver<Command>,
) -> Result<(), String> {
    native::hurry();
    let mut audio = None;
    if with_sound {
        match Audio::new() {
            Ok(new) => {
                session.machine.set_sample_rate(new.sample_rate());
                audio = Some(new);
            }
            Err(e) => eprintln!("No sound: {e}"),
        }
    }
    let mut pacing = Pacing::new();
    let mut last_save = Instant::now();
    loop {
        pacing.wait();
        for command in commands.try_iter() {
            let result = match command {
                Command::Reset => {
                    session.machine.reset();
                    Ok(None)
                }
                Command::SaveState => session.save_state().map(Some),
                Command::LoadState => session.load_state().map(Some),
                Command::Open(rom) => open(&mut session, &rom, audio.as_ref()).map(|()| None),
            };
            let mut shared = shared.0.lock().unwrap();
            shared.name = session.name().into();
            // Also while the game is paused.
            shared.show(&session.machine);
            match result {
                Ok(Some(message)) | Err(message) => shared.tell(message),
                Ok(None) => shared.message = None,
            }
        }
        // As late as possible, so that the buttons are fresh.
        let controls = {
            let shared = shared.0.lock().unwrap();
            if shared.quit {
                break;
            }
            shared.controls
        };
        if !controls.paused {
            play(&mut session, controls, audio.as_mut());
            shared.0.lock().unwrap().show(&session.machine);
        }
        shared.1.notify_all();

        if last_save.elapsed() > SAVE_INTERVAL {
            last_save = Instant::now();
            if let Err(e) = session.write_save() {
                shared.0.lock().unwrap().tell(e);
            }
        }
    }
    session.write_save()
}

/// Changes to another game. After an error the old one goes on.
fn open(session: &mut Session, rom: &Path, audio: Option<&Audio>) -> Result<(), String> {
    // The old game's file must be complete first: it may be the same game.
    session.write_save()?;
    *session = Session::start(rom)?;
    if let Some(audio) = audio {
        session.machine.set_sample_rate(audio.sample_rate());
    }
    Ok(())
}

/// Plays one picture, or as many as fit in the time of one.
fn play(session: &mut Session, controls: Controls, audio: Option<&mut Audio>) {
    let machine = &mut session.machine;
    for (controller, buttons) in controls.buttons.into_iter().enumerate() {
        machine.set_buttons(controller, buttons);
    }
    let start = Instant::now();
    machine.run_frame();
    while controls.fast && start.elapsed() < Pacing::frame_time().mul_f64(0.8) {
        machine.run_frame();
    }
    let mut samples = machine.take_samples();
    if let Some(audio) = audio
        && !controls.fast
    {
        if controls.muted {
            samples.fill(0.0);
        }
        let rate = audio.play(&samples);
        machine.set_sample_rate(rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game that does nothing but write 0x5A to its battery RAM.
    fn game(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/player-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let rom = folder.join(format!("{name}.nes"));
        let mut file = b"NES\x1A\x01\0\x02\0\0\0\0\0\0\0\0\0".to_vec();
        file.resize(16 + 0x4000, 0);
        // LDA #$5A; STA $6000; JMP $8005
        file[16..24].copy_from_slice(&[0xA9, 0x5A, 0x8D, 0x00, 0x60, 0x4C, 0x05, 0x80]);
        file[16 + 0x3FFD] = 0x80;
        std::fs::write(&rom, file).unwrap();
        let _ = std::fs::remove_file(rom.with_extension("sav"));
        rom
    }

    fn saved(rom: &Path) -> Option<u8> {
        std::fs::read(rom.with_extension("sav"))
            .ok()
            .map(|save| save[0])
    }

    #[test]
    fn plays_on_while_the_window_is_busy() {
        let rom = game("busy");
        let mut player = Player::start(Session::start(&rom).unwrap(), false);
        let mut picture = Vec::new();
        assert!(player.next_picture(&mut picture, Duration::from_secs(5)));
        assert_eq!(picture.len(), WIDTH * HEIGHT);
        let before = player.seen;
        std::thread::sleep(Duration::from_millis(500));
        assert!(player.next_picture(&mut picture, Duration::from_secs(5)));
        // 30 at full speed; the limit is low because the computer may be busy.
        assert!(player.seen - before >= 10, "{}", player.seen - before);
        player.stop().unwrap();
        assert_eq!(saved(&rom), Some(0x5A));
    }

    #[test]
    fn opening_another_game_saves_the_first() {
        let (first, second) = (game("first"), game("second"));
        let mut player = Player::start(Session::start(&first).unwrap(), false);
        let mut picture = Vec::new();
        assert!(player.next_picture(&mut picture, Duration::from_secs(5)));
        player.send(Command::Open("missing.nes".into()));
        player.send(Command::Open(second));
        let end = Instant::now() + Duration::from_secs(5);
        while player.status().0 != "second" && Instant::now() < end {
            player.next_picture(&mut picture, Duration::from_millis(20));
        }
        assert_eq!(player.status(), ("second".into(), None));
        assert_eq!(saved(&first), Some(0x5A));
        player.stop().unwrap();
    }

    #[test]
    fn pausing_stops_the_pictures() {
        let rom = game("paused");
        let mut player = Player::start(Session::start(&rom).unwrap(), false);
        let mut picture = Vec::new();
        assert!(player.next_picture(&mut picture, Duration::from_secs(5)));
        player.control(Controls {
            paused: true,
            ..Controls::default()
        });
        // One may be on its way.
        std::thread::sleep(Duration::from_millis(100));
        player.next_picture(&mut picture, Duration::ZERO);
        assert!(!player.next_picture(&mut picture, Duration::from_millis(200)));
        player.stop().unwrap();
    }

    #[test]
    fn states_are_saved_and_loaded_while_paused() {
        let rom = game("state");
        let state = rom.with_extension("state");
        let _ = std::fs::remove_file(&state);
        let mut player = Player::start(Session::start(&rom).unwrap(), false);
        let mut picture = Vec::new();
        assert!(player.next_picture(&mut picture, Duration::from_secs(5)));
        let wait_for = |player: &mut Player, message: &str| {
            let end = Instant::now() + Duration::from_secs(5);
            while player.status().1.as_deref() != Some(message) {
                assert!(Instant::now() < end, "{message}: {:?}", player.status());
                player.next_picture(&mut Vec::new(), Duration::from_millis(20));
            }
        };
        player.control(Controls {
            paused: true,
            ..Controls::default()
        });
        player.send(Command::LoadState);
        wait_for(&mut player, "no state saved yet");
        player.send(Command::SaveState);
        wait_for(&mut player, "state saved");
        assert!(state.exists());
        player.send(Command::LoadState);
        wait_for(&mut player, "state loaded");
        player.stop().unwrap();
    }
}
