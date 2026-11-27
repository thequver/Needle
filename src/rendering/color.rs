use embedded_graphics::{pixelcolor::raw::RawU32, prelude::*};

/// Coverage travels through the ordinary embedded-graphics DrawTarget API.
/// Canvas resolves it against the actual destination, including selected text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(u32);
impl PixelColor for Color {
    type Raw = RawU32;
}
impl Color {
    pub const fn rgb(rgb: u32) -> Self {
        Self(0xff00_0000 | (rgb & 0x00ff_ffff))
    }
    pub fn coverage(self) -> u8 {
        (self.0 >> 24) as u8
    }
    pub fn rgb_bits(self) -> u32 {
        self.0 & 0x00ff_ffff
    }
    pub fn over(self, background: u32) -> u32 {
        let a = u32::from(self.coverage());
        if a == 255 {
            return self.rgb_bits();
        }
        if a == 0 {
            return background;
        }
        let channel = |shift: u32| {
            let back = (background >> shift) & 255;
            let front = (self.0 >> shift) & 255;
            (back * (255 - a) + front * a + 127) / 255
        };
        (channel(16) << 16) | (channel(8) << 8) | channel(0)
    }
}
pub trait CoverageColor: PixelColor {
    fn with_coverage(self, coverage: u8) -> Self;
}
impl CoverageColor for Color {
    fn with_coverage(self, coverage: u8) -> Self {
        Self((u32::from(coverage) << 24) | self.rgb_bits())
    }
}
