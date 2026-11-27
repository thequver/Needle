use crate::{app::index::Snapshot, ui::editor::Editor};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    Parent,
    CopyPaths,
    CopyNames,
    SelectAll,
    Rename,
    Recycle,
    Export,
}
pub const MENU: [(&str, &str, Command); 8] = [
    ("Open", "Enter", Command::Open),
    ("Open parent", "Ctrl+Enter", Command::Parent),
    ("Copy paths", "Ctrl+C", Command::CopyPaths),
    ("Copy names", "Ctrl+Shift+C", Command::CopyNames),
    ("Select all", "Ctrl+A", Command::SelectAll),
    ("Rename", "F2", Command::Rename),
    ("Move to trash", "Delete", Command::Recycle),
    ("Export results CSV", "Ctrl+E", Command::Export),
];
#[derive(Clone)]
pub enum DialogKind {
    SaveSearch {
        filter: bool,
    },
    Rename(PathBuf),
    Recycle(Vec<PathBuf>),
    Export {
        index: Arc<Snapshot>,
        rows: Arc<super::search::RowIds>,
    },
}
pub struct Dialog {
    pub kind: DialogKind,
    pub editor: Editor,
    pub message: String,
    pub busy: bool,
}
impl Dialog {
    pub fn title(&self) -> &'static str {
        match self.kind {
            DialogKind::SaveSearch { filter } => {
                if filter {
                    "Add custom filter"
                } else {
                    "Add bookmark"
                }
            }
            DialogKind::Rename(_) => "Rename selected item",
            DialogKind::Recycle(_) => "Confirm move to system trash",
            DialogKind::Export { .. } => "Export current results to CSV",
        }
    }
    pub fn prompt(&self) -> String {
        match &self.kind {
            DialogKind::SaveSearch { .. } => {
                "Enter a unique name (1..100 printable characters).".into()
            }
            DialogKind::Rename(p) => format!("{}", crate::os::paths::display(p)),
            DialogKind::Recycle(paths) => format!(
                "{} item(s), including {}",
                paths.len(),
                paths
                    .first()
                    .map_or(String::new(), |p| crate::os::paths::display(p).to_string())
            ),
            DialogKind::Export { rows, .. } => format!(
                "{} result(s). Enter a NEW destination file; existing files are never overwritten.",
                rows.len()
            ),
        }
    }
    pub fn has_input(&self) -> bool {
        !matches!(self.kind, DialogKind::Recycle(_))
    }
    pub fn confirm_label(&self) -> &'static str {
        match self.kind {
            DialogKind::SaveSearch { .. } => "Add",
            DialogKind::Rename(_) => "Rename",
            DialogKind::Recycle(_) => "Move to trash",
            DialogKind::Export { .. } => "Export",
        }
    }
}
#[derive(Debug)]
pub struct Completed {
    pub message: String,
    pub rescan: bool,
}
pub fn perform(kind: DialogKind, value: String) -> Result<Completed, String> {
    match kind {
        DialogKind::SaveSearch { .. } => {
            Err("Saved searches are handled by the application controller".into())
        }
        DialogKind::Rename(path) => {
            let name = Path::new(&value);
            if value.is_empty()
                || value == "."
                || value == ".."
                || value.contains(['\0', '/', '\\'])
                || name.components().count() != 1
            {
                return Err("Enter a filename only, not a path".into());
            }
            let target = path
                .parent()
                .ok_or("Cannot rename a filesystem root")?
                .join(name);
            if target == path {
                return Ok(Completed {
                    message: "Name unchanged".into(),
                    rescan: false,
                });
            }
            crate::os::files::rename_no_replace(&path, &target)?;
            Ok(Completed {
                message: format!("Renamed to {}", crate::os::paths::display(&target)),
                rescan: true,
            })
        }
        DialogKind::Recycle(paths) => {
            let done = crate::os::files::recycle(paths)?;
            Ok(Completed {
                message: format!("Moved {done} item(s) to system trash"),
                rescan: true,
            })
        }
        DialogKind::Export { index, rows } => {
            let path = PathBuf::from(value);
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| format!("{}: {e}", crate::os::paths::display(&path)))?;
            let outcome = (|| -> std::io::Result<()> {
                let mut out = std::io::BufWriter::new(file);
                out.write_all(b"Name,Path,Size,ModifiedUtc,Type\r\n")?;
                for row in rows.iter() {
                    let e = &index.entries[row];
                    let modified = e
                        .modified()
                        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                        .map(|d| d.to_rfc3339())
                        .unwrap_or_default();
                    let fields = [
                        e.name().into_owned(),
                        crate::os::paths::display(&e.path()).into_owned(),
                        e.size().map(|s| s.to_string()).unwrap_or_default(),
                        modified,
                        if e.is_dir {
                            "Folder"
                        } else if e.is_link {
                            "Link"
                        } else {
                            "File"
                        }
                        .into(),
                    ];
                    for (i, field) in fields.iter().enumerate() {
                        if i > 0 {
                            out.write_all(b",")?;
                        }
                        csv_field(&mut out, field)?;
                    }
                    out.write_all(b"\r\n")?;
                }
                out.flush()
            })();
            if let Err(e) = outcome {
                let _ = std::fs::remove_file(&path);
                return Err(format!("CSV write failed: {e}"));
            }
            Ok(Completed {
                message: format!(
                    "Exported {} result(s) to {}",
                    rows.len(),
                    crate::os::paths::display(&path)
                ),
                rescan: false,
            })
        }
    }
}
fn csv_field(out: &mut impl Write, value: &str) -> std::io::Result<()> {
    // Prevent spreadsheet formula execution when opening untrusted filenames.
    let guarded = matches!(
        value.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r')
    );
    out.write_all(b"\"")?;
    if guarded {
        out.write_all(b"'")?;
    }
    for b in value.bytes() {
        if b == b'"' {
            out.write_all(b"\"")?;
        }
        out.write_all(&[b])?;
    }
    out.write_all(b"\"")
}
