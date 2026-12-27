//! Saves the whole machine and brings it back. The cartridge's ROM and the sound output are left
//! out: the machine that loads a state needs the same cartridge, and keeps its own sound.

use crate::machine::Machine;
use std::fmt;

const MAGIC: &[u8] = b"NES STATE\n";
/// Increase this whenever a type that is part of the machine's state changes.
const VERSION: u8 = 1;
const HEADER: usize = MAGIC.len() + 1 + 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StateError {
    NotAState,
    Damaged,
    OtherVersion,
    OtherGame,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            StateError::NotAState => "not a saved state",
            StateError::Damaged => "the saved state is damaged",
            StateError::OtherVersion => "saved by a different version of the emulator",
            StateError::OtherGame => "saved in a different game",
        })
    }
}

impl std::error::Error for StateError {}

/// A 64-bit FNV-1a hash. It finds mistakes, not forgeries.
pub(crate) fn hash(parts: &[&[u8]]) -> [u8; 8] {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for &byte in parts.iter().copied().flatten() {
        hash = (hash ^ byte as u64).wrapping_mul(0x100_0000_01B3);
    }
    hash.to_le_bytes()
}

impl Machine {
    /// The machine's state as a file.
    pub fn save_state(&self) -> Vec<u8> {
        let mut data = MAGIC.to_vec();
        data.push(VERSION);
        data.extend(self.cartridge().identity());
        let mut data = postcard::to_extend(self, data).expect("the state can always be written");
        data.extend(hash(&[&data]));
        data
    }

    /// Continues from a saved state. After an error the machine is unchanged.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), StateError> {
        if !data.starts_with(MAGIC) {
            return Err(StateError::NotAState);
        }
        let (content, check) = data
            .split_last_chunk::<8>()
            .filter(|(content, _)| content.len() >= HEADER)
            .ok_or(StateError::Damaged)?;
        if hash(&[content]) != *check {
            return Err(StateError::Damaged);
        }
        if content[MAGIC.len()] != VERSION {
            return Err(StateError::OtherVersion);
        }
        if content[MAGIC.len() + 1..HEADER] != self.cartridge().identity() {
            return Err(StateError::OtherGame);
        }
        let loaded = postcard::from_bytes(&content[HEADER..]).map_err(|_| StateError::Damaged)?;
        self.replace_state(loaded);
        Ok(())
    }
}

/// Lets serde handle byte arrays of any size.
pub(crate) mod bytes {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub(crate) fn serialize<const N: usize, S: Serializer>(
        data: &[u8; N],
        to: S,
    ) -> Result<S::Ok, S::Error> {
        data.as_slice().serialize(to)
    }

    pub(crate) fn deserialize<'a, const N: usize, D: Deserializer<'a>>(
        from: D,
    ) -> Result<[u8; N], D::Error> {
        let data = Vec::deserialize(from)?;
        let size = data.len();
        data.try_into()
            .map_err(|_| D::Error::invalid_length(size, &"another size"))
    }
}
