use super::widgets::{control, PaintWidget};
use crate::rendering::{
    color::CoverageColor,
    kolibri::ui::{GuiResult, Response, Ui},
};
use embedded_graphics::prelude::*;

pub struct Button<'a> {
    label: &'a str,
    quiet: bool,
}
impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            quiet: false,
        }
    }
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
}
impl PaintWidget for Button<'_> {
    fn draw<D: DrawTarget<Color = C>, C: CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        control(ui, self.label, self.quiet, None)
    }
}
