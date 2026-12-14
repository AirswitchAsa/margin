use super::put;
use super::text;
use super::theme::Theme;
use crate::review::{LineRange, Side};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditTarget {
    Range {
        path: String,
        side: Side,
        range: LineRange,
    },
    File {
        path: String,
    },
    Existing {
        id: String,
    },
}

#[derive(Clone, Debug)]
pub struct EditorState {
    pub target: EditTarget,
    pub title: String,
    pub text: TextArea,
}

/// A small multiline text buffer. Columns are counted in characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextArea {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

impl Default for TextArea {
    fn default() -> TextArea {
        TextArea::new("")
    }
}

fn byte_at(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map_or(line.len(), |(i, _)| i)
}

impl TextArea {
    pub fn new(text: &str) -> TextArea {
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let row = lines.len() - 1;
        let col = lines[row].chars().count();
        TextArea { lines, row, col }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_blank(&self) -> bool {
        self.lines.iter().all(|line| line.trim().is_empty())
    }

    fn len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    pub fn insert_char(&mut self, c: char) {
        let at = byte_at(&self.lines[self.row], self.col);
        self.lines[self.row].insert(at, c);
        self.col += 1;
    }

    pub fn newline(&mut self) {
        let at = byte_at(&self.lines[self.row], self.col);
        let rest = self.lines[self.row].split_off(at);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    /// Inserts pasted or typed text, normalizing line endings and dropping
    /// control characters.
    pub fn insert_str(&mut self, text: &str) {
        for c in text.replace("\r\n", "\n").replace('\r', "\n").chars() {
            match c {
                '\n' => self.newline(),
                '\t' => (0..4).for_each(|_| self.insert_char(' ')),
                c if text::is_unsafe(c) => {}
                c => self.insert_char(c),
            }
        }
    }

    fn backspace(&mut self) {
        if self.col > 0 {
            let at = byte_at(&self.lines[self.row], self.col - 1);
            self.lines[self.row].remove(at);
            self.col -= 1;
        } else if self.row > 0 {
            let line = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.len(self.row);
            self.lines[self.row].push_str(&line);
        }
    }

    fn delete(&mut self) {
        if self.col < self.len(self.row) {
            let at = byte_at(&self.lines[self.row], self.col);
            self.lines[self.row].remove(at);
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.len(self.row);
        }
    }

    fn right(&mut self) {
        if self.col < self.len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    fn vertical(&mut self, down: bool) {
        if down && self.row + 1 < self.lines.len() {
            self.row += 1;
        } else if !down && self.row > 0 {
            self.row -= 1;
        }
        self.col = self.col.min(self.len(self.row));
    }

    fn word_left(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        while self.col > 0 && chars[self.col - 1].is_whitespace() {
            self.col -= 1;
        }
        while self.col > 0 && !chars[self.col - 1].is_whitespace() {
            self.col -= 1;
        }
    }

    fn word_right(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        while self.col < chars.len() && chars[self.col].is_whitespace() {
            self.col += 1;
        }
        while self.col < chars.len() && !chars[self.col].is_whitespace() {
            self.col += 1;
        }
    }

    fn delete_word_back(&mut self) {
        let end = self.col;
        self.word_left();
        let (from, to) = (
            byte_at(&self.lines[self.row], self.col),
            byte_at(&self.lines[self.row], end),
        );
        self.lines[self.row].replace_range(from..to, "");
    }

    /// Applies a text-editing key. Returns false for keys it does not use.
    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Enter => self.newline(),
            KeyCode::Tab => self.insert_str("\t"),
            KeyCode::Backspace if alt || ctrl => self.delete_word_back(),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left if alt || ctrl => self.word_left(),
            KeyCode::Right if alt || ctrl => self.word_right(),
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Up => self.vertical(false),
            KeyCode::Down => self.vertical(true),
            KeyCode::Home => self.col = 0,
            KeyCode::End => self.col = self.len(self.row),
            KeyCode::Char('a') if ctrl => self.col = 0,
            KeyCode::Char('e') if ctrl => self.col = self.len(self.row),
            KeyCode::Char('w') if ctrl => self.delete_word_back(),
            KeyCode::Char('h') if ctrl => self.backspace(),
            KeyCode::Char('d') if ctrl => self.delete(),
            KeyCode::Char(c) if !ctrl && !alt => self.insert_char(c),
            _ => return false,
        }
        true
    }

    /// Soft-wrapped visual lines and the cursor's (row, column) among them.
    fn visual(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        let width = width.max(2);
        let mut out = Vec::new();
        let mut cursor = (0, 0);
        for (row, line) in self.lines.iter().enumerate() {
            let mut current = String::new();
            let mut used = 0;
            if row == self.row && self.col == 0 {
                cursor = (out.len(), 0);
            }
            for (index, c) in line.chars().enumerate() {
                let w = c.width().unwrap_or(0);
                if used + w > width {
                    out.push(std::mem::take(&mut current));
                    used = 0;
                }
                current.push(c);
                used += w;
                if row == self.row && index + 1 == self.col {
                    cursor = (out.len(), used);
                }
            }
            out.push(current);
        }
        if cursor.1 >= width {
            cursor = (cursor.0 + 1, 0);
            if cursor.0 >= out.len() {
                out.push(String::new());
            }
        }
        (out, cursor)
    }
}

pub fn height(body_height: u16) -> u16 {
    10.min(body_height.saturating_sub(3)).max(3)
}

/// Draws the editor into `area` and returns where the terminal cursor goes.
pub fn render(
    state: &EditorState,
    theme: &Theme,
    area: Rect,
    buf: &mut Buffer,
) -> Option<(u16, u16)> {
    if area.height < 2 || area.width < 4 {
        return None;
    }
    buf.set_style(area, Style::new().bg(theme.background).fg(theme.foreground));
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            buf[(x, y)].set_symbol(" ");
        }
    }
    let rule = "─".repeat(area.width as usize);
    put(
        buf,
        area,
        area.x,
        area.y,
        &rule,
        Style::new().fg(theme.border),
    );
    let title = text::truncate_left(
        &text::label(&state.title),
        area.width.saturating_sub(4) as usize,
    );
    put(
        buf,
        area,
        area.x + 1,
        area.y,
        &format!(" {title} "),
        Style::new().fg(theme.focus).add_modifier(Modifier::BOLD),
    );
    let width = area.width.saturating_sub(2) as usize;
    let rows = area.height as usize - 1;
    let (lines, (cursor_row, cursor_col)) = state.text.visual(width);
    let scroll = (cursor_row + 1).saturating_sub(rows);
    for (offset, line) in lines.iter().skip(scroll).take(rows).enumerate() {
        put(
            buf,
            area,
            area.x + 1,
            area.y + 1 + offset as u16,
            line,
            Style::new().fg(theme.foreground),
        );
    }
    Some((
        area.x + 1 + cursor_col as u16,
        area.y + 1 + (cursor_row - scroll) as u16,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(area: &mut TextArea, code: KeyCode) {
        area.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn edits_multiline_unicode_text() {
        let mut area = TextArea::default();
        area.insert_str("héllo wörld");
        press(&mut area, KeyCode::Enter);
        area.insert_str("第二行");
        assert_eq!(area.text(), "héllo wörld\n第二行");
        press(&mut area, KeyCode::Backspace);
        press(&mut area, KeyCode::Up);
        press(&mut area, KeyCode::Home);
        press(&mut area, KeyCode::Delete);
        assert_eq!(area.text(), "éllo wörld\n第二");
        press(&mut area, KeyCode::End);
        press(&mut area, KeyCode::Delete);
        assert_eq!(area.text(), "éllo wörld第二");
        area.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(area.text(), "éllo 第二");
    }

    #[test]
    fn pasted_text_is_normalized() {
        let mut area = TextArea::default();
        area.insert_str("one\r\ntwo\x1b[31m\tend");
        assert_eq!(area.text(), "one\ntwo[31m    end");
        assert!(!area.is_blank());
        assert!(TextArea::new("  \n ").is_blank());
    }

    #[test]
    fn wraps_long_lines_and_tracks_the_cursor() {
        let area = TextArea::new("abcdefgh\nxy");
        let (lines, cursor) = area.visual(5);
        assert_eq!(lines, ["abcde", "fgh", "xy"]);
        assert_eq!(cursor, (2, 2));
    }
}
