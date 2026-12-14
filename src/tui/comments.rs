use super::text;
use super::theme::Theme;
use super::{Attention, bar, fill, put};
use crate::review::{AnchorStatus, Comment, Side};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

pub const HEADER_ROWS: u16 = 2;
const EXCERPT_LINES: usize = 3;

#[derive(Clone, Debug, Default)]
pub struct CommentsState {
    pub selected: Option<String>,
    pub show_resolved: bool,
    pub filter: String,
    pub scroll: usize,
    pub reveal: bool,
}

impl CommentsState {
    /// Comments shown in the panel, in panel order.
    pub fn visible<'a>(&self, comments: &'a [Comment]) -> Vec<&'a Comment> {
        let needle = self.filter.to_lowercase();
        comments
            .iter()
            .filter(|c| self.show_resolved || c.is_open())
            .filter(|c| {
                needle.is_empty()
                    || c.body.to_lowercase().contains(&needle)
                    || c.path.to_lowercase().contains(&needle)
                    || c.id.contains(&needle)
            })
            .collect()
    }

    pub fn selected_index(&self, visible: &[&Comment]) -> Option<usize> {
        let id = self.selected.as_deref()?;
        visible.iter().position(|c| c.id == id)
    }
}

/// One rendered line of the panel and the comment it belongs to.
pub struct PanelLine {
    pub comment: Option<usize>,
    pub parts: Vec<(String, Style)>,
}

pub fn lines(
    visible: &[&Comment],
    selected: Option<usize>,
    width: usize,
    theme: &Theme,
) -> Vec<PanelLine> {
    let muted = Style::new().fg(theme.muted);
    let mut out = Vec::new();
    for (index, comment) in visible.iter().enumerate() {
        let resolved = !comment.is_open();
        let id_style = if selected == Some(index) {
            Style::new()
                .fg(theme.comment_selected)
                .add_modifier(Modifier::BOLD)
        } else if resolved {
            Style::new().fg(theme.comment_resolved)
        } else {
            Style::new().fg(theme.comment_marker)
        };
        let location = text::label(&comment.location());
        let room = width.saturating_sub(comment.id.len() + 1);
        out.push(PanelLine {
            comment: Some(index),
            parts: vec![
                (format!("{} ", comment.id), id_style),
                (
                    text::truncate_left(&location, room),
                    Style::new().fg(if resolved {
                        theme.comment_resolved
                    } else {
                        theme.foreground
                    }),
                ),
            ],
        });
        let mut tags: Vec<(String, Style)> = Vec::new();
        let mut tag = |text: String, style: Style| {
            if !tags.is_empty() {
                tags.push((" · ".to_owned(), muted));
            }
            tags.push((text, style));
        };
        if resolved {
            tag("resolved".to_owned(), Style::new().fg(theme.success));
        }
        if let Some(anchor) = &comment.anchor {
            if anchor.side == Side::Old {
                tag("old side".to_owned(), muted);
            }
            match anchor.status {
                AnchorStatus::Exact => {}
                AnchorStatus::Relocated if anchor.current == Some(anchor.original.range()) => {
                    tag("reindented".to_owned(), muted)
                }
                AnchorStatus::Relocated => tag(
                    format!("moved from {}", anchor.original.range().label()),
                    muted,
                ),
                AnchorStatus::Outdated => tag(
                    "outdated".to_owned(),
                    Style::new().fg(theme.comment_outdated),
                ),
            }
        }
        if !tags.is_empty() {
            out.push(PanelLine {
                comment: Some(index),
                parts: tags,
            });
        }
        if let Some(anchor) = comment.anchor.as_ref().filter(|_| comment.is_outdated()) {
            let excerpt: Vec<&str> = anchor.selected_text.split('\n').collect();
            let indent = excerpt
                .iter()
                .filter(|line| !line.trim().is_empty())
                .map(|line| line.len() - line.trim_start().len())
                .min()
                .unwrap_or(0);
            for line in excerpt.iter().take(EXCERPT_LINES) {
                let line = line.get(indent..).unwrap_or(line.trim_start()).trim_end();
                let shown = text::truncate(&text::label(line), width.saturating_sub(2));
                out.push(PanelLine {
                    comment: Some(index),
                    parts: vec![("│ ".to_owned(), muted), (shown, muted)],
                });
            }
        }
        let body = Style::new().fg(if resolved {
            theme.comment_resolved
        } else {
            theme.foreground
        });
        for line in text::wrap(&comment.body, width) {
            out.push(PanelLine {
                comment: Some(index),
                parts: vec![(line, body)],
            });
        }
        out.push(PanelLine {
            comment: None,
            parts: Vec::new(),
        });
    }
    out
}

pub fn text_width(area: Rect) -> usize {
    area.width.saturating_sub(2) as usize
}

/// Keeps the selected comment on screen after the selection moved.
pub fn clamp(
    state: &mut CommentsState,
    lines: &[PanelLine],
    selected: Option<usize>,
    height: usize,
) {
    if state.reveal
        && height > 0
        && let Some(index) = selected
    {
        let first = lines.iter().position(|l| l.comment == Some(index));
        let last = lines.iter().rposition(|l| l.comment == Some(index));
        if let (Some(first), Some(last)) = (first, last) {
            if first < state.scroll {
                state.scroll = first;
            } else if last >= state.scroll + height {
                state.scroll = (last + 1 - height).min(first);
            }
        }
    }
    state.reveal = false;
    state.scroll = state.scroll.min(lines.len().saturating_sub(height.max(1)));
}

pub fn comment_at(state: &CommentsState, lines: &[PanelLine], area: Rect, y: u16) -> Option<usize> {
    let offset = y.checked_sub(area.y + HEADER_ROWS)? as usize;
    lines.get(state.scroll + offset)?.comment
}

pub fn render(
    state: &CommentsState,
    visible: &[&Comment],
    counts: crate::review::export::Counts,
    Attention { focused, hover }: Attention,
    theme: &Theme,
    area: Rect,
    buf: &mut Buffer,
) {
    let muted = Style::new().fg(theme.muted);
    let title = if focused {
        Style::new().fg(theme.focus).add_modifier(Modifier::BOLD)
    } else {
        Style::new()
            .fg(theme.foreground)
            .add_modifier(Modifier::BOLD)
    };
    let x = put(buf, area, area.x + 1, area.y, "Comments", title);
    let mut summary = if state.show_resolved {
        format!("{} total", counts.open + counts.resolved)
    } else {
        format!("{} open", counts.open)
    };
    if !state.filter.is_empty() {
        summary = format!("/{}", text::label(&state.filter));
    }
    let room = (area.x + area.width).saturating_sub(x + 3) as usize;
    let summary = text::truncate(&summary, room);
    let sx = area.x + area.width.saturating_sub(text::width(&summary) as u16 + 1);
    put(buf, area, sx, area.y, &summary, muted);

    let top = area.y + HEADER_ROWS;
    let height = area.height.saturating_sub(HEADER_ROWS) as usize;
    if visible.is_empty() {
        let message = if !state.filter.is_empty() {
            "No matching comments"
        } else if counts.resolved > 0 {
            "No open comments"
        } else {
            "No comments yet"
        };
        put(buf, area, area.x + 1, top, message, muted);
        return;
    }
    let selected = state.selected_index(visible);
    let lines = lines(visible, selected, text_width(area), theme);
    let hovered = hover
        .filter(|(x, y)| {
            *x >= area.x && *x < area.x + area.width && *y >= top && *y < area.bottom()
        })
        .and_then(|(_, y)| lines.get(state.scroll + (y - top) as usize)?.comment);
    for (offset, line) in lines.iter().skip(state.scroll).take(height).enumerate() {
        let y = top + offset as u16;
        if line.comment.is_some() && line.comment == selected {
            bar(buf, area, y, focused, theme);
        } else if line.comment.is_some() && line.comment == hovered {
            fill(buf, Rect::new(area.x, y, area.width, 1), theme.hover);
        }
        let mut x = area.x + 1;
        for (part, style) in &line.parts {
            x = put(buf, area, x, y, part, *style);
        }
    }
}
