use super::{fill, put, text};
use crate::action::{Action, Context, KeyMap};
use crate::app::{App, Level, Modal};
use crate::document::{RowKind, ViewMode};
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
            if search.target != Focus::Files || app.files.selected_node().is_some() {
                hints.push((Confirm, confirm));
            }
            hints.extend([
                (PreviousResult, "Previous"),
                (NextResult, "Next"),
                (Cancel, "Clear"),
            ]);
            return hints;
        }
        Modal::None => {}
    }
    match app.focus {
        Focus::Files => {
            let node = app.files.selected_node();
            if let Some(node) = node {
                hints.push((
                    Select,
                    if !node.is_dir {
                        "Open"
                    } else if node.expanded {
                        "Collapse"
                    } else {
                        "Expand"
                    },
                ));
            }
            hints.extend([(ToggleScope, "Switch list"), (Search, "Search")]);
            if node.is_some_and(|n| !n.is_dir) {
                hints.extend([(FileComment, "Comment"), (OpenEditor, "Open editor")]);
            }
            hints.push((OpenProject, "Open folder"));
        }
        Focus::Comments => {
            if let Some(comment) = app.selected_comment() {
                if comment.is_outdated() {
                    hints.push((Reattach, "Move"));
                }
                hints.extend([
                    (Jump, "Jump"),
                    (Edit, "Edit"),
                    (
                        ToggleResolution,
                        if comment.is_open() {
                            "Resolve"
                        } else {
                            "Reopen"
                        },
                    ),
                    (Delete, "Delete"),
                ]);
                if !comment.is_outdated() {
                    hints.push((Reattach, "Move"));
                }
            }
            if !app.panel.filter.is_empty() && app.moving.is_none() {
                hints.push((Cancel, "Clear filter"));
            }
            hints.extend([
                (
                    ToggleResolved,
                    if app.panel.show_resolved {
                        "Hide resolved"
                    } else {
                        "Show resolved"
                    },
                ),
                (Search, "Search"),
            ]);
        }
        Focus::Viewer => {
            let view = &app.viewer;
            let row = view.rows.get(view.cursor);
            let markers = view.comments_at_cursor(app.panel.selected.as_deref());
            let fold = |expanded| if expanded { "Fold" } else { "Expand" };
            if let Some(comment) = &app.moving {
                if view.data.is_some()
                    && (comment.anchor.is_none()
                        || view.selection.is_some()
                        || row.is_some_and(|r| r.is_source()))
                {
                    hints.push((Reattach, "Attach here"));
                }
                hints.push((Cancel, "Cancel"));
                if comment.anchor.is_some() && row.is_some_and(|r| r.is_source()) {
                    hints.push((
                        SelectRange,
                        if view.selection.is_some() {
                            "Deselect"
                        } else {
                            "Select"
                        },
                    ));
                }
                hints.push((FocusFiles, "Files"));
            } else if view.selection.is_some() {
                hints.extend([(AddComment, "Comment"), (SelectRange, "Deselect")]);
            } else if let Some(marker) = markers
                .first()
                .filter(|_| view.comment_at_cursor().is_some() || !view.inline)
            {
                if view.inline {
                    hints.push((ExpandContext, fold(view.is_expanded(marker))));
                }
                hints.extend([
                    (AddComment, "Edit"),
                    (
                        ToggleResolution,
                        if marker.resolved { "Reopen" } else { "Resolve" },
                    ),
                    (Delete, "Delete"),
                ]);
            } else if row.is_some_and(|r| r.is_source()) {
                hints.extend([(AddComment, "Comment"), (SelectRange, "Select")]);
                if !markers.is_empty() {
                    hints.push((
                        ToggleComment,
                        fold(markers.iter().any(|m| view.is_expanded(m))),
                    ));
                }
            } else if row.is_some_and(|r| matches!(r.kind, RowKind::Fold { .. })) {
                hints.push((ExpandContext, "Expand"));
            } else if view.entry.is_some() {
                hints.push((FileComment, "Comment file"));
            }
            if view.inline && !view.markers.is_empty() {
                hints.push((
                    ToggleAllComments,
                    if view.markers.iter().any(|m| view.is_expanded(m)) {
                        "Fold all"
                    } else {
                        "Expand all"
                    },
                ));
            }
            if let Some(data) = &view.data {
                if data.has_diff() {
                    hints.push((
                        ToggleSource,
                        if view.mode == ViewMode::Diff {
                            "Show file"
                        } else if view.split
                            && app.layout().viewer.is_some_and(|area| app.split_fits(area))
                        {
                            "Show split"
                        } else {
                            "Show diff"
                        },
                    ));
                    if data.old.is_some() && data.new.is_some() {
                        hints.push((
                            ToggleSplit,
                            if view.mode == ViewMode::Diff && view.split {
                                "Unsplit"
                            } else {
                                "Split"
                            },
                        ));
                    }
                }
                hints.extend([(Search, "Search"), (OpenEditor, "Open editor")]);
            }
            hints.push((OpenProject, "Open folder"));
        }
    }
    if app.moving.is_some() && app.focus != Focus::Viewer {
        hints.insert(0, (Cancel, "Cancel move"));
    }
    if app.show_files || app.show_comments {
        let at = hints
            .iter()
            .position(|(action, _)| matches!(action, OpenEditor | OpenProject))
            .unwrap_or(hints.len());
        hints.insert(at, (FocusNext, "Next panel"));
    }
    hints.extend([(Help, "Help"), (Quit, "Quit")]);
    hints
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
    let status = if matches!(
        app.modal,
        Modal::ConfirmDelete { .. } | Modal::Help { .. } | Modal::Search(_)
    ) {
        String::new()
    } else {
        text::truncate(&status, area.width as usize / 2)
    };
    let status_x = (area.x + area.width).saturating_sub(text::width(&status) as u16 + 1);
    put(buf, area, status_x, area.y, &status, status_style);
    let left = Rect::new(
        area.x,
        area.y,
        status_x.saturating_sub(area.x + 2),
        area.height,
    );

    let mut x = area.x + 1;
    let mut cursor = None;
    match &app.modal {
        Modal::Search(search) => {
            x = put(buf, left, x, area.y, "/", Style::new().fg(theme.focus));
            let query = text::truncate_left(
                &text::label(&search.query),
                (left.width as usize / 2).max(4),
            );
            x = put(buf, left, x, area.y, &query, strong);
            cursor = Some((x, area.y));
            x += 2;
            if let (Focus::Viewer, Some((at, total))) = (search.target, app.viewer.match_position())
            {
                let count = if total == 0 {
                    "no matches".to_owned()
                } else {
                    format!("{at}/{total}")
                };
                x = put(buf, left, x, area.y, &count, muted) + 2;
            }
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
    let mut pinned = 0;
    for (action, label) in hints(app) {
        let Some(key) = app.keymap.hint(context, action) else {
            continue;
        };
        if matches!(action, Action::Quit | Action::Help) && app.moving.is_none() {
            pinned += 1;
        }
        if let Some((existing, _)) = keys.iter_mut().find(|(_, other)| *other == label) {
            existing.push('/');
            existing.push_str(&key);
        } else {
            keys.push((key, label));
        }
    }
    let hints = &keys;
    let compact = area.width < 55;
    let needed = |(key, label): &(String, &str)| {
        text::width(key) + text::width(label) + if compact { 3 } else { 5 }
    };
    let end = (left.x + left.width) as usize + 2;
    let reserved: usize = hints[hints.len() - pinned..].iter().map(needed).sum();
    let mut shown = Vec::new();
    let mut used = x as usize;
    for (index, hint) in hints.iter().enumerate() {
        let pin = index >= hints.len() - pinned;
        let budget = if pin {
            end
        } else {
            end.saturating_sub(reserved)
        };
        if used + needed(hint) > budget {
            continue;
        }
        used += needed(hint);
        shown.push(hint);
    }
    for (key, label) in shown {
        let key = if compact {
            key.to_owned()
        } else {
            format!(" {key} ")
        };
        let key_end = put(
            buf,
            left,
            x,
            area.y,
            &key,
            strong.add_modifier(Modifier::BOLD),
        );
        fill(
            buf,
            Rect::new(x, area.y, key_end.saturating_sub(x), 1),
            theme.cursor,
        );
        x = put(buf, left, key_end + 1, area.y, label, muted) + 2;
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
