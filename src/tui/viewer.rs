use super::put;
use super::text::{self, TAB_WIDTH};
use super::theme::Theme;
use crate::document::{self, FileData, FileEntry, Pos, Row, RowKind, Span, ViewMode};
use crate::review::{LineRange, Side};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

pub const HEADER_ROWS: u16 = 2;
const SCROLL_MARGIN: usize = 2;
const TABS: &str = "Diff  Source";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    None,
    Nearest,
    Center,
}

#[derive(Clone, Debug, Default)]
pub struct CodeSearch {
    pub query: String,
    pub matches: Vec<(usize, Range<usize>)>,
}

/// A comment that has a position in the file being viewed.
#[derive(Clone, Debug)]
pub struct Marker {
    pub id: String,
    pub side: Side,
    pub range: LineRange,
    pub resolved: bool,
    pub selected: bool,
    pub preview: String,
}

impl Marker {
    pub fn covers(&self, row: &Row) -> bool {
        row.line_on(self.side)
            .is_some_and(|l| self.range.contains(l))
    }
}

#[derive(Clone, Debug)]
pub struct ViewerState {
    pub entry: Option<FileEntry>,
    pub data: Option<Arc<FileData>>,
    pub mode: ViewMode,
    pub rows: Vec<Row>,
    /// Row index of the code cursor; independent of the scroll offset.
    pub cursor: usize,
    /// Other end of a range selection.
    pub selection: Option<usize>,
    pub top: usize,
    pub hscroll: usize,
    pub wrap: bool,
    pub reveal: Reveal,
    /// Folds opened by the user, keyed by their first new-side line.
    pub expanded: BTreeSet<u32>,
    pub search: Option<CodeSearch>,
    pub intraline: bool,
    pub loading: bool,
}

impl ViewerState {
    pub fn new(wrap: bool, intraline: bool) -> ViewerState {
        ViewerState {
            entry: None,
            data: None,
            mode: ViewMode::Diff,
            rows: Vec::new(),
            cursor: 0,
            selection: None,
            top: 0,
            hscroll: 0,
            wrap,
            reveal: Reveal::None,
            expanded: BTreeSet::new(),
            search: None,
            intraline,
            loading: false,
        }
    }

    pub fn path(&self) -> Option<&str> {
        self.entry.as_ref().map(|e| e.path.as_str())
    }

    pub fn rebuild_rows(&mut self) {
        self.rows = match &self.data {
            Some(data) if data.note.is_none() => match self.mode {
                ViewMode::Diff => document::diff_rows(data, &self.expanded, self.intraline),
                ViewMode::Source => document::source_rows(data),
            },
            _ => Vec::new(),
        };
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        self.selection = None;
        if let Some(query) = self.search.as_ref().map(|s| s.query.clone()) {
            self.set_search(&query);
        }
    }

    /// Logical position of the cursor, taken from the nearest source row.
    pub fn cursor_pos(&self) -> Option<Pos> {
        let after = self.rows.get(self.cursor..)?.iter().find_map(Row::pos);
        after.or_else(|| self.rows[..self.cursor].iter().rev().find_map(Row::pos))
    }

    pub fn find_row(&self, pos: Pos) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.line_on(pos.side) == Some(pos.line))
    }

    fn fold_containing(&self, pos: Pos) -> Option<u32> {
        self.rows.iter().find_map(|row| {
            let RowKind::Fold { len } = row.kind else {
                return None;
            };
            let start = match pos.side {
                Side::Old => row.old?,
                Side::New => row.new?,
            };
            (start..start + len).contains(&pos.line).then_some(row.new?)
        })
    }

    /// Moves the cursor to a logical position, opening a fold if the line is
    /// hidden and falling back to the closest line when it does not exist.
    pub fn goto(&mut self, pos: Pos, reveal: Reveal) {
        if self.find_row(pos).is_none()
            && let Some(fold) = self.fold_containing(pos)
        {
            self.expanded.insert(fold);
            self.rebuild_rows();
        }
        let mut pos = pos;
        if self.find_row(pos).is_none()
            && pos.side == Side::Old
            && let Some(data) = self.data.as_ref().filter(|d| d.new.is_some())
        {
            pos = Pos {
                side: Side::New,
                line: data.old_to_new(pos.line),
            };
        }
        let found = self.find_row(pos).or_else(|| {
            self.rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| Some((row.line_on(pos.side)?.abs_diff(pos.line), index)))
                .min()
                .map(|(_, index)| index)
        });
        if let Some(index) = found {
            self.cursor = index;
            self.reveal = reveal;
        }
    }

    pub fn set_mode(&mut self, mode: ViewMode) {
        if self.mode == mode {
            return;
        }
        let pos = self.cursor_pos();
        let offset = self.cursor.saturating_sub(self.top);
        self.mode = mode;
        self.hscroll = 0;
        self.rebuild_rows();
        if let Some(pos) = pos {
            self.goto(pos, Reveal::Nearest);
            self.top = self.cursor.saturating_sub(offset);
        }
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let last = self.rows.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(delta).min(last);
        self.reveal = Reveal::Nearest;
    }

    pub fn selection_bounds(&self) -> (usize, usize) {
        let other = self.selection.unwrap_or(self.cursor);
        (self.cursor.min(other), self.cursor.max(other))
    }

    /// Smart-case substring search over the visible document.
    pub fn set_search(&mut self, query: &str) {
        if query.is_empty() {
            self.search = None;
            return;
        }
        let sensitive = query.chars().any(char::is_uppercase);
        let needle = if sensitive {
            query.to_owned()
        } else {
            query.to_ascii_lowercase()
        };
        let mut matches = Vec::new();
        for (index, row) in self.rows.iter().enumerate().filter(|(_, r)| r.is_source()) {
            let haystack = if sensitive {
                std::borrow::Cow::Borrowed(row.text.as_str())
            } else {
                std::borrow::Cow::Owned(row.text.to_ascii_lowercase())
            };
            let mut from = 0;
            while let Some(found) = haystack[from..].find(&needle) {
                let start = from + found;
                matches.push((index, start..start + needle.len()));
                from = start + needle.len();
            }
        }
        self.search = Some(CodeSearch {
            query: query.to_owned(),
            matches,
        });
    }

    /// Jumps to the first match at or after `from`, wrapping around.
    pub fn match_from(&mut self, from: usize) -> bool {
        let Some(search) = &self.search else {
            return false;
        };
        let target = search
            .matches
            .iter()
            .find(|(row, _)| *row >= from)
            .or(search.matches.first())
            .map(|(row, _)| *row);
        if let Some(row) = target {
            self.cursor = row;
            self.reveal = Reveal::Nearest;
        }
        target.is_some()
    }

    pub fn step_match(&mut self, forward: bool) -> bool {
        let Some(search) = &self.search else {
            return false;
        };
        let rows = search.matches.iter().map(|(row, _)| *row);
        let target = if forward {
            rows.clone()
                .find(|row| *row > self.cursor)
                .or(rows.clone().next())
        } else {
            rows.clone()
                .rev()
                .find(|row| *row < self.cursor)
                .or(rows.clone().next_back())
        };
        if let Some(row) = target {
            self.cursor = row;
            self.reveal = Reveal::Nearest;
        }
        target.is_some()
    }

    fn is_change(&self, index: usize) -> bool {
        matches!(
            self.rows.get(index).map(|r| r.kind),
            Some(RowKind::Addition | RowKind::Deletion)
        )
    }

    /// Moves to the start of the next or previous run of changed lines.
    pub fn step_hunk(&mut self, forward: bool) -> bool {
        let starts = (0..self.rows.len())
            .filter(|i| self.is_change(*i) && (*i == 0 || !self.is_change(*i - 1)));
        let target = if forward {
            starts.clone().find(|i| *i > self.cursor)
        } else {
            starts.clone().rfind(|i| *i < self.cursor)
        };
        if let Some(index) = target {
            self.cursor = index;
            self.reveal = Reveal::Nearest;
        }
        target.is_some()
    }

    /// Opens the fold under the cursor, or the folds around the current hunk.
    pub fn expand_context(&mut self) -> bool {
        let fold_at = |index: usize| match self.rows.get(index) {
            Some(Row {
                kind: RowKind::Fold { .. },
                new: Some(new),
                ..
            }) => Some(*new),
            _ => None,
        };
        let mut folds: Vec<u32> = fold_at(self.cursor).into_iter().collect();
        if folds.is_empty() {
            let before = (0..self.cursor).rev().find_map(fold_at);
            let after = (self.cursor..self.rows.len()).find_map(fold_at);
            folds.extend(before.into_iter().chain(after));
        }
        if folds.is_empty() {
            return false;
        }
        let pos = self.cursor_pos();
        let on_fold = fold_at(self.cursor);
        self.expanded.extend(folds);
        self.rebuild_rows();
        match (on_fold, pos) {
            (Some(new), _) => self.goto(
                Pos {
                    side: Side::New,
                    line: new,
                },
                Reveal::Nearest,
            ),
            (None, Some(pos)) => self.goto(pos, Reveal::Nearest),
            _ => {}
        }
        true
    }

    fn display_width(&self, index: usize) -> usize {
        let mut col = 0;
        for c in self.rows[index].text.chars() {
            col += match c {
                '\t' => TAB_WIDTH - col % TAB_WIDTH,
                c if text::is_unsafe(c) => 1,
                c => c.width().unwrap_or(0),
            };
        }
        col
    }

    /// Terminal rows a logical row occupies, before inline previews.
    pub fn row_height(&self, index: usize, code_width: usize) -> usize {
        if !self.wrap || !self.rows[index].is_source() {
            return 1;
        }
        self.display_width(index).div_ceil(code_width.max(1)).max(1)
    }

    /// Clamps scroll state and, after a cursor move, brings the cursor back
    /// into view. `extra` reports inline preview lines below a row.
    pub fn clamp(&mut self, height: usize, code_width: usize, extra: &dyn Fn(usize) -> usize) {
        let last = self.rows.len().saturating_sub(1);
        self.cursor = self.cursor.min(last);
        self.top = self.top.min(last);
        if let Some(other) = self.selection {
            self.selection = Some(other.min(last));
        }
        let reveal = std::mem::replace(&mut self.reveal, Reveal::None);
        if self.rows.is_empty() || height == 0 {
            return;
        }
        match reveal {
            Reveal::None => {}
            Reveal::Center => self.top = self.cursor.saturating_sub(height / 3),
            Reveal::Nearest => {
                let margin = SCROLL_MARGIN.min(height.saturating_sub(1) / 2);
                let mut top = self.top.min(self.cursor.saturating_sub(margin));
                let tall = |index: usize| self.row_height(index, code_width) + extra(index);
                let high = (self.cursor + margin).min(last);
                let mut first = high;
                let mut used = tall(high);
                while first > 0 && used + tall(first - 1) <= height {
                    first -= 1;
                    used += tall(first);
                }
                if first > top {
                    top = first.min(self.cursor);
                }
                self.top = top;
            }
        }
    }

    pub fn row_at(
        &self,
        metrics: &Metrics,
        y: u16,
        extra: &dyn Fn(usize) -> usize,
    ) -> Option<usize> {
        let mut line = y.checked_sub(metrics.body.y)? as usize;
        for index in self.top..self.rows.len() {
            let tall = self.row_height(index, metrics.code_width) + extra(index);
            if line < tall {
                return Some(index);
            }
            line -= tall;
        }
        self.rows.len().checked_sub(1)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub body: Rect,
    pub number_width: usize,
    pub code_x: u16,
    pub code_width: usize,
    pub marker_x: u16,
}

pub fn metrics(state: &ViewerState, area: Rect, line_numbers: bool) -> Metrics {
    let body = Rect::new(
        area.x,
        area.y + HEADER_ROWS.min(area.height),
        area.width,
        area.height.saturating_sub(HEADER_ROWS),
    );
    let max_line = state
        .rows
        .iter()
        .rev()
        .take(64)
        .filter_map(|row| row.old.max(row.new))
        .max()
        .unwrap_or(0);
    let number_width = max_line.to_string().len().max(2);
    let numbers = match (line_numbers, state.mode) {
        (false, _) => 0,
        (true, ViewMode::Diff) => number_width * 2 + 2,
        (true, ViewMode::Source) => number_width + 1,
    };
    let gutter = 1 + numbers + 2;
    Metrics {
        body,
        number_width,
        code_x: area.x + gutter as u16,
        code_width: (area.width as usize).saturating_sub(gutter + 3).max(1),
        marker_x: area.x + area.width.saturating_sub(2),
    }
}

/// Column ranges of the Diff and Source tabs in the header row.
pub fn tab_at(area: Rect, x: u16) -> Option<ViewMode> {
    let start = (area.x + area.width).checked_sub(TABS.len() as u16 + 1)?;
    let offset = x.checked_sub(start)?;
    match offset {
        0..=3 => Some(ViewMode::Diff),
        6..=11 => Some(ViewMode::Source),
        _ => None,
    }
}

struct Cell {
    text: String,
    width: usize,
    style: Style,
}

fn in_ranges(ranges: &[Range<usize>], at: usize) -> bool {
    ranges.iter().any(|range| range.contains(&at))
}

fn over(style: Style, background: Color, fallback: Modifier) -> Style {
    if background == Color::Reset {
        style.add_modifier(fallback)
    } else {
        style.bg(background)
    }
}

fn cells(
    row: &Row,
    spans: &[Span],
    matches: &[Range<usize>],
    emphasis_bg: Color,
    theme: &Theme,
) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::with_capacity(row.text.len());
    let mut span = 0;
    let mut col = 0;
    for (at, c) in row.text.char_indices() {
        while span < spans.len() && spans[span].end as usize <= at {
            span += 1;
        }
        let slot = match spans.get(span) {
            Some(s) if (s.start as usize) <= at => s.slot as usize,
            _ => 0,
        };
        let mut style = Style::new().fg(theme.syntax[slot.min(theme.syntax.len() - 1)]);
        if in_ranges(&row.emphasis, at) {
            style = over(style, emphasis_bg, Modifier::BOLD);
        }
        if in_ranges(matches, at) {
            style = over(style, theme.search_match, Modifier::REVERSED);
        }
        if c == '\t' {
            for _ in 0..TAB_WIDTH - col % TAB_WIDTH {
                out.push(Cell {
                    text: " ".to_owned(),
                    width: 1,
                    style,
                });
                col += 1;
            }
            continue;
        }
        if text::is_unsafe(c) {
            out.push(Cell {
                text: "·".to_owned(),
                width: 1,
                style: style.fg(theme.muted),
            });
            col += 1;
            continue;
        }
        match c.width().unwrap_or(0) {
            0 => {
                if let Some(last) = out.last_mut() {
                    last.text.push(c);
                }
            }
            width => {
                out.push(Cell {
                    text: c.to_string(),
                    width,
                    style,
                });
                col += width;
            }
        }
    }
    out
}

pub struct View<'a> {
    pub state: &'a ViewerState,
    pub theme: &'a Theme,
    pub markers: &'a [Marker],
    pub focused: bool,
    pub line_numbers: bool,
    pub inline_comments: bool,
    /// Second header line: historical or deleted-content notices.
    pub notice: Option<String>,
}

impl View<'_> {
    /// Inline preview lines drawn below `index`.
    pub fn extra(&self, index: usize) -> usize {
        if !self.inline_comments {
            return 0;
        }
        let row = &self.state.rows[index];
        self.markers
            .iter()
            .filter(|m| row.line_on(m.side) == Some(m.range.end_line))
            .count()
    }

    fn header(&self, area: Rect, buf: &mut Buffer) {
        let state = self.state;
        let muted = Style::new().fg(self.theme.muted);
        let tabs_x = (area.x + area.width).saturating_sub(TABS.len() as u16 + 1);
        let active = if self.focused {
            Style::new()
                .fg(self.theme.focus)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new()
                .fg(self.theme.foreground)
                .add_modifier(Modifier::BOLD)
        };
        let title = match (
            &state.entry,
            state.data.as_ref().and_then(|d| d.old_path.as_ref()),
        ) {
            (Some(entry), Some(old)) => format!("{old} → {}", entry.path),
            (Some(entry), None) => entry.path.clone(),
            (None, _) => String::new(),
        };
        let room = (tabs_x.saturating_sub(area.x + 3)) as usize;
        let title = text::truncate_left(&text::label(&title), room);
        put(buf, area, area.x + 1, area.y, &title, active);
        if state.entry.is_some() {
            let (diff, source) = match state.mode {
                ViewMode::Diff => (active, muted),
                ViewMode::Source => (muted, active),
            };
            put(buf, area, tabs_x, area.y, "Diff", diff);
            put(buf, area, tabs_x + 6, area.y, "Source", source);
        }
        if let Some(notice) = &self.notice {
            let notice =
                text::truncate(&text::label(notice), area.width.saturating_sub(2) as usize);
            put(buf, area, area.x + 1, area.y + 1, &notice, muted);
        }
    }

    fn message(&self, body: Rect, buf: &mut Buffer, message: &str) {
        let message = text::truncate(&text::label(message), body.width.saturating_sub(2) as usize);
        let x = body.x + (body.width.saturating_sub(text::width(&message) as u16)) / 2;
        let y = body.y + body.height / 3;
        put(buf, body, x, y, &message, Style::new().fg(self.theme.muted));
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if area.height == 0 || area.width < 4 {
            return;
        }
        self.header(area, buf);
        let state = self.state;
        let metrics = metrics(state, area, self.line_numbers);
        let body = metrics.body;
        if body.height == 0 {
            return;
        }
        let Some(data) = &state.data else {
            let message = match (&state.entry, state.loading) {
                (None, _) => "No file selected",
                (Some(_), true) => "",
                (Some(_), false) => "Nothing to display",
            };
            self.message(body, buf, message);
            return;
        };
        if let Some(note) = &data.note {
            self.message(body, buf, note);
            return;
        }
        if state.rows.is_empty() {
            let message = match state.mode {
                ViewMode::Diff => "No textual changes",
                ViewMode::Source => "Empty file",
            };
            self.message(body, buf, message);
            return;
        }
        let (select_low, select_high) = state.selection_bounds();
        let selecting = state.selection.is_some();
        let mut y = body.y;
        let bottom = body.y + body.height;
        for index in state.top..state.rows.len() {
            if y >= bottom {
                break;
            }
            let row = &state.rows[index];
            let is_cursor = index == state.cursor;
            let selected = selecting && (select_low..=select_high).contains(&index);
            y = self.row(
                row, index, is_cursor, selected, data, &metrics, y, bottom, buf,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        row: &Row,
        index: usize,
        is_cursor: bool,
        selected: bool,
        data: &FileData,
        m: &Metrics,
        y: u16,
        bottom: u16,
        buf: &mut Buffer,
    ) -> u16 {
        let theme = self.theme;
        let state = self.state;
        let body = m.body;
        let muted = Style::new().fg(theme.muted);
        let diff = state.mode == ViewMode::Diff;
        let (tint, emphasis, sign, sign_color) = match row.kind {
            RowKind::Addition => (
                theme.diff_added_bg,
                theme.diff_added_emphasis,
                "+",
                theme.diff_added_fg,
            ),
            RowKind::Deletion => (
                theme.diff_deleted_bg,
                theme.diff_deleted_emphasis,
                "-",
                theme.diff_deleted_fg,
            ),
            _ => (Color::Reset, Color::Reset, " ", theme.muted),
        };
        let background = if selected && theme.selection != Color::Reset {
            theme.selection
        } else if is_cursor && self.focused && theme.cursor != Color::Reset {
            theme.cursor
        } else if diff {
            tint
        } else {
            Color::Reset
        };
        let height = state.row_height(index, m.code_width) as u16;
        let lines = height.min(bottom - y);
        if background != Color::Reset {
            let x = m.code_x.saturating_sub(2);
            let width = (body.x + body.width).saturating_sub(x + 1);
            buf.set_style(Rect::new(x, y, width, lines), Style::new().bg(background));
        }
        if is_cursor || selected {
            let color = if self.focused {
                theme.focus
            } else {
                theme.muted
            };
            for line in 0..lines {
                put(buf, body, body.x, y + line, "▌", Style::new().fg(color));
            }
        }
        if !row.is_source() {
            let label = match row.kind {
                RowKind::Fold { .. } => format!("⋯ {}", row.text),
                _ => row.text.clone(),
            };
            let label = text::truncate(&text::label(&label), m.code_width);
            put(
                buf,
                body,
                m.code_x,
                y,
                &label,
                muted.add_modifier(Modifier::ITALIC),
            );
            return y + 1;
        }
        if self.line_numbers {
            let width = m.number_width;
            let style = if is_cursor {
                Style::new().fg(theme.foreground)
            } else if diff && row.kind != RowKind::Context {
                Style::new().fg(sign_color)
            } else {
                muted
            };
            let number = |n: Option<u32>| match n {
                Some(n) => format!("{n:>width$}"),
                None => " ".repeat(width),
            };
            let numbers = if diff {
                format!("{} {}", number(row.old), number(row.new))
            } else {
                number(row.new.or(row.old))
            };
            put(buf, body, body.x + 1, y, &numbers, style);
        }
        put(
            buf,
            body,
            m.code_x - 2,
            y,
            sign,
            Style::new().fg(sign_color),
        );

        let snapshot = match (row.kind, row.new) {
            (RowKind::Deletion, _) | (_, None) => data.old.as_ref().zip(row.old),
            (_, Some(new)) => data.new.as_ref().zip(Some(new)),
        };
        let spans: &[Span] = snapshot
            .and_then(|(snapshot, line)| snapshot.spans.get(line as usize - 1))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let matches: Vec<Range<usize>> = state
            .search
            .iter()
            .flat_map(|s| s.matches.iter())
            .filter(|(at, _)| *at == index)
            .map(|(_, range)| range.clone())
            .collect();
        let cells = cells(row, spans, &matches, emphasis, theme);
        let start = if state.wrap { 0 } else { state.hscroll };
        let mut x = 0usize;
        let mut line = 0u16;
        let mut skipped = 0usize;
        for cell in &cells {
            if skipped < start {
                skipped += cell.width;
                continue;
            }
            if x + cell.width > m.code_width {
                if !state.wrap {
                    break;
                }
                line += 1;
                x = 0;
            }
            if line >= lines {
                break;
            }
            put(
                buf,
                body,
                m.code_x + x as u16,
                y + line,
                &cell.text,
                cell.style,
            );
            x += cell.width;
        }

        let marker = self
            .markers
            .iter()
            .filter(|mk| mk.covers(row))
            .max_by_key(|mk| (mk.selected, !mk.resolved));
        if let Some(marker) = marker {
            let first = row.line_on(marker.side) == Some(marker.range.start_line);
            let color = if marker.selected {
                theme.comment_selected
            } else if marker.resolved {
                theme.comment_resolved
            } else {
                theme.comment_marker
            };
            let glyph = if first { "●" } else { "│" };
            put(buf, body, m.marker_x, y, glyph, Style::new().fg(color));
        }
        let mut y = y + lines;
        if self.inline_comments {
            for marker in self
                .markers
                .iter()
                .filter(|mk| row.line_on(mk.side) == Some(mk.range.end_line))
            {
                if y >= bottom {
                    break;
                }
                let preview = format!("↳ {} {}", marker.id, marker.preview);
                let preview = text::truncate(&text::label(&preview), m.code_width);
                let color = if marker.resolved {
                    theme.comment_resolved
                } else {
                    theme.comment_marker
                };
                put(buf, body, m.code_x, y, &preview, Style::new().fg(color));
                y += 1;
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Snapshot;
    use crate::git::Status;
    use crate::git::diff::parse_unified;
    use crate::review::anchor;

    fn snapshot(text: &str) -> Snapshot {
        Snapshot {
            lines: anchor::split_lines(text),
            spans: Arc::new(Vec::new()),
            hash: anchor::content_hash(text.as_bytes()),
            revision: None,
        }
    }

    fn state() -> ViewerState {
        let old: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        let new = old.replace("line 15\n", "LINE fifteen\nextra\n");
        let diff = "@@ -14,3 +14,4 @@\n line 14\n-line 15\n+LINE fifteen\n+extra\n line 16\n";
        let mut state = ViewerState::new(false, true);
        state.data = Some(Arc::new(FileData {
            path: "f.txt".into(),
            old_path: None,
            status: Some(Status::Modified),
            old: Some(snapshot(&old)),
            new: Some(snapshot(&new)),
            hunks: parse_unified(diff).hunks,
            note: None,
        }));
        state.rebuild_rows();
        state
    }

    fn new_pos(line: u32) -> Pos {
        Pos {
            side: Side::New,
            line,
        }
    }

    #[test]
    fn switching_modes_preserves_the_logical_position() {
        let mut state = state();
        state.goto(new_pos(16), Reveal::Nearest);
        assert_eq!(state.rows[state.cursor].text, "extra");
        state.set_mode(ViewMode::Source);
        assert_eq!(state.rows.len(), 31);
        assert_eq!(state.cursor_pos(), Some(new_pos(16)));
        state.set_mode(ViewMode::Diff);
        assert_eq!(state.rows[state.cursor].text, "extra");
    }

    #[test]
    fn goto_expands_folds_that_hide_the_target() {
        let mut state = state();
        assert!(state.find_row(new_pos(3)).is_none());
        state.goto(new_pos(3), Reveal::Center);
        assert_eq!(state.rows[state.cursor].text, "line 3");
        assert_eq!(state.cursor_pos(), Some(new_pos(3)));
    }

    #[test]
    fn removed_lines_map_to_the_nearest_line_in_source_mode() {
        let mut state = state();
        let deleted = state
            .rows
            .iter()
            .position(|r| r.kind == RowKind::Deletion)
            .unwrap();
        state.cursor = deleted;
        assert_eq!(
            state.cursor_pos(),
            Some(Pos {
                side: Side::Old,
                line: 15
            })
        );
        state.set_mode(ViewMode::Source);
        assert_eq!(state.cursor_pos(), Some(new_pos(15)));
    }

    #[test]
    fn hunk_navigation_and_search_move_the_cursor() {
        let mut state = state();
        state.cursor = 0;
        assert!(state.step_hunk(true));
        assert_eq!(state.rows[state.cursor].kind, RowKind::Deletion);
        assert!(!state.step_hunk(true));
        state.set_search("line f");
        assert_eq!(state.search.as_ref().unwrap().matches.len(), 1);
        state.set_search("LINE 1");
        assert!(state.search.as_ref().unwrap().matches.is_empty());
        state.set_search("extra");
        assert!(state.match_from(0));
        assert_eq!(state.rows[state.cursor].text, "extra");
    }

    #[test]
    fn expanding_context_keeps_the_cursor_on_the_same_line() {
        let mut state = state();
        state.goto(new_pos(14), Reveal::Nearest);
        assert!(state.expand_context());
        assert_eq!(state.cursor_pos(), Some(new_pos(14)));
        assert!(
            state
                .rows
                .iter()
                .all(|r| !matches!(r.kind, RowKind::Fold { .. }))
        );
        assert!(!state.expand_context());
    }

    #[test]
    fn wrapping_changes_row_heights_but_not_positions() {
        let mut state = state();
        state.wrap = true;
        state.goto(new_pos(15), Reveal::Nearest);
        assert_eq!(state.row_height(state.cursor, 5), 3);
        assert_eq!(state.row_height(state.cursor, 80), 1);
        assert_eq!(state.cursor_pos(), Some(new_pos(15)));
    }

    #[test]
    fn revealing_the_cursor_scrolls_just_enough() {
        let mut state = state();
        state.set_mode(ViewMode::Source);
        state.cursor = 20;
        state.reveal = Reveal::Nearest;
        state.clamp(10, 80, &|_| 0);
        assert_eq!(state.top, 13);
        state.cursor = 5;
        state.reveal = Reveal::Nearest;
        state.clamp(10, 80, &|_| 0);
        assert_eq!(state.top, 3);
        state.top = 25;
        state.clamp(10, 80, &|_| 0);
        assert_eq!(state.top, 25);
    }
}
