use winit::event_loop::EventLoopProxy;

// Keep the native event-loop handle behind a typed, thread-safe sender.
pub struct EventSink<T: 'static>(pub(super) EventLoopProxy<T>);
impl<T: 'static> Clone for EventSink<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: 'static> EventSink<T> {
    pub fn send_event(&self, event: T) -> Result<(), T> {
        self.0.send_event(event).map_err(|e| e.0)
    }
}
