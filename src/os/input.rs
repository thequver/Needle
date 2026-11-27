use embedded_graphics::geometry::Point;
use std::path::PathBuf;
use winit::{
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard,
};

#[derive(Clone, Copy, Default)]
pub struct ModifiersState {
    control: bool,
    shift: bool,
    alt: bool,
}
impl ModifiersState {
    pub fn control_key(self) -> bool {
        self.control
    }
    pub fn shift_key(self) -> bool {
        self.shift
    }
    pub fn alt_key(self) -> bool {
        self.alt
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Backspace,
    ContextMenu,
    Delete,
    End,
    Enter,
    Escape,
    F1,
    F10,
    F2,
    F5,
    Home,
    PageDown,
    PageUp,
    Tab,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Key {
    Named(NamedKey),
    Character(String),
    Other,
}

// Application-facing events contain no winit types, physical coordinates or native handles.
pub enum Input {
    Close,
    Repaint,
    ModifiersChanged(ModifiersState),
    Key { key: Key, text: Option<String> },
    Commit(String),
    Preedit(String),
    CursorMoved(Point),
    CursorEntered,
    CursorLeft,
    LeftButton(bool),
    RightRelease,
    Scroll(f32),
    PixelScroll(f64),
    DroppedFile(PathBuf),
    Focused(bool),
}
pub(super) fn translate(event: WindowEvent, scale: f64) -> Option<Input> {
    Some(match event {
        WindowEvent::CloseRequested => Input::Close,
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => Input::Repaint,
        WindowEvent::ModifiersChanged(m) => {
            let m = m.state();
            Input::ModifiersChanged(ModifiersState {
                control: m.control_key(),
                shift: m.shift_key(),
                alt: m.alt_key(),
            })
        }
        WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
            Input::Key {
                key: key(event.logical_key),
                text: event.text.map(|s| s.to_string()),
            }
        }
        WindowEvent::Ime(Ime::Commit(text)) => Input::Commit(text),
        WindowEvent::Ime(Ime::Preedit(text, _)) => Input::Preedit(text),
        WindowEvent::CursorEntered { .. } => Input::CursorEntered,
        WindowEvent::CursorLeft { .. } => Input::CursorLeft,
        WindowEvent::CursorMoved { position, .. } => Input::CursorMoved(Point::new(
            (position.x / scale) as i32,
            (position.y / scale) as i32,
        )),
        WindowEvent::MouseInput {
            state,
            button: MouseButton::Left,
            ..
        } => Input::LeftButton(state == ElementState::Pressed),
        WindowEvent::MouseInput {
            state: ElementState::Released,
            button: MouseButton::Right,
            ..
        } => Input::RightRelease,
        WindowEvent::MouseWheel { delta, .. } => match delta {
            MouseScrollDelta::LineDelta(_, y) => Input::Scroll(y * 3.0),
            MouseScrollDelta::PixelDelta(p) => Input::PixelScroll(p.y / scale),
        },
        WindowEvent::DroppedFile(path) => Input::DroppedFile(path),
        WindowEvent::Focused(focused) => Input::Focused(focused),
        _ => return None,
    })
}
fn key(key: keyboard::Key) -> Key {
    use keyboard::{Key as K, NamedKey as N};
    Key::Named(match key {
        K::Character(text) => return Key::Character(text.to_string()),
        K::Named(N::ArrowDown) => NamedKey::ArrowDown,
        K::Named(N::ArrowLeft) => NamedKey::ArrowLeft,
        K::Named(N::ArrowRight) => NamedKey::ArrowRight,
        K::Named(N::ArrowUp) => NamedKey::ArrowUp,
        K::Named(N::Backspace) => NamedKey::Backspace,
        K::Named(N::ContextMenu) => NamedKey::ContextMenu,
        K::Named(N::Delete) => NamedKey::Delete,
        K::Named(N::End) => NamedKey::End,
        K::Named(N::Enter) => NamedKey::Enter,
        K::Named(N::Escape) => NamedKey::Escape,
        K::Named(N::F1) => NamedKey::F1,
        K::Named(N::F10) => NamedKey::F10,
        K::Named(N::F2) => NamedKey::F2,
        K::Named(N::F5) => NamedKey::F5,
        K::Named(N::Home) => NamedKey::Home,
        K::Named(N::PageDown) => NamedKey::PageDown,
        K::Named(N::PageUp) => NamedKey::PageUp,
        K::Named(N::Tab) => NamedKey::Tab,
        _ => return Key::Other,
    })
}
