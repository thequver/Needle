use super::canvas::Canvas;
use std::{num::NonZeroU32, sync::Arc};
use winit::window::Window;

// The only native-window-aware rendering module. Kolibri and Canvas stay OS-independent.
pub struct Display {
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
}
impl Display {
    pub fn new(window: Arc<Window>) -> Result<Self, String> {
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&context, window).map_err(|e| e.to_string())?;
        Ok(Self { surface })
    }
    pub fn present(&mut self, canvas: &Canvas, width: u32, height: u32) -> Result<(), String> {
        let (Some(width), Some(height)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return Ok(());
        };
        self.surface
            .resize(width, height)
            .map_err(|e| e.to_string())?;
        let mut buffer = self.surface.buffer_mut().map_err(|e| e.to_string())?;
        canvas.present_into(&mut buffer, width.get(), height.get());
        buffer.present().map_err(|e| e.to_string())
    }
}
