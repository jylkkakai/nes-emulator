/// What the CPU sees on its address and data lines. Reads take `&mut self` because reading
/// many NES registers has side effects.
pub trait Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, value: u8);
}

/// 64 KiB of plain RAM, for CPU tests.
pub struct FlatRam(pub Box<[u8; 0x10000]>);

impl FlatRam {
    pub fn new() -> Self {
        FlatRam(Box::new([0; 0x10000]))
    }
}

impl Default for FlatRam {
    fn default() -> Self {
        Self::new()
    }
}

impl Bus for FlatRam {
    fn read(&mut self, addr: u16) -> u8 {
        self.0[addr as usize]
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.0[addr as usize] = value;
    }
}
