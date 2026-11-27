use super::layout::{column_cuts, HEADER, ROW};
use crate::ui::widgets::PaintWidget;
use crate::{
    app::search::{Column, Results, Sort},
    rendering::kolibri::ui::{GuiResult, Interaction, Response, Ui},
    ui::widgets::{bounds, fill, text, Tone},
};
use embedded_graphics::{prelude::*, primitives::Rectangle};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    Sort(Column),
    ResizeStart(usize),
    Select(usize),
    Scroll,
}
pub struct ResultsTable<'a> {
    pub results: Option<&'a Results>,
    pub selected: &'a mut usize,
    pub selection: &'a crate::ui::selection::RowSet,
    pub scroll: &'a mut usize,
    pub sort: Sort,
    pub columns: &'a [u16; 3],
    pub column_types: &'a [Column; 4],
    pub action: &'a mut Option<TableAction>,
    pub empty_text: &'a str,
    pub size: Size,
}
impl PaintWidget for ResultsTable<'_> {
    fn draw<D: DrawTarget<Color = C>, C: crate::rendering::color::CoverageColor>(
        &mut self,
        ui: &mut Ui<D, C>,
    ) -> GuiResult<Response> {
        let r = ui.allocate_exact_size(self.size)?;
        let a = r.area;
        let origin = a.top_left;
        let w = a.size.width as i32;
        let h = a.size.height as i32;
        let cuts = column_cuts(w, self.columns);
        let count = self.results.map_or(0, |r| r.rows.len());
        let visible = (a.size.height.saturating_sub(HEADER) / ROW).max(1) as usize;
        *self.scroll = (*self.scroll).min(count.saturating_sub(visible));
        let pointer = match r.interaction {
            Interaction::Click(p)
            | Interaction::Release(p)
            | Interaction::Drag(p)
            | Interaction::Hover(p) => Some(p - origin),
            Interaction::None => None,
        };
        if let Some(p) = pointer {
            let divider = (1..4).find(|i| (p.x - cuts[*i]).abs() <= 5);
            if let Some(divider) = divider
                .filter(|_| p.y < HEADER as i32 && matches!(r.interaction, Interaction::Click(_)))
            {
                *self.action = Some(TableAction::ResizeStart(divider - 1));
            } else if matches!(r.interaction, Interaction::Release(_))
                && p.y < HEADER as i32
                && divider.is_none()
            {
                let slot = (1..4).find(|i| p.x < cuts[*i]).map_or(3, |i| i - 1);
                let col = self.column_types[slot];
                *self.action = Some(TableAction::Sort(col));
            } else if p.y >= HEADER as i32
                && p.x >= w - 12
                && matches!(
                    r.interaction,
                    Interaction::Click(_) | Interaction::Release(_) | Interaction::Drag(_)
                )
            {
                let fraction = (p.y - HEADER as i32) as f64 / (h - HEADER as i32).max(1) as f64;
                *self.scroll =
                    (count.saturating_sub(visible) as f64 * fraction.clamp(0.0, 1.0)) as usize;
                *self.action = Some(TableAction::Scroll);
            } else if p.y >= HEADER as i32
                && p.x < w - 12
                && matches!(r.interaction, Interaction::Release(_))
            {
                let row = *self.scroll + ((p.y - HEADER as i32) / ROW as i32) as usize;
                if row < count && row < *self.scroll + visible {
                    *self.selected = row;
                    *self.action = Some(TableAction::Select(row));
                }
            }
        }
        fill(ui, a, Tone::Background)?;
        fill(
            ui,
            Rectangle::new(origin, Size::new(a.size.width, HEADER)),
            Tone::Panel,
        )?;
        for (i, column) in self.column_types.iter().enumerate() {
            let label = column.label();
            let label = if self.sort.column == *column {
                format!("{label} {}", if self.sort.descending { "↓" } else { "↑" })
            } else {
                label.to_string()
            };
            text(
                ui,
                &label,
                origin + Point::new(cuts[i] + 8, 3),
                (cuts[i + 1] - cuts[i] - 16).max(0) as u32,
                if self.sort.column == *column {
                    Tone::Accent
                } else {
                    Tone::Muted
                },
            )?;
            fill(
                ui,
                bounds(origin.x + cuts[i + 1], origin.y, 1, HEADER as i32),
                Tone::Border,
            )?;
        }
        if let Some(result) = self.results {
            for (line, index) in result
                .rows
                .iter()
                .skip(*self.scroll)
                .take(visible)
                .enumerate()
            {
                let y = HEADER as i32 + line as i32 * ROW as i32;
                let e = &result.index.entries[index];
                let hover =
                    pointer.is_some_and(|p| p.x < w - 12 && p.y >= y && p.y < y + ROW as i32);
                let tone = if self.selection.contains(&(*self.scroll + line)) {
                    Tone::Selected
                } else if hover {
                    Tone::Hover
                } else {
                    Tone::Background
                };
                fill(ui, bounds(origin.x, origin.y + y, w - 12, ROW as i32), tone)?;
                if self.selection.contains(&(*self.scroll + line)) {
                    fill(
                        ui,
                        bounds(origin.x, origin.y + y + 3, 2, ROW as i32 - 6),
                        Tone::Accent,
                    )?;
                }
                for (slot, column) in self.column_types.iter().enumerate() {
                    let is_name = *column == Column::Name;
                    if is_name {
                        // Shape, not color, distinguishes folders from files.
                        let x = origin.x + cuts[slot] + 8;
                        let iy = origin.y + y + 5;
                        let ink = Tone::Muted;
                        let height = if e.is_dir { 8 } else { 11 };
                        let top = if e.is_dir { iy + 2 } else { iy };
                        fill(ui, bounds(x, top, 10, 1), ink)?;
                        fill(ui, bounds(x, top + height - 1, 10, 1), ink)?;
                        fill(ui, bounds(x, top, 1, height), ink)?;
                        fill(ui, bounds(x + 9, top, 1, height), ink)?;
                        if e.is_dir {
                            fill(ui, bounds(x, iy, 5, 2), ink)?;
                        } else {
                            fill(ui, bounds(x + 3, iy + 4, 4, 1), ink)?;
                            fill(ui, bounds(x + 3, iy + 7, 4, 1), ink)?;
                        }
                    }
                    let padding = if is_name { 24 } else { 8 };
                    text(
                        ui,
                        &column.text(e),
                        origin + Point::new(cuts[slot] + padding, y + 2),
                        (cuts[slot + 1] - cuts[slot] - padding - 6).max(0) as u32,
                        if matches!(column, Column::Name | Column::Size) {
                            Tone::Text
                        } else {
                            Tone::Muted
                        },
                    )?;
                }
            }
        }
        if count == 0 {
            text(
                ui,
                self.empty_text,
                origin + Point::new(24, 56),
                a.size.width.saturating_sub(48),
                Tone::Muted,
            )?;
        }
        fill(
            ui,
            bounds(
                origin.x + w - 12,
                origin.y + HEADER as i32,
                12,
                h - HEADER as i32,
            ),
            Tone::Panel,
        )?;
        if count > visible {
            let track = (h - HEADER as i32).max(1);
            let thumb = ((track as f64 * visible as f64 / count as f64) as i32)
                .max(22)
                .min(track);
            let top = ((track - thumb) as f64 * (*self.scroll) as f64
                / count.saturating_sub(visible).max(1) as f64) as i32;
            fill(
                ui,
                bounds(origin.x + w - 8, origin.y + HEADER as i32 + top, 4, thumb),
                Tone::Border,
            )?;
        }
        Ok(Response::new(r).set_clicked(self.action.is_some()))
    }
}
