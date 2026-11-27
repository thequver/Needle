use super::lexer::{normalized, Token, Word};
use crate::app::{
    index::Entry,
    search::{Column, Results, RowIds},
};
use std::cmp::Ordering;
#[derive(Debug)]
pub(super) struct Transform {
    mode: Mode,
    properties: Vec<Column>,
}
#[derive(Debug, Clone, Copy)]
enum Mode {
    Duplicate,
    Distinct,
    Unique,
}
impl Transform {
    fn known(&self, e: &Entry) -> bool {
        self.properties.iter().all(|p| match p {
            Column::Size => e.size().is_some(),
            Column::Modified => e.modified().is_some(),
            Column::Created => e.created().is_some(),
            Column::Accessed => e.accessed().is_some(),
            _ => true,
        })
    }
    fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        for property in &self.properties {
            // These are equality groups, not display sorting: names/extensions
            // use exact lowercase keys, not natural-number equivalence.
            let order = match property {
                Column::Name => a.name_lower().cmp(b.name_lower()),
                Column::Path => a.parent_lower().cmp(b.parent_lower()),
                Column::Size => a.size().cmp(&b.size()),
                Column::Modified => a.modified().cmp(&b.modified()),
                Column::Created => a.created().cmp(&b.created()),
                Column::Accessed => a.accessed().cmp(&b.accessed()),
                Column::Extension => a
                    .name_lower()
                    .rsplit_once('.')
                    .map_or("", |(_, s)| s)
                    .cmp(b.name_lower().rsplit_once('.').map_or("", |(_, s)| s)),
                Column::Attributes => a.attributes.cmp(&b.attributes),
                Column::Type => kind(a).cmp(&kind(b)),
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    }
    pub fn apply(&self, result: &mut Results, current: &impl Fn() -> bool) -> bool {
        let count = result.rows.len();
        // One compact permutation and one bit per result. Never allocate or
        // clone strings/Vec<Key> per row and never build a per-result hash map.
        let mut order = RowIds::with_capacity(count);
        for (position, row) in result.rows.iter().enumerate() {
            if position % 512 == 0 && !current() {
                return false;
            }
            if self.known(&result.index.entries[row]) {
                order.push(position);
            }
        }
        let entry = |position: usize| &result.index.entries[result.rows.at(position)];
        order.sort_unstable_by(|a, b| self.compare(entry(a), entry(b)));
        if !current() {
            return false;
        }
        let default = !matches!(self.mode, Mode::Duplicate);
        let mut keep = vec![if default { u64::MAX } else { 0 }; count.div_ceil(64)];
        let mut start = 0;
        while start < order.len() {
            if !current() {
                return false;
            }
            let mut end = start + 1;
            let mut first = order.at(start);
            while end < order.len()
                && self.compare(entry(order.at(start)), entry(order.at(end))) == Ordering::Equal
            {
                if end % 512 == 0 && !current() {
                    return false;
                }
                first = first.min(order.at(end));
                end += 1;
            }
            for i in start..end {
                let position = order.at(i);
                let selected = match self.mode {
                    Mode::Duplicate => end - start > 1,
                    Mode::Unique => end - start == 1,
                    Mode::Distinct => position == first,
                };
                let mask = 1 << (position % 64);
                if selected {
                    keep[position / 64] |= mask;
                } else {
                    keep[position / 64] &= !mask;
                }
            }
            start = end;
        }
        // Preserve the user's sort order and the first sorted representative
        // for distinct:. Unknown metadata remains unique, as before.
        let mut position = 0;
        result.rows.retain(|_| {
            let selected = keep[position / 64] & (1 << (position % 64)) != 0;
            position += 1;
            selected
        });
        current()
    }
}
fn kind(e: &Entry) -> u8 {
    if e.is_link {
        2
    } else if e.is_dir {
        1
    } else {
        0
    }
}
pub(super) fn extract(tokens: &mut Vec<Token>) -> Result<Vec<Transform>, String> {
    let mut transforms = Vec::new();
    let mut positions = Vec::new();
    let mut depth = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::L(_) => depth += 1,
            Token::R(_) => depth = depth.saturating_sub(1),
            Token::Word(word) => {
                let Some((mut prefix, mut properties)) = word.text.split_once(':') else {
                    continue;
                };
                let mut restriction = None;
                if matches!(
                    normalized(prefix).as_str(),
                    "file" | "folder" | "nofile" | "nofolder"
                ) {
                    let Some((next, rest)) = properties.split_once(':') else {
                        continue;
                    };
                    restriction = Some(format!("{prefix}:"));
                    prefix = next;
                    properties = rest;
                }
                if word.literal[..word.text.len() - properties.len()]
                    .iter()
                    .any(|b| *b)
                {
                    continue;
                }
                let mode = match normalized(prefix).as_str() {
                    "dupe" => Mode::Duplicate,
                    "distinct" => Mode::Distinct,
                    "unique" => Mode::Unique,
                    _ => continue,
                };
                if depth != 0
                    || i > 0 && matches!(tokens[i - 1], Token::Or | Token::Not)
                    || tokens.get(i + 1) == Some(&Token::Or)
                {
                    return Err(
                        "dupe:/distinct:/unique: must be top-level AND result modifiers".into(),
                    );
                }
                let properties = if properties.is_empty() {
                    vec![Column::Name]
                } else {
                    properties.split(';').map(|p|Column::parse(p).ok_or_else(||format!("Unsupported duplicate property {p}; only cached file properties are supported"))).collect::<Result<Vec<_>,_>>()?
                };
                if properties.len() > 8 {
                    return Err("Duplicate search supports at most 8 properties".into());
                }
                transforms.push(Transform { mode, properties });
                positions.push((i, restriction));
            }
            _ => {}
        }
    }
    // Result modifiers do not form part of the boolean predicate.
    for (i, restriction) in positions.into_iter().rev() {
        if let Some(text) = restriction {
            tokens[i] = Token::Word(Word {
                literal: vec![false; text.len()],
                text,
            });
        } else {
            tokens.remove(i);
        }
    }
    Ok(transforms)
}
