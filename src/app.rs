mod loader;
use loader::Request;
pub use loader::{Loader, Msg, Scan, scan};

use crate::action::{Action, Context, Key, KeyMap};
use crate::config::Config;

use crate::document::{self, FileData, FileEntry, Pos, ViewMode, selection};
use crate::editor::{self, EditorCommand};
use crate::git::{ChangedFile, Repo, Scope, ScopeSpec, diff, files};
use crate::review::anchor::{self, NewAnchor};
use crate::review::{self, Anchor, Comment, LineRange, Resolution, Session, Side, Store, UiState};
use crate::tui::comment_editor::{EditTarget, EditorState, TextArea};
use crate::tui::comments::{self, CommentsState};
use crate::tui::files::{self as files_panel, FilesState};
use crate::tui::layout::{self, Focus, Layout, Panels};
use crate::tui::text;
use crate::tui::theme::Theme;
use crate::tui::viewer::{self, Draft, Marker, Place, Reveal, Tab, ViewerState};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use std::sync::Arc;

use std::time::{Duration, Instant};

const SCAN_DEBOUNCE: Duration = Duration::from_millis(200);
const UI_SAVE_DELAY: Duration = Duration::from_millis(800);
const WHEEL_LINES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

pub struct StatusLine {
    pub text: String,
    pub level: Level,
    until: Instant,
}

pub struct SearchState {
    pub target: Focus,
    pub query: String,
    origin: (usize, usize),
}

pub enum Modal {
    None,
    Editor(EditorState),
    Search(SearchState),
    ConfirmDelete { id: String, original: String },
    Help { scroll: usize },
}

/// What should happen once a requested file has loaded.
struct OpenIntent {
    target: Option<Pos>,
    mode: Option<ViewMode>,
}

enum Drag {
    FilesDivider,
    CommentsDivider,
    Select(usize),
}

pub struct App {
    pub repo: Repo,
    pub config: Config,
    pub theme: Theme,
    pub keymap: KeyMap,
    pub store: Store,
    pub scope: Scope,
    pub session: Session,
    pub changed: Vec<ChangedFile>,
    pub all_files: Vec<String>,
    pub comments: Vec<Comment>,
    pub files: FilesState,
    pub viewer: ViewerState,
    pub panel: CommentsState,
    pub focus: Focus,
    pub show_files: bool,
    pub show_comments: bool,
    pub files_width: Option<u16>,
    pub comments_width: Option<u16>,
    pub modal: Modal,
    pub moving: Option<Comment>,
    pub status: Option<StatusLine>,
    /// Set while the last write of review data failed.
    pub save_error: Option<String>,
    pub size: Rect,
    pub quit: bool,
    pub dirty: bool,
    /// Last known pointer position, for hover highlights.
    pub hover: Option<(u16, u16)>,
    source_default: bool,
    loader: Loader,
    scan_seq: u64,
    file_seq: u64,
    pending_open: Option<OpenIntent>,
    scan_due: Option<Instant>,
    refresh_after_draft: bool,
    ui_due: Option<Instant>,
    ui_locked: bool,
    drag: Option<Drag>,
    terminal_editor: Option<EditorCommand>,
}

impl App {
    pub fn new(
        repo: Repo,
        config: Config,
        theme: Theme,
        keymap: KeyMap,
        spec: &ScopeSpec,
        source: bool,
        loader: Loader,
    ) -> Result<App> {
        let store = Store::new(&repo);
        let first = scan(&repo, spec)?;
        let session = review::open_session(&store, &repo, &first.scope)?;
        let (ui, ui_locked) = match store.load_ui() {
            Ok(ui) => (ui, false),
            Err(_) => (UiState::default(), true),
        };
        let mut app = App {
            files: FilesState {
                all: source || ui.all_files || first.changed.is_empty(),
                collapsed: ui.collapsed_dirs.iter().cloned().collect(),
                ..FilesState::default()
            },
            viewer: ViewerState {
                split: ui.split.unwrap_or(config.diff.split),
                inline: config.ui.inline_comments,
                ..ViewerState::new(
                    ui.wrap.unwrap_or(config.ui.wrap_lines),
                    config.diff.intraline_highlighting,
                )
            },
            panel: CommentsState {
                show_resolved: ui.show_resolved,
                ..CommentsState::default()
            },
            focus: Focus::Viewer,
            show_files: ui.show_files.unwrap_or(config.ui.show_files),
            show_comments: ui.show_comments.unwrap_or(config.ui.show_comments),
            files_width: ui.file_panel_width.or(config.ui.file_panel_width),
            comments_width: ui.comment_panel_width.or(config.ui.comment_panel_width),
            modal: Modal::None,
            moving: None,
            status: None,
            save_error: None,
            size: Rect::new(0, 0, 120, 40),
            quit: false,
            dirty: true,
            hover: None,
            source_default: source,
            loader,
            scan_seq: 0,
            file_seq: 0,
            pending_open: None,
            scan_due: None,
            refresh_after_draft: false,
            ui_due: None,
            ui_locked,
            drag: None,
            terminal_editor: None,
            scope: first.scope,
            changed: first.changed,
            all_files: first.all_files,
            comments: Vec::new(),
            repo,
            config,
            theme,
            keymap,
            store,
            session,
        };
        if ui_locked {
            app.warn("ui-state.json is malformed; interface preferences will not be saved");
        }
        app.sync_comments();
        app.rebuild_files();
        let remembered = ui
            .selected_file
            .map(|path| {
                let previous = app.session.rename_sources.get(&path).map(String::as_str);
                files::renamed_path(&path, previous, &app.changed).to_owned()
            })
            .filter(|path| app.path_exists(path));
        let (path, target, mode) = match remembered {
            Some(path) => {
                if !app.files.select_path(&path) {
                    app.reveal_in_files(&path);
                }
                let target = ui
                    .cursor_side
                    .zip(ui.cursor_line)
                    .map(|(side, line)| Pos { side, line });
                let mode = ui.source_mode.then_some(ViewMode::Source);
                (Some(path), target, mode)
            }
            None => {
                let first = app.files.nodes.iter().position(|node| !node.is_dir);
                app.files.selected = first.unwrap_or(0);
                (
                    first.map(|index| app.files.nodes[index].path.clone()),
                    None,
                    None,
                )
            }
        };
        if let Some(path) = path {
            app.open_path(&path, target, mode);
        }
        app.pump();
        Ok(app)
    }

    // ---- status -----------------------------------------------------

    fn set_status(&mut self, text: impl Into<String>, level: Level) {
        let seconds = if level == Level::Info { 4 } else { 8 };
        self.status = Some(StatusLine {
            text: text.into(),
            level,
            until: Instant::now() + Duration::from_secs(seconds),
        });
        self.dirty = true;
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.set_status(text, Level::Info);
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.set_status(text, Level::Warning);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.set_status(text, Level::Error);
    }

    // ---- data -------------------------------------------------------

    fn path_exists(&self, path: &str) -> bool {
        self.changed.iter().any(|f| f.path == path)
            || self
                .all_files
                .binary_search_by(|p| p.as_str().cmp(path))
                .is_ok()
    }

    fn entry_for(&self, path: &str) -> FileEntry {
        FileEntry {
            path: path.to_owned(),
            change: self.changed.iter().find(|f| f.path == path).cloned(),
        }
    }

    fn rebuild_files(&mut self) {
        self.files
            .rebuild(&self.changed, &self.all_files, &self.comments);
    }

    fn reload_comments(&mut self) {
        match self.store.load() {
            Ok(state) => {
                self.comments = review::session_comments(&state, &self.session.id);
                self.rebuild_files();
                let markers = self.markers();
                if self.viewer.markers != markers {
                    self.drag = None;
                    self.viewer.markers = markers;
                    self.viewer.refresh_rows();
                }
                let visible = self.panel.visible(&self.comments);
                if self.panel.selected_index(&visible).is_none() {
                    self.panel.selected = None;
                    if self.focus == Focus::Comments {
                        self.ensure_comment_selection();
                    }
                }
            }
            Err(err) => self.error(format!("{err:#}")),
        }
        self.dirty = true;
    }

    /// Brings anchors up to date with current content, then reloads.
    fn sync_comments(&mut self) {
        if let Err(err) = review::sync_anchors(
            &self.store,
            &self.repo,
            &self.scope,
            &self.session.id,
            &self.changed,
        ) {
            self.error(format!("{err:#}"));
        }
        self.reload_comments();
    }

    /// Runs a mutation of review data and reports whether it was saved.
    fn persist<T>(&mut self, result: Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                self.save_error = None;
                self.reload_comments();
                Some(value)
            }
            Err(err) => {
                let message = format!("{err:#}");
                self.save_error = Some(message.clone());
                self.reload_comments();
                self.error(message);
                None
            }
        }
    }

    pub fn request_scan(&mut self) {
        self.scan_seq += 1;
        self.scan_due = None;
        self.loader.request(Request::Scan { seq: self.scan_seq });
    }

    fn request_file(&mut self, entry: FileEntry) {
        self.file_seq += 1;
        self.loader.request(Request::File {
            seq: self.file_seq,
            entry: Box::new(entry),
            scope: Box::new(self.scope.clone()),
        });
    }

    /// Applies results produced by an inline loader.
    pub fn pump(&mut self) {
        while let Some(msg) = self.loader.take() {
            self.handle_msg(msg);
        }
    }

    pub fn busy(&self) -> bool {
        self.viewer.loading || self.scan_due.is_some()
    }

    pub fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Scanned { seq, result } if seq == self.scan_seq => match result {
                Ok(scan) => self.apply_scan(scan),
                Err(err) => self.error(format!("Refresh failed: {err:#}")),
            },
            Msg::File { seq, data } if seq == self.file_seq => self.apply_file(data),
            Msg::Scanned { .. } | Msg::File { .. } => {}
            Msg::RepoChanged => {
                self.scan_due.get_or_insert(Instant::now() + SCAN_DEBOUNCE);
            }
            Msg::StateChanged => self.reload_comments(),
        }
    }

    fn apply_scan(&mut self, scan: Scan) {
        if matches!(self.modal, Modal::Editor(_)) {
            self.refresh_after_draft = true;
            return;
        }
        let renamed = self.viewer.entry.as_ref().and_then(|entry| {
            let previous = entry
                .change
                .as_ref()
                .filter(|_| self.scope.base_oid == scan.scope.base_oid)
                .and_then(|f| f.old_path.as_deref());
            let next = files::renamed_path(&entry.path, previous, &scan.changed);
            (next != entry.path).then(|| next.to_owned())
        });
        self.scope = scan.scope;
        self.session.base_oid.clone_from(&self.scope.base_oid);
        self.session.target_oid = self.scope.target_oid().map(str::to_owned);
        self.changed = scan.changed;
        self.all_files = scan.all_files;
        self.sync_comments();
        if let Some(path) = self.viewer.path().map(str::to_owned) {
            if let Some(new) = renamed {
                let target = self.viewer.cursor_pos();
                self.reveal_in_files(&new);
                self.open_file(&new, target, Some(self.viewer.mode));
                return;
            }
            let entry = self.entry_for(&path);
            self.viewer.entry = Some(entry.clone());
            self.request_file(entry);
        } else if let Some(first) = self.files.nodes.iter().find(|n| !n.is_dir) {
            self.open_file(&first.path.clone(), None, None);
        }
        self.dirty = true;
    }

    fn apply_file(&mut self, data: Arc<FileData>) {
        if matches!(self.modal, Modal::Editor(_)) && self.viewer.data.is_some() {
            self.refresh_after_draft = true;
            return;
        }
        self.viewer.loading = false;
        self.dirty = true;
        let intent = self.pending_open.take();
        if intent.is_none() && self.viewer.data.as_deref() == Some(&*data) {
            return;
        }
        let has_diff = data.has_diff();
        self.drag = None;
        self.viewer.data = Some(data);
        self.viewer.markers = self.markers();
        match intent {
            Some(intent) => {
                self.viewer.expanded.clear();
                self.viewer.search = None;
                self.viewer.hscroll = 0;
                self.viewer.top = 0;
                self.viewer.cursor = 0;
                self.viewer.mode = ViewMode::Source;
                self.apply_intent(intent);
            }
            None => {
                if !has_diff {
                    self.viewer.mode = ViewMode::Source;
                }
                self.viewer.refresh_rows();
            }
        }
        if let Some(row) = self.viewer.draft_row() {
            self.viewer.cursor = row;
            self.viewer.reveal = Reveal::Nearest;
        }
    }

    fn apply_intent(&mut self, intent: OpenIntent) {
        let Some(data) = self.viewer.data.clone() else {
            return;
        };
        let wants_old = intent.target.is_some_and(|t| t.side == Side::Old);
        let mode = match intent.mode {
            _ if !data.has_diff() => ViewMode::Source,
            _ if wants_old && data.new.is_some() => ViewMode::Diff,
            Some(mode) => mode,
            None if self.source_default => ViewMode::Source,
            None => ViewMode::Diff,
        };
        self.viewer.mode = mode;
        self.viewer.rebuild_rows();
        match intent.target {
            Some(target) => self.viewer.goto(target, Reveal::Center),
            None => {
                let first_change = self.viewer.rows.iter().position(|row| {
                    matches!(
                        row.kind,
                        document::RowKind::Addition | document::RowKind::Deletion
                    )
                });
                self.viewer.cursor = match mode {
                    ViewMode::Diff => first_change.unwrap_or(0),
                    ViewMode::Source => 0,
                };
                self.viewer.top = 0;
                self.viewer.reveal = Reveal::Nearest;
            }
        }
    }

    /// Opens `path` in the viewer. Keeps the current mode when the file is
    /// already open and no mode is requested.
    pub fn open_path(&mut self, path: &str, target: Option<Pos>, mode: Option<ViewMode>) {
        self.open_file(path, target, mode);
        self.pump();
    }

    fn open_file(&mut self, path: &str, target: Option<Pos>, mode: Option<ViewMode>) {
        self.dirty = true;
        self.ui_changed();
        if self
            .files
            .selected_node()
            .is_none_or(|node| node.path != path)
        {
            self.files.select_path(path);
        }
        if self.viewer.path() == Some(path) && self.viewer.data.is_some() {
            if let Some(mode) = mode {
                self.viewer.set_mode(mode);
            }
            if let Some(target) = target {
                if target.side == Side::Old
                    && self
                        .viewer
                        .data
                        .as_ref()
                        .is_some_and(|d| d.new.is_some() && d.has_diff())
                {
                    self.viewer.set_mode(ViewMode::Diff);
                }
                self.viewer.goto(target, Reveal::Center);
            }
            return;
        }
        let entry = self.entry_for(path);
        self.viewer.entry = Some(entry.clone());
        self.viewer.data = None;
        self.drag = None;
        self.viewer.markers.clear();
        self.viewer.clear_rows();
        self.viewer.loading = true;
        self.pending_open = Some(OpenIntent { target, mode });
        self.request_file(entry);
    }

    fn reveal_in_files(&mut self, path: &str) {
        if self.files.filter.is_some() {
            return;
        }
        if !self.files.all && !self.changed.iter().any(|f| f.path == path) {
            self.files.all = true;
        }
        self.files.uncollapse(path);
        self.rebuild_files();
        self.files.select_path(path);
    }

    // ---- layout -----------------------------------------------------

    pub fn layout(&self) -> Layout {
        layout::compute(
            self.size,
            Panels {
                show_files: self.show_files,
                show_comments: self.show_comments,
                files_width: self.files_width,
                comments_width: self.comments_width,
                focus: if matches!(self.modal, Modal::Editor(_)) {
                    Focus::Viewer
                } else {
                    self.focus
                },
            },
        )
    }

    /// Comments that belong to the file in the viewer.
    pub fn markers(&self) -> Vec<Marker> {
        let Some(data) = &self.viewer.data else {
            return Vec::new();
        };
        self.comments
            .iter()
            .filter_map(|comment| {
                let place = match &comment.anchor {
                    None if comment.path == data.path => None,
                    None => return None,
                    Some(anchor) if comment.path == data.path_on(anchor.side) => {
                        Some((anchor.side, anchor.current?))
                    }
                    Some(_) => return None,
                };
                Some(Marker {
                    id: comment.id.clone(),
                    place,
                    resolved: !comment.is_open(),
                    body: comment.body.clone(),
                })
            })
            .collect()
    }

    fn metrics(&self) -> Option<viewer::Metrics> {
        let area = self.layout().viewer?;
        Some(viewer::metrics(
            &self.viewer,
            area,
            self.config.ui.line_numbers,
        ))
    }

    /// Whether the diff can be shown side by side in `area`.
    pub(crate) fn split_fits(&self, area: Rect) -> bool {
        area.width >= viewer::MIN_SPLIT_WIDTH
            && self
                .viewer
                .data
                .as_ref()
                .is_some_and(|data| data.old.is_some() && data.new.is_some())
    }

    /// Settles scroll positions for the given terminal size before drawing.
    pub fn prepare(&mut self, size: Rect) {
        self.size = size;
        let layout = self.layout();
        if let Some(area) = layout.files {
            self.files
                .clamp(area.height.saturating_sub(files_panel::HEADER_ROWS) as usize);
        }
        if let Some(area) = layout.comments {
            let visible = self.panel.visible(&self.comments);
            let selected = self.panel.selected_index(&visible);
            let lines =
                comments::lines(&visible, selected, comments::text_width(area), &self.theme);
            let height = area.height.saturating_sub(comments::HEADER_ROWS) as usize;
            comments::clamp(&mut self.panel, &lines, selected, height);
        }
        if let Some(area) = layout.viewer {
            let split =
                self.viewer.split && self.viewer.mode == ViewMode::Diff && self.split_fits(area);
            self.viewer.set_split_active(split);
            let metrics = viewer::metrics(&self.viewer, area, self.config.ui.line_numbers);
            if let (Modal::Editor(editor), Some(draft)) = (&self.modal, &mut self.viewer.draft) {
                let lines = editor.text.visual(metrics.text_width()).0.len();
                draft.height = lines.clamp(1, viewer::MAX_DRAFT_ROWS);
                self.viewer.reveal = Reveal::Nearest;
            }
            self.viewer.clamp(&metrics);
        }
    }

    fn viewer_height(&self) -> usize {
        self.layout()
            .viewer
            .map_or(20, |a| {
                a.height.saturating_sub(viewer::HEADER_ROWS) as usize
            })
            .max(2)
    }

    // ---- input ------------------------------------------------------

    pub fn context(&self) -> Context {
        match self.modal {
            Modal::Editor(_) => Context::CommentEditor,
            Modal::Search(_) => Context::Search,
            Modal::ConfirmDelete { .. } | Modal::Help { .. } => Context::Dialog,
            Modal::None => match self.focus {
                Focus::Files => Context::Files,
                Focus::Viewer => Context::Viewer,
                Focus::Comments => Context::Comments,
            },
        }
    }

    pub fn handle_key(&mut self, event: KeyEvent) {
        self.dirty = true;
        self.hover = None;
        self.drag = None;
        let key = Key::from_event(event);
        if let Some(action) = self.keymap.resolve(self.context(), key) {
            self.dispatch(action);
            return;
        }
        match &mut self.modal {
            Modal::Editor(editor) => {
                editor.text.handle_key(event);
            }
            Modal::Search(search) => {
                let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
                let edited = match event.code {
                    KeyCode::Backspace => search.query.pop().is_some(),
                    KeyCode::Char('u') if ctrl => {
                        search.query.clear();
                        true
                    }
                    KeyCode::Char(c) if !ctrl => {
                        search.query.push(c);
                        true
                    }
                    _ => false,
                };
                if edited {
                    self.search_changed();
                }
            }
            _ => {}
        }
    }

    pub fn handle_paste(&mut self, pasted: &str) {
        self.dirty = true;
        match &mut self.modal {
            Modal::Editor(editor) => editor.text.insert_str(pasted),
            Modal::Search(search) => {
                search
                    .query
                    .push_str(&text::label(pasted.lines().next().unwrap_or("")));
                self.search_changed();
            }
            _ => {}
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        self.dirty = true;
        match self.modal {
            Modal::Editor(_) => {
                self.editor_action(action);
                return self.pump();
            }
            Modal::Search(_) => return self.search_action(action),
            Modal::ConfirmDelete { .. } => return self.confirm_action(action),
            Modal::Help { .. } => return self.help_action(action),
            Modal::None => {}
        }
        match action {
            Action::Quit => self.quit = true,
            Action::FocusNext => self.cycle_focus(1),
            Action::FocusPrevious => self.cycle_focus(-1),
            Action::FocusFiles => {
                self.show_files = true;
                self.set_focus(Focus::Files);
            }
            Action::FocusViewer => self.set_focus(Focus::Viewer),
            Action::FocusComments => {
                self.show_comments = true;
                self.set_focus(Focus::Comments);
            }
            Action::ToggleFiles => {
                self.show_files = !self.show_files;
                if !self.show_files && self.focus == Focus::Files {
                    self.focus = Focus::Viewer;
                }
                self.ui_changed();
            }
            Action::ToggleComments => {
                self.show_comments = !self.show_comments;
                if !self.show_comments && self.focus == Focus::Comments {
                    self.focus = Focus::Viewer;
                }
                self.ui_changed();
            }
            Action::Help => self.modal = Modal::Help { scroll: 0 },
            Action::Refresh => self.request_scan(),
            Action::OpenEditor => self.open_editor(true),
            Action::OpenProject => self.open_editor(false),
            Action::Cancel => self.cancel(),
            Action::Search => {
                let origin = (self.viewer.cursor, self.viewer.top);
                let query = match self.focus {
                    Focus::Comments => self.panel.filter.clone(),
                    _ => String::new(),
                };
                self.modal = Modal::Search(SearchState {
                    target: self.focus,
                    query,
                    origin,
                });
                self.search_changed();
            }
            other => match self.focus {
                Focus::Files => self.files_action(other),
                Focus::Viewer => self.viewer_action(other),
                Focus::Comments => self.comments_action(other),
            },
        }
        self.pump();
    }

    fn set_focus(&mut self, focus: Focus) {
        self.focus = focus;
        self.viewer.reveal = Reveal::Nearest;
        if focus == Focus::Comments {
            self.ensure_comment_selection();
        }
        self.ui_changed();
    }

    fn ensure_comment_selection(&mut self) {
        if self.selected_comment().is_none() {
            let first = self
                .panel
                .visible(&self.comments)
                .first()
                .map(|c| c.id.clone());
            self.panel.selected = first;
        }
        self.panel.reveal = true;
    }

    fn cycle_focus(&mut self, step: isize) {
        let next = match (self.focus, step) {
            (Focus::Comments, -1) | (Focus::Files, 1) => Focus::Viewer,
            (Focus::Viewer, -1) => {
                self.show_files = true;
                Focus::Files
            }
            (Focus::Viewer, 1) => {
                self.show_comments = true;
                Focus::Comments
            }
            _ => return,
        };
        self.set_focus(next);
    }

    fn cancel(&mut self) {
        if self.moving.take().is_some() {
            self.viewer.selection = None;
            self.info("Move cancelled");
            return;
        }
        match self.focus {
            Focus::Viewer if self.viewer.selection.is_none() && self.viewer.inline => {
                for id in self.comments_at_cursor() {
                    if self
                        .viewer
                        .marker(&id)
                        .is_some_and(|marker| self.viewer.is_expanded(marker))
                    {
                        self.viewer.set_expanded(&id, false);
                    }
                }
            }
            Focus::Viewer | Focus::Files => self.viewer.selection = None,
            Focus::Comments => {
                self.panel.filter.clear();
                self.ensure_comment_selection();
            }
        }
    }

    // ---- files ------------------------------------------------------

    fn files_action(&mut self, action: Action) {
        let page = (self.layout().body.height as isize / 2).max(1);
        let node = self.files.selected_node().cloned();
        match action {
            Action::MoveDown => self.files.move_by(1),
            Action::MoveUp => self.files.move_by(-1),
            Action::PageDown => self.files.move_by(page),
            Action::PageUp => self.files.move_by(-page),
            Action::Top => self.files.move_by(isize::MIN),
            Action::Bottom => self.files.move_by(isize::MAX),
            Action::Expand | Action::Collapse | Action::Select => {
                let Some(node) = node else { return };
                match (action, node.is_dir, node.expanded) {
                    (Action::Select, false, _) => {
                        self.open_file(&node.path, None, None);
                        self.set_focus(Focus::Viewer);
                    }
                    (Action::Expand, true, true) => {
                        self.files.move_by(1);
                        self.preview_selected();
                    }
                    (Action::Expand | Action::Select, true, false) => {
                        self.files.collapsed.remove(&node.path);
                        self.rebuild_files();
                    }
                    (Action::Collapse | Action::Select, true, true) => {
                        self.files.collapsed.insert(node.path);
                        self.rebuild_files();
                    }
                    (Action::Collapse, _, _) => {
                        let parent = self.files.nodes[..self.files.selected]
                            .iter()
                            .rposition(|n| n.is_dir && n.depth < node.depth);
                        if let Some(parent) = parent {
                            self.files.selected = parent;
                            self.files.reveal = true;
                        }
                    }
                    _ => {}
                }
                self.ui_changed();
                return;
            }
            Action::ToggleScope => {
                self.files.all = !self.files.all;
                self.rebuild_files();
                if let Some(path) = self.viewer.path().map(str::to_owned) {
                    self.files.select_path(&path);
                }
                self.files.reveal = true;
                self.ui_changed();
                return;
            }
            Action::FileComment => {
                match node.filter(|n| !n.is_dir) {
                    Some(node) => {
                        self.open_file(&node.path, None, None);
                        self.begin_file_comment(&node.path);
                    }
                    None => self.warn("Select a file to comment on"),
                }
                return;
            }
            _ => return,
        }
        self.preview_selected();
    }

    /// Opens the file under the Files cursor without moving focus.
    fn preview_selected(&mut self) {
        let path = self
            .files
            .selected_node()
            .filter(|node| !node.is_dir)
            .map(|node| node.path.clone());
        if let Some(path) = path.filter(|p| self.viewer.path() != Some(p)) {
            self.open_file(&path, None, None);
        }
    }

    // ---- viewer -----------------------------------------------------

    fn viewer_action(&mut self, action: Action) {
        let half = (self.viewer_height() / 2).max(1) as isize;
        match action {
            Action::MoveDown => self.viewer.move_cursor(1),
            Action::MoveUp => self.viewer.move_cursor(-1),
            Action::PageDown | Action::PageUp => {
                let step = if action == Action::PageDown {
                    half
                } else {
                    -half
                };
                self.viewer.top = self.viewer.top.saturating_add_signed(step);
                self.viewer.move_cursor(step);
            }
            Action::Top => self.viewer.move_cursor(isize::MIN),
            Action::Bottom => self.viewer.move_cursor(isize::MAX),
            Action::ScrollLeft => {
                if !self.viewer.switch_pane(Side::Old) {
                    self.viewer.hscroll = self.viewer.hscroll.saturating_sub(8);
                }
            }
            Action::ScrollRight => {
                if !self.viewer.switch_pane(Side::New) && !self.viewer.wrap {
                    self.viewer.hscroll += 8;
                }
            }
            Action::NextHunk | Action::PreviousHunk => {
                let forward = action == Action::NextHunk;
                if !self.viewer.step_hunk(forward) {
                    self.info(if forward {
                        "No more changes below"
                    } else {
                        "No more changes above"
                    });
                }
            }
            Action::SelectRange => {
                if self.viewer.selection.is_none()
                    && !self
                        .viewer
                        .rows
                        .get(self.viewer.cursor)
                        .is_some_and(|r| r.is_source())
                {
                    return self.info("Start a selection on a code line");
                }
                self.viewer.selection = self
                    .viewer
                    .selection
                    .is_none()
                    .then_some(self.viewer.cursor);
            }
            Action::Reattach => return self.attach_here(),
            Action::AddComment => return self.begin_comment(),
            Action::FileComment => match self.viewer.path().map(str::to_owned) {
                Some(path) => return self.begin_file_comment(&path),
                None => self.warn("No file is open"),
            },
            Action::NextView => {
                if self
                    .viewer
                    .data
                    .as_ref()
                    .is_some_and(|data| data.has_diff())
                {
                    match self.viewer.mode {
                        ViewMode::Source => {
                            self.viewer.set_mode(ViewMode::Diff);
                            self.set_split(false);
                        }
                        ViewMode::Diff
                            if !self.viewer.split
                                && self
                                    .layout()
                                    .viewer
                                    .is_some_and(|area| self.split_fits(area)) =>
                        {
                            self.set_split(true)
                        }
                        ViewMode::Diff => self.viewer.set_mode(ViewMode::Source),
                    }
                }
            }
            Action::ToggleSource => {
                let has_diff = self.viewer.data.as_ref().is_some_and(|d| d.has_diff());
                match self.viewer.mode {
                    ViewMode::Diff => self.viewer.set_mode(ViewMode::Source),
                    ViewMode::Source if has_diff => self.viewer.set_mode(ViewMode::Diff),
                    ViewMode::Source => self.info("No changes in this file"),
                }
            }
            Action::ToggleSplit => {
                self.set_split(self.viewer.mode == ViewMode::Source || !self.viewer.split)
            }
            Action::ExpandContext => {
                if self.viewer.comment_at_cursor().is_some() {
                    self.toggle_comments_at_cursor();
                } else if !self.viewer.expand_context() {
                    self.info("No folded lines here");
                }
            }
            Action::ToggleComment => self.toggle_comments_at_cursor(),
            Action::ToggleAllComments => {
                let expand = !self
                    .viewer
                    .markers
                    .iter()
                    .any(|marker| self.viewer.is_expanded(marker));
                let ids: Vec<String> = self.viewer.markers.iter().map(|m| m.id.clone()).collect();
                if ids.is_empty() {
                    self.info("No comments in this file");
                }
                for id in ids {
                    self.viewer.set_expanded(&id, expand);
                }
                self.viewer.reveal = Reveal::Nearest;
            }
            Action::ToggleResolution | Action::Delete => {
                let id = self.comments_at_cursor().into_iter().next();
                let comment = id.and_then(|id| self.comments.iter().find(|c| c.id == id).cloned());
                match (comment, action) {
                    (None, _) => self.info("No comment on this line"),
                    (Some(comment), Action::Delete) => {
                        self.modal = Modal::ConfirmDelete {
                            id: comment.id,
                            original: comment.body,
                        }
                    }
                    (Some(comment), _) => self.toggle_resolution(&comment),
                }
                return;
            }
            Action::ToggleWrap => {
                self.viewer.wrap = !self.viewer.wrap;
                self.viewer.hscroll = 0;
                self.viewer.reveal = Reveal::Nearest;
            }
            _ => return,
        }
        self.follow_comment_under_cursor();
        self.ui_changed();
    }

    fn set_split(&mut self, split: bool) {
        if split {
            if !self
                .viewer
                .data
                .as_ref()
                .is_some_and(|data| data.has_diff() && data.old.is_some() && data.new.is_some())
            {
                return self.info("Split needs both file versions");
            }
            self.viewer.set_mode(ViewMode::Diff);
            if self
                .layout()
                .viewer
                .is_some_and(|area| area.width < viewer::MIN_SPLIT_WIDTH)
            {
                self.info("Split needs 60 columns. Try hiding a panel");
            }
        }
        self.viewer.split = split;
        self.viewer.reveal = Reveal::Nearest;
        self.ui_changed();
    }

    fn comments_at_cursor(&self) -> Vec<String> {
        self.viewer
            .comments_at_cursor(self.panel.selected.as_deref())
            .into_iter()
            .map(|m| m.id.clone())
            .collect()
    }

    fn toggle_comments_at_cursor(&mut self) {
        let ids = self.comments_at_cursor();
        if ids.is_empty() {
            return self.info("No comment on this line");
        }
        let expand = !ids.iter().any(|id| {
            self.viewer
                .marker(id)
                .is_some_and(|marker| self.viewer.is_expanded(marker))
        });
        for id in ids {
            self.viewer.set_expanded(&id, expand);
        }
        self.viewer.reveal = Reveal::Nearest;
    }

    /// Keeps the Comments panel on the comment the cursor is on.
    fn follow_comment_under_cursor(&mut self) {
        if self.viewer.selection.is_some() {
            return;
        }
        if let Some(id) = self.viewer.comment_at_cursor() {
            self.panel.selected = Some(id.to_owned());
            self.panel.reveal = true;
        } else if !self.viewer.inline {
            let ids = self.comments_at_cursor();
            if let Some(marker) = ids.first().and_then(|id| self.viewer.marker(id)) {
                let preview = text::label(marker.body.lines().next().unwrap_or_default());
                self.info(format!("{}: {preview}", marker.id));
            }
        }
    }

    /// Opens the inline editor at `place` in the viewer.
    fn open_draft(&mut self, place: Place, editor: EditorState) {
        self.viewer.draft = Some(Draft { place, height: 1 });
        self.viewer.selection = None;
        self.viewer.refresh_rows();
        if let Some(row) = self.viewer.draft_row() {
            self.viewer.cursor = row;
        }
        self.viewer.reveal = Reveal::Nearest;
        self.status = None;
        self.modal = Modal::Editor(editor);
    }

    /// Removes the inline editor and puts the cursor back on its target.
    fn close_draft(&mut self) {
        self.modal = Modal::None;
        if std::mem::take(&mut self.refresh_after_draft) {
            self.request_scan();
        }
        let Some(draft) = self.viewer.draft.take() else {
            return;
        };
        self.viewer.refresh_rows();
        match draft.place {
            Place::Top => self.viewer.cursor = 0,
            Place::After(pos) => self.viewer.goto(pos, Reveal::Nearest),
            Place::Replace(id) => {
                if let Some(row) = self.viewer.find_comment(&id) {
                    self.viewer.cursor = row;
                }
            }
        }
        self.viewer.reveal = Reveal::Nearest;
    }

    fn selected_range(&self) -> Result<(Side, LineRange), &'static str> {
        let (low, high) = self.viewer.selection_bounds();
        if self.viewer.split_active {
            selection::resolve_on(&self.viewer.rows, low, high, self.viewer.active_side())
        } else {
            selection::resolve(&self.viewer.rows, low, high)
        }
    }

    fn create_anchor(&self, path: &str, side: Side, range: LineRange) -> Option<Anchor> {
        let snapshot = self.viewer.data.as_ref()?.snapshot(side)?;
        let blob_oid = snapshot
            .revision
            .as_deref()
            .and_then(|rev| self.repo.blob_oid(rev, path));
        Some(anchor::create(NewAnchor {
            side,
            path,
            lines: &snapshot.lines,
            content_hash: &snapshot.hash,
            range,
            revision: snapshot.revision.clone(),
            blob_oid,
        }))
    }

    fn attach_here(&mut self) {
        let Some(previous) = &self.moving else {
            return self.info("Start a move in Comments");
        };
        let Some(data) = self.viewer.data.as_ref() else {
            return self.warn("Open the destination file first");
        };
        let (path, anchor) = if previous.anchor.is_some() {
            let (side, range) = match self.selected_range() {
                Ok(target) => target,
                Err(message) => return self.warn(message),
            };
            let path = data.path_on(side);
            let Some(anchor) = self.create_anchor(path, side, range) else {
                return self.warn("Choose a line of code");
            };
            let current = review::side_bytes(&self.repo, &self.scope, side, path);
            if current
                .is_none_or(|bytes| anchor::content_hash(&bytes) != anchor.original.content_hash)
            {
                self.request_scan();
                return self.warn("File changed. Check the target and retry");
            }
            (path, Some(anchor))
        } else if self.path_exists(&data.path) {
            (data.path.as_str(), None)
        } else {
            return self.warn("Choose a file in Files");
        };
        let result = review::reattach(&self.store, previous, path, anchor);
        self.moving = None;
        self.viewer.selection = None;
        if let Some(comment) = self.persist(result) {
            self.panel.selected = Some(comment.id.clone());
            self.panel.reveal = true;
            self.info(format!("Attached {} to {}", comment.id, comment.location()));
        }
    }

    fn begin_comment(&mut self) {
        if self.viewer.selection.is_none() {
            let existing = match self.viewer.inline {
                true => self.viewer.comment_at_cursor().map(str::to_owned),
                false => self.comments_at_cursor().into_iter().next(),
            };
            if let Some(id) = existing {
                return self.begin_edit(&id);
            }
        }
        let Some(data) = self.viewer.data.clone().filter(|d| d.note.is_none()) else {
            return self.warn("Select a code line or comment on the file");
        };
        match self.selected_range() {
            Ok((side, range)) => {
                let path = data.path_on(side).to_owned();
                let version = if side == Side::Old { " (old side)" } else { "" };
                let place = Place::After(Pos {
                    side,
                    line: range.end_line,
                });
                self.open_draft(
                    place,
                    EditorState {
                        title: format!("Comment on {path}:{}{version}", range.label()),
                        target: EditTarget::Range { path, side, range },
                        text: TextArea::default(),
                    },
                );
            }
            Err(message) => self.warn(message),
        }
    }

    fn begin_file_comment(&mut self, path: &str) {
        self.open_draft(
            Place::Top,
            EditorState {
                title: format!("Comment on file {path}"),
                target: EditTarget::File {
                    path: path.to_owned(),
                },
                text: TextArea::default(),
            },
        );
    }

    fn begin_edit(&mut self, id: &str) {
        let Some(comment) = self.comments.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        if self.viewer.find_comment(id).is_none() {
            self.select_comment(&comment);
        }
        self.open_draft(
            Place::Replace(comment.id.clone()),
            EditorState {
                title: format!("Edit {} · {}", comment.id, comment.location()),
                target: EditTarget::Existing {
                    id: id.to_owned(),
                    original: comment.body.clone(),
                },
                text: TextArea::new(&comment.body),
            },
        );
    }

    fn editor_action(&mut self, action: Action) {
        match action {
            Action::Cancel => {
                self.save_error = None;
                self.close_draft();
                self.info("Draft discarded");
            }
            Action::Submit => self.submit_comment(),
            Action::Newline => {
                if let Modal::Editor(editor) = &mut self.modal {
                    editor.text.newline();
                }
            }
            _ => {}
        }
    }

    fn submit_comment(&mut self) {
        let Modal::Editor(editor) = &self.modal else {
            return;
        };
        if editor.text.is_blank() {
            return self.warn("Write a comment before saving");
        }
        let body = editor.text.text();
        let result = match &editor.target {
            EditTarget::Existing { id, original } => {
                review::edit_comment(&self.store, id, original, &body)
            }
            EditTarget::File { path } => {
                review::add_comment(&self.store, &self.session.id, path, &body, None)
            }
            EditTarget::Range { path, side, range } => {
                let Some(anchor) = self.create_anchor(path, *side, *range) else {
                    return self.error("Source unavailable. Keep the draft and retry");
                };
                review::add_comment(&self.store, &self.session.id, path, &body, Some(anchor))
            }
        };
        if let Some(comment) = self.persist(result) {
            self.close_draft();
            self.viewer.selection = None;
            self.panel.selected = Some(comment.id.clone());
            self.panel.reveal = true;
            self.info(format!("Saved {}", comment.id));
        }
    }

    // ---- comments ---------------------------------------------------

    pub(crate) fn selected_comment(&self) -> Option<&Comment> {
        let id = self.panel.selected.as_deref()?;
        self.panel
            .visible(&self.comments)
            .into_iter()
            .find(|c| c.id == id)
    }

    fn move_comment(&mut self, step: isize) {
        let visible = self.panel.visible(&self.comments);
        if visible.is_empty() {
            return;
        }
        let index = match self.panel.selected_index(&visible) {
            Some(index) => index.saturating_add_signed(step).min(visible.len() - 1),
            None => 0,
        };
        let comment = visible[index].clone();
        self.select_comment(&comment);
    }

    /// Selects a comment and shows its source without moving focus.
    pub fn select_comment(&mut self, comment: &Comment) {
        self.panel.selected = Some(comment.id.clone());
        self.panel.reveal = true;
        let old_side = comment.anchor.as_ref().is_some_and(|a| a.side == Side::Old);
        let path = self
            .changed
            .iter()
            .find(|f| old_side && f.old_path.as_deref() == Some(comment.path.as_str()))
            .map_or(comment.path.clone(), |f| f.path.clone());
        let target = comment.anchor.as_ref().map(|anchor| Pos {
            side: anchor.side,
            line: anchor
                .current
                .map_or(anchor.original.start_line, |r| r.start_line),
        });
        self.reveal_in_files(&path);
        self.open_file(&path, target, None);
        if comment.is_outdated() {
            self.warn(format!(
                "{} is outdated. Showing its original location",
                comment.id
            ));
        }
    }

    fn comments_action(&mut self, action: Action) {
        match action {
            Action::MoveDown => self.move_comment(1),
            Action::MoveUp => self.move_comment(-1),
            Action::ToggleResolved => {
                self.panel.show_resolved = !self.panel.show_resolved;
                self.ensure_comment_selection();
                self.ui_changed();
            }
            _ => {
                let Some(comment) = self.selected_comment().cloned() else {
                    return self.info("No comment selected");
                };
                match action {
                    Action::Jump | Action::Reattach => {
                        self.select_comment(&comment);
                        self.set_focus(Focus::Viewer);
                        if action == Action::Reattach {
                            self.viewer.selection = None;
                            self.status = None;
                            self.moving = Some(comment);
                        }
                    }
                    Action::Edit => self.begin_edit(&comment.id),
                    Action::Delete => {
                        self.modal = Modal::ConfirmDelete {
                            id: comment.id,
                            original: comment.body,
                        }
                    }
                    Action::ToggleResolution => self.toggle_resolution(&comment),
                    _ => {}
                }
            }
        }
    }

    fn toggle_resolution(&mut self, comment: &Comment) {
        let status = match comment.status {
            Resolution::Open => Resolution::Resolved,
            Resolution::Resolved => Resolution::Open,
        };
        let before: Vec<String> = self
            .panel
            .visible(&self.comments)
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let result = review::set_resolution(&self.store, std::slice::from_ref(&comment.id), status);
        if self.persist(result).is_some() {
            self.keep_selection_near(&before, &comment.id);
            self.info(format!("{} {}", comment.id, status.as_str()));
        }
    }

    /// After a comment left the visible list, selects its neighbour.
    fn keep_selection_near(&mut self, before: &[String], id: &str) {
        let visible = self.panel.visible(&self.comments);
        if visible.iter().any(|c| c.id == id) {
            self.panel.selected = Some(id.to_owned());
            return;
        }
        let was = before.iter().position(|other| other == id).unwrap_or(0);
        let next = visible.get(was.min(visible.len().saturating_sub(1)));
        self.panel.selected = next.map(|c| c.id.clone());
        self.panel.reveal = true;
    }

    fn confirm_action(&mut self, action: Action) {
        let Modal::ConfirmDelete { id, original } = &self.modal else {
            return;
        };
        let id = id.clone();
        let original = original.clone();
        match action {
            Action::Confirm => {
                self.modal = Modal::None;
                let before: Vec<String> = self
                    .panel
                    .visible(&self.comments)
                    .iter()
                    .map(|c| c.id.clone())
                    .collect();
                let result = review::delete_comment(&self.store, &id, &original);
                if self.persist(result).is_some() {
                    self.keep_selection_near(&before, &id);
                    self.info(format!("Deleted {id}"));
                }
            }
            Action::Cancel => self.modal = Modal::None,
            _ => {}
        }
    }

    fn help_action(&mut self, action: Action) {
        let Modal::Help { scroll } = &mut self.modal else {
            return;
        };
        match action {
            Action::MoveDown => *scroll += 1,
            Action::MoveUp => *scroll = scroll.saturating_sub(1),
            Action::Cancel | Action::Confirm => self.modal = Modal::None,
            _ => {}
        }
    }

    // ---- search -----------------------------------------------------

    fn search_changed(&mut self) {
        let Modal::Search(search) = &self.modal else {
            return;
        };
        let (target, query, origin) = (search.target, search.query.clone(), search.origin);
        match target {
            Focus::Files => {
                self.files.filter = Some(query);
                self.rebuild_files();
                self.files.selected = 0;
                self.files.scroll = 0;
            }
            Focus::Viewer => {
                self.viewer.set_search(&query);
                self.viewer.cursor = origin.0;
                self.viewer.top = origin.1;
                self.viewer.match_from(origin.0);
            }
            Focus::Comments => {
                self.panel.filter = query;
                self.panel.scroll = 0;
                self.ensure_comment_selection();
            }
        }
    }

    /// Enter steps through matches in a file, opens the chosen file, or
    /// keeps the comment filter. Esc always leaves nothing behind.
    fn search_action(&mut self, action: Action) {
        let Modal::Search(search) = &self.modal else {
            return;
        };
        let target = search.target;
        match (action, target) {
            (Action::NextResult, Focus::Files) => self.files.move_by(1),
            (Action::PreviousResult, Focus::Files) => self.files.move_by(-1),
            (Action::Confirm | Action::NextResult, Focus::Viewer) => {
                self.viewer.step_match(true);
            }
            (Action::PreviousResult, Focus::Viewer) => {
                self.viewer.step_match(false);
            }
            (Action::NextResult, Focus::Comments) => self.move_comment(1),
            (Action::PreviousResult, Focus::Comments) => self.move_comment(-1),
            (Action::Confirm, Focus::Files) => {
                let Some(path) = self
                    .files
                    .selected_node()
                    .filter(|n| !n.is_dir)
                    .map(|node| node.path.clone())
                else {
                    return;
                };
                self.modal = Modal::None;
                self.files.filter = None;
                self.rebuild_files();
                self.reveal_in_files(&path);
                self.open_file(&path, None, None);
                self.set_focus(Focus::Viewer);
            }
            (Action::Confirm, Focus::Comments) => {
                self.modal = Modal::None;
                if let Some(comment) = self.selected_comment().cloned() {
                    self.select_comment(&comment);
                }
            }
            (Action::Cancel, target) => {
                self.modal = Modal::None;
                match target {
                    Focus::Files => {
                        self.files.filter = None;
                        self.rebuild_files();
                        if let Some(path) = self.viewer.path().map(str::to_owned) {
                            self.files.select_path(&path);
                        }
                    }
                    Focus::Viewer => self.viewer.search = None,
                    Focus::Comments => {
                        self.panel.filter.clear();
                        self.ensure_comment_selection();
                    }
                }
            }
            _ => {}
        }
        self.pump();
    }

    // ---- external editor --------------------------------------------

    fn open_editor(&mut self, file: bool) {
        let root = self.repo.root.clone();
        let env = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let mut note = None;
        let mut line = 1;
        let mut path = None;
        if file {
            let relative = match self.focus {
                Focus::Files => self
                    .files
                    .selected_node()
                    .filter(|n| !n.is_dir)
                    .map(|n| n.path.clone()),
                _ => self.viewer.path().map(str::to_owned),
            };
            let Some(relative) = relative else {
                return self.warn("No file to open");
            };
            let full = root.join(&relative);
            if !full.is_file() {
                return self.error(format!("Missing from the working tree: {relative}"));
            }
            if self.viewer.path() == Some(relative.as_str()) {
                (line, note) = self.editor_line(&relative);
            }
            path = Some(full);
        }
        let target = editor::Target {
            file: path.as_deref(),
            line,
            column: 1,
            directory: &root,
        };
        match editor::command(&self.config.editor, &env, &target) {
            Err(err) => self.error(format!("{err:#}")),
            Ok(command) if command.terminal => {
                if let Some(note) = note {
                    self.info(note);
                }
                self.terminal_editor = Some(command);
            }
            Ok(command) => match editor::spawn_detached(&command, &root) {
                Ok(()) => {
                    self.info(note.unwrap_or_else(|| format!("Opened in {}", command.argv[0])))
                }
                Err(err) => self.error(format!("{err:#}")),
            },
        }
    }

    /// The working-tree line to open, with a notice whenever the viewer is
    /// not showing that exact line of the working-tree file.
    fn editor_line(&self, relative: &str) -> (u32, Option<String>) {
        let Some(data) = &self.viewer.data else {
            return (1, None);
        };
        let Some(pos) = self.viewer.cursor_pos() else {
            return (1, None);
        };
        let target = match pos.side {
            Side::New => Some(pos.line),
            Side::Old => self
                .viewer
                .find_row(pos)
                .and_then(|row| self.viewer.rows[row].new),
        };
        if !self.scope.is_working_tree() {
            let same = match (diff::read_worktree(&self.repo, relative), &data.new) {
                (diff::Blob::Bytes(bytes), Some(new)) => anchor::content_hash(&bytes) == new.hash,
                _ => false,
            };
            if !same {
                return (
                    1,
                    Some("Revision differs. Opened the working file at line 1".to_owned()),
                );
            }
        }
        match target {
            Some(line) => (line, None),
            None => {
                let line = data.old_to_new(pos.line);
                (
                    line,
                    Some(format!(
                        "Removed line: opened the nearest working-tree line {line}"
                    )),
                )
            }
        }
    }

    pub fn take_terminal_editor(&mut self) -> Option<EditorCommand> {
        self.terminal_editor.take()
    }

    pub fn editor_finished(&mut self, result: Result<std::process::ExitStatus>) {
        match result {
            Ok(status) if status.success() => {}
            Ok(status) => self.warn(format!("Editor exited with {status}")),
            Err(err) => self.error(format!("{err:#}")),
        }
        self.request_scan();
        self.dirty = true;
    }

    // ---- mouse ------------------------------------------------------

    pub fn handle_mouse(&mut self, event: MouseEvent) {
        let layout = self.layout();
        let (x, y) = (event.column, event.row);
        let inside = |area: Option<Rect>| {
            area.filter(|a| x >= a.x && x < a.x + a.width && y >= a.y && y < a.y + a.height)
        };
        if let Modal::Help { scroll } = &mut self.modal {
            match event.kind {
                MouseEventKind::ScrollDown => *scroll += WHEEL_LINES,
                MouseEventKind::ScrollUp => *scroll = scroll.saturating_sub(WHEEL_LINES),
                _ => return,
            }
            self.dirty = true;
            return;
        }
        if !matches!(self.modal, Modal::None) {
            return;
        }
        if event.kind == MouseEventKind::Moved {
            // Only themes with a hover colour have anything to redraw.
            if self.hover != Some((x, y)) && self.theme.hover != ratatui::style::Color::Reset {
                self.dirty = true;
            }
            self.hover = Some((x, y));
            return;
        }
        self.hover = Some((x, y));
        let was_dirty = std::mem::replace(&mut self.dirty, true);
        let in_body = y >= layout.body.y && y < layout.body.y + layout.body.height;
        match event.kind {
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let step = if event.kind == MouseEventKind::ScrollDown {
                    WHEEL_LINES as isize
                } else {
                    -(WHEEL_LINES as isize)
                };
                if inside(layout.files).is_some() {
                    self.files.scroll = self.files.scroll.saturating_add_signed(step);
                } else if inside(layout.comments).is_some() {
                    self.panel.scroll = self.panel.scroll.saturating_add_signed(step);
                } else if inside(layout.viewer).is_some() {
                    self.viewer.top = self.viewer.top.saturating_add_signed(step);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if in_body && layout.files_divider == Some(x) {
                    self.drag = Some(Drag::FilesDivider);
                } else if in_body && layout.comments_divider == Some(x) {
                    self.drag = Some(Drag::CommentsDivider);
                } else if let Some(area) = inside(layout.files) {
                    self.click_files(area, x, y);
                } else if let Some(area) = inside(layout.comments) {
                    self.click_comments(area, y);
                } else if let Some(area) = inside(layout.viewer) {
                    self.click_viewer(area, x, y);
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Some(Drag::FilesDivider) => {
                    self.files_width = Some(layout::clamp_width(
                        x.saturating_sub(layout.body.x),
                        layout.body.width,
                    ));
                    self.ui_changed();
                }
                Some(Drag::CommentsDivider) => {
                    let right = layout.body.x + layout.body.width;
                    self.comments_width = Some(layout::clamp_width(
                        right.saturating_sub(x + 1),
                        layout.body.width,
                    ));
                    self.ui_changed();
                }
                Some(Drag::Select(origin)) => {
                    if let Some(area) = layout.viewer
                        && let Some(row) = self.viewer_row_at(area, x, y).or_else(|| {
                            if self.viewer.split_active {
                                return None;
                            }
                            self.viewer.rows.iter().rposition(document::Row::is_source)
                        })
                        && self.viewer.rows[row].is_source()
                    {
                        self.viewer.cursor = row;
                        self.viewer.selection = (row != origin).then_some(origin);
                        self.viewer.reveal = Reveal::Nearest;
                    }
                }
                None => {}
            },
            MouseEventKind::Up(MouseButton::Left) => self.drag = None,
            _ => {
                // Other buttons change nothing on screen.
                self.dirty = was_dirty;
                return;
            }
        }
        self.pump();
    }

    fn click_files(&mut self, area: Rect, x: u16, y: u16) {
        self.set_focus(Focus::Files);
        if y == area.y {
            if let Some(all) = files_panel::tab_at(area, x)
                && all != self.files.all
            {
                self.files_action(Action::ToggleScope);
            }
            return;
        }
        if let Some(index) = self.files.row_at(area, y) {
            self.files.selected = index;
            if self.files.nodes[index].is_dir {
                self.files_action(Action::Select);
            } else {
                self.preview_selected();
            }
        }
    }

    fn click_comments(&mut self, area: Rect, y: u16) {
        self.set_focus(Focus::Comments);
        let visible = self.panel.visible(&self.comments);
        let selected = self.panel.selected_index(&visible);
        let lines = comments::lines(&visible, selected, comments::text_width(area), &self.theme);
        let clicked = comments::comment_at(&self.panel, &lines, area, y)
            .and_then(|index| visible.get(index))
            .map(|comment| (*comment).clone());
        if let Some(comment) = clicked {
            self.select_comment(&comment);
        }
    }

    fn viewer_row_at(&self, area: Rect, x: u16, y: u16) -> Option<usize> {
        let metrics = viewer::metrics(&self.viewer, area, self.config.ui.line_numbers);
        let y = y.clamp(
            metrics.body.y,
            metrics.body.y + metrics.body.height.saturating_sub(1),
        );
        self.viewer.row_at(&metrics, x, y)
    }

    fn click_viewer(&mut self, area: Rect, x: u16, y: u16) {
        self.set_focus(Focus::Viewer);
        self.viewer.reveal = Reveal::None;
        if y == area.y {
            let has_diff = self.viewer.data.as_ref().is_some_and(|d| d.has_diff());
            match viewer::tab_at(area, x) {
                Some(Tab::File) => self.viewer.set_mode(ViewMode::Source),
                Some(_) if !has_diff => {
                    self.info("No changes in this file");
                }
                Some(Tab::Diff) => {
                    self.viewer.set_mode(ViewMode::Diff);
                    self.set_split(false);
                }
                Some(Tab::Split) => self.set_split(true),
                None => {}
            }
            self.ui_changed();
            return;
        }
        if y < area.y + viewer::HEADER_ROWS || self.viewer.rows.is_empty() {
            return;
        }
        let Some(row) = self.viewer_row_at(area, x, y) else {
            return;
        };
        self.viewer.cursor = row;
        self.viewer.selection = None;
        if let Some(metrics) = self.metrics()
            && metrics.split
        {
            self.viewer.side = if x < metrics.body.x + metrics.pane_width {
                Side::Old
            } else {
                Side::New
            };
        }
        match self.viewer.rows[row].kind {
            document::RowKind::Fold { .. } => {
                self.viewer.expand_context();
            }
            document::RowKind::Comment => {
                self.toggle_comments_at_cursor();
                self.viewer.reveal = Reveal::None;
            }
            _ if self.viewer.rows[row].is_source() => self.drag = Some(Drag::Select(row)),
            _ => {}
        }
        self.follow_comment_under_cursor();
        self.ui_changed();
    }

    // ---- timers and persistence -------------------------------------

    pub fn tick(&mut self, now: Instant) {
        if self.status.as_ref().is_some_and(|s| s.until <= now) {
            self.status = None;
            self.dirty = true;
        }
        if self.scan_due.is_some_and(|due| due <= now) {
            self.request_scan();
        }
        if self.ui_due.is_some_and(|due| due <= now) {
            self.save_ui();
        }
        self.pump();
    }

    fn ui_changed(&mut self) {
        self.ui_due.get_or_insert(Instant::now() + UI_SAVE_DELAY);
    }

    pub fn ui_state(&self) -> UiState {
        let pos = self.viewer.cursor_pos();
        UiState {
            selected_file: self.viewer.path().map(str::to_owned),
            source_mode: self.viewer.mode == ViewMode::Source
                && self.viewer.data.as_ref().is_some_and(|d| d.has_diff()),
            cursor_side: pos.map(|p| p.side),
            cursor_line: pos.map(|p| p.line),
            all_files: self.files.all,
            show_files: (self.show_files != self.config.ui.show_files).then_some(self.show_files),
            show_comments: (self.show_comments != self.config.ui.show_comments)
                .then_some(self.show_comments),
            file_panel_width: self
                .files_width
                .filter(|_| self.files_width != self.config.ui.file_panel_width),
            comment_panel_width: self
                .comments_width
                .filter(|_| self.comments_width != self.config.ui.comment_panel_width),
            collapsed_dirs: self.files.collapsed.iter().cloned().collect(),
            show_resolved: self.panel.show_resolved,
            wrap: (self.viewer.wrap != self.config.ui.wrap_lines).then_some(self.viewer.wrap),
            split: (self.viewer.split != self.config.diff.split).then_some(self.viewer.split),
        }
    }

    pub fn save_ui(&mut self) {
        self.ui_due = None;
        if self.ui_locked {
            return;
        }
        if let Err(err) = self.store.save_ui(&self.ui_state()) {
            self.warn(format!("Could not save interface state: {err:#}"));
        }
    }
}
