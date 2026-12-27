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
        c.cpu_write(addr, 0xA5);
    }
    assert_eq!(c.cpu_read(0x4020), None);
    assert_eq!(c.cpu_read(0x6000), Some(0xA5));
    assert_eq!(c.cpu_read(0x7FFF), Some(0xA5));
    assert_eq!(c.cpu_read(0x8000), Some(0x00));
}

#[test]
fn without_prg_ram_the_bus_is_left_alone() {
    let mut c = Cartridge::from_bytes(&file([1, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0], 0x4000)).unwrap();
    c.cpu_write(0x6000, 1);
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
            data[6] &= 0x0F;
            data[7] &= 0x0F;
            data[8] = 0;
            data[9] = 0;
        }
        if let Ok(mut c) = Cartridge::from_bytes(&data) {
            loaded += 1;
            for addr in [0x4020, 0x6000, 0x7FFF, 0x8000, 0xFFFF] {
                c.cpu_write(addr, 1);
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
