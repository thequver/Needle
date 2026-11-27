mod rows;
pub use rows::RowIds;

use crate::{
    app::index::Snapshot,
    app::query::{Options, Query},
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering as AtomicOrdering},
        Arc,
    },
    time::Instant,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    #[default]
    Name,
    Path,
    Size,
    Modified,
    Created,
    Accessed,
    Extension,
    Attributes,
    Type,
}
impl Column {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().replace('-', "").as_str() {
            "name" => Self::Name,
            "path" => Self::Path,
            "size" => Self::Size,
            "dm" | "modified" | "datemodified" => Self::Modified,
            "dc" | "created" | "datecreated" => Self::Created,
            "da" | "accessed" | "dateaccessed" => Self::Accessed,
            "ext" | "extension" => Self::Extension,
            "attrib" | "attributes" => Self::Attributes,
            "type" => Self::Type,
            _ => return None,
        })
    }
    pub const ALL: [Self; 9] = [
        Self::Name,
        Self::Path,
        Self::Size,
        Self::Modified,
        Self::Created,
        Self::Accessed,
        Self::Extension,
        Self::Attributes,
        Self::Type,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Path => "Path",
            Self::Size => "Size",
            Self::Modified => "Modified (UTC)",
            Self::Created => "Created (UTC)",
            Self::Accessed => "Accessed (UTC)",
            Self::Extension => "Extension",
            Self::Attributes => "Attributes",
            Self::Type => "Type",
        }
    }
    pub fn text<'a>(self, e: &'a super::index::Entry) -> std::borrow::Cow<'a, str> {
        use std::borrow::Cow;
        match self {
            Self::Name => e.name(),
            Self::Path => crate::os::paths::display(e.parent_path()),
            Self::Size => e
                .size()
                .map(|s| Cow::Owned(crate::ui::format::format_size(s)))
                .unwrap_or_else(|| Cow::Borrowed(if e.is_dir { "<DIR>" } else { "<LINK>" })),
            Self::Modified | Self::Created | Self::Accessed => {
                let time = match self {
                    Self::Modified => e.modified(),
                    Self::Created => e.created(),
                    _ => e.accessed(),
                };
                time.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                    .map(|d| Cow::Owned(d.format("%Y-%m-%d %H:%M").to_string()))
                    .unwrap_or(Cow::Borrowed("-"))
            }
            Self::Extension => {
                if e.is_dir {
                    Cow::Borrowed("")
                } else {
                    match e.native_name() {
                        Cow::Borrowed(path) => {
                            path.extension().unwrap_or_default().to_string_lossy()
                        }
                        Cow::Owned(path) => Cow::Owned(
                            path.extension()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    }
                }
            }
            Self::Attributes => Cow::Owned(crate::os::metadata::attribute_text(e.attributes)),
            Self::Type => Cow::Borrowed(if e.is_link {
                "Link"
            } else if e.is_dir {
                "Folder"
            } else {
                "File"
            }),
        }
    }
}
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sort {
    pub column: Column,
    pub descending: bool,
}
#[derive(Debug)]
pub struct Results {
    pub generation: u64,
    pub index: Arc<Snapshot>,
    pub rows: RowIds,
    pub elapsed_ms: u128,
    pub error: Option<String>,
    pub content_errors: usize,
    pub samples: Vec<String>,
}
pub struct Job {
    pub generation: u64,
    pub index: Arc<Snapshot>,
    pub text: String,
    pub filter: Option<(String, Options)>,
    pub options: Options,
    pub content_limit: usize,
    pub sort: Sort,
}
pub fn execute(job: Job, current: &AtomicU64) -> Option<Results> {
    let start = Instant::now();
    let mut result = Results {
        generation: job.generation,
        index: job.index,
        rows: RowIds::default(),
        elapsed_ms: 0,
        error: None,
        content_errors: 0,
        samples: Vec::new(),
    };
    let query = match Query::compile(&job.text, job.options) {
        Ok(q) => q,
        Err(e) => {
            result.error = Some(e);
            return Some(result);
        }
    };
    let filter = match job
        .filter
        .as_ref()
        .map(|(text, options)| Query::compile(text, *options))
        .transpose()
    {
        Ok(filter) => filter,
        Err(e) => {
            result.error = Some(format!("Filter: {e}"));
            return Some(result);
        }
    };
    let is_current = || current.load(AtomicOrdering::Relaxed) == job.generation;
    for (i, entry) in result.index.entries.iter().enumerate() {
        if !is_current() {
            return None;
        }
        let ctx = super::query::Evaluation::new(entry, job.content_limit, &is_current);
        let matched = if filter.as_ref().is_some_and(|f| f.cost() < query.cost()) {
            filter.as_ref().unwrap().evaluate(&ctx).and_then(|ok| {
                if ok {
                    query.evaluate(&ctx)
                } else {
                    Ok(false)
                }
            })
        } else {
            query.evaluate(&ctx).and_then(|ok| {
                if ok {
                    filter.as_ref().map_or(Ok(true), |f| f.evaluate(&ctx))
                } else {
                    Ok(false)
                }
            })
        };
        match matched {
            Ok(true) => result.rows.push(i),
            Ok(false) => {}
            Err(error) => {
                if !is_current() {
                    return None;
                }
                result.content_errors += 1;
                if result.samples.len() < 5 {
                    result.samples.push(format!(
                        "{}: {error}",
                        crate::os::paths::display(&entry.path())
                    ));
                }
            }
        }
    }
    result.rows.sort_unstable_by(|a, b| {
        let (a, b) = (&result.index.entries[a], &result.index.entries[b]);
        let order = match job.sort.column {
            Column::Name => natural_cmp(a.name_lower(), b.name_lower()),
            Column::Path => natural_bytes(
                a.lower_path_parts().into_iter().flat_map(str::bytes),
                b.lower_path_parts().into_iter().flat_map(str::bytes),
            ),
            Column::Size => a.size().cmp(&b.size()),
            Column::Modified => a.modified().cmp(&b.modified()),
            Column::Created => a.created().cmp(&b.created()),
            Column::Accessed => a.accessed().cmp(&b.accessed()),
            Column::Extension => natural_cmp(
                a.name_lower().rsplit_once('.').map_or("", |(_, ext)| ext),
                b.name_lower().rsplit_once('.').map_or("", |(_, ext)| ext),
            ),
            Column::Attributes => a.attributes.cmp(&b.attributes),
            Column::Type => (a.is_dir, a.is_link).cmp(&(b.is_dir, b.is_link)),
        }
        .then_with(|| a.cmp_path(b));
        if job.sort.descending {
            order.reverse()
        } else {
            order
        }
    });
    if current.load(AtomicOrdering::Relaxed) != job.generation {
        return None;
    }
    if !query.transform(&mut result, &is_current)
        || filter
            .as_ref()
            .is_some_and(|f| !f.transform(&mut result, &is_current))
    {
        return None;
    }
    result.rows.shrink_to_fit();
    result.elapsed_ms = start.elapsed().as_millis();
    Some(result)
}

// Compare numeric runs without parsing integers, allocating keys, or risking
// overflow. Cloneable byte cursors also compare shared path segments directly.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    natural_bytes(a.bytes(), b.bytes())
}
fn natural_bytes(
    a: impl Iterator<Item = u8> + Clone,
    b: impl Iterator<Item = u8> + Clone,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.peekable(), b.peekable());
    while let (Some(&x), Some(&y)) = (a.peek(), b.peek()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            while a.peek() == Some(&b'0') {
                a.next();
            }
            while b.peek() == Some(&b'0') {
                b.next();
            }
            let na = a.clone().take_while(u8::is_ascii_digit).count();
            let nb = b.clone().take_while(u8::is_ascii_digit).count();
            let order = na.cmp(&nb);
            if order != Ordering::Equal {
                return order;
            }
            let order = a.by_ref().take(na).cmp(b.by_ref().take(nb));
            if order != Ordering::Equal {
                return order;
            }
        } else {
            let order = x.cmp(&y);
            if order != Ordering::Equal {
                return order;
            }
            a.next();
            b.next();
        }
    }
    a.next().is_some().cmp(&b.next().is_some())
}
