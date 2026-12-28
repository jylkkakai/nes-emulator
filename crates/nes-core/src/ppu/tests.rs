use super::*;

/// A PPU with a CHR RAM cartridge whose tile 1 is solid colour 1, tile 0 empty, and vertical
/// mirroring. Palette entry n holds colour n.
struct Bench {
    ppu: Ppu,
    cartridge: Cartridge,
}

impl Bench {
    fn new() -> Self {
        let mut file = b"NES\x1A\x01\0\x01\0\0\0\0\0\0\0\0\0".to_vec();
        file.resize(16 + 0x4000, 0);
        let mut bench = Bench {
            ppu: Ppu::new(),
            cartridge: Cartridge::from_bytes(&file).unwrap(),
        };
        bench.store(0x0010, &[0xFF; 8]);
        let colours: Vec<u8> = (0..32).collect();
        bench.store(0x3F00, &colours);
        bench.store(0x3F00, &[0]);
        bench
    }

    fn write(&mut self, register: u16, value: u8) {
        self.ppu.write(register, value, &mut self.cartridge);
        // The time until the CPU could write again.
        for _ in 0..12 {
            self.ppu.tick(&mut self.cartridge);
        }
    }

    fn read(&mut self, register: u16) -> u8 {
        self.ppu.read(register)
    }

    fn point_at(&mut self, addr: u16) {
        self.read(2);
        self.write(6, (addr >> 8) as u8);
        self.write(6, addr as u8);
    }

    fn store(&mut self, addr: u16, bytes: &[u8]) {
        self.point_at(addr);
        for &byte in bytes {
            self.write(7, byte);
        }
    }

    /// Stores sprites in the order Y, tile, attributes, X, and moves all others off the screen.
    fn sprites(&mut self, sprites: &[[u8; 4]]) {
        self.write(3, 0);
        for i in 0..64 {
            for byte in sprites.get(i).copied().unwrap_or([0xFF; 4]) {
                self.write(4, byte);
            }
        }
    }

    fn run_to(&mut self, line: u16, dot: u16) {
        while self.ppu.position() != (line, dot) {
            self.ppu.tick(&mut self.cartridge);
        }
    }

    /// Draws a whole frame with this scroll position and value for $2001.
    fn draw(&mut self, x: u8, y: u8, mask: u8) {
        self.run_to(242, 0);
        self.write(0, 0);
        self.read(2);
        self.write(5, x);
        self.write(5, y);
        self.write(1, mask);
        self.run_to(0, 0);
        self.run_to(240, 0);
    }

    fn pixel(&self, x: usize, y: usize) -> u16 {
        self.ppu.picture()[y * WIDTH + x]
    }
}

#[test]
fn background_tile_is_where_it_should_be() {
    let mut b = Bench::new();
    // Column 3, row 2, with palette 2.
    b.store(0x2000 + 2 * 32 + 3, &[1]);
    b.store(0x23C0, &[0b1000_0000]);
    b.draw(0, 0, 0x0A);
    for (x, y, colour) in [
        (24, 16, 9),
        (31, 23, 9),
        (23, 16, 0),
        (32, 16, 0),
        (24, 15, 0),
        (24, 24, 0),
    ] {
        assert_eq!(b.pixel(x, y), colour, "{x},{y}");
    }
}

#[test]
fn scrolling_moves_into_the_next_nametable() {
    let mut b = Bench::new();
    b.store(0x2400, &[1]);
    b.draw(5, 3, 0x0A);
    // The second nametable starts at 256 - 5, and its first 3 lines are above the screen.
    assert_eq!(b.pixel(250, 0), 0);
    assert_eq!(b.pixel(251, 0), 1);
    assert_eq!(b.pixel(251, 4), 1);
    assert_eq!(b.pixel(251, 5), 0);
}

#[test]
fn left_column_can_be_hidden() {
    let mut b = Bench::new();
    b.store(0x2000, &[1, 1]);
    b.draw(0, 0, 0x08);
    assert_eq!((b.pixel(7, 0), b.pixel(8, 0)), (0, 1));
}

#[test]
fn sprites_appear_one_line_below_their_y() {
    let mut b = Bench::new();
    b.sprites(&[[9, 1, 0x02, 100]]);
    b.draw(0, 0, 0x14);
    for (x, y, colour) in [
        (100, 10, 0x19),
        (107, 17, 0x19),
        (100, 9, 0),
        (100, 18, 0),
        (99, 10, 0),
        (108, 10, 0),
    ] {
        assert_eq!(b.pixel(x, y), colour, "{x},{y}");
    }
}

#[test]
fn a_hidden_sprite_still_covers_later_ones() {
    let mut b = Bench::new();
    b.store(0x2000 + 32 + 1, &[1]);
    // The first sprite is behind the background, the second one in front of it.
    b.sprites(&[[7, 1, 0x20, 8], [7, 1, 0x01, 12]]);
    b.draw(0, 0, 0x1E);
    assert_eq!(b.pixel(8, 8), 1);
    assert_eq!(b.pixel(12, 8), 1);
    assert_eq!(b.pixel(16, 8), 0x15);
}

#[test]
fn a_line_has_at_most_eight_sprites() {
    let mut b = Bench::new();
    let row: Vec<[u8; 4]> = (0..9).map(|i| [49, 1, 0, i * 16]).collect();
    b.sprites(&row);
    b.draw(0, 0, 0x14);
    assert_eq!(b.pixel(7 * 16, 50), 0x11);
    assert_eq!(b.pixel(8 * 16, 50), 0);
    assert_eq!(b.read(2) & STATUS_OVERFLOW, STATUS_OVERFLOW);
    b.sprites(&row[..8]);
    b.draw(0, 0, 0x14);
    assert_eq!(b.read(2) & STATUS_OVERFLOW, 0);
}

#[test]
fn grey_and_emphasis_bits() {
    let mut b = Bench::new();
    b.store(0x3F00, &[0x16]);
    b.draw(0, 0, 0x08);
    assert_eq!(b.pixel(0, 0), 0x16);
    b.draw(0, 0, 0xA9);
    assert_eq!(b.pixel(0, 0), 0x10 | 5 << 6);
}

#[test]
fn every_second_frame_is_a_dot_shorter() {
    let mut b = Bench::new();
    b.run_to(241, 0);
    let mut frame = |mask| {
        b.ppu.write(1, mask, &mut b.cartridge);
        b.ppu.tick(&mut b.cartridge);
        let mut dots = 1;
        while b.ppu.position() != (241, 0) {
            b.ppu.tick(&mut b.cartridge);
            dots += 1;
        }
        dots
    };
    let full = 341 * 262;
    assert_eq!([frame(0), frame(0)], [full; 2]);
    let mut lengths = [frame(8), frame(8)];
    lengths.sort();
    assert_eq!(lengths, [full - 1, full]);
}
