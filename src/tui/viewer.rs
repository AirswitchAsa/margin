use super::comment_editor::{EditTarget, EditorState};
use super::text::{self, TAB_WIDTH};
use super::theme::Theme;
use super::{chip, fill, put};
use crate::document::{self, FileData, FileEntry, Pos, Row, RowKind, Span, ViewMode};
use crate::review::{LineRange, Side};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

pub const HEADER_ROWS: u16 = 2;
pub const MIN_SPLIT_WIDTH: u16 = 60;
pub const MAX_DRAFT_ROWS: usize = 12;
const SCROLL_MARGIN: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Diff,
    Split,
    File,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Diff, " Diff "),
    (Tab::Split, " Split "),
    (Tab::File, " File "),
];
const TABS_WIDTH: u16 = 19;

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

/// A comment shown in the file being viewed. `place` is `None` for a
/// comment on the whole file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub id: String,
    pub place: Option<(Side, LineRange)>,
    pub resolved: bool,
    pub body: String,
}

impl Marker {
    pub fn covers(&self, row: &Row) -> bool {
        self.place
            .is_some_and(|(side, range)| row.line_on(side).is_some_and(|l| range.contains(l)))
    }

    fn ends_at(&self, row: &Row) -> bool {
        self.place
            .is_some_and(|(side, range)| row.line_on(side) == Some(range.end_line))
    }

    fn label(&self) -> String {
        match self.place {
            None => "whole file".to_owned(),
            Some((side, range)) => format!(
                "{} {}{}",
                if range.start_line == range.end_line {
                    "line"
                } else {
                    "lines"
                },
                range.label(),
                if side == Side::Old { " (removed)" } else { "" }
            ),
        }
    }
}

/// Where the inline comment editor sits among the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Top,
    After(Pos),
    Replace(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub place: Place,
    pub height: usize,
}

/// One screen line of the document: a row across the full width, or an
/// old-side and a new-side row next to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Full(usize),
    Pair(Option<usize>, Option<usize>),
}

#[derive(Clone, Debug)]
pub struct ViewerState {
    pub entry: Option<FileEntry>,
    pub data: Option<Arc<FileData>>,
    pub mode: ViewMode,
    /// Logical rows in unified order, including comment rows.
    pub rows: Vec<Row>,
    /// Screen lines built from `rows`; `top` indexes into these.
    pub lines: Vec<Line>,
    pub row_line: Vec<usize>,
    /// Row index of the code cursor; independent of the scroll offset.
    pub cursor: usize,
    /// Other end of a range selection.
    pub selection: Option<usize>,
    pub top: usize,
    pub hscroll: usize,
    pub wrap: bool,
    /// Side-by-side diff requested, and whether it is in effect.
    pub split: bool,
    pub split_active: bool,
    /// Pane the cursor prefers on lines that have both sides.
    pub side: Side,
    pub reveal: Reveal,
    /// Folds opened by the user, keyed by their first new-side line.
    pub expanded: BTreeSet<u32>,
    pub search: Option<CodeSearch>,
    pub intraline: bool,
    pub loading: bool,
    /// Show comments between code lines.
    pub inline: bool,
    pub markers: Vec<Marker>,
    /// Comments the user expanded (true) or folded (false) by hand, kept
    /// separately for their open and resolved states.
    pub folds: HashMap<String, [Option<bool>; 2]>,
    pub draft: Option<Draft>,
}

fn synthetic(kind: RowKind, text: &str) -> Row {
    Row {
        kind,
        old: None,
        new: None,
        text: text.to_owned(),
        emphasis: Vec::new(),
    }
}

impl ViewerState {
    pub fn new(wrap: bool, intraline: bool) -> ViewerState {
        ViewerState {
            entry: None,
            data: None,
            mode: ViewMode::Diff,
            rows: Vec::new(),
            lines: Vec::new(),
            row_line: Vec::new(),
            cursor: 0,
            selection: None,
            top: 0,
            hscroll: 0,
            wrap,
            split: false,
            split_active: false,
            side: Side::New,
            reveal: Reveal::None,
            expanded: BTreeSet::new(),
            search: None,
            intraline,
            loading: false,
            inline: true,
            markers: Vec::new(),
            folds: HashMap::new(),
            draft: None,
        }
    }

    pub fn clear_rows(&mut self) {
        self.rows.clear();
        self.lines.clear();
        self.row_line.clear();
        self.selection = None;
    }

    pub fn path(&self) -> Option<&str> {
        self.entry.as_ref().map(|e| e.path.as_str())
    }

    /// Resolved comments start folded; a manual toggle wins.
    pub fn is_expanded(&self, marker: &Marker) -> bool {
        self.folds
            .get(&marker.id)
            .and_then(|choice| choice[usize::from(marker.resolved)])
            .unwrap_or(!marker.resolved)
    }

    pub fn set_expanded(&mut self, id: &str, expanded: bool) {
        if let Some(resolved) = self.marker(id).map(|marker| marker.resolved) {
            self.folds.entry(id.to_owned()).or_default()[usize::from(resolved)] = Some(expanded);
        }
    }

    pub fn marker(&self, id: &str) -> Option<&Marker> {
        self.markers.iter().find(|marker| marker.id == id)
    }

    pub fn comment_at_cursor(&self) -> Option<&str> {
        self.rows
            .get(self.cursor)
            .filter(|row| row.kind == RowKind::Comment)
            .map(|row| row.text.as_str())
    }

    pub fn find_comment(&self, id: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.kind == RowKind::Comment && row.text == id)
    }

    pub fn draft_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.kind == RowKind::Draft)
    }

    /// Adds comment rows below the last line they refer to, and the editor
    /// row where its target is.
    fn attach(&self, base: Vec<Row>) -> Vec<Row> {
        let place = self.draft.as_ref().map(|draft| &draft.place);
        let mut top: Vec<Row> = Vec::new();
        let mut after: HashMap<usize, Vec<Row>> = HashMap::new();
        let mut draft_placed = false;
        if self.inline {
            for marker in &self.markers {
                let owner = match marker.place {
                    None => None,
                    Some(_) => match base.iter().position(|row| marker.ends_at(row)) {
                        Some(owner) => Some(owner),
                        None => continue,
                    },
                };
                let row = if place == Some(&Place::Replace(marker.id.clone())) {
                    draft_placed = true;
                    synthetic(RowKind::Draft, "")
                } else {
                    synthetic(RowKind::Comment, &marker.id)
                };
                match owner {
                    None => top.push(row),
                    Some(owner) => after.entry(owner).or_default().push(row),
                }
            }
        }
        if let Some(Place::After(pos)) = place
            && let Some(owner) = base
                .iter()
                .position(|row| row.line_on(pos.side) == Some(pos.line))
        {
            after
                .entry(owner)
                .or_default()
                .push(synthetic(RowKind::Draft, ""));
            draft_placed = true;
        }
        if place.is_some() && !draft_placed {
            top.push(synthetic(RowKind::Draft, ""));
        }
        if top.is_empty() && after.is_empty() {
            return base;
        }
        let mut rows = top;
        for (index, row) in base.into_iter().enumerate() {
            rows.push(row);
            if let Some(extra) = after.remove(&index) {
                rows.extend(extra);
            }
        }
        rows
    }

    pub fn rebuild_rows(&mut self) {
        let base = match &self.data {
            Some(data) if data.note.is_none() => match self.mode {
                ViewMode::Diff => document::diff_rows(data, &self.expanded, self.intraline),
                ViewMode::Source => document::source_rows(data),
            },
            _ => Vec::new(),
        };
        self.rows = self.attach(base);
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        self.selection = None;
        self.relayout();
        if let Some(query) = self.search.as_ref().map(|s| s.query.clone()) {
            self.set_search(&query);
        }
    }

    /// Rebuilds rows, keeping the cursor, the selection and the scroll
    /// offset on the same logical lines.
    pub fn refresh_rows(&mut self) {
        let comment = self.comment_at_cursor().map(str::to_owned);
        let on_draft = self
            .rows
            .get(self.cursor)
            .is_some_and(|r| r.kind == RowKind::Draft);
        let pos = self.cursor_pos();
        let offset = self.cursor_line().saturating_sub(self.top);
        let selection = self
            .selection
            .and_then(|index| self.rows.get(index))
            .and_then(Row::pos);
        let reveal = self.reveal;
        self.rebuild_rows();
        let found = match comment {
            Some(id) => self.find_comment(&id),
            None if on_draft => self.draft_row(),
            None => None,
        };
        match (found, pos) {
            (Some(index), _) => self.cursor = index,
            (None, Some(pos)) => self.goto(pos, Reveal::None),
            (None, None) => {}
        }
        self.selection = selection.and_then(|pos| self.find_row(pos));
        self.reveal = reveal;
        self.top = self.cursor_line().saturating_sub(offset);
    }

    fn is_change(&self, index: usize) -> bool {
        matches!(
            self.rows.get(index).map(|r| r.kind),
            Some(RowKind::Addition | RowKind::Deletion)
        )
    }

    /// Pairs removed lines with the added lines that replace them when the
    /// diff is shown side by side. Comment rows stay below their line.
    fn relayout(&mut self) {
        let count = self.rows.len();
        let mut lines = Vec::with_capacity(count);
        let mut index = 0;
        while index < count {
            if !self.split_active || !self.is_change(index) {
                lines.push(Line::Full(index));
                index += 1;
                continue;
            }
            let mut old: Vec<Vec<usize>> = Vec::new();
            let mut new: Vec<Vec<usize>> = Vec::new();
            while index < count {
                match self.rows[index].kind {
                    RowKind::Deletion if new.is_empty() => old.push(vec![index]),
                    RowKind::Addition => new.push(vec![index]),
                    RowKind::Comment | RowKind::Draft => {
                        let group = if new.is_empty() { &mut old } else { &mut new };
                        group.last_mut().expect("a change row").push(index);
                    }
                    _ => break,
                }
                index += 1;
            }
            for at in 0..old.len().max(new.len()) {
                let (left, right) = (old.get(at), new.get(at));
                lines.push(Line::Pair(left.map(|g| g[0]), right.map(|g| g[0])));
                for group in [left, right].into_iter().flatten() {
                    lines.extend(group[1..].iter().map(|row| Line::Full(*row)));
                }
            }
        }
        self.row_line = vec![0; count];
        for (at, line) in lines.iter().enumerate() {
            match *line {
                Line::Full(row) => self.row_line[row] = at,
                Line::Pair(left, right) => {
                    for row in [left, right].into_iter().flatten() {
                        self.row_line[row] = at;
                    }
                }
            }
        }
        self.lines = lines;
    }

    pub fn set_split_active(&mut self, active: bool) {
        if self.split_active == active {
            return;
        }
        let top_row = self.lines.get(self.top).map(|line| match *line {
            Line::Full(row) => row,
            Line::Pair(left, right) => left.or(right).unwrap_or(0),
        });
        self.split_active = active;
        self.relayout();
        self.top = top_row.map_or(0, |row| self.row_line[row]);
        self.sync_side();
    }

    pub fn cursor_line(&self) -> usize {
        self.row_line.get(self.cursor).copied().unwrap_or(0)
    }

    /// The pane the cursor is in when the diff is shown side by side.
    pub fn active_side(&self) -> Side {
        match self.rows.get(self.cursor).map(|row| row.kind) {
            Some(RowKind::Deletion) => Side::Old,
            Some(RowKind::Addition) => Side::New,
            _ => self.side,
        }
    }

    fn sync_side(&mut self) {
        self.side = self.active_side();
    }

    /// Moves the cursor to the other pane of the current line. Returns
    /// false when there is nothing to move to.
    pub fn switch_pane(&mut self, side: Side) -> bool {
        if !self.split_active || self.active_side() == side {
            return false;
        }
        match self.lines.get(self.cursor_line()) {
            Some(Line::Pair(left, right)) => {
                let target = if side == Side::Old { *left } else { *right };
                let Some(target) = target else { return false };
                self.cursor = target;
            }
            Some(Line::Full(row)) if self.rows[*row].is_source() => {}
            _ => return false,
        }
        self.side = side;
        true
    }

    /// Logical position of the cursor. Between source rows it is the line a
    /// comment belongs to, or the line a fold or hunk header precedes.
    pub fn cursor_pos(&self) -> Option<Pos> {
        let row = self.rows.get(self.cursor)?;
        let before = || self.rows[..self.cursor].iter().rev().find_map(Row::pos);
        let after = || self.rows[self.cursor..].iter().find_map(Row::pos);
        match row.kind {
            RowKind::Comment | RowKind::Draft => before().or_else(after),
            _ => after().or_else(before),
        }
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
            self.side = pos.side;
            self.sync_side();
            self.reveal = reveal;
        }
    }

    pub fn set_mode(&mut self, mode: ViewMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.hscroll = 0;
        self.refresh_rows();
        self.reveal = Reveal::Nearest;
    }

    fn row_on_line(&self, line: usize) -> usize {
        match self.lines[line] {
            Line::Full(row) => row,
            Line::Pair(left, right) => match self.side {
                Side::Old => left.or(right),
                Side::New => right.or(left),
            }
            .unwrap_or(0),
        }
    }

    /// Moves by screen lines. While a range is being selected, comment
    /// rows are stepped over: they are not part of the source.
    pub fn move_cursor(&mut self, delta: isize) {
        if self.lines.is_empty() {
            return;
        }
        let last = self.lines.len() - 1;
        let mut line = self.cursor_line().saturating_add_signed(delta).min(last);
        let step = if delta < 0 { -1 } else { 1 };
        while self.selection.is_some()
            && !self.rows[self.row_on_line(line)].is_source()
            && line
                .checked_add_signed(step)
                .is_some_and(|next| next <= last)
        {
            line = line.saturating_add_signed(step);
        }
        self.cursor = self.row_on_line(line);
        self.reveal = Reveal::Nearest;
    }

    pub fn selection_bounds(&self) -> (usize, usize) {
        let other = self.selection.unwrap_or(self.cursor);
        (self.cursor.min(other), self.cursor.max(other))
    }

    /// Whether a row is part of the range selection. Side by side, only
    /// rows in the cursor's pane are.
    pub fn is_selected(&self, index: usize) -> bool {
        let (low, high) = self.selection_bounds();
        self.selection.is_some()
            && (low..=high).contains(&index)
            && (!self.split_active || self.rows[index].line_on(self.active_side()).is_some())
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
            self.sync_side();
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
            self.sync_side();
            self.reveal = Reveal::Nearest;
        }
        target.is_some()
    }

    /// Position of the cursor among the rows that contain a match, and the
    /// number of such rows.
    pub fn match_position(&self) -> Option<(usize, usize)> {
        let search = self.search.as_ref()?;
        let mut rows: Vec<usize> = search.matches.iter().map(|(row, _)| *row).collect();
        rows.dedup();
        let at = rows.iter().position(|row| *row == self.cursor);
        Some((at.map_or(0, |at| at + 1), rows.len()))
    }

    /// Moves to the start of the next or previous run of changed lines.
    pub fn step_hunk(&mut self, forward: bool) -> bool {
        let change_before = |index: usize| {
            self.rows[..index]
                .iter()
                .rev()
                .find(|row| !matches!(row.kind, RowKind::Comment | RowKind::Draft))
                .is_some_and(|row| matches!(row.kind, RowKind::Addition | RowKind::Deletion))
        };
        let starts = (0..self.rows.len()).filter(|i| self.is_change(*i) && !change_before(*i));
        let target = if forward {
            starts.clone().find(|i| *i > self.cursor)
        } else {
            starts.clone().rfind(|i| *i < self.cursor)
        };
        if let Some(index) = target {
            self.cursor = index;
            self.sync_side();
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

    /// Terminal rows a logical row occupies.
    pub fn row_height(&self, index: usize, m: &Metrics) -> usize {
        let row = &self.rows[index];
        match row.kind {
            RowKind::Comment => match self.marker(&row.text) {
                Some(marker) if self.is_expanded(marker) => {
                    1 + text::wrap(&marker.body, m.text_width()).len()
                }
                _ => 1,
            },
            RowKind::Draft => self.draft.as_ref().map_or(1, |draft| draft.height.max(1)),
            _ if self.wrap && row.is_source() => self
                .display_width(index)
                .div_ceil(m.code_width.max(1))
                .max(1),
            _ => 1,
        }
    }

    pub fn line_height(&self, line: usize, m: &Metrics) -> usize {
        match self.lines[line] {
            Line::Full(row) => self.row_height(row, m),
            Line::Pair(left, right) => [left, right]
                .into_iter()
                .flatten()
                .map(|row| self.row_height(row, m))
                .max()
                .unwrap_or(1),
        }
    }

    /// Clamps scroll state and, after a cursor move, brings the cursor back
    /// into view.
    pub fn clamp(&mut self, m: &Metrics) {
        let height = m.body.height as usize;
        let last_row = self.rows.len().saturating_sub(1);
        self.cursor = self.cursor.min(last_row);
        if let Some(other) = self.selection {
            self.selection = Some(other.min(last_row));
        }
        let last = self.lines.len().saturating_sub(1);
        self.top = self.top.min(last);
        let reveal = std::mem::replace(&mut self.reveal, Reveal::None);
        if self.rows.is_empty() || height == 0 || reveal == Reveal::None {
            return;
        }
        let at = self.cursor_line();
        if reveal == Reveal::Center {
            self.top = at.saturating_sub(height / 3);
        }
        let margin = SCROLL_MARGIN.min(height.saturating_sub(1) / 2);
        let mut top = self.top.min(at.saturating_sub(margin));
        let tall = |line: usize| self.line_height(line, m);
        let high = (at + margin).min(last);
        let mut first = high;
        let mut used = tall(high);
        while first > 0 && used + tall(first - 1) <= height {
            first -= 1;
            used += tall(first);
        }
        if first > top {
            top = first.min(at);
        }
        self.top = top;
    }

    /// The row drawn at a screen position.
    pub fn row_at(&self, m: &Metrics, x: u16, y: u16) -> Option<usize> {
        let mut offset = y.checked_sub(m.body.y)? as usize;
        for line in self.top..self.lines.len() {
            let tall = self.line_height(line, m);
            if offset < tall {
                return Some(match self.lines[line] {
                    Line::Full(row) => row,
                    Line::Pair(left, right) if x < m.body.x + m.pane_width => left.or(right)?,
                    Line::Pair(left, right) => right.or(left)?,
                });
            }
            offset -= tall;
        }
        self.rows.len().checked_sub(1)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub body: Rect,
    pub number_width: usize,
    pub split: bool,
    /// Columns before the code in a pane.
    pub gutter: u16,
    /// Code columns in a pane.
    pub code_width: usize,
    /// Width of a pane: the whole body, or half of it side by side.
    pub pane_width: u16,
    /// Where comment blocks start, and the columns they span.
    pub block_x: u16,
    pub block_width: usize,
}

impl Metrics {
    /// Columns available to comment text and to the inline editor.
    pub fn text_width(&self) -> usize {
        self.block_width.saturating_sub(2).max(1)
    }

    fn panes(&self) -> (Pane, Pane) {
        (
            Pane {
                x: self.body.x,
                width: self.pane_width,
                side: Some(Side::Old),
            },
            Pane {
                x: self.body.x + self.pane_width + 1,
                width: self.pane_width,
                side: Some(Side::New),
            },
        )
    }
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
    let split = state.split_active;
    let numbers = match (line_numbers, split, state.mode) {
        (false, _, _) => 0,
        (true, false, ViewMode::Diff) => number_width * 2 + 2,
        (true, _, _) => number_width + 1,
    };
    let gutter = 1 + numbers + 2;
    let pane_width = if split {
        area.width.saturating_sub(1) / 2
    } else {
        area.width
    };
    Metrics {
        body,
        number_width,
        split,
        gutter: gutter as u16,
        code_width: (pane_width as usize).saturating_sub(gutter + 3).max(1),
        pane_width,
        block_x: area.x + gutter as u16,
        block_width: (area.width as usize).saturating_sub(gutter + 3).max(4),
    }
}

fn tabs_x(area: Rect) -> u16 {
    (area.x + area.width).saturating_sub(TABS_WIDTH + 1)
}

/// The tab at column `x` of the header row.
pub fn tab_at(area: Rect, x: u16) -> Option<Tab> {
    let mut start = tabs_x(area);
    for (tab, label) in TABS {
        let end = start + label.len() as u16;
        if (start..end).contains(&x) {
            return Some(tab);
        }
        start = end;
    }
    None
}

#[derive(Clone, Copy)]
struct Pane {
    x: u16,
    width: u16,
    /// `None` when the pane shows both sides, as in a unified diff.
    side: Option<Side>,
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
    pub focused: bool,
    pub line_numbers: bool,
    /// Second header line: historical or deleted-content notices.
    pub notice: Option<String>,
    /// The comment selected in the Comments panel.
    pub selected: Option<&'a str>,
    pub hover: Option<(u16, u16)>,
    /// The comment being written, drawn in the editor row.
    pub editor: Option<&'a EditorState>,
}

impl View<'_> {
    fn hovered(&self, rect: Rect) -> bool {
        self.hover.is_some_and(|(x, y)| {
            x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
        })
    }

    fn header(&self, area: Rect, buf: &mut Buffer) {
        let state = self.state;
        let theme = self.theme;
        let muted = Style::new().fg(theme.muted);
        let tabs_x = tabs_x(area);
        let active = if self.focused {
            Style::new().fg(theme.focus).add_modifier(Modifier::BOLD)
        } else {
            Style::new()
                .fg(theme.foreground)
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
            let current = match (state.mode, state.split) {
                (ViewMode::Source, _) => Tab::File,
                (ViewMode::Diff, true) => Tab::Split,
                (ViewMode::Diff, false) => Tab::Diff,
            };
            let mut x = tabs_x;
            for (tab, label) in TABS {
                let hovered = self.hovered(Rect::new(x, area.y, label.len() as u16, 1));
                x = chip(
                    buf,
                    area,
                    (x, area.y),
                    label,
                    (tab == current, hovered, self.focused),
                    theme,
                );
            }
        }
        if let Some(notice) = &self.notice {
            let notice =
                text::truncate(&text::label(notice), area.width.saturating_sub(2) as usize);
            put(buf, area, area.x + 1, area.y + 1, &notice, muted);
        }
    }

    fn message(&self, body: Rect, y: u16, buf: &mut Buffer, message: &str) {
        let message = text::truncate(&text::label(message), body.width.saturating_sub(2) as usize);
        let x = body.x + (body.width.saturating_sub(text::width(&message) as u16)) / 2;
        put(buf, body, x, y, &message, Style::new().fg(self.theme.muted));
    }

    /// Draws the viewer and returns the terminal cursor position while a
    /// comment is being written.
    pub fn render(&self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        if area.height == 0 || area.width < 4 {
            return None;
        }
        self.header(area, buf);
        let state = self.state;
        let m = metrics(state, area, self.line_numbers);
        let body = m.body;
        if body.height == 0 {
            return None;
        }
        let bottom = body.y + body.height;
        let mut y = body.y;
        let mut cursor = None;
        if let Some(data) = &state.data {
            let (left, right) = m.panes();
            let whole = Pane {
                x: body.x,
                width: body.width,
                side: None,
            };
            for line in state.top..state.lines.len() {
                if y >= bottom {
                    break;
                }
                let height = state.line_height(line, &m).min((bottom - y) as usize) as u16;
                let rect = Rect::new(body.x, y, body.width, height);
                let pair = match state.lines[line] {
                    Line::Full(index) => match state.rows[index].kind {
                        RowKind::Comment => {
                            self.comment(index, &m, rect, buf);
                            None
                        }
                        RowKind::Draft => {
                            cursor = self.draft(&m, rect, buf);
                            None
                        }
                        RowKind::HunkHeader | RowKind::Fold { .. } => {
                            self.band(index, &m, rect, buf);
                            None
                        }
                        _ if m.split => Some((Some(index), Some(index))),
                        _ => {
                            self.code(whole, index, data, &m, rect, buf);
                            None
                        }
                    },
                    Line::Pair(old, new) => Some((old, new)),
                };
                if let Some(pair) = pair {
                    for (pane, index) in [(left, pair.0), (right, pair.1)] {
                        let rect = Rect::new(pane.x, y, pane.width, height);
                        match index {
                            Some(index) => self.code(pane, index, data, &m, rect, buf),
                            None => fill(
                                buf,
                                Rect::new(pane.x + 1, y, pane.width.saturating_sub(1), height),
                                self.theme.surface,
                            ),
                        }
                    }
                    for line in 0..height {
                        put(
                            buf,
                            body,
                            left.x + left.width,
                            y + line,
                            "│",
                            Style::new().fg(self.theme.border),
                        );
                    }
                }
                y += height;
            }
        }
        let message = match &state.data {
            None => match (&state.entry, state.loading) {
                (None, _) => Some("No file selected".to_owned()),
                (Some(_), true) => None,
                (Some(_), false) => Some("Nothing to display".to_owned()),
            },
            Some(data) => data.note.clone().or_else(|| {
                state.rows.iter().all(|row| !row.is_source()).then(|| {
                    match state.mode {
                        ViewMode::Diff => "No textual changes",
                        ViewMode::Source => "Empty file",
                    }
                    .to_owned()
                })
            }),
        };
        if let Some(message) = message {
            let at = (body.y + body.height / 3).max(y + 1);
            self.message(body, at, buf, &message);
        }
        cursor
    }

    fn bar(&self, x: u16, rect: Rect, buf: &mut Buffer) {
        let color = if self.focused {
            self.theme.focus
        } else {
            self.theme.muted
        };
        for line in 0..rect.height {
            put(buf, rect, x, rect.y + line, "▌", Style::new().fg(color));
        }
    }

    fn code(
        &self,
        pane: Pane,
        index: usize,
        data: &FileData,
        m: &Metrics,
        rect: Rect,
        buf: &mut Buffer,
    ) {
        let theme = self.theme;
        let state = self.state;
        let row = &state.rows[index];
        let y = rect.y;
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
        let in_pane = pane.side.is_none_or(|side| side == state.active_side());
        let is_cursor = index == state.cursor && in_pane;
        let targeted = self.editor.is_some_and(|editor| match &editor.target {
            EditTarget::Range { side, range, .. } => {
                row.line_on(*side).is_some_and(|line| range.contains(line))
                    && pane.side.is_none_or(|pane| pane == *side)
            }
            _ => false,
        });
        let selected = targeted || (state.is_selected(index) && in_pane);
        let code_x = pane.x + m.gutter;
        let tinted = Rect::new(
            code_x - 2,
            y,
            (pane.x + pane.width).saturating_sub(code_x - 1),
            rect.height,
        );
        let background = if selected && theme.selection != Color::Reset {
            theme.selection
        } else if is_cursor && self.focused && theme.cursor != Color::Reset {
            theme.cursor
        } else if self.hovered(rect) && theme.hover != Color::Reset {
            theme.hover
        } else if diff {
            tint
        } else {
            Color::Reset
        };
        fill(buf, tinted, background);
        if is_cursor || selected {
            self.bar(pane.x, rect, buf);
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
            let numbers = match (pane.side, diff) {
                (Some(Side::Old), _) => number(row.old),
                (Some(Side::New), _) => number(row.new),
                (None, true) => format!("{} {}", number(row.old), number(row.new)),
                (None, false) => number(row.new.or(row.old)),
            };
            put(buf, rect, pane.x + 1, y, &numbers, style);
        }
        put(buf, rect, code_x - 2, y, sign, Style::new().fg(sign_color));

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
            if line >= rect.height {
                break;
            }
            put(
                buf,
                rect,
                code_x + x as u16,
                y + line,
                &cell.text,
                cell.style,
            );
            x += cell.width;
        }

        let marker = state
            .markers
            .iter()
            .filter(|mk| mk.covers(row))
            .filter(|mk| {
                pane.side
                    .is_none_or(|side| mk.place.map(|p| p.0) == Some(side))
            })
            .max_by_key(|mk| (self.selected == Some(mk.id.as_str()), !mk.resolved));
        if let Some(marker) = marker {
            let first = marker
                .place
                .is_some_and(|(side, range)| row.line_on(side) == Some(range.start_line));
            let glyph = if first { "●" } else { "│" };
            let x = (pane.x + pane.width).saturating_sub(2);
            put(buf, rect, x, y, glyph, Style::new().fg(self.accent(marker)));
        }
    }

    fn accent(&self, marker: &Marker) -> Color {
        if self.selected == Some(marker.id.as_str()) {
            self.theme.comment_selected
        } else if marker.resolved {
            self.theme.comment_resolved
        } else {
            self.theme.comment_marker
        }
    }

    /// Background of a full-width row: the cursor, the pointer, or `rest`.
    fn row_background(&self, index: usize, rect: Rect, rest: Color) -> Color {
        let theme = self.theme;
        if index == self.state.cursor && self.focused && theme.cursor != Color::Reset {
            theme.cursor
        } else if self.hovered(rect) && theme.hover != Color::Reset {
            theme.hover
        } else {
            rest
        }
    }

    /// A hunk header or a run of folded lines.
    fn band(&self, index: usize, m: &Metrics, rect: Rect, buf: &mut Buffer) {
        let theme = self.theme;
        let state = self.state;
        let row = &state.rows[index];
        let inner = Rect::new(rect.x + 1, rect.y, rect.width.saturating_sub(2), 1);
        fill(buf, inner, self.row_background(index, rect, theme.surface));
        if index == state.cursor {
            self.bar(rect.x, rect, buf);
        }
        let style = Style::new().fg(theme.muted).add_modifier(Modifier::ITALIC);
        let RowKind::Fold { len } = row.kind else {
            let label = text::truncate(&text::label(&row.text), m.block_width);
            put(buf, inner, m.block_x, rect.y, &label, style);
            return;
        };
        let hidden = state
            .markers
            .iter()
            .filter(|marker| {
                marker.place.is_some_and(|(side, range)| {
                    let start = match side {
                        Side::Old => row.old,
                        Side::New => row.new,
                    };
                    start.is_some_and(|start| (start..start + len).contains(&range.end_line))
                })
            })
            .count();
        let x = put(
            buf,
            inner,
            m.block_x,
            rect.y,
            &format!("⋯ {}", row.text),
            style,
        );
        if hidden > 0 {
            let note = format!(
                " · {hidden} {}",
                if hidden == 1 { "comment" } else { "comments" }
            );
            put(
                buf,
                inner,
                x,
                rect.y,
                &note,
                Style::new().fg(theme.comment_marker),
            );
        }
    }

    /// Left edge and background shared by comment blocks and the editor.
    fn block(&self, m: &Metrics, rect: Rect, background: Color, edge: Color, buf: &mut Buffer) {
        let x = m.block_x.saturating_sub(2);
        let width = (rect.x + rect.width).saturating_sub(x + 1);
        fill(buf, Rect::new(x, rect.y, width, rect.height), background);
        for line in 0..rect.height {
            put(buf, rect, x, rect.y + line, "▎", Style::new().fg(edge));
        }
    }

    fn comment(&self, index: usize, m: &Metrics, rect: Rect, buf: &mut Buffer) {
        let theme = self.theme;
        let state = self.state;
        let Some(marker) = state.marker(&state.rows[index].text) else {
            return;
        };
        let accent = self.accent(marker);
        let background = self.row_background(index, rect, theme.surface);
        self.block(m, rect, background, accent, buf);
        if index == state.cursor {
            self.bar(rect.x, rect, buf);
        }
        let muted = Style::new().fg(theme.muted);
        let body = Style::new().fg(if marker.resolved {
            theme.comment_resolved
        } else {
            theme.foreground
        });
        let expanded = state.is_expanded(marker);
        let clip = Rect::new(
            m.block_x,
            rect.y,
            (m.block_width as u16).min((rect.x + rect.width).saturating_sub(m.block_x)),
            rect.height,
        );
        let glyph = if expanded { "▾ " } else { "▸ " };
        let x = put(buf, clip, m.block_x, rect.y, glyph, muted);
        let x = put(
            buf,
            clip,
            x,
            rect.y,
            &marker.id,
            Style::new().fg(accent).add_modifier(Modifier::BOLD),
        );
        let x = if marker.resolved {
            put(
                buf,
                clip,
                x + 2,
                rect.y,
                "resolved",
                Style::new().fg(theme.success),
            )
        } else {
            x
        };
        if !expanded {
            let room = (clip.x + clip.width).saturating_sub(x + 2) as usize;
            let preview = text::label(marker.body.lines().next().unwrap_or_default());
            put(
                buf,
                clip,
                x + 2,
                rect.y,
                &text::truncate(&preview, room),
                body,
            );
            return;
        }
        put(buf, clip, x + 2, rect.y, &marker.label(), muted);
        let lines = text::wrap(&marker.body, m.text_width());
        for (offset, line) in lines.iter().enumerate().take(rect.height as usize - 1) {
            put(
                buf,
                clip,
                m.block_x + 2,
                rect.y + 1 + offset as u16,
                line,
                body,
            );
        }
    }

    /// The inline comment editor. Returns where the terminal cursor goes.
    fn draft(&self, m: &Metrics, rect: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let theme = self.theme;
        let editor = self.editor?;
        let background = if theme.hover == Color::Reset {
            theme.surface
        } else {
            theme.hover
        };
        self.block(m, rect, background, theme.focus, buf);
        self.bar(rect.x, rect, buf);
        let x = m.block_x;
        let clip = Rect::new(
            x,
            rect.y,
            (rect.x + rect.width).saturating_sub(x + 1),
            rect.height,
        );
        let (lines, (cursor_row, cursor_col)) = editor.text.visual(m.text_width());
        if editor.text.is_empty() {
            let hint = text::truncate(&text::label(&editor.title), m.text_width());
            put(
                buf,
                clip,
                x,
                rect.y,
                &hint,
                Style::new().fg(theme.muted).add_modifier(Modifier::ITALIC),
            );
        }
        let rows = rect.height as usize;
        let scroll = (cursor_row + 1).saturating_sub(rows);
        for (offset, line) in lines.iter().skip(scroll).take(rows).enumerate() {
            put(
                buf,
                clip,
                x,
                rect.y + offset as u16,
                line,
                Style::new().fg(theme.foreground),
            );
        }
        Some((x + cursor_col as u16, rect.y + (cursor_row - scroll) as u16))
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

    fn sized(state: &ViewerState, width: u16, height: u16) -> Metrics {
        metrics(state, Rect::new(0, 0, width, height + HEADER_ROWS), true)
    }

    fn marker(id: &str, line: u32, resolved: bool) -> Marker {
        Marker {
            id: id.into(),
            place: Some((Side::New, LineRange::new(line, line))),
            resolved,
            body: "first\nsecond".into(),
        }
    }

    #[test]
    fn wrapping_changes_row_heights_but_not_positions() {
        let mut state = state();
        state.wrap = true;
        state.goto(new_pos(15), Reveal::Nearest);
        let narrow = sized(&state, 17, 10);
        assert_eq!(narrow.code_width, 5);
        assert_eq!(state.row_height(state.cursor, &narrow), 3);
        assert_eq!(state.row_height(state.cursor, &sized(&state, 80, 10)), 1);
        assert_eq!(state.cursor_pos(), Some(new_pos(15)));
    }

    #[test]
    fn revealing_the_cursor_scrolls_just_enough() {
        let mut state = state();
        state.set_mode(ViewMode::Source);
        let m = sized(&state, 80, 10);
        state.cursor = 20;
        state.reveal = Reveal::Nearest;
        state.clamp(&m);
        assert_eq!(state.top, 13);
        state.cursor = 5;
        state.reveal = Reveal::Nearest;
        state.clamp(&m);
        assert_eq!(state.top, 3);
        state.top = 25;
        state.clamp(&m);
        assert_eq!(state.top, 25);
    }

    #[test]
    fn comments_become_rows_below_their_line_and_fold() {
        let mut state = state();
        state.markers = vec![marker("c_01", 15, false), marker("c_02", 16, true)];
        state.refresh_rows();
        let kinds: Vec<(RowKind, &str)> = state
            .rows
            .iter()
            .filter(|row| matches!(row.kind, RowKind::Addition | RowKind::Comment))
            .map(|row| (row.kind, row.text.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (RowKind::Addition, "LINE fifteen"),
                (RowKind::Comment, "c_01"),
                (RowKind::Addition, "extra"),
                (RowKind::Comment, "c_02"),
            ]
        );
        let m = sized(&state, 80, 20);
        let open = state.find_comment("c_01").unwrap();
        let resolved = state.find_comment("c_02").unwrap();
        assert_eq!(state.row_height(open, &m), 3);
        assert_eq!(state.row_height(resolved, &m), 1);
        state.set_expanded("c_01", false);
        state.set_expanded("c_02", true);
        assert_eq!(state.row_height(open, &m), 1);
        assert_eq!(state.row_height(resolved, &m), 3);

        state.cursor = open;
        assert_eq!(state.cursor_pos(), Some(new_pos(15)));
        state.markers.remove(0);
        state.refresh_rows();
        assert_eq!(state.rows[state.cursor].text, "LINE fifteen");
    }

    #[test]
    fn comments_inside_folded_lines_are_not_rows() {
        let mut state = state();
        state.markers = vec![marker("c_01", 3, false)];
        state.refresh_rows();
        assert_eq!(state.find_comment("c_01"), None);
        state.goto(new_pos(3), Reveal::Nearest);
        assert!(state.find_comment("c_01").is_some());
    }

    #[test]
    fn side_by_side_pairs_removed_and_added_lines() {
        let mut state = state();
        state.markers = vec![marker("c_01", 15, false)];
        state.refresh_rows();
        state.set_split_active(true);
        let deleted = state
            .rows
            .iter()
            .position(|r| r.kind == RowKind::Deletion)
            .unwrap();
        let added = state.find_row(new_pos(15)).unwrap();
        let extra = state.find_row(new_pos(16)).unwrap();
        let comment = state.find_comment("c_01").unwrap();
        let line = state.row_line[deleted];
        assert_eq!(state.lines[line], Line::Pair(Some(deleted), Some(added)));
        assert_eq!(state.lines[line + 1], Line::Full(comment));
        assert_eq!(state.lines[line + 2], Line::Pair(None, Some(extra)));

        state.goto(new_pos(14), Reveal::Nearest);
        state.move_cursor(1);
        assert_eq!(state.cursor, added);
        assert!(state.switch_pane(Side::Old));
        assert_eq!(state.cursor, deleted);
        assert!(!state.switch_pane(Side::Old));
        state.move_cursor(2);
        assert_eq!(state.cursor, extra);
        assert_eq!(state.active_side(), Side::New);

        let m = sized(&state, 81, 20);
        assert!(m.split && m.pane_width == 40);
        state.top = line;
        assert_eq!(state.row_at(&m, 3, HEADER_ROWS), Some(deleted));
        assert_eq!(state.row_at(&m, 50, HEADER_ROWS), Some(added));

        state.set_split_active(false);
        assert_eq!(state.lines.len(), state.rows.len());
        assert_eq!(state.cursor, extra);
    }

    #[test]
    fn the_editor_row_sits_at_its_target() {
        let mut state = state();
        state.markers = vec![marker("c_01", 15, false)];
        state.draft = Some(Draft {
            place: Place::After(new_pos(14)),
            height: 2,
        });
        state.refresh_rows();
        let row = state.draft_row().unwrap();
        assert_eq!(state.rows[row - 1].text, "line 14");
        assert_eq!(state.row_height(row, &sized(&state, 80, 20)), 2);
        state.draft = Some(Draft {
            place: Place::Replace("c_01".into()),
            height: 1,
        });
        state.refresh_rows();
        assert_eq!(state.find_comment("c_01"), None);
        assert_eq!(
            state.rows[state.draft_row().unwrap() - 1].text,
            "LINE fifteen"
        );
        state.draft = Some(Draft {
            place: Place::Top,
            height: 1,
        });
        state.refresh_rows();
        assert_eq!(state.draft_row(), Some(0));
    }
}
