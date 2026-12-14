use super::{Line, Marker, Metrics, Pane, TABS, Tab, ViewerState, metrics, tabs_x};
use crate::document::{FileData, Row, RowKind, Span, ViewMode};
use crate::review::Side;
use crate::tui::comment_editor::{EditTarget, EditorState};
use crate::tui::text::{self, TAB_WIDTH};
use crate::tui::theme::Theme;
use crate::tui::{chip, fill, put};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::ops::Range;
use unicode_width::UnicodeWidthChar;

struct Cell {
    text: String,
    width: usize,
    style: Style,
}

fn in_ranges(ranges: &[Range<usize>], at: usize) -> bool {
    ranges
        .get(ranges.partition_point(|range| range.end <= at))
        .is_some_and(|range| range.contains(&at))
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
            style = over(
                style.fg(theme.foreground),
                theme.search_match,
                Modifier::REVERSED,
            );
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
        let (room, y) = if room < 8 && self.notice.is_none() {
            (area.width.saturating_sub(2) as usize, area.y + 1)
        } else {
            (room, area.y)
        };
        let title = text::truncate_left(&text::label(&title), room);
        put(buf, area, area.x + 1, y, &title, active);
        if state.entry.is_some() {
            let current = match (state.mode, state.split_active) {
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
        } else if diff && tint != Color::Reset {
            if is_cursor && self.focused {
                fill(
                    buf,
                    Rect::new(pane.x, y, m.gutter - 2, rect.height),
                    theme.cursor,
                );
            } else if self.hovered(rect) {
                fill(
                    buf,
                    Rect::new(pane.x, y, m.gutter - 2, rect.height),
                    theme.hover,
                );
            }
            tint
        } else if is_cursor && self.focused && theme.cursor != Color::Reset {
            theme.cursor
        } else if self.hovered(rect) && theme.hover != Color::Reset {
            theme.hover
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
        let matches = state
            .search
            .as_ref()
            .and_then(|s| {
                let at = s
                    .matches
                    .binary_search_by_key(&index, |(row, _)| *row)
                    .ok()?;
                Some(s.matches[at].1.as_slice())
            })
            .unwrap_or_default();
        let cells = cells(row, spans, matches, emphasis, theme);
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
            .markers_on(row, pane.side)
            .min_by_key(|m| m.priority(self.selected));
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
        let width = (rect.x + rect.width).saturating_sub(x);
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
        let background = theme.cursor;
        self.block(m, rect, background, theme.focus, buf);
        self.bar(rect.x, rect, buf);
        let x = m.block_x + 2;
        let clip = Rect::new(
            x,
            rect.y,
            (rect.x + rect.width).saturating_sub(x + 1),
            rect.height,
        );
        let (lines, (cursor_row, cursor_col)) = editor.text.visual(m.text_width());
        if editor.text.is_empty() {
            let hint = text::truncate("Write a comment…", m.text_width());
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
