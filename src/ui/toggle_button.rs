use super::widgets::{control, PaintWidget};
use crate::rendering::{
    color::CoverageColor,
    kolibri::ui::{GuiResult, Response, Ui},
};
use embedded_graphics::prelude::*;

pub struct ToggleButton<'a> {
    label: &'a str,
    active: &'a mut bool,
}
impl<'a> ToggleButton<'a> {
    pub fn new(label: &'a str, active: &'a mut bool) -> Self {
        Self { label, active }
    }
}
impl PaintWidget for ToggleButton<'_> {
    fn draw<D: DrawTarget<Color = C>, C: CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        control(ui, self.label, true, Some(self.active))
    }
}
