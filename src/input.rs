//! Multi-line text input with soft wrapping, mouse positioning and history.

use unicode_width::UnicodeWidthChar;

#[derive(Default)]
pub struct Input {
    pub lines: Vec<String>,
    pub row: usize,
    /// Cursor column, in chars.
    pub col: usize,
    /// First visible visual row.
    pub scroll: usize,
    history: Vec<String>,
    hist_idx: Option<usize>,
}

fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map(|(b, _)| b).unwrap_or(s.len())
}

fn cw(c: char) -> usize {
    c.width().unwrap_or(0)
}

impl Input {
    pub fn new() -> Self {
        Self { lines: vec![String::new()], ..Default::default() }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.is_empty())
    }

    pub fn clear(&mut self) {
        self.lines = vec![String::new()];
        self.row = 0;
        self.col = 0;
        self.scroll = 0;
        self.hist_idx = None;
    }

    pub fn set_text(&mut self, text: &str) {
        self.lines = text.split('\n').map(String::from).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.row = self.lines.len() - 1;
        self.col = self.line_len(self.row);
    }

    /// The word being typed (from the last space to the cursor): (start col, text).
    pub fn current_word(&self) -> (usize, String) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let end = self.col.min(chars.len());
        let mut start = end;
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        (start, chars[start..end].iter().collect())
    }

    /// Replace the word under the cursor (see `current_word`) with `text`.
    pub fn replace_current_word(&mut self, text: &str) {
        let (start, _) = self.current_word();
        let line = &mut self.lines[self.row];
        let (a, b) = (byte_at(line, start), byte_at(line, self.col));
        line.replace_range(a..b, text);
        self.col = start + text.chars().count();
        self.hist_idx = None;
    }

    pub fn push_history(&mut self, text: String) {
        if self.history.last() != Some(&text) {
            self.history.push(text);
        }
        self.hist_idx = None;
    }

    fn line_len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    pub fn insert_char(&mut self, c: char) {
        match c {
            '\n' => self.newline(),
            '\r' => {}
            '\t' => self.insert_str("    "),
            c => {
                let b = byte_at(&self.lines[self.row], self.col);
                self.lines[self.row].insert(b, c);
                self.col += 1;
            }
        }
        self.hist_idx = None;
    }

    pub fn insert_str(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        for c in s.chars() {
            if c == '\t' {
                for _ in 0..4 {
                    self.insert_char(' ');
                }
            } else {
                self.insert_char(c);
            }
        }
    }

    pub fn newline(&mut self) {
        let b = byte_at(&self.lines[self.row], self.col);
        let rest = self.lines[self.row].split_off(b);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    pub fn backspace(&mut self) {
        if self.col > 0 {
            let b = byte_at(&self.lines[self.row], self.col - 1);
            self.lines[self.row].remove(b);
            self.col -= 1;
        } else if self.row > 0 {
            let cur = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.line_len(self.row);
            self.lines[self.row].push_str(&cur);
        }
    }

    pub fn delete(&mut self) {
        if self.col < self.line_len(self.row) {
            let b = byte_at(&self.lines[self.row], self.col);
            self.lines[self.row].remove(b);
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    pub fn delete_word_back(&mut self) {
        if self.col == 0 {
            self.backspace();
            return;
        }
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let mut i = self.col;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        let (a, b) = (byte_at(&self.lines[self.row], i), byte_at(&self.lines[self.row], self.col));
        self.lines[self.row].replace_range(a..b, "");
        self.col = i;
    }

    pub fn kill_to_start(&mut self) {
        let b = byte_at(&self.lines[self.row], self.col);
        self.lines[self.row].replace_range(..b, "");
        self.col = 0;
    }

    pub fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.line_len(self.row);
        }
    }

    pub fn right(&mut self) {
        if self.col < self.line_len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn word_left(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        if self.col == 0 {
            return self.left();
        }
        let mut i = self.col;
        while i > 0 && !chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        self.col = i;
    }

    pub fn word_right(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        if self.col >= chars.len() {
            return self.right();
        }
        let mut i = self.col;
        while i < chars.len() && !chars[i].is_alphanumeric() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_alphanumeric() {
            i += 1;
        }
        self.col = i;
    }

    pub fn home(&mut self) {
        self.col = 0;
    }

    pub fn end(&mut self) {
        self.col = self.line_len(self.row);
    }

    /// Move up one visual row; at the top, browse history. Returns false if nothing happened.
    pub fn up(&mut self, width: usize) -> bool {
        let (vr, x) = self.cursor_visual(width);
        if vr > 0 {
            self.set_cursor_visual(width, vr - 1, x);
            return true;
        }
        self.history_prev()
    }

    pub fn down(&mut self, width: usize) -> bool {
        let (vr, x) = self.cursor_visual(width);
        if vr + 1 < self.visual_rows(width).len() {
            self.set_cursor_visual(width, vr + 1, x);
            return true;
        }
        self.history_next()
    }

    fn history_prev(&mut self) -> bool {
        if self.history.is_empty() || (!self.is_empty() && self.hist_idx.is_none()) {
            return false;
        }
        let idx = match self.hist_idx {
            None => self.history.len() - 1,
            Some(0) => return false,
            Some(i) => i - 1,
        };
        let text = self.history[idx].clone();
        self.set_text(&text);
        self.hist_idx = Some(idx);
        true
    }

    fn history_next(&mut self) -> bool {
        let Some(i) = self.hist_idx else { return false };
        if i + 1 < self.history.len() {
            let text = self.history[i + 1].clone();
            self.set_text(&text);
            self.hist_idx = Some(i + 1);
        } else {
            self.clear();
        }
        true
    }

    /// Soft-wrapped rows: (line index, start char, end char).
    pub fn visual_rows(&self, width: usize) -> Vec<(usize, usize, usize)> {
        let width = width.max(2);
        let mut rows = Vec::new();
        for (li, line) in self.lines.iter().enumerate() {
            let mut start = 0;
            let mut w = 0;
            let mut n = 0;
            for c in line.chars() {
                let c_w = cw(c);
                if w + c_w > width - 1 && n > start {
                    rows.push((li, start, n));
                    start = n;
                    w = 0;
                }
                w += c_w;
                n += 1;
            }
            rows.push((li, start, n));
        }
        rows
    }

    pub fn cursor_visual(&self, width: usize) -> (usize, usize) {
        let rows = self.visual_rows(width);
        let mut found = 0;
        for (i, &(li, s, e)) in rows.iter().enumerate() {
            if li != self.row {
                continue;
            }
            let last_of_line = rows.get(i + 1).is_none_or(|r| r.0 != li);
            if self.col >= s && (self.col < e || last_of_line) {
                found = i;
                break;
            }
        }
        let (li, s, _) = rows[found];
        let x = self.lines[li].chars().skip(s).take(self.col - s).map(cw).sum();
        (found, x)
    }

    pub fn set_cursor_visual(&mut self, width: usize, vrow: usize, x: usize) {
        let rows = self.visual_rows(width);
        let Some(&(li, s, e)) = rows.get(vrow.min(rows.len() - 1)) else { return };
        let mut col = s;
        let mut w = 0;
        for c in self.lines[li].chars().skip(s).take(e - s) {
            if w + cw(c) > x {
                break;
            }
            w += cw(c);
            col += 1;
        }
        self.row = li;
        self.col = col;
    }

    /// Keep the cursor inside a viewport of `height` rows.
    pub fn ensure_visible(&mut self, width: usize, height: usize) {
        let (vr, _) = self.cursor_visual(width);
        if vr < self.scroll {
            self.scroll = vr;
        } else if vr >= self.scroll + height {
            self.scroll = vr + 1 - height;
        }
        let total = self.visual_rows(width).len();
        self.scroll = self.scroll.min(total.saturating_sub(height));
    }
}
