use super::color::Color;
use embedded_graphics::{prelude::*, primitives::Rectangle};
use std::convert::Infallible;

pub struct Canvas {
    pub pixels: Vec<u32>,
    pub width: u32,
    pub height: u32,
}
impl Canvas {
    pub fn new() -> Self {
        Self {
            pixels: Vec::new(),
            width: 0,
            height: 0,
        }
    }
    pub fn present_into(&self, target: &mut [u32], width: u32, height: u32) {
        if self.width == width && self.height == height {
            target.copy_from_slice(&self.pixels);
            return;
        }
        // Integer-only nearest-neighbour copy: crisp bitmap pixels, no filter or scratch buffer.
        for y in 0..height {
            let sy = y as u64 * self.height as u64 / height as u64;
            let source = &self.pixels[sy as usize * self.width as usize..];
            let row = &mut target[y as usize * width as usize..(y + 1) as usize * width as usize];
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = source[x * self.width as usize / width as usize];
            }
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.pixels.resize(width as usize * height as usize, 0);
    }
}
impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}
impl DrawTarget for Canvas {
    type Color = Color;
    type Error = Infallible;
    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Color>>,
    {
        for Pixel(p, c) in pixels {
            if p.x >= 0 && p.y >= 0 && p.x < self.width as i32 && p.y < self.height as i32 {
                let pixel = &mut self.pixels[p.y as usize * self.width as usize + p.x as usize];
                *pixel = c.over(*pixel);
            }
        }
        Ok(())
    }
    fn fill_solid(&mut self, area: &Rectangle, c: Color) -> Result<(), Self::Error> {
        let clipped = area.intersection(&self.bounding_box());
        if c.coverage() != 255 {
            return self.draw_iter(clipped.points().map(|p| Pixel(p, c)));
        }
        let color = c.rgb_bits();
        for y in clipped.rows() {
            let from = y as usize * self.width as usize + clipped.top_left.x as usize;
            self.pixels[from..from + clipped.size.width as usize].fill(color);
        }
        Ok(())
    }
    fn clear(&mut self, c: Color) -> Result<(), Self::Error> {
        self.fill_solid(&self.bounding_box(), c)?;
        Ok(())
    }
}
impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}
