// Clipboard ownership is retained for Linux/X11. Initialization is lazy.
#[derive(Default)]
pub struct Clipboard {
    native: Option<arboard::Clipboard>,
}
impl Clipboard {
    fn native(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.native.is_none() {
            self.native = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        self.native
            .as_mut()
            .ok_or_else(|| "Clipboard unavailable".into())
    }
    pub fn set_text(&mut self, text: String) -> Result<(), String> {
        self.native()?.set_text(text).map_err(|e| e.to_string())
    }
    pub fn get_text(&mut self) -> Result<String, String> {
        self.native()?.get_text().map_err(|e| e.to_string())
    }
}
