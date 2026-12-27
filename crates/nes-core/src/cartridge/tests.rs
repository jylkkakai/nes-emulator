use super::*;

/// A file with this header, whose PRG ROM holds the number of each 256-byte page.
fn file(header: [u8; 12], rom_size: usize) -> Vec<u8> {
    let mut file = b"NES\x1A".to_vec();
    file.extend(header);
    file.extend((0..rom_size).map(|i| (i >> 8) as u8));
    file
}

fn parse(header: [u8; 12]) -> Header {
    Header::parse(&file(header, 0)).unwrap()
}

#[test]
fn ines_header() {
    let h = parse([2, 1, 0x43, 0x10, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!((h.nes2, h.mapper, h.submapper), (false, 0x14, 0));
    assert_eq!((h.prg_rom_size, h.chr_rom_size), (0x8000, 0x2000));
    assert_eq!((h.prg_ram_size, h.chr_ram_size), (0x2000, 0));
    assert_eq!(h.mirroring, Mirroring::Vertical);
    assert!(h.battery && !h.trainer);
}

#[test]
fn mirroring() {
    let mirroring = |flags| parse([1, 0, flags, 0, 0, 0, 0, 0, 0, 0, 0, 0]).mirroring;
    assert_eq!(mirroring(0), Mirroring::Horizontal);
    assert_eq!(mirroring(1), Mirroring::Vertical);
    assert_eq!(mirroring(8), Mirroring::FourScreen);
    assert_eq!(mirroring(9), Mirroring::FourScreen);
}

#[test]
fn text_in_an_old_header_is_not_a_mapper() {
    let mut header = [1, 1, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    header[3..].copy_from_slice(b"DiskDude!");
    assert_eq!(parse(header).mapper, 1);
}

#[test]
fn nes2_header() {
    let h = parse([0x02, 0x01, 0x40, 0x18, 0x31, 0x21, 0x70, 0x07, 0, 0, 0, 0]);
    assert_eq!((h.nes2, h.mapper, h.submapper), (true, 0x114, 3));
    assert_eq!(h.prg_rom_size, 0x102 * 0x4000);
    assert_eq!(h.chr_rom_size, 0x201 * 0x2000);
    assert_eq!((h.prg_ram_size, h.chr_ram_size), (0x2000, 0x2000));
}

#[test]
fn nes2_odd_and_impossible_rom_sizes() {
    // 2^13 * 3 bytes.
    let h = parse([13 << 2 | 1, 0, 0, 8, 0, 0x0F, 0, 0, 0, 0, 0, 0]);
    assert_eq!(h.prg_rom_size, 0x6000);
    let too_large = file([0xFF, 0, 0, 8, 0, 0x0F, 0, 0, 0, 0, 0, 0], 0);
    assert!(matches!(
        Header::parse(&too_large),
        Err(LoadError::BadHeader(_))
    ));
}

#[test]
fn nrom_128_appears_twice() {
    let c = Cartridge::from_bytes(&file([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000)).unwrap();
    assert_eq!(c.cpu_read(0x8100), Some(0x01));
    assert_eq!(c.cpu_read(0xC100), Some(0x01));
    assert_eq!(c.cpu_read(0xFFFF), Some(0x3F));
}

#[test]
fn nrom_256_fills_the_whole_area() {
    let c = Cartridge::from_bytes(&file([2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x8000)).unwrap();
    assert_eq!(c.cpu_read(0x8100), Some(0x01));
    assert_eq!(c.cpu_read(0xC100), Some(0x41));
}

#[test]
fn only_prg_ram_is_writable() {
    let mut c = Cartridge::from_bytes(&file([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000)).unwrap();
    for addr in [0x4020, 0x6000, 0x7FFF, 0x8000] {
        c.cpu_write(addr, 0xA5, 0);
    }
    assert_eq!(c.cpu_read(0x4020), None);
    assert_eq!(c.cpu_read(0x6000), Some(0xA5));
    assert_eq!(c.cpu_read(0x7FFF), Some(0xA5));
    assert_eq!(c.cpu_read(0x8000), Some(0x00));
}

#[test]
fn without_prg_ram_the_bus_is_left_alone() {
    let mut c = Cartridge::from_bytes(&file([1, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000)).unwrap();
    c.cpu_write(0x6000, 1, 0);
    assert_eq!(c.cpu_read(0x6000), None);
}

#[test]
fn trainer_goes_to_0x7000_and_moves_the_rom() {
    let mut data = file([1, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0);
    data.extend([0x77; TRAINER_SIZE]);
    data.extend([0x11; 0x4000]);
    let c = Cartridge::from_bytes(&data).unwrap();
    assert_eq!(c.cpu_read(0x6FFF), Some(0));
    assert_eq!(c.cpu_read(0x7000), Some(0x77));
    assert_eq!(c.cpu_read(0x71FF), Some(0x77));
    assert_eq!(c.cpu_read(0x7200), Some(0));
    assert_eq!(c.cpu_read(0x8000), Some(0x11));
}

#[test]
fn chr_rom_is_read_only_and_chr_ram_is_not() {
    let mut data = file([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x6000);
    let mut c = Cartridge::from_bytes(&data).unwrap();
    c.ppu_write(0x0100, 0xA5);
    assert_eq!(c.ppu_read(0x0100), 0x41);

    data[5] = 0;
    let mut c = Cartridge::from_bytes(&data).unwrap();
    assert_eq!(c.ppu_read(0x0100), 0);
    c.ppu_write(0x0100, 0xA5);
    assert_eq!(c.ppu_read(0x0100), 0xA5);
}

#[test]
fn nametable_layouts() {
    let layout = |flags| {
        let data = file([1, 1, flags, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x6000);
        let c = Cartridge::from_bytes(&data).unwrap();
        [0x2001, 0x2401, 0x2801, 0x3C01].map(|addr| c.nametable_index(addr))
    };
    assert_eq!(layout(0), [0x001, 0x001, 0x401, 0x401]);
    assert_eq!(layout(1), [0x001, 0x401, 0x001, 0x401]);
    assert_eq!(layout(8), [0x001, 0x401, 0x801, 0xC01]);
}

#[test]
fn unsupported_mapper() {
    let data = file([1, 0, 0x50, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000);
    assert_eq!(
        Cartridge::from_bytes(&data).unwrap_err(),
        LoadError::UnsupportedMapper(5)
    );
}

#[test]
fn every_truncation_is_an_error() {
    let data = file([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x6000);
    assert!(Cartridge::from_bytes(&data).is_ok());
    for length in 0..data.len() {
        assert!(Cartridge::from_bytes(&data[..length]).is_err(), "{length}");
    }
}

#[test]
fn random_headers_never_panic() {
    let mut data = file([0; 12], 0xA000);
    let mut seed = 0x2545_F491_u32;
    let mut loaded = 0;
    for _ in 0..20_000 {
        for byte in &mut data[4..16] {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *byte = (seed >> 8) as u8;
        }
        // Mapper 0 and small ROMs in some of them, to get past the first checks.
        if seed & 1 != 0 {
            data[4] &= 3;
            data[5] &= 1;
            data[6] = data[6] & 0x0F | (seed as u8 & 0x70);
            data[7] &= 0x0F;
            data[8] = 0;
            data[9] = 0;
        }
        if let Ok(mut c) = Cartridge::from_bytes(&data) {
            loaded += 1;
            for (i, addr) in (0x4020..=0xFFFF).step_by(0x35D).enumerate() {
                c.cpu_write(addr, data[4 + i % 12], 2 * i as u64);
                c.cpu_read(addr);
            }
            for addr in [0, 0x1FFF] {
                c.ppu_write(addr, 1);
                c.ppu_read(addr);
            }
            assert!(c.nametable_index(0x3FFF) < 0x1000);
        }
    }
    assert!(loaded > 1000, "only {loaded} headers were valid");
}

/// A file for this mapper with 16 KiB PRG and 8 KiB CHR banks. Every PRG byte holds the number of
/// its 8 KiB bank and every CHR byte that of its 1 KiB bank.
fn banked(mapper: u8, prg: u8, chr: u8) -> Cartridge {
    let header = [prg, chr, mapper << 4, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut data = file(header, 0);
    data.extend((0..prg as usize * 0x4000).map(|i| (i / 0x2000) as u8));
    data.extend((0..chr as usize * 0x2000).map(|i| (i / 0x400) as u8));
    Cartridge::from_bytes(&data).unwrap()
}

fn prg(c: &Cartridge) -> [u8; 4] {
    [0x8000, 0xA000, 0xC000, 0xE000].map(|addr| c.cpu_read(addr).unwrap())
}

fn chr(c: &Cartridge) -> [u8; 8] {
    std::array::from_fn(|i| c.ppu_read(i as u16 * 0x400))
}

/// Writes an MMC1 register bit by bit, starting at the given cycle.
fn mmc1(c: &mut Cartridge, addr: u16, value: u8, cycle: u64) {
    for bit in 0..5 {
        c.cpu_write(addr, value >> bit & 1, cycle + bit * 6);
    }
}

#[test]
fn uxrom_switches_the_first_half() {
    let mut c = banked(2, 8, 0);
    assert_eq!(prg(&c), [0, 1, 14, 15]);
    c.cpu_write(0x8000, 5, 0);
    assert_eq!(prg(&c), [10, 11, 14, 15]);
}

#[test]
fn cnrom_switches_patterns() {
    let mut c = banked(3, 2, 4);
    c.cpu_write(0xFFFF, 2, 0);
    assert_eq!(prg(&c), [0, 1, 2, 3]);
    assert_eq!(chr(&c), [16, 17, 18, 19, 20, 21, 22, 23]);
}

#[test]
fn axrom_switches_everything_and_the_nametable() {
    let mut c = banked(7, 8, 0);
    c.cpu_write(0x8000, 2, 0);
    assert_eq!(prg(&c), [8, 9, 10, 11]);
    assert_eq!(c.nametable_index(0x2C05), 0x005);
    c.cpu_write(0x8000, 0x13, 0);
    assert_eq!(prg(&c), [12, 13, 14, 15]);
    assert_eq!(c.nametable_index(0x2005), 0x405);
}

#[test]
fn bus_conflicts_only_with_submapper_2() {
    for (submapper, bank) in [(0, 3), (1, 3), (2, 1)] {
        let mut data = file([4, 0, 0x20, 8, submapper << 4, 0, 0, 7, 0, 0, 0, 0], 0);
        data.extend((0..0x10000).map(|i| (i / 0x4000) as u8 | 1));
        let mut c = Cartridge::from_bytes(&data).unwrap();
        // The ROM holds 1 there.
        c.cpu_write(0x8000, 3, 0);
        assert_eq!(c.cpu_read(0x8000), Some(bank | 1), "{submapper}");
    }
}

#[test]
fn mmc1_prg_modes() {
    let mut c = banked(1, 8, 0);
    assert_eq!(prg(&c), [0, 1, 14, 15]);
    mmc1(&mut c, 0xE000, 5, 0);
    assert_eq!(prg(&c), [10, 11, 14, 15]);
    mmc1(&mut c, 0x8000, 0x08, 100);
    assert_eq!(prg(&c), [0, 1, 10, 11]);
    mmc1(&mut c, 0x8000, 0x00, 200);
    assert_eq!(prg(&c), [8, 9, 10, 11]);
}

#[test]
fn mmc1_chr_modes_and_mirroring() {
    let mut c = banked(1, 2, 4);
    mmc1(&mut c, 0xA000, 3, 0);
    mmc1(&mut c, 0xC000, 6, 100);
    assert_eq!(chr(&c), [8, 9, 10, 11, 12, 13, 14, 15]);
    mmc1(&mut c, 0x8000, 0x1E, 200);
    assert_eq!(chr(&c), [12, 13, 14, 15, 24, 25, 26, 27]);
    assert_eq!(c.nametable_index(0x2400), 0x400);
    for (mode, index) in [(0, 0x000), (1, 0x400), (3, 0x000)] {
        mmc1(&mut c, 0x8000, 0x1C | mode, 300 + mode as u64 * 100);
        assert_eq!(c.nametable_index(0x2400), index);
    }
}

#[test]
fn mmc1_reset_and_double_writes() {
    let mut c = banked(1, 8, 0);
    // Two bits, a reset, then a complete value.
    c.cpu_write(0xE000, 1, 0);
    c.cpu_write(0xE000, 1, 6);
    c.cpu_write(0xE000, 0x80, 12);
    mmc1(&mut c, 0xE000, 2, 18);
    assert_eq!(prg(&c), [4, 5, 14, 15]);
    // In the cycle after another write, a write does nothing.
    for bit in 0..5 {
        c.cpu_write(0xE000, 3 >> bit & 1, 100 + bit * 6);
        c.cpu_write(0xE000, 1, 101 + bit * 6);
    }
    assert_eq!(prg(&c), [6, 7, 14, 15]);
}

#[test]
fn mmc1_can_switch_its_ram_off() {
    let mut c = banked(1, 2, 0);
    c.cpu_write(0x6000, 0xA5, 0);
    mmc1(&mut c, 0xE000, 0x10, 10);
    c.cpu_write(0x6000, 0x11, 50);
    assert_eq!(c.cpu_read(0x6000), None);
    mmc1(&mut c, 0xE000, 0x00, 100);
    assert_eq!(c.cpu_read(0x6000), Some(0xA5));
}

#[test]
fn saves_need_a_battery_and_the_right_size() {
    let cartridge = |flags| {
        Cartridge::from_bytes(&file([1, 0, flags, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000)).unwrap()
    };
    let mut plain = cartridge(0);
    plain.cpu_write(0x6000, 1, 0);
    assert!(plain.take_save().is_none() && !plain.load_save(&[0; 0x2000]));

    let mut c = cartridge(2);
    assert!(c.take_save().is_none());
    c.cpu_write(0x6001, 7, 0);
    let save = c.take_save().unwrap().to_vec();
    assert_eq!((save.len(), save[1]), (0x2000, 7));
    assert!(c.take_save().is_none());

    let mut c = cartridge(2);
    assert!(!c.load_save(&save[1..]));
    assert!(c.load_save(&save));
    assert_eq!(c.cpu_read(0x6001), Some(7));
}

fn mmc3(c: &mut Cartridge, register: u8, bank: u8) {
    c.cpu_write(0x8000, register, 0);
    c.cpu_write(0x8001, bank, 0);
}

#[test]
fn mmc3_banks() {
    let mut c = banked(4, 8, 8);
    for (register, bank) in [21, 31, 40, 41, 42, 43, 5, 6].into_iter().enumerate() {
        mmc3(&mut c, register as u8, bank);
    }
    // 2 KiB banks ignore the lowest bit.
    assert_eq!(chr(&c), [20, 21, 30, 31, 40, 41, 42, 43]);
    assert_eq!(prg(&c), [5, 6, 14, 15]);
    c.cpu_write(0x9FFE, 0xC0, 0);
    assert_eq!(chr(&c), [40, 41, 42, 43, 20, 21, 30, 31]);
    assert_eq!(prg(&c), [14, 6, 5, 15]);
}

#[test]
fn mmc3_mirroring_and_ram() {
    let mut c = banked(4, 2, 1);
    c.cpu_write(0xA000, 0, 0);
    assert_eq!(c.nametable_index(0x2400), 0x400);
    c.cpu_write(0xA000, 1, 0);
    assert_eq!(c.nametable_index(0x2400), 0x000);

    c.cpu_write(0x6000, 0xA5, 0);
    c.cpu_write(0xA001, 0xC0, 0);
    c.cpu_write(0x6000, 0x11, 0);
    assert_eq!(c.cpu_read(0x6000), Some(0xA5));
    c.cpu_write(0xA001, 0x00, 0);
    assert_eq!(c.cpu_read(0x6000), None);
}

/// Counts once: the address line is low for long enough and then high.
fn count_line(c: &mut Cartridge) {
    c.ppu_address(0x0000);
    (0..3).for_each(|_| c.end_cpu_cycle());
    c.ppu_address(0x1000);
}

#[test]
fn mmc3_interrupts() {
    let mut c = banked(4, 2, 1);
    c.cpu_write(0xC000, 2, 0);
    c.cpu_write(0xC001, 0, 0);
    c.cpu_write(0xE001, 0, 0);
    let mut requests = Vec::new();
    for _ in 0..6 {
        count_line(&mut c);
        requests.push(c.irq());
        // Switches off and on again, which also ends the request.
        c.cpu_write(0xE000, 0, 0);
        assert!(!c.irq());
        c.cpu_write(0xE001, 0, 0);
    }
    assert_eq!(requests, [false, false, true, false, false, true]);

    // A short pause doesn't count.
    count_line(&mut c);
    for _ in 0..9 {
        c.ppu_address(0x0000);
        (0..2).for_each(|_| c.end_cpu_cycle());
        c.ppu_address(0x1000);
    }
    assert!(!c.irq());
}

/// Which counts out of four from 0 request an interrupt, for a chip of this submapper.
fn zero_requests(submapper: u8) -> [bool; 4] {
    let header = [2, 1, 0x40, 8, submapper << 4, 0, 0, 0, 0, 0, 0, 0];
    let mut c = Cartridge::from_bytes(&file(header, 0xA000)).unwrap();
    c.cpu_write(0xC001, 0, 0);
    [(); 4].map(|_| {
        c.cpu_write(0xE000, 0, 0);
        c.cpu_write(0xE001, 0, 0);
        count_line(&mut c);
        c.irq()
    })
}

#[test]
fn mmc3_versions_differ_when_counting_from_0() {
    assert_eq!(zero_requests(0), [true; 4]);
    assert_eq!(zero_requests(4), [true, false, false, false]);
}
