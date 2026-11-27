#[derive(Debug, Default)]
pub struct Editor {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub pointer_anchor: Option<usize>,
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
}
impl Editor {
    pub fn new(text: String) -> Self {
        let n = text.len();
        Self {
            text,
            cursor: n,
            anchor: n,
            ..Self::default()
        }
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }
    pub fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        let r = self.range();
        if self.text.len() - r.len() + s.len() > 4096 {
            return;
        }
        if r.is_empty() && s.is_empty() {
            return;
        }
        self.undo
            .push((self.text.clone(), self.cursor, self.anchor));
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.text.replace_range(r.clone(), &s);
        self.cursor = r.start + s.len();
        self.anchor = self.cursor;
    }
    pub fn left(&mut self, shift: bool) {
        self.cursor = if !shift && !self.range().is_empty() {
            self.range().start
        } else {
            self.text[..self.cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        if !shift {
            self.anchor = self.cursor;
        }
    }
    pub fn right(&mut self, shift: bool) {
        self.cursor = if !shift && !self.range().is_empty() {
            self.range().end
        } else {
            self.cursor
                + self.text[self.cursor..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
        };
        if !shift {
            self.anchor = self.cursor;
        }
    }
    pub fn home(&mut self, shift: bool) {
        self.cursor = 0;
        if !shift {
            self.anchor = 0;
        }
    }
    pub fn end(&mut self, shift: bool) {
        self.cursor = self.text.len();
        if !shift {
            self.anchor = self.cursor;
        }
    }
    pub fn backspace(&mut self) {
        if self.range().is_empty() {
            self.left(true);
        }
        self.insert("");
    }
    pub fn delete(&mut self) {
        if self.range().is_empty() {
            self.right(true);
        }
        self.insert("");
    }
    pub fn undo(&mut self) {
        if let Some((s, c, a)) = self.undo.pop() {
            self.redo.push((
                std::mem::replace(&mut self.text, s),
                self.cursor,
                self.anchor,
            ));
            self.cursor = c;
            self.anchor = a;
        }
    }
    pub fn redo(&mut self) {
        if let Some((s, c, a)) = self.redo.pop() {
            self.undo.push((
                std::mem::replace(&mut self.text, s),
                self.cursor,
                self.anchor,
            ));
            self.cursor = c;
            self.anchor = a;
        }
    }
}
