use ratatui::layout::Rect;

pub const MIN_VIEWER: u16 = 40;
pub const MIN_PANEL: u16 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Files,
    Viewer,
    Comments,
}

#[derive(Clone, Copy, Debug)]
pub struct Panels {
    pub show_files: bool,
    pub show_comments: bool,
    pub files_width: Option<u16>,
    pub comments_width: Option<u16>,
    pub focus: Focus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub header: Rect,
    pub body: Rect,
    pub footer: Rect,
    pub files: Option<Rect>,
    pub viewer: Option<Rect>,
    pub comments: Option<Rect>,
    /// Columns holding the vertical separators, for mouse resizing.
    pub files_divider: Option<u16>,
    pub comments_divider: Option<u16>,
}

pub fn clamp_width(width: u16, total: u16) -> u16 {
    width.clamp(MIN_PANEL, (total / 2).max(MIN_PANEL))
}

/// Side panels default to roughly 20% and 25% of the terminal.
pub fn default_widths(total: u16) -> (u16, u16) {
    ((total / 5).clamp(20, 44), (total / 4).clamp(24, 56))
}

/// Splits the screen. The viewer keeps at least `MIN_VIEWER` columns: side
/// panels collapse to make room, the unfocused one first. When even one
/// panel cannot fit beside the viewer, a focused side panel takes the body.
pub fn compute(area: Rect, panels: Panels) -> Layout {
    let rows = area.height;
    let header = Rect::new(area.x, area.y, area.width, rows.min(1));
    let footer = Rect::new(
        area.x,
        area.y + rows.saturating_sub(1),
        area.width,
        rows.min(1),
    );
    let body = Rect::new(
        area.x,
        area.y + 2.min(rows),
        area.width,
        rows.saturating_sub(4),
    );
    let mut layout = Layout {
        header,
        body,
        footer,
        ..Layout::default()
    };
    if body.width == 0 || body.height == 0 {
        return layout;
    }
    let (default_files, default_comments) = default_widths(body.width);
    let files_width = clamp_width(panels.files_width.unwrap_or(default_files), body.width);
    let comments_width = clamp_width(
        panels.comments_width.unwrap_or(default_comments),
        body.width,
    );
    let needed = |files: bool, comments: bool| {
        MIN_VIEWER
            + if files { files_width + 1 } else { 0 }
            + if comments { comments_width + 1 } else { 0 }
    };
    let (mut files, mut comments) = (panels.show_files, panels.show_comments);
    if files && comments && needed(true, true) > body.width {
        if panels.focus == Focus::Comments {
            files = false;
        } else {
            comments = false;
        }
    }
    if needed(files, comments) > body.width {
        let focused_side = (files && panels.focus == Focus::Files)
            || (comments && panels.focus == Focus::Comments);
        if focused_side && body.width < MIN_VIEWER + MIN_PANEL + 1 {
            if files {
                layout.files = Some(body);
            } else {
                layout.comments = Some(body);
            }
            return layout;
        }
        if !focused_side {
            files = false;
            comments = false;
        }
    }
    let mut left = body.x;
    let mut right = body.x + body.width;
    if files {
        let width = files_width.min(body.width.saturating_sub(MIN_VIEWER + 1));
        layout.files = Some(Rect::new(left, body.y, width, body.height));
        layout.files_divider = Some(left + width);
        left += width + 1;
    }
    if comments {
        let width = comments_width.min((right - left).saturating_sub(MIN_VIEWER + 1));
        right -= width;
        layout.comments = Some(Rect::new(right, body.y, width, body.height));
        right -= 1;
        layout.comments_divider = Some(right);
    }
    layout.viewer = Some(Rect::new(left, body.y, right - left, body.height));
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panels(focus: Focus) -> Panels {
        Panels {
            show_files: true,
            show_comments: true,
            files_width: None,
            comments_width: None,
            focus,
        }
    }

    #[test]
    fn wide_terminals_show_three_panels() {
        let layout = compute(Rect::new(0, 0, 120, 40), panels(Focus::Viewer));
        let (files, viewer, comments) = (
            layout.files.unwrap(),
            layout.viewer.unwrap(),
            layout.comments.unwrap(),
        );
        assert_eq!(files.width, 24);
        assert_eq!(comments.width, 30);
        assert_eq!(viewer.x, 25);
        assert_eq!(viewer.width, 120 - 24 - 30 - 2);
        assert_eq!(layout.files_divider, Some(24));
        assert_eq!(layout.comments_divider, Some(89));
        assert_eq!((layout.body.y, layout.body.height), (2, 36));
    }

    #[test]
    fn narrow_terminals_collapse_side_panels_for_the_viewer() {
        let layout = compute(Rect::new(0, 0, 80, 24), panels(Focus::Viewer));
        assert!(layout.files.is_some() && layout.comments.is_none());
        let layout = compute(Rect::new(0, 0, 80, 24), panels(Focus::Comments));
        assert!(layout.files.is_none() && layout.comments.is_some());
        let layout = compute(Rect::new(0, 0, 50, 24), panels(Focus::Viewer));
        assert!(layout.files.is_none() && layout.comments.is_none());
        assert_eq!(layout.viewer.unwrap().width, 50);
    }

    #[test]
    fn a_focused_side_panel_takes_over_a_tiny_terminal() {
        let layout = compute(Rect::new(0, 0, 50, 24), panels(Focus::Files));
        assert_eq!(layout.files, Some(layout.body));
        assert!(layout.viewer.is_none());
    }

    #[test]
    fn configured_widths_are_respected() {
        let mut prefs = panels(Focus::Viewer);
        prefs.files_width = Some(28);
        prefs.comments_width = Some(36);
        let layout = compute(Rect::new(0, 0, 140, 30), prefs);
        assert_eq!(layout.files.unwrap().width, 28);
        assert_eq!(layout.comments.unwrap().width, 36);
    }
}
