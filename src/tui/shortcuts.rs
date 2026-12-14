use super::{fill, put, text};
use crate::action::{Action, Context, KeyMap};
use crate::app::{App, Level, Modal};
use crate::document::RowKind;
use crate::tui::layout::Focus;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

fn hints(app: &App) -> Vec<(Action, &'static str)> {
    use Action::*;
    let mut hints = Vec::new();
    match &app.modal {
        Modal::Help { .. } => {
            return vec![
                (Cancel, "Close"),
                (MoveDown, "Scroll down"),
                (MoveUp, "Scroll up"),
            ];
        }
        Modal::ConfirmDelete { .. } => return vec![(Confirm, "Delete"), (Cancel, "Keep")],
        Modal::Editor(_) => {
            return vec![(Submit, "Save"), (Newline, "New line"), (Cancel, "Discard")];
        }
        Modal::Search(search) => {
            let confirm = match search.target {
                Focus::Viewer => "Next",
                Focus::Files => "Open",
                Focus::Comments => "Keep filter",
            };
            hints.push((Confirm, confirm));
            hints.extend([
                (PreviousResult, "Previous"),
                (NextResult, "Next"),
                (Cancel, "Clear"),
            ]);
            return hints;
        }
        Modal::None => {}
    }
    hints
}

fn panel_footer(app: &App, area: Rect, buf: &mut Buffer) {
    use Action::*;
    let focus = app.focus;
    let context = app.context();
    let view = &app.viewer;
    let node = app.files.selected_node();
    let row = view.rows.get(view.cursor);
    let source = row.is_some_and(|row| row.is_source());
    let selected = view.selection.is_some();
    let markers = view.comments_at_cursor(app.panel.selected.as_deref());
    let marker = markers
        .first()
        .filter(|_| view.comment_at_cursor().is_some() || !view.inline);
    let comment = app.selected_comment();
    let moving = app.moving.as_ref();
    let viewer = focus == Focus::Viewer;
    let files = focus == Focus::Files;
    let comments = focus == Focus::Comments;
    let placed =
        view.data.is_some() && moving.is_some_and(|c| c.anchor.is_none() || selected || source);
    let (comment_action, comment_label, can_comment) = match focus {
        Focus::Files => (FileComment, "Comment", node.is_some_and(|n| !n.is_dir)),
        Focus::Viewer => (
            AddComment,
            if marker.is_some() && !selected {
                "Edit"
            } else {
                "Comment"
            },
            selected || marker.is_some() || source,
        ),
        Focus::Comments => (Edit, "Edit", comment.is_some()),
    };
    let (enter_action, enter_label, can_enter) = match focus {
        Focus::Files => (
            Select,
            match node {
                Some(n) if n.is_dir && n.expanded => "Collapse",
                Some(n) if n.is_dir => "Expand",
                _ => "Open",
            },
            node.is_some(),
        ),
        Focus::Viewer => (
            ExpandContext,
            if marker.is_some_and(|m| view.is_expanded(m)) {
                "Fold"
            } else {
                "Expand"
            },
            row.is_some_and(|r| matches!(r.kind, RowKind::Fold { .. }))
                || view.comment_at_cursor().is_some(),
        ),
        Focus::Comments => (Jump, "Jump", comment.is_some()),
    };
    let resolved = if comments {
        comment.map(|c| !c.is_open())
    } else {
        marker.map(|m| m.resolved)
    };
    let review_context = if comments {
        Context::Comments
    } else {
        Context::Viewer
    };
    let tabs = if files { ToggleScope } else { NextView };
    let slots = [
        (13, context, comment_action, comment_label, can_comment),
        (12, context, Search, "Search", true),
        (
            13,
            Context::Viewer,
            SelectRange,
            if selected { "Deselect" } else { "Select" },
            viewer && (selected || source),
        ),
        (
            18,
            if files {
                Context::Files
            } else {
                Context::Viewer
            },
            tabs,
            "Cycle tabs",
            files || viewer && view.data.as_ref().is_some_and(|d| d.has_diff()),
        ),
        (17, context, enter_action, enter_label, can_enter),
        (
            17,
            review_context,
            Reattach,
            if moving.is_some() {
                "Attach here"
            } else {
                "Move"
            },
            comments && comment.is_some() || viewer && placed,
        ),
        (
            19,
            Context::Comments,
            ToggleResolved,
            if app.panel.show_resolved {
                "Hide resolved"
            } else {
                "Show resolved"
            },
            comments,
        ),
        (
            14,
            review_context,
            ToggleResolution,
            if resolved == Some(true) {
                "Reopen"
            } else {
                "Resolve"
            },
            !files && resolved.is_some(),
        ),
        (
            13,
            review_context,
            Delete,
            "Delete",
            !files && resolved.is_some(),
        ),
        (
            17,
            context,
            OpenEditor,
            "Open editor",
            if files {
                node.is_some_and(|n| !n.is_dir)
            } else {
                view.entry.is_some()
            },
        ),
        (
            16,
            Context::Viewer,
            FileComment,
            "Comment file",
            viewer && view.entry.is_some(),
        ),
        (
            16,
            context,
            Cancel,
            "Cancel",
            moving.is_some()
                || selected
                || comments && !app.panel.filter.is_empty()
                || viewer && view.inline && markers.iter().any(|m| view.is_expanded(m)),
        ),
    ];
    let pinned = area.right().saturating_sub(20).max(area.x);
    let mut x = area.x + 1;
    for (width, binding_context, action, label, active) in slots {
        if x + width > pinned {
            break;
        }
        if let Some(key) = app.keymap.hint(binding_context, action) {
            let cell = Rect::new(x, area.y, width, 1);
            draw_hint(app, cell, &key, label, active, buf);
        }
        x += width;
    }
    for (offset, action, label) in [(0, Help, "Help"), (10, Quit, "Quit")] {
        if let Some(key) = app.keymap.hint(context, action) {
            draw_hint(
                app,
                Rect::new(pinned + offset, area.y, 10, 1).intersection(area),
                &key,
                label,
                true,
                buf,
            );
        }
    }
}

fn draw_hint(app: &App, cell: Rect, key: &str, label: &str, active: bool, buf: &mut Buffer) {
    let theme = &app.theme;
    let label_style = Style::new().fg(theme.foreground);
    let key_style = if active {
        Style::new()
            .fg(theme.foreground)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme.muted).add_modifier(Modifier::DIM)
    };
    let badge = if cell.width < 10 {
        key.to_owned()
    } else {
        format!(" {key} ")
    };
    let end = put(buf, cell, cell.x, cell.y, &badge, key_style);
    if active {
        fill(
            buf,
            Rect::new(cell.x, cell.y, end.saturating_sub(cell.x), 1),
            theme.cursor,
        );
    }
    put(
        buf,
        cell,
        end + 1,
        cell.y,
        label,
        if active { label_style } else { key_style },
    );
}

/// Draws the footer and returns the cursor position of a text prompt.
pub(super) fn footer(app: &App, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
    let theme = &app.theme;
    let muted = Style::new().fg(theme.muted);
    let strong = Style::new().fg(theme.foreground);
    fill(buf, area, theme.surface);
    let (status, status_style) = match (&app.status, &app.save_error) {
        (Some(status), _) => (
            text::label(&status.text),
            Style::new().fg(match status.level {
                Level::Info => theme.foreground,
                Level::Warning => theme.warning,
                Level::Error => theme.error,
            }),
        ),
        (None, Some(error)) => (
            format!("Not saved: {}", text::label(error)),
            Style::new().fg(theme.error),
        ),
        (None, None) if matches!(app.modal, Modal::Editor(_)) && area.width >= 62 => {
            ("Unsaved draft".to_owned(), muted)
        }
        (None, None) if app.moving.is_some() => (String::new(), muted),
        (None, None) if matches!(app.modal, Modal::None) && area.width >= 120 => {
            ("All saved".to_owned(), muted)
        }
        (None, None) => (String::new(), muted),
    };
    let status_width = match app.modal {
        Modal::None => area.width.saturating_sub(132).min(14),
        Modal::Editor(_) => area.width / 3,
        _ => 0,
    };
    let status_x = area.right().saturating_sub(status_width);
    if status_width > 0 || matches!(app.modal, Modal::None) && !status.is_empty() {
        if text::width(&status) >= status_width as usize && area.y > buf.area.y + 1 {
            let band = Rect::new(area.x, area.y - 1, area.width, 1);
            let message = text::truncate(&status, area.width.saturating_sub(2) as usize);
            put(
                buf,
                band,
                band.x + 1,
                band.y,
                &format!(" {message} "),
                status_style,
            );
        } else {
            put(buf, area, status_x, area.y, &status, status_style);
        }
    }
    let left = Rect::new(
        area.x,
        area.y,
        status_x.saturating_sub(area.x + 2),
        area.height,
    );

    if matches!(app.modal, Modal::None) {
        panel_footer(app, left, buf);
        return None;
    }

    let mut x = area.x + 1;
    let mut cursor = None;
    match &app.modal {
        Modal::Search(search) => {
            x = put(buf, left, x, area.y, "/", Style::new().fg(theme.focus));
            let query_end = left.x + (left.width / 4).max(3);
            let query = text::truncate_left(
                &text::label(&search.query),
                query_end.saturating_sub(x + 1) as usize,
            );
            x = put(buf, left, x, area.y, &query, strong);
            cursor = Some((x, area.y));
            x = query_end;
            if let (Focus::Viewer, Some((at, total))) = (search.target, app.viewer.match_position())
            {
                let count = if total == 0 {
                    "no matches".to_owned()
                } else {
                    format!("{at}/{total}")
                };
                put(buf, left, x, area.y, &count, muted);
            }
            x += 12;
        }
        Modal::ConfirmDelete { id, .. } => {
            let prompt = if area.width >= 70 {
                format!("Delete {id}? This cannot be undone.  ")
            } else {
                format!("Delete {id}?  ")
            };
            x = put(
                buf,
                left,
                x,
                area.y,
                &prompt,
                Style::new().fg(theme.warning),
            );
        }
        _ => {}
    }
    let context = app.context();
    let mut keys: Vec<(String, &str)> = Vec::new();
    for (action, label) in hints(app) {
        let Some(key) = app.keymap.hint(context, action) else {
            continue;
        };
        if let Some((existing, _)) = keys.iter_mut().find(|(_, other)| *other == label) {
            existing.push('/');
            existing.push_str(&key);
        } else {
            keys.push((key, label));
        }
    }
    let compact = area.width < 55;
    let slot: u16 = if compact { 13 } else { 20 };
    for (index, (key, label)) in keys.iter().enumerate() {
        let start = x.saturating_add(index as u16 * slot);
        let width = slot;
        let cell = Rect::new(start, area.y, width, 1).intersection(left);
        if cell.width < 3 {
            continue;
        }
        let active = !(matches!(&app.modal, Modal::Search(search) if search.target == Focus::Files)
            && *label == "Open"
            && app.files.selected_node().is_none());
        draw_hint(app, cell, key, label, active, buf);
    }
    cursor
}

fn help_lines(keymap: &KeyMap, current: Context, width: usize) -> Vec<(String, String, bool)> {
    let mut order = vec![current, Context::Global];
    order.extend(
        Context::ALL
            .iter()
            .filter(|c| **c != current && **c != Context::Global),
    );
    let mut lines = Vec::new();
    for context in order {
        if !lines.is_empty() {
            lines.push((String::new(), String::new(), false));
        }
        for heading in text::wrap(context.title(), width.saturating_sub(3)) {
            lines.push((heading, String::new(), true));
        }
        for binding in keymap.bindings(context) {
            let keys: Vec<String> = binding.keys.iter().map(|key| key.label()).collect();
            let keys = if keys.is_empty() {
                "unbound".to_owned()
            } else {
                keys.join(", ")
            };
            let indent = help_indent(width);
            if width < 50 || text::width(&keys) + 3 > indent {
                for part in text::wrap(&keys, width.saturating_sub(3)) {
                    lines.push((part, String::new(), false));
                }
                for part in text::wrap(binding.help, width.saturating_sub(5)) {
                    lines.push((format!("  {part}"), String::new(), false));
                }
            } else {
                let mut keys = keys;
                for part in text::wrap(binding.help, width.saturating_sub(indent + 1)) {
                    lines.push((std::mem::take(&mut keys), part, false));
                }
            }
        }
    }
    lines
}

fn help_indent(width: usize) -> usize {
    (width / 3).clamp(10, 30)
}

pub(super) fn help(app: &App, scroll: usize, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    super::clear(buf, area, theme);
    let context = match app.focus {
        Focus::Files => Context::Files,
        Focus::Viewer => Context::Viewer,
        Focus::Comments => Context::Comments,
    };
    let lines = help_lines(&app.keymap, context, area.width as usize);
    let scroll = scroll.min(lines.len().saturating_sub(area.height as usize));
    for (offset, (left, right, heading)) in lines
        .iter()
        .skip(scroll)
        .take(area.height as usize)
        .enumerate()
    {
        let y = area.y + offset as u16;
        if *heading {
            put(
                buf,
                area,
                area.x + 2,
                y,
                left,
                Style::new().fg(theme.focus).add_modifier(Modifier::BOLD),
            );
        } else {
            put(
                buf,
                area,
                area.x + 2,
                y,
                left,
                Style::new().fg(theme.foreground),
            );
            put(
                buf,
                area,
                area.x + help_indent(area.width as usize) as u16,
                y,
                right,
                Style::new().fg(theme.muted),
            );
        }
    }
}
