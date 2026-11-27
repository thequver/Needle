use crate::{
    app::{
        catalog::{self, Filter, Library, SavedSearch, Tab, BUILTIN_FILTERS},
        desktop::{Command, Dialog, MENU},
        layout::{FOOTER, TABLE_TOP},
        query::{Kind, Options},
        results_table::{ResultsTable, TableAction},
        search::{Column, Results, Sort},
        theme,
    },
    rendering::{
        canvas::Canvas,
        kolibri::ui::{GuiResult, Interaction, Ui},
    },
    ui::{
        button::Button,
        editor::Editor,
        textbox::TextField,
        toggle_button::ToggleButton,
        widgets::{at, bounds, ChoiceRow, HelpPanel, MenuItem, Panel, Surface, Tone, UnicodeLabel},
    },
};
use crate::{rendering::color::Color, ui::widgets::PaintWidget};
use embedded_graphics::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Search,
    Root,
    List,
}
#[derive(Default)]
pub struct Actions {
    pub rescan: bool,
    pub all_drives: bool,
    pub watch_changed: bool,
    pub pick_column: Option<Column>,
    pub close_columns: bool,
    pub library: Option<catalog::Action>,
    pub open: bool,
    pub parent: bool,
    pub options_changed: bool,
    pub table: Option<TableAction>,
    pub focus: Option<Focus>,
    pub command: Option<Command>,
    pub confirm: bool,
    pub cancel: bool,
    pub dismiss_menu: bool,
}
pub struct View<'a> {
    pub query: &'a mut Editor,
    pub root: &'a mut Editor,
    pub options: &'a mut Options,
    pub focus: Focus,
    pub extend_selection: bool,
    pub results: Option<&'a Results>,
    pub selected: &'a mut usize,
    pub selection: &'a crate::ui::selection::RowSet,
    pub menu: Option<Point>,
    pub dialog: Option<&'a mut Dialog>,
    pub scroll: &'a mut usize,
    pub sort: Sort,
    pub message: &'a str,
    pub summary: &'a str,
    pub empty_text: &'a str,
    pub warning: bool,
    pub help: bool,
    pub details: Option<&'a [&'a str]>,
    pub all_drives: bool,
    pub help_offset: usize,
    pub watch: &'a mut bool,
    pub columns: &'a [u16; 3],
    pub column_types: &'a [Column; 4],
    pub column_picker: Option<usize>,
    pub library: Option<Library>,
    pub history: &'a [SavedSearch],
    pub bookmarks: &'a [SavedSearch],
    pub filters: &'a [Filter],
    pub active_filter: Option<&'a Filter>,
}
fn button(
    ui: &mut Ui<Canvas, Color>,
    label: &str,
    area: embedded_graphics::primitives::Rectangle,
    selected: bool,
) -> GuiResult<bool> {
    let mut clicked = false;
    ui.unchecked_sub_ui(area, |sub| {
        if selected {
            let s = sub.style_mut();
            s.item_background_color = s.primary_color;
            s.border_color = s.highlight_border_color;
            s.highlight_item_background_color = s.primary_color;
        }
        clicked = (if selected {
            Button::new(label)
        } else {
            Button::new(label).quiet()
        })
        .draw(sub)?
        .clicked();
        Ok(())
    })?;
    Ok(clicked)
}
fn toggle(
    ui: &mut Ui<Canvas, Color>,
    label: &str,
    area: embedded_graphics::primitives::Rectangle,
    value: &mut bool,
) -> GuiResult<bool> {
    Ok(at(ui, area, ToggleButton::new(label, value))?.changed())
}
pub fn draw(
    canvas: &mut Canvas,
    mut model: View<'_>,
    interaction: Interaction,
) -> GuiResult<Actions> {
    let w = canvas.width as i32;
    let h = canvas.height as i32;
    let mut ui = Ui::new_fullscreen(canvas, theme::dark());
    ui.interact(
        if model.help
            || model.menu.is_some()
            || model.dialog.is_some()
            || model.library.is_some()
            || model.column_picker.is_some()
        {
            Interaction::None
        } else {
            interaction
        },
    );
    ui.clear_background()?;
    let mut actions = Actions::default();
    let label = |ui: &mut Ui<Canvas, Color>,
                 text: &str,
                 x: i32,
                 y: i32,
                 width: i32,
                 tone: Tone|
     -> GuiResult<()> {
        at(
            ui,
            bounds(x, y, width, 18),
            UnicodeLabel {
                text,
                height: 18,
                tone,
            },
        )?;
        Ok(())
    };
    actions.all_drives = button(&mut ui, "PC", bounds(8, 4, 40, 24), model.all_drives)?;
    if at(
        &mut ui,
        bounds(56, 4, w - 228, 24),
        TextField {
            editor: model.root,
            focused: model.focus == Focus::Root,
            placeholder: "Folder or TOML array of folders",
            extend_selection: model.extend_selection,
        },
    )?
    .clicked()
    {
        actions.focus = Some(Focus::Root);
    }
    actions.rescan = button(&mut ui, "Rescan", bounds(w - 164, 4, 78, 24), false)?;
    actions.watch_changed = toggle(&mut ui, "Watch", bounds(w - 82, 4, 74, 24), model.watch)?;
    label(&mut ui, "Search", 8, 36, 56, Tone::Muted)?;
    if at(
        &mut ui,
        bounds(68, 32, w - 76, 24),
        TextField {
            editor: model.query,
            focused: model.focus == Focus::Search,
            placeholder: "Search names or advanced query",
            extend_selection: model.extend_selection,
        },
    )?
    .clicked()
    {
        actions.focus = Some(Focus::Search);
    }
    for (title, kind, x, width) in [
        ("All", Kind::All, 8, 40),
        ("Files", Kind::Files, 52, 58),
        ("Folders", Kind::Folders, 114, 78),
    ] {
        if button(
            &mut ui,
            title,
            bounds(x, 60, width, 24),
            model.options.kind == kind,
        )? {
            model.options.kind = kind;
            actions.options_changed = true;
        }
    }
    actions.options_changed |= toggle(
        &mut ui,
        "Case",
        bounds(200, 60, 58, 24),
        &mut model.options.case,
    )?;
    actions.options_changed |= toggle(
        &mut ui,
        "Path",
        bounds(262, 60, 58, 24),
        &mut model.options.path,
    )?;
    actions.options_changed |= toggle(
        &mut ui,
        "Regex",
        bounds(324, 60, 68, 24),
        &mut model.options.regex,
    )?;
    for (title, tab, x, width) in [
        ("Filter", Tab::Filters, 400, 70),
        ("History", Tab::History, 474, 82),
        ("Bookmarks", Tab::Bookmarks, 560, 102),
    ] {
        if button(
            &mut ui,
            title,
            bounds(x, 60, width, 24),
            tab == Tab::Filters && model.active_filter.is_some(),
        )? {
            actions.library = Some(catalog::Action::Tab(tab));
        }
    }
    actions.open = button(&mut ui, "Open", bounds(w - 136, 60, 56, 24), false)?;
    actions.parent = button(&mut ui, "Parent", bounds(w - 76, 60, 68, 24), false)?;
    let table_size = Size::new(w.max(1) as u32, (h - TABLE_TOP - FOOTER).max(42) as u32);
    at(
        &mut ui,
        bounds(0, TABLE_TOP, w, h - TABLE_TOP - FOOTER),
        ResultsTable {
            results: model.results,
            selected: model.selected,
            selection: model.selection,
            scroll: model.scroll,
            sort: model.sort,
            columns: model.columns,
            column_types: model.column_types,
            action: &mut actions.table,
            empty_text: model.empty_text,
            size: table_size,
        },
    )?;
    if matches!(
        actions.table,
        Some(TableAction::Select(_) | TableAction::Scroll)
    ) {
        actions.focus = Some(Focus::List);
    }
    at(
        &mut ui,
        bounds(0, h - FOOTER, w, 1),
        Panel {
            size: Size::new(w.max(1) as u32, 1),
            tone: Tone::Border,
        },
    )?;
    label(&mut ui, model.message, 8, h - 37, w - 16, Tone::Muted)?;
    label(
        &mut ui,
        model.summary,
        8,
        h - 19,
        w - 16,
        if model.warning {
            Tone::Warning
        } else {
            Tone::Muted
        },
    )?;
    if model.help {
        at(
            &mut ui,
            bounds(20, 32, w - 40, h - 64),
            HelpPanel {
                lines: model.details.unwrap_or(&HELP),
                offset: model.help_offset,
                size: Size::new((w - 40).max(1) as u32, (h - 64).max(1) as u32),
            },
        )?;
    }
    if let Some(library) = model.library {
        ui.interact(interaction);
        let x = 20;
        let y = 28;
        let width = w - 40;
        let height = h - 56;
        at(
            &mut ui,
            bounds(x, y, width, height),
            Surface {
                size: Size::new(width as u32, height as u32),
            },
        )?;
        for (i, tab) in [Tab::Filters, Tab::History, Tab::Bookmarks]
            .iter()
            .enumerate()
        {
            if button(
                &mut ui,
                tab.name(),
                bounds(x + 8 + i as i32 * 120, y + 8, 114, 24),
                library.tab == *tab,
            )? {
                actions.library = Some(catalog::Action::Tab(*tab));
            }
        }
        if button(
            &mut ui,
            "Close",
            bounds(x + width - 78, y + 8, 70, 24),
            false,
        )? {
            actions.library = Some(catalog::Action::Close);
        }
        let count = match library.tab {
            Tab::History => model.history.len(),
            Tab::Bookmarks => model.bookmarks.len(),
            Tab::Filters => BUILTIN_FILTERS.len() + model.filters.len(),
        };
        let reserved = if library.tab == Tab::Filters {
            128
        } else {
            104
        };
        let visible = ((height - reserved) / 26).max(1) as usize;
        let offset = library.offset.min(count.saturating_sub(1));
        let active_filter = catalog::active_filter_index(model.active_filter, model.filters);
        for (line, index) in (offset..count).take(visible).enumerate() {
            let (name, query) = match library.tab {
                Tab::History => (
                    model.history[index].name.as_str(),
                    model.history[index].query.as_str(),
                ),
                Tab::Bookmarks => (
                    model.bookmarks[index].name.as_str(),
                    model.bookmarks[index].query.as_str(),
                ),
                Tab::Filters if index < BUILTIN_FILTERS.len() => BUILTIN_FILTERS[index],
                Tab::Filters => (
                    model.filters[index - BUILTIN_FILTERS.len()].name.as_str(),
                    model.filters[index - BUILTIN_FILTERS.len()].query.as_str(),
                ),
            };
            let row_y = y + 44 + line as i32 * 26;
            let row_label = if library.tab == Tab::Filters && index < BUILTIN_FILTERS.len() {
                format!("{name}   |   {}", catalog::FILTER_DESCRIPTIONS[index])
            } else if query.is_empty() || query == name {
                name.to_string()
            } else {
                format!("{name}   |   {query}")
            };
            if at(
                &mut ui,
                bounds(x + 8, row_y, width - 100, 24),
                ChoiceRow {
                    label: &row_label,
                    selected: library.tab == Tab::Filters && active_filter == Some(index),
                    size: Size::new((width - 100) as u32, 24),
                },
            )?
            .clicked()
            {
                actions.library = Some(catalog::Action::Apply(index));
            }
            if (library.tab != Tab::Filters || index >= BUILTIN_FILTERS.len())
                && button(
                    &mut ui,
                    "Remove",
                    bounds(x + width - 86, row_y, 78, 24),
                    false,
                )?
            {
                actions.library = Some(catalog::Action::Delete(index));
            }
        }
        if count == 0 {
            label(
                &mut ui,
                "No saved searches yet. Use Add current or Ctrl+D.",
                x + 16,
                y + 54,
                width - 32,
                Tone::Muted,
            )?;
        }
        if library.tab == Tab::Filters {
            label(&mut ui,"Presets combine with Search. Everything removes the filter. No extra input is needed.",x+16,y+height-64,width-32,Tone::Muted)?;
        }
        if button(
            &mut ui,
            "Previous",
            bounds(x + 8, y + height - 38, 94, 24),
            false,
        )? {
            actions.library = Some(catalog::Action::Page(-(visible as isize)));
        }
        if button(
            &mut ui,
            "Next",
            bounds(x + 108, y + height - 38, 58, 24),
            false,
        )? {
            actions.library = Some(catalog::Action::Page(visible as isize));
        }
        if button(
            &mut ui,
            if library.tab == Tab::Filters {
                "Save search as filter"
            } else {
                "Add current"
            },
            bounds(
                x + 180,
                y + height - 38,
                if library.tab == Tab::Filters {
                    166
                } else {
                    124
                },
                24,
            ),
            false,
        )? {
            actions.library = Some(catalog::Action::Add(library.tab == Tab::Filters));
        }
        if library.tab == Tab::History
            && button(
                &mut ui,
                "Clear history",
                bounds(x + 320, y + height - 38, 144, 24),
                false,
            )?
        {
            actions.library = Some(catalog::Action::ClearHistory);
        }
    }
    if let Some(slot) = model.column_picker {
        ui.interact(interaction);
        let x = (w - 320) / 2;
        let y = (h - 272) / 2;
        at(
            &mut ui,
            bounds(x, y, 320, 272),
            Surface {
                size: Size::new(320, 272),
            },
        )?;
        label(
            &mut ui,
            &format!("Column {} — choose property", slot + 1),
            x + 10,
            y + 8,
            300,
            Tone::Accent,
        )?;
        for (i, column) in Column::ALL.iter().enumerate() {
            if at(
                &mut ui,
                bounds(x + 8, y + 32 + i as i32 * 24, 304, 24),
                ChoiceRow {
                    label: column.label(),
                    selected: model.column_types[slot] == *column,
                    size: Size::new(304, 24),
                },
            )?
            .clicked()
            {
                actions.pick_column = Some(*column);
            }
        }
        label(&mut ui, "Escape closes", x + 10, y + 250, 300, Tone::Muted)?;
        if let Interaction::Release(p) = interaction {
            if !bounds(x, y, 320, 272).contains(p) {
                actions.close_columns = true;
            }
        }
    }
    if let Some(pos) = model.menu {
        ui.interact(interaction);
        let x = pos.x.clamp(4, (w - 324).max(4));
        let y = pos.y.clamp(4, (h - 226).max(4));
        at(
            &mut ui,
            bounds(x, y, 320, 220),
            Surface {
                size: Size::new(320, 220),
            },
        )?;
        for (i, (title, shortcut, command)) in MENU.iter().enumerate() {
            if at(
                &mut ui,
                bounds(x + 6, y + 6 + i as i32 * 26, 308, 24),
                MenuItem {
                    label: title,
                    shortcut,
                    size: Size::new(308, 24),
                },
            )?
            .clicked()
            {
                actions.command = Some(*command);
            }
        }
        if let Interaction::Release(p) = interaction {
            if !bounds(x, y, 320, 220).contains(p) {
                actions.dismiss_menu = true;
            }
        }
    }
    if let Some(dialog) = model.dialog.as_deref_mut() {
        let x = (w - 720) / 2;
        let y = (h - 260) / 2;
        ui.interact(if dialog.busy {
            Interaction::None
        } else {
            interaction
        });
        at(
            &mut ui,
            bounds(x, y, 720, 260),
            Surface {
                size: Size::new(720, 260),
            },
        )?;
        let background = ui.style().background_color;
        ui.style_mut().background_color = ui.style().item_background_color;
        label(&mut ui, dialog.title(), x + 16, y + 16, 688, Tone::Accent)?;
        label(&mut ui, &dialog.prompt(), x + 16, y + 52, 688, Tone::Text)?;
        label(
            &mut ui,
            if matches!(
                dialog.kind,
                crate::app::desktop::DialogKind::SaveSearch { .. }
            ) {
                "Saved automatically beside the executable; --memory-only keeps this session in RAM."
            } else if matches!(dialog.kind, crate::app::desktop::DialogKind::Recycle(_)) {
                "Uses the OS trash/recycle bin. This changes files and creates system trash records."
            } else {
                "Explicit file operation. Enter confirms; Escape cancels. Existing targets are protected."
            },
            x + 16,
            y + 78,
            688,
            Tone::Muted,
        )?;
        if dialog.has_input() {
            at(
                &mut ui,
                bounds(x + 16, y + 114, 688, 24),
                TextField {
                    editor: &mut dialog.editor,
                    focused: true,
                    placeholder: "",
                    extend_selection: model.extend_selection,
                },
            )?;
        }
        label(
            &mut ui,
            &dialog.message,
            x + 16,
            y + 160,
            688,
            Tone::Warning,
        )?;
        if dialog.busy {
            label(
                &mut ui,
                "Working… Please wait.",
                x + 16,
                y + 208,
                680,
                Tone::Muted,
            )?;
        } else {
            actions.confirm = button(
                &mut ui,
                dialog.confirm_label(),
                bounds(x + 16, y + 208, 220, 30),
                true,
            )?;
            actions.cancel = button(&mut ui, "Cancel", bounds(x + 260, y + 208, 150, 30), false)?;
        }
        ui.style_mut().background_color = background;
    }

    Ok(actions)
}
const HELP: [&str; 38] = [
    "Needle — Kolibri desktop file search",
    "Upstream Kolibri layout and input; desktop controls use the bitmap renderer.",
    "Settings and index are saved automatically beside the executable; --memory-only disables both.",
    "Queries: space = AND, | = OR (higher precedence), ! = NOT; < > or ( ) groups.",
    "Quotes keep spaces: \"annual report\". Wildcards: * and ?.",
    "ext:rs;toml   file:   folder:   path:src   name:report",
    "Wildcards match whole names: *.rs, report*; ** can cross path separators.",
    "Modifiers chain/group: file:case:README  case:<README | LICENSE>  ww:report",
    "Ranges: size:1MiB..10MiB  len:5..20  dm:2025-01-01..2025-12-31",
    "audio: video: image: doc: exe: zip:; parent: exact folder; stem: no extension.",
    "size:>=10MiB (KB/MB use 1024 units)   dm:today (local)   prefix:README",
    "regex:\"^report.*[.]pdf$\"  |  Regex toggle treats the whole query as regex.",
    "Ctrl+L/F search; Ctrl+O root; Tab focus; Ctrl+A select all.",
    "Click in a textfield to place the caret; Shift+click extends selection.",
    "Enter opens result; Ctrl+Enter opens parent; F5 refreshes the saved database.",
    "Startup loads the database. F5 checks changes made while closed; --refresh forces a fresh scan.",
    "Up/Down, PageUp/PageDown select; wheel scrolls; click header sorts.",
    "Root: one path or a TOML array [\"/one\", \"/two\"]. Enter applies; F5 rescans.",
    "Symlinks are listed, not traversed. Hidden files are included.",
    "Alt+Left/Right browses history. Drag column dividers to resize. Watch uses rescans.",
    "Ctrl+H history; Ctrl+B bookmarks; Ctrl+D add bookmark; Ctrl+Shift+D save filter.",
    "Ctrl+C/V/X: clipboard editing. Ctrl+Z/Y: undo/redo in text fields.",
    "List: Ctrl+A selects all; Ctrl/Shift+click or Shift+arrows select many.",
    "Right-click / Menu key: actions; Ctrl+C paths; Ctrl+Shift+C names.",
    "F2 renames; Delete confirms recycle-bin move; Ctrl+E exports CSV.",
    "--memory-only disables settings/index reads/writes. No home/AppData/temp fallback.",
    "Explicit file/clipboard actions can leave OS/app records. F1/Escape closes help.",
    "content:phrase / regex:content:pattern reads UTF-8 or BOM UTF-16 on demand.",
    "Content is not indexed. 16 MiB cap per file; skipped reads show INCOMPLETE.",
    "dc: / da: search creation/access dates. Dates are local; utc:dm: uses UTC.",
    "attributes:RH requires read-only + hidden. Linux uses equivalent native flags.",
    "Right-click a column header to choose its property; click it to sort.",
    "dupe:name;size / distinct:path / unique:size filter current results.",
    "?case: affects remaining terms; ::case: built-in; regex*: treats remainder raw.",
    "PC / Ctrl+Shift+O: all local drives. Windows defaults to this on a fresh launch.",
    "Ctrl+I: index coverage and errors; Ctrl+C copies the open coverage report.",
    "Ctrl+Shift+F: clear filters/case/regex/type restrictions. Query is retained.",
    "Folders outside the selected scope are not searched. Path includes parent names.",
];

pub fn help_scroll_limit(window_height: u32, count: Option<usize>) -> usize {
    (count.unwrap_or(HELP.len()) - 1)
        .saturating_sub(window_height.saturating_sub(128) as usize / 20)
}
