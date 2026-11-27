use embedded_graphics::{prelude::*, primitives::Rectangle};

// Pre-rasterized Roboto Condensed Regular at 14px, with DejaVu Sans Mono
// fallback symbols at 12px. Coverage is packed at 4 bits/pixel, pre-rasterized
// offline. No runtime font parser, rasterizer, cache or drawing allocations.
// Licenses are retained in THIRD-PARTY-NOTICES.
#[derive(Debug, Clone, Copy)]
pub struct BitmapFont {
    bits: &'static [u8],
    metrics: &'static [u8],
    pub height: u32,
}
pub const FONT: BitmapFont = BitmapFont {
    bits: include_bytes!("../../assets/font.bits"),
    metrics: include_bytes!("../../assets/font.map"),
    height: 16,
};
#[derive(Clone, Copy)]
struct Glyph {
    offset: usize,
    advance: i32,
    width: i32,
    height: i32,
    left: i32,
    top: i32,
    pitch: usize,
}
impl BitmapFont {
    // Records: codepoint:u32, bitmap offset:u32, advance/width/height:u8,
    // left/top:i8, row pitch:u8, 2 padding bytes. Integers are big-endian.
    fn glyph(self, c: char) -> Glyph {
        let code = if c.is_control() { ' ' } else { c } as u32;
        let index = if (32..127).contains(&code) {
            (code - 32) as usize
        } else {
            let mut low = 0;
            let mut high = self.metrics.len() / 16;
            let mut found = 31;
            while low < high {
                let mid = low + (high - low) / 2;
                let value =
                    u32::from_be_bytes(self.metrics[mid * 16..mid * 16 + 4].try_into().unwrap());
                match value.cmp(&code) {
                    core::cmp::Ordering::Less => low = mid + 1,
                    core::cmp::Ordering::Greater => high = mid,
                    core::cmp::Ordering::Equal => {
                        found = mid;
                        break;
                    }
                }
            }
            found
        };
        let m = &self.metrics[index * 16..index * 16 + 16];
        Glyph {
            offset: u32::from_be_bytes(m[4..8].try_into().unwrap()) as usize,
            advance: m[8] as i32,
            width: m[9] as i32,
            height: m[10] as i32,
            left: m[11] as i8 as i32,
            top: m[12] as i8 as i32,
            pitch: m[13] as usize,
        }
    }
    pub fn advance(self, c: char) -> i32 {
        self.glyph(c).advance
    }
    pub fn measure(self, text: &str) -> i32 {
        text.chars()
            .fold(0i32, |sum, c| sum.saturating_add(self.advance(c)))
    }
    pub fn caret_at(self, text: &str, x: i32) -> usize {
        let mut pen = 0i32;
        for (index, c) in text.char_indices() {
            let advance = self.advance(c);
            if x < pen.saturating_add((advance + 1) / 2) {
                return index;
            }
            pen = pen.saturating_add(advance);
        }
        text.len()
    }

    pub fn text<C: PixelColor>(
        self,
        text: &str,
        position: Point,
        width: u32,
        color: C,
    ) -> BitmapText<'_, C> {
        BitmapText {
            font: self,
            text,
            position,
            width,
            color,
        }
    }
}
pub struct BitmapText<'a, C: PixelColor> {
    font: BitmapFont,
    text: &'a str,
    position: Point,
    width: u32,
    color: C,
}
impl<C: PixelColor> Dimensions for BitmapText<'_, C> {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            self.position,
            Size::new(
                self.width.min(self.font.measure(self.text) as u32),
                self.font.height,
            ),
        )
    }
}
impl<C: super::color::CoverageColor> Drawable for BitmapText<'_, C> {
    type Color = C;
    type Output = ();
    fn draw<D: DrawTarget<Color = C>>(&self, target: &mut D) -> Result<(), D::Error> {
        let mut x = self.position.x;
        let right = self
            .position
            .x
            .saturating_add(self.width.min(i32::MAX as u32) as i32);
        let bottom = self.position.y + self.font.height as i32;
        for c in self.text.chars() {
            let glyph = self.font.glyph(c);
            if x.saturating_add(glyph.advance) > right {
                break;
            }
            let left = x + glyph.left;
            let top = self.position.y + glyph.top;
            for row in 0..glyph.height {
                for col in 0..glyph.width {
                    let p = Point::new(left + col, top + row);
                    if p.x < self.position.x
                        || p.x >= right
                        || p.y < self.position.y
                        || p.y >= bottom
                    {
                        continue;
                    }
                    let pair = self.font.bits
                        [glyph.offset + row as usize * glyph.pitch + col as usize / 2];
                    let coverage = if col % 2 == 0 { pair >> 4 } else { pair & 15 };
                    if coverage != 0 {
                        target.draw_iter(core::iter::once(Pixel(
                            p,
                            self.color.with_coverage(coverage * 17),
                        )))?;
                    }
                }
            }
            x = x.saturating_add(glyph.advance);
        }
        Ok(())
    }
}
