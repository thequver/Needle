use super::{
    editor::Editor,
    widgets::{bounds, fill, text, Tone},
};
use crate::rendering::kolibri::ui::{GuiResult, Interaction, Response, Ui};
use crate::ui::widgets::PaintWidget;
use embedded_graphics::{
    prelude::*,
    primitives::{PrimitiveStyleBuilder, RoundedRectangle},
};

fn text_width(text: &str, font: crate::rendering::font::BitmapFont) -> i32 {
    font.measure(text)
}
pub struct TextField<'a> {
    pub editor: &'a mut Editor,
    pub focused: bool,
    pub placeholder: &'a str,
    pub extend_selection: bool,
}
impl PaintWidget for TextField<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let font = crate::rendering::font::FONT;
        let r = ui.allocate_exact_size(Size::new(ui.space_available().width, 24))?;
        let a = r.area;
        let x = a.top_left.x;
        let y = a.top_left.y;
        let w = a.size.width as i32;
        let mut skip = 0;
        let mut offset = 0;
        let before = text_width(&self.editor.text[..self.editor.cursor], font);
        let desired = (before - w + 30).max(0);
        for (i, c) in self.editor.text.char_indices() {
            if offset >= desired {
                skip = i;
                break;
            }
            offset += font.advance(c);
            skip = i + c.len_utf8();
        }
        let interacted = matches!(
            r.interaction,
            Interaction::Click(_) | Interaction::Release(_) | Interaction::Drag(_)
        );
        if let Interaction::Click(p) | Interaction::Release(p) | Interaction::Drag(p) =
            r.interaction
        {
            if !matches!(r.interaction, Interaction::Drag(_)) || self.focused {
                let cursor = font.caret_at(&self.editor.text, p.x - x - 8 + offset);
                self.editor.cursor = cursor;
                match r.interaction {
                    Interaction::Click(_) => {
                        if !self.extend_selection {
                            self.editor.anchor = cursor;
                        }
                        self.editor.pointer_anchor = Some(self.editor.anchor);
                    }
                    Interaction::Drag(_) => {}
                    Interaction::Release(_) => {
                        if let Some(anchor) = self.editor.pointer_anchor.take() {
                            self.editor.anchor = anchor;
                        } else if !self.extend_selection {
                            self.editor.anchor = cursor;
                        }
                    }
                    _ => {}
                }
            }
        }
        let focused = self.focused || interacted;
        let border = if focused {
            ui.style().highlight_border_color
        } else {
            ui.style().border_color
        };
        let style = PrimitiveStyleBuilder::new()
            .fill_color(ui.style().background_color)
            .stroke_color(border)
            .stroke_width(1)
            .build();
        ui.draw(&RoundedRectangle::with_equal_corners(a, Size::new(4, 4)).into_styled(style))?;
        if focused {
            let range = self.editor.range();
            let l = text_width(&self.editor.text[..range.start], font) - offset;
            let rr = text_width(&self.editor.text[..range.end], font) - offset;
            let l = l.clamp(0, (w - 16).max(0));
            let rr = rr.clamp(0, (w - 16).max(0));
            if rr > l {
                fill(ui, bounds(x + 8 + l, y + 3, rr - l, 18), Tone::Selected)?;
            }
        }
        let s = if self.editor.text.is_empty() {
            self.placeholder
        } else {
            &self.editor.text[skip..]
        };
        text(
            ui,
            s,
            Point::new(x + 8, y + (24 - font.height as i32) / 2),
            a.size.width.saturating_sub(16),
            if self.editor.text.is_empty() {
                Tone::Muted
            } else {
                Tone::Text
            },
        )?;
        if focused {
            let cx = (text_width(&self.editor.text[..self.editor.cursor], font) - offset)
                .clamp(0, (w - 16).max(0));
            fill(ui, bounds(x + 8 + cx, y + 4, 1, 16), Tone::Accent)?;
        }
        Ok(Response::new(r).set_clicked(interacted))
    }
}
