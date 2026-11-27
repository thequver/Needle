use crate::rendering::kolibri::{
    style::Style,
    ui::{GuiResult, Interaction, Response, Ui},
};
use embedded_graphics::{
    prelude::*,
    primitives::{PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, RoundedRectangle},
};

#[derive(Clone, Copy)]
pub enum Tone {
    Text,
    Muted,
    Accent,
    Border,
    Background,
    Panel,
    Hover,
    Selected,
    Warning,
}
pub(crate) fn color<C: crate::rendering::color::CoverageColor>(style: &Style<C>, tone: Tone) -> C {
    match tone {
        Tone::Text => style.text_color,
        Tone::Muted => style.icon_color,
        Tone::Accent => style.highlight_border_color,
        Tone::Border => style.border_color,
        Tone::Background => style.background_color,
        Tone::Panel => style.item_background_color,
        Tone::Hover => style.highlight_item_background_color,
        Tone::Selected => style.primary_color,
        Tone::Warning => style.secondary_color,
    }
}
pub fn at<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
    ui: &mut Ui<D, C>,
    bounds: Rectangle,
    mut widget: impl PaintWidget,
) -> GuiResult<Response> {
    let mut result = None;
    ui.unchecked_sub_ui(bounds, |sub| {
        result = Some(widget.draw(sub)?);
        Ok(())
    })?;
    Ok(result.expect("sub-UI closure is synchronous"))
}
pub fn bounds(x: i32, y: i32, w: i32, h: i32) -> Rectangle {
    Rectangle::new(
        Point::new(x, y),
        Size::new(w.max(1) as u32, h.max(1) as u32),
    )
}
pub(crate) fn fill<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
    ui: &mut Ui<D, C>,
    area: Rectangle,
    tone: Tone,
) -> GuiResult<()> {
    ui.draw(&area.into_styled(PrimitiveStyle::with_fill(color(ui.style(), tone))))
}
pub(crate) fn text<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
    ui: &mut Ui<D, C>,
    s: &str,
    position: Point,
    width: u32,
    tone: Tone,
) -> GuiResult<()> {
    let font = crate::rendering::font::FONT;
    ui.draw(&font.text(s, position, width, color(ui.style(), tone)))?;
    Ok(())
}

pub struct Panel {
    pub size: Size,
    pub tone: Tone,
}
impl PaintWidget for Panel {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        fill(ui, r.area, self.tone)?;
        Ok(Response::new(r))
    }
}
pub struct UnicodeLabel<'a> {
    pub text: &'a str,
    pub height: u32,
    pub tone: Tone,
}
impl PaintWidget for UnicodeLabel<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(Size::new(ui.space_available().width, self.height))?;
        text(
            ui,
            self.text,
            r.area.top_left
                + Point::new(
                    0,
                    self.height
                        .saturating_sub(crate::rendering::font::FONT.height)
                        as i32
                        / 2,
                ),
            r.area.size.width,
            self.tone,
        )?;
        Ok(Response::new(r))
    }
}
pub struct HelpPanel<'a> {
    pub lines: &'a [&'a str],
    pub offset: usize,
    pub size: Size,
}
impl PaintWidget for HelpPanel<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        let a = r.area;
        let style = PrimitiveStyleBuilder::new()
            .fill_color(ui.style().item_background_color)
            .stroke_color(ui.style().border_color)
            .stroke_width(1)
            .build();
        ui.draw(&RoundedRectangle::with_equal_corners(a, Size::new(6, 6)).into_styled(style))?;
        let visible = self.size.height.saturating_sub(64) as usize / 20;
        let offset = self
            .offset
            .min(self.lines.len().saturating_sub(visible + 1));
        text(
            ui,
            self.lines.first().copied().unwrap_or("Help"),
            a.top_left + Point::new(16, 12),
            a.size.width.saturating_sub(32),
            Tone::Accent,
        )?;
        for (i, line) in self.lines.iter().skip(1 + offset).take(visible).enumerate() {
            text(
                ui,
                line,
                a.top_left + Point::new(16, 36 + i as i32 * 20),
                a.size.width.saturating_sub(32),
                Tone::Text,
            )?;
        }
        text(
            ui,
            "Wheel / PgUp / PgDn scroll | F1 / Escape closes help",
            a.top_left + Point::new(16, a.size.height.saturating_sub(24) as i32),
            a.size.width.saturating_sub(32),
            Tone::Muted,
        )?;
        Ok(Response::new(r))
    }
}

pub struct ChoiceRow<'a> {
    pub label: &'a str,
    pub selected: bool,
    pub size: Size,
}
impl PaintWidget for ChoiceRow<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        let hover = !matches!(r.interaction, Interaction::None);
        fill(
            ui,
            r.area,
            if self.selected {
                Tone::Selected
            } else if hover {
                Tone::Hover
            } else {
                Tone::Background
            },
        )?;
        if self.selected {
            fill(
                ui,
                Rectangle::new(
                    r.area.top_left + Point::new(0, 4),
                    Size::new(2, self.size.height.saturating_sub(8)),
                ),
                Tone::Accent,
            )?;
        }
        text(
            ui,
            self.label,
            r.area.top_left + Point::new(10, 3),
            self.size.width.saturating_sub(20),
            Tone::Text,
        )?;
        let clicked = matches!(r.interaction, Interaction::Release(_));
        Ok(Response::new(r).set_clicked(clicked))
    }
}

/// Opaque, outlined surface for menus and dialogs (not toolbar separators).
pub struct Surface {
    pub size: Size,
}
impl PaintWidget for Surface {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        let style = PrimitiveStyleBuilder::new()
            .fill_color(ui.style().item_background_color)
            .stroke_color(ui.style().border_color)
            .stroke_width(1)
            .build();
        ui.draw(&RoundedRectangle::with_equal_corners(r.area, Size::new(6, 6)).into_styled(style))?;
        Ok(Response::new(r))
    }
}
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub shortcut: &'a str,
    pub size: Size,
}
impl PaintWidget for MenuItem<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        let font = crate::rendering::font::FONT;
        if !matches!(r.interaction, Interaction::None) {
            ui.draw(
                &RoundedRectangle::with_equal_corners(r.area, Size::new(4, 4)).into_styled(
                    PrimitiveStyle::with_fill(ui.style().highlight_item_background_color),
                ),
            )?;
        }
        let shortcut_width =
            (font.measure(self.shortcut).max(0) as u32).min(self.size.width.saturating_sub(20));
        let pos = r.area.top_left + Point::new(10, 3);
        text(
            ui,
            self.label,
            pos,
            self.size.width.saturating_sub(shortcut_width + 32),
            Tone::Text,
        )?;
        text(
            ui,
            self.shortcut,
            r.area.top_left
                + Point::new(
                    self.size.width.saturating_sub(shortcut_width + 10) as i32,
                    3,
                ),
            shortcut_width,
            Tone::Muted,
        )?;
        let clicked = matches!(r.interaction, Interaction::Release(_));
        Ok(Response::new(r).set_clicked(clicked))
    }
}

/// Desktop controls use coverage-aware bitmap text with upstream Kolibri layout.
pub trait PaintWidget {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response>;
}

/// Desktop toolbar appearance over Kolibri's native allocation and hit testing.
pub(crate) fn control<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
    ui: &mut Ui<D, C>,
    label: &str,
    quiet: bool,
    mut toggle: Option<&mut bool>,
) -> GuiResult<Response> {
    let style = *ui.style();
    let font = crate::rendering::font::FONT;
    let height = style
        .default_widget_height
        .max(font.height + 2 * style.spacing.button_padding.height);
    let hit = ui.allocate_exact_size(Size::new(ui.space_available().width, height))?;
    let released = matches!(hit.interaction, Interaction::Release(_));
    let pressed = matches!(
        hit.interaction,
        Interaction::Click(_) | Interaction::Drag(_)
    );
    let hovered = hit.interaction != Interaction::None;
    let is_toggle = toggle.is_some();
    if let Some(value) = toggle.as_deref_mut() {
        if released {
            *value = !*value;
        }
    }
    let selected = toggle.as_deref().copied().unwrap_or(false);
    if selected || hovered || !quiet {
        let background = if selected || pressed {
            style.primary_color
        } else if hovered {
            style.highlight_item_background_color
        } else {
            style.item_background_color
        };
        ui.draw(
            &RoundedRectangle::with_equal_corners(hit.area, Size::new(4, 4)).into_styled(
                PrimitiveStyleBuilder::new()
                    .fill_color(background)
                    .stroke_color(style.border_color)
                    .stroke_width(if quiet { 0 } else { style.border_width })
                    .build(),
            ),
        )?;
    }
    let ink = if is_toggle && !selected && !hovered {
        style.icon_color
    } else {
        style.text_color
    };
    let marker = if is_toggle && selected { 8 } else { 0 };
    let width = hit.area.size.width.saturating_sub(12 + marker);
    let label_width = (font.measure(label).max(0) as u32).min(width);
    let left =
        hit.area.top_left.x + (hit.area.size.width as i32 - label_width as i32 - marker as i32) / 2;
    if marker != 0 {
        ui.draw(
            &Rectangle::new(
                Point::new(left, hit.area.top_left.y + height as i32 / 2 - 1),
                Size::new(3, 3),
            )
            .into_styled(PrimitiveStyle::with_fill(ink)),
        )?;
    }
    ui.draw(&font.text(
        label,
        Point::new(
            left + marker as i32,
            hit.area.top_left.y + ((height - font.height) / 2) as i32,
        ),
        width,
        ink,
    ))?;
    Ok(Response::new(hit)
        .set_clicked(released)
        .set_changed(is_toggle && released))
}
