// One bit per result, rather than a tree node per selected row. Select-all on a
// million rows takes 125 KB and does not allocate a million individual nodes.
#[derive(Default)]
pub struct RowSet {
    words: Vec<u64>,
    count: usize,
}
impl RowSet {
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn contains(&self, row: &usize) -> bool {
        self.words
            .get(row / 64)
            .is_some_and(|word| word & (1 << (row % 64)) != 0)
    }
    fn clear(&mut self) {
        self.words.clear();
        self.count = 0;
    }
    fn insert(&mut self, row: usize) {
        self.words.resize(self.words.len().max(row / 64 + 1), 0);
        let mask = 1 << (row % 64);
        let word = &mut self.words[row / 64];
        self.count += usize::from(*word & mask == 0);
        *word |= mask;
    }
    fn remove(&mut self, row: usize) -> bool {
        if !self.contains(&row) {
            return false;
        }
        self.words[row / 64] &= !(1 << (row % 64));
        self.count -= 1;
        true
    }
    fn all(&mut self, count: usize) {
        self.words.resize(count.div_ceil(64), u64::MAX);
        self.words.fill(u64::MAX);
        if !count.is_multiple_of(64) {
            if let Some(last) = self.words.last_mut() {
                *last = (1 << (count % 64)) - 1;
            }
        }
        self.count = count;
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(i, mut word)| {
                std::iter::from_fn(move || {
                    if word == 0 {
                        return None;
                    }
                    let bit = word.trailing_zeros() as usize;
                    word &= word - 1;
                    Some(i * 64 + bit)
                })
            })
    }
}
#[derive(Default)]
pub struct Selection {
    pub rows: RowSet,
    anchor: usize,
}
impl Selection {
    pub fn only(&mut self, row: usize) {
        self.rows.clear();
        self.rows.insert(row);
        self.anchor = row;
    }
    pub fn clear(&mut self) {
        self.rows.clear();
        self.anchor = 0;
    }
    pub fn all(&mut self, count: usize) {
        self.rows.all(count);
        self.anchor = 0;
    }
    pub fn choose(&mut self, row: usize, ctrl: bool, shift: bool) {
        if shift {
            if !ctrl {
                self.rows.clear();
            }
            for row in self.anchor.min(row)..=self.anchor.max(row) {
                self.rows.insert(row);
            }
        } else if ctrl {
            if !self.rows.remove(row) {
                self.rows.insert(row);
            }
            self.anchor = row;
        } else {
            self.only(row);
        }
    }
}
