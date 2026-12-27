//! Colours. The PPU makes an analogue TV signal and has no RGB values of its own, so this decodes
//! that signal as a TV would. The voltages were measured on real chips and are published on the
//! NESdev wiki, "NTSC video".

/// Voltages of the signal's low and high half, for the four brightness levels.
const LOW: [f32; 4] = [0.228, 0.312, 0.552, 0.880];
const HIGH: [f32; 4] = [0.616, 0.840, 1.100, 1.100];
const BLACK: f32 = 0.312;
const WHITE: f32 = 1.100;
/// Emphasis bits lower the voltage by this factor, during a third of the colour cycle each.
const EMPHASIS: f32 = 0.746;

/// Red, green and blue for each value in [`crate::ppu::Ppu::picture`].
pub fn rgb_palette() -> [[u8; 3]; 512] {
    std::array::from_fn(rgb)
}

fn rgb(value: usize) -> [u8; 3] {
    let (hue, level, emphasis) = (value & 0x0F, value >> 4 & 0x03, value >> 6);
    if hue > 13 {
        return [0; 3];
    }
    // One colour cycle has 12 half dots, and a colour is high during six of them.
    let in_phase = |colour: usize, phase: usize| (colour + phase) % 12 < 6;
    let (mut y, mut i, mut q) = (0.0, 0.0, 0.0);
    for phase in 0..12 {
        let high = match hue {
            0 => true,
            13 => false,
            _ => in_phase(hue, phase),
        };
        let mut voltage = if high { HIGH[level] } else { LOW[level] };
        if (0..3).any(|bit| emphasis >> bit & 1 != 0 && in_phase(bit * 4, phase)) {
            voltage *= EMPHASIS;
        }
        let signal = (voltage - BLACK) / (WHITE - BLACK) / 12.0;
        let angle = std::f32::consts::PI * (phase as f32 + 3.5) / 6.0;
        y += signal;
        i += signal * angle.cos() * 2.0;
        q += signal * angle.sin() * 2.0;
    }
    [
        y + 0.956 * i + 0.619 * q,
        y - 0.272 * i - 0.647 * q,
        y - 1.106 * i + 1.703 * q,
    ]
    .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_look_as_named() {
        let palette = rgb_palette();
        assert_eq!(palette[0x0F], [0, 0, 0]);
        assert_eq!(palette[0x1D], [0, 0, 0]);
        assert_eq!(palette[0x20], [255, 255, 255]);
        let [r, g, b] = palette[0x00];
        assert!(r == g && g == b && (80..130).contains(&r));
        // Blue, red and green, by their strongest part.
        for (value, strongest) in [(0x12, 2), (0x16, 0), (0x1A, 1)] {
            let colour = palette[value];
            let max = (0..3).max_by_key(|&c| colour[c]).unwrap();
            assert_eq!(max, strongest, "{value:02X}: {colour:?}");
        }
    }

    #[test]
    fn emphasis_favours_its_own_colour() {
        let palette = rgb_palette();
        for strongest in 0..3 {
            let colour = palette[0x10 | 0x40 << strongest];
            for other in (0..3).filter(|&c| c != strongest) {
                assert!(colour[strongest] > colour[other], "{strongest}: {colour:?}");
            }
        }
    }
}
