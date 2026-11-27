use std::cmp::Ordering;

// Row IDs and grouping permutations use four bytes on normal indexes, without
// changing the configured entry cap. Huge indexes transparently use usize IDs.
#[derive(Debug, Clone)]
pub enum RowIds {
    Small(Vec<u32>),
    Wide(Vec<usize>),
}
impl Default for RowIds {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}
impl RowIds {
    pub fn with_capacity(count: usize) -> Self {
        if u32::try_from(count).is_ok() {
            Self::Small(Vec::with_capacity(count))
        } else {
            Self::Wide(Vec::with_capacity(count))
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Self::Small(v) => v.len(),
            Self::Wide(v) => v.len(),
        }
    }

    pub fn get(&self, index: usize) -> Option<usize> {
        match self {
            Self::Small(v) => v.get(index).map(|n| *n as usize),
            Self::Wide(v) => v.get(index).copied(),
        }
    }
    pub fn at(&self, index: usize) -> usize {
        self.get(index).expect("Result row out of range")
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        (0..self.len()).map(|i| self.at(i))
    }
    pub fn push(&mut self, row: usize) {
        match self {
            Self::Small(v) => {
                if let Ok(row) = u32::try_from(row) {
                    v.push(row);
                } else {
                    let mut wide = Vec::with_capacity(v.len() + 1);
                    wide.extend(v.iter().map(|n| *n as usize));
                    wide.push(row);
                    *self = Self::Wide(wide);
                }
            }
            Self::Wide(v) => v.push(row),
        }
    }
    pub fn sort_unstable_by(&mut self, mut compare: impl FnMut(usize, usize) -> Ordering) {
        match self {
            Self::Small(v) => v.sort_unstable_by(|a, b| compare(*a as usize, *b as usize)),
            Self::Wide(v) => v.sort_unstable_by(|a, b| compare(*a, *b)),
        }
    }
    pub fn retain(&mut self, mut keep: impl FnMut(usize) -> bool) {
        match self {
            Self::Small(v) => v.retain(|row| keep(*row as usize)),
            Self::Wide(v) => v.retain(|row| keep(*row)),
        }
    }
    pub fn shrink_to_fit(&mut self) {
        match self {
            Self::Small(v) => v.shrink_to_fit(),
            Self::Wide(v) => v.shrink_to_fit(),
        }
    }
}
