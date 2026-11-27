use super::{
    events::EventSink,
    input::{self, Input},
};
use crate::rendering::{canvas::Canvas, platform::Display};
use embedded_graphics::geometry::Size;
use std::{sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Icon, Theme, Window, WindowId},
};

// Runtime owns native handles; the client owns domain state and produces a logical canvas.
pub trait Client {
    type Message: 'static;
    fn started(&mut self);
    fn message(&mut self, message: Self::Message);
    fn input(&mut self, input: Input) -> bool;
    fn draw(&mut self, size: Size) -> Result<&Canvas, String>;
    fn tick(&mut self) -> Option<Instant>;
    fn take_redraw_request(&self) -> bool;
}
pub struct WindowOptions {
    pub title: &'static str,
    pub size: (u32, u32),
    pub minimum: (u32, u32),
    pub dark: bool,
}
pub fn run<C: Client>(
    options: WindowOptions,
    create: impl FnOnce(EventSink<C::Message>) -> C,
) -> Result<(), String> {
    let event_loop = EventLoop::<C::Message>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let client = create(EventSink(event_loop.create_proxy()));
    let mut runtime = Runtime {
        client,
        options,
        window: None,
        display: None,
    };
    event_loop.run_app(&mut runtime).map_err(|e| e.to_string())
}
struct Runtime<C> {
    client: C,
    options: WindowOptions,
    window: Option<Arc<Window>>,
    display: Option<Display>,
}
impl<C: Client> Runtime<C> {
    fn flush_redraw(&self) {
        if self.client.take_redraw_request() {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }
    fn draw(&mut self) -> Result<(), String> {
        let (Some(window), Some(display)) = (&self.window, &mut self.display) else {
            return Ok(());
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        if size.width as u64 * size.height as u64 > 40_000_000 {
            return Err("Window framebuffer exceeds safety limit".into());
        }
        let dpi = window.scale_factor().max(1.0);
        let logical = Size::new(
            (size.width as f64 / dpi).round().max(1.0) as u32,
            (size.height as f64 / dpi).round().max(1.0) as u32,
        );
        let canvas = self.client.draw(logical)?;
        display.present(canvas, size.width, size.height)
    }
}
impl<C: Client> ApplicationHandler<C::Message> for Runtime<C> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let options = &self.options;
        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_title(options.title)
                .with_window_icon(
                    Icon::from_rgba(include_bytes!("../../assets/needle.rgba").to_vec(), 64, 64)
                        .ok(),
                )
                .with_theme(Some(if options.dark {
                    Theme::Dark
                } else {
                    Theme::Light
                }))
                .with_inner_size(LogicalSize::new(options.size.0, options.size.1))
                .with_min_inner_size(LogicalSize::new(options.minimum.0, options.minimum.1)),
        ) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                super::console::report_error(&format!("Window: {e}"));
                event_loop.exit();
                return;
            }
        };
        window.set_ime_allowed(true);
        let display = match Display::new(window.clone()) {
            Ok(display) => display,
            Err(e) => {
                super::console::report_error(&format!("Software display: {e}"));
                event_loop.exit();
                return;
            }
        };
        self.window = Some(window);
        self.display = Some(display);
        self.client.started();
        self.flush_redraw();
    }
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: C::Message) {
        self.client.message(event);
        self.flush_redraw();
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = &self.window else {
            return;
        };
        if window.id() != id {
            return;
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            if let Err(e) = self.draw() {
                super::console::report_error(&format!("Rendering: {e}"));
                event_loop.exit();
                return;
            }
        } else if let Some(input) = input::translate(event, window.scale_factor().max(1.0)) {
            if self.client.input(input) {
                event_loop.exit();
                return;
            }
        }
        self.flush_redraw();
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next = self.client.tick();
        self.flush_redraw();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
