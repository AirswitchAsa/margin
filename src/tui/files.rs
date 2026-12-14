use super::text;
use super::theme::Theme;
use super::{Attention, bar, chip, fill, put};
use crate::git::{ChangedFile, Status};
use crate::review::{Comment, Side};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const HEADER_ROWS: u16 = 2;
const CHANGES_TAB: (u16, u16) = (0, 9);
const ALL_TAB: (u16, u16) = (9, 14);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub depth: usize,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub expanded: bool,
    pub status: Option<Status>,
    pub comments: usize,
}

#[derive(Clone, Debug, Default)]
pub struct FilesState {
    /// All Files rather than Changes.
    pub all: bool,
    pub collapsed: BTreeSet<String>,
    pub nodes: Vec<Node>,
    pub selected: usize,
    pub scroll: usize,
    /// Fuzzy query; while set, `nodes` is a flat ranked list.
    pub filter: Option<String>,
    pub reveal: bool,
}

#[derive(Default)]
struct Dir<'a> {
    dirs: BTreeMap<&'a str, Dir<'a>>,
    files: Vec<(&'a str, &'a str)>,
}

impl<'a> Dir<'a> {
    fn insert(&mut self, path: &'a str) {
        let mut dir = self;
        let mut rest = path;
        while let Some((head, tail)) = rest.split_once('/') {
            dir = dir.dirs.entry(head).or_default();
            rest = tail;
        }
        dir.files.push((rest, path));
    }

    fn comments(&self, counts: &HashMap<&str, usize>) -> usize {
        self.dirs
            .values()
            .map(|d| d.comments(counts))
            .sum::<usize>()
            + self
                .files
                .iter()
                .map(|(_, path)| counts.get(path).copied().unwrap_or(0))
                .sum::<usize>()
    }
}

struct Build<'a> {
    collapsed: &'a BTreeSet<String>,
    status: HashMap<&'a str, Status>,
    counts: HashMap<&'a str, usize>,
    nodes: Vec<Node>,
}

impl Build<'_> {
    fn file(&self, depth: usize, name: &str, path: &str) -> Node {
        Node {
            depth,
            name: name.to_owned(),
            path: path.to_owned(),
            is_dir: false,
            expanded: false,
            status: self.status.get(path).copied(),
            comments: self.counts.get(path).copied().unwrap_or(0),
        }
    }

    fn flatten(&mut self, dir: &Dir<'_>, prefix: &str, depth: usize) {
        for (name, sub) in &dir.dirs {
            let path = format!("{prefix}{name}");
            let expanded = !self.collapsed.contains(&path);
            self.nodes.push(Node {
                depth,
                name: (*name).to_owned(),
                path: path.clone(),
                is_dir: true,
                expanded,
                status: None,
                comments: sub.comments(&self.counts),
            });
            if expanded {
                self.flatten(sub, &format!("{path}/"), depth + 1);
            }
        }
        for (name, path) in &dir.files {
            let node = self.file(depth, name, path);
            self.nodes.push(node);
        }
    }
}

impl FilesState {
    pub fn selected_node(&self) -> Option<&Node> {
        self.nodes.get(self.selected)
    }

    pub fn rebuild(&mut self, changed: &[ChangedFile], all_files: &[String], comments: &[Comment]) {
        let keep = self.selected_node().map(|node| node.path.clone());
        let mut build = Build {
            collapsed: &self.collapsed,
            status: changed
                .iter()
                .map(|f| (f.path.as_str(), f.status))
                .collect(),
            counts: HashMap::new(),
            nodes: Vec::new(),
        };
        for comment in comments.iter().filter(|c| c.is_open()) {
            let old_side = comment.anchor.as_ref().is_some_and(|a| a.side == Side::Old);
            let path = changed
                .iter()
                .find(|f| old_side && f.old_path.as_deref() == Some(comment.path.as_str()))
                .map_or(comment.path.as_str(), |f| f.path.as_str());
            *build.counts.entry(path).or_default() += 1;
        }
        let mut paths: BTreeSet<&str> = changed.iter().map(|f| f.path.as_str()).collect();
        if self.all {
            paths.extend(all_files.iter().map(String::as_str));
        }
        match self.filter.as_deref() {
            Some(query) => {
                let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
                let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
                let ranked = pattern.match_list(paths.iter().copied(), &mut matcher);
                build.nodes = ranked
                    .into_iter()
                    .map(|(path, _)| build.file(0, path, path))
                    .collect();
            }
            None => {
                let mut root = Dir::default();
                for path in &paths {
                    root.insert(path);
                }
                build.flatten(&root, "", 0);
            }
        }
        self.nodes = build.nodes;
        self.selected = keep
            .and_then(|path| self.nodes.iter().position(|node| node.path == path))
            .unwrap_or(0)
            .min(self.nodes.len().saturating_sub(1));
    }

    /// Selects `path` if it is currently listed.
    pub fn select_path(&mut self, path: &str) -> bool {
        match self.nodes.iter().position(|n| !n.is_dir && n.path == path) {
            Some(index) => {
                self.selected = index;
                self.reveal = true;
                true
            }
            None => false,
        }
    }

    /// Expands every ancestor directory of `path`. The caller rebuilds.
    pub fn uncollapse(&mut self, path: &str) {
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() {
                self.collapsed.remove(&prefix);
                prefix.push('/');
            }
            prefix.push_str(part);
        }
    }

    pub fn move_by(&mut self, delta: isize) {
        let last = self.nodes.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
        self.reveal = true;
    }

    pub fn clamp(&mut self, height: usize) {
        let last = self.nodes.len().saturating_sub(1);
        self.selected = self.selected.min(last);
        if self.reveal && height > 0 {
            if self.selected < self.scroll {
                self.scroll = self.selected;
            } else if self.selected >= self.scroll + height {
                self.scroll = self.selected + 1 - height;
            }
        }
        self.reveal = false;
        self.scroll = self
            .scroll
            .min(self.nodes.len().saturating_sub(height.max(1)));
    }

    pub fn row_at(&self, area: Rect, y: u16) -> Option<usize> {
        let offset = y.checked_sub(area.y + HEADER_ROWS)? as usize;
        let index = self.scroll + offset;
        (index < self.nodes.len()).then_some(index)
    }
}

/// Whether a click at `x` on the header row hit the Changes or All tab.
pub fn tab_at(area: Rect, x: u16) -> Option<bool> {
    let x = x.checked_sub(area.x)?;
    if (CHANGES_TAB.0..CHANGES_TAB.1).contains(&x) {
        Some(false)
    } else if (ALL_TAB.0..ALL_TAB.1).contains(&x) {
        Some(true)
    } else {
        None
    }
}

fn status_style(status: Status, theme: &Theme) -> Style {
    Style::new().fg(match status {
        Status::Modified => theme.warning,
        Status::Added | Status::Untracked => theme.success,
        Status::Deleted => theme.error,
        Status::Renamed | Status::TypeChanged => theme.focus,
    })
}

pub fn render(
    state: &FilesState,
    open: Option<&str>,
    Attention { focused, hover }: Attention,
    theme: &Theme,
    area: Rect,
    buf: &mut Buffer,
) {
    let muted = Style::new().fg(theme.muted);
    let hover = hover.filter(|(x, _)| *x >= area.x && *x < area.x + area.width);
    for (label, tab, all) in [(" Changes ", CHANGES_TAB, false), (" All ", ALL_TAB, true)] {
        let hovered =
            hover.is_some_and(|(x, y)| y == area.y && (tab.0..tab.1).contains(&(x - area.x)));
        chip(
            buf,
            area,
            (area.x + tab.0, area.y),
            label,
            (state.all == all, hovered, focused),
            theme,
        );
    }

    let top = area.y + HEADER_ROWS;
    let height = area.height.saturating_sub(HEADER_ROWS) as usize;
    if state.nodes.is_empty() {
        let message = match (&state.filter, state.all) {
            (Some(_), _) => "No matching files",
            (None, false) => "No changes",
            (None, true) => "No files",
        };
        put(buf, area, area.x + 1, top, message, muted);
        return;
    }
    for (offset, node) in state
        .nodes
        .iter()
        .skip(state.scroll)
        .take(height)
        .enumerate()
    {
        let y = top + offset as u16;
        let selected = state.scroll + offset == state.selected;
        if selected {
            bar(buf, area, y, focused, theme);
        } else if hover.is_some_and(|(_, hy)| hy == y) {
            fill(buf, Rect::new(area.x, y, area.width, 1), theme.hover);
        }
        let mut right = String::new();
        if let Some(status) = node.status {
            right.push(status.code());
        }
        let count = (node.comments > 0 && (!node.is_dir || !node.expanded))
            .then(|| node.comments.to_string());
        let right_width = right.len() + count.as_ref().map_or(0, |c| c.len() + 1);
        let indent =
            (1 + node.depth * 2).min((area.width as usize).saturating_sub(right_width + 9).max(1));
        let glyph = match (node.is_dir, node.expanded) {
            (true, true) => "▾ ",
            (true, false) => "▸ ",
            (false, _) => "  ",
        };
        let available = (area.width as usize).saturating_sub(indent + 2 + right_width + 2);
        let mut style = if node.is_dir {
            muted
        } else {
            Style::new().fg(theme.foreground)
        };
        if open == Some(node.path.as_str()) && !node.is_dir {
            style = style.add_modifier(Modifier::BOLD);
        }
        let x = area.x + indent as u16;
        let x = put(buf, area, x, y, glyph, muted);
        let name = if node.depth == 0 && state.filter.is_some() {
            text::truncate_left(&text::label(&node.name), available)
        } else {
            text::truncate(&text::label(&node.name), available)
        };
        put(buf, area, x, y, &name, style);
        let mut x = area.x + area.width.saturating_sub(right_width as u16 + 1);
        if let Some(status) = node.status {
            x = put(buf, area, x, y, &right, status_style(status, theme)) + 1;
        }
        if let Some(count) = count {
            put(
                buf,
                area,
                x,
                y,
                &count,
                Style::new().fg(theme.comment_marker),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(path: &str, status: Status) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            old_path: None,
            status,
        }
    }

    fn names(state: &FilesState) -> Vec<String> {
        state
            .nodes
            .iter()
            .map(|n| format!("{}{}", "  ".repeat(n.depth), n.name))
            .collect()
    }

    #[test]
    fn builds_a_tree_with_directories_first() {
        let mut state = FilesState::default();
        let changes = [
            changed("src/tui/mod.rs", Status::Modified),
            changed("README.md", Status::Added),
            changed("src/lib.rs", Status::Deleted),
        ];
        state.rebuild(&changes, &[], &[]);
        assert_eq!(
            names(&state),
            ["src", "  tui", "    mod.rs", "  lib.rs", "README.md"]
        );
        assert_eq!(state.nodes[3].status, Some(Status::Deleted));
    }

    #[test]
    fn collapsing_hides_children_and_all_files_adds_unchanged_ones() {
        let mut state = FilesState::default();
        let changes = [changed("src/lib.rs", Status::Modified)];
        let all = [
            "Cargo.toml".to_owned(),
            "src/lib.rs".to_owned(),
            "src/main.rs".to_owned(),
        ];
        state.all = true;
        state.rebuild(&changes, &all, &[]);
        assert_eq!(
            names(&state),
            ["src", "  lib.rs", "  main.rs", "Cargo.toml"]
        );
        state.collapsed.insert("src".into());
        state.rebuild(&changes, &all, &[]);
        assert_eq!(names(&state), ["src", "Cargo.toml"]);
        state.uncollapse("src/main.rs");
        state.rebuild(&changes, &all, &[]);
        assert!(state.select_path("src/main.rs"));
        assert_eq!(state.selected, 2);
    }

    #[test]
    fn fuzzy_filter_ranks_matching_paths() {
        let mut state = FilesState {
            all: true,
            filter: Some("cach".into()),
            ..Default::default()
        };
        let all = [
            "src/cache.rs".to_owned(),
            "src/client.rs".to_owned(),
            "tests/cache.rs".to_owned(),
        ];
        state.rebuild(&[], &all, &[]);
        let paths: Vec<&str> = state.nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&"src/cache.rs") && paths.contains(&"tests/cache.rs"));
    }
}
