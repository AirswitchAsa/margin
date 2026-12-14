pub mod comment_editor;
pub mod comments;
pub mod files;
pub mod layout;
pub mod text;
pub mod theme;
pub mod viewer;
pub mod watch;

use crate::action::{Action, Context, KeyMap};
use crate::app::{App, Level, Loader, Modal, Msg};
use crate::config::{self, Config};
use crate::editor;
use crate::git::{Repo, ScopeSpec};
use crate::review::export::Counts;
use anyhow::{Result, anyhow};
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use layout::Focus;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::io::{Stdout, stdout};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use theme::{ColorDepth, Theme};

/// Writes `text` at (x, y), clipped to `clip`. Returns the next column.
pub fn put(buf: &mut Buffer, clip: Rect, x: u16, y: u16, text: &str, style: Style) -> u16 {
    let clip = clip.intersection(buf.area);
    if y < clip.y || y >= clip.y + clip.height || x < clip.x || x >= clip.x + clip.width {
        return x;
    }
    let room = (clip.x + clip.width - x) as usize;
    buf.set_stringn(x, y, text, room, style).0
}

/// Marks a selected list row: a bar at the left edge and, when the theme
/// has one, the selection background.
pub fn bar(buf: &mut Buffer, area: Rect, y: u16, focused: bool, theme: &Theme) {
    if theme.selection != Color::Reset && focused {
        let row = Rect::new(area.x, y, area.width, 1).intersection(buf.area);
        buf.set_style(row, Style::new().bg(theme.selection));
    }
    let color = if focused { theme.focus } else { theme.muted };
    put(buf, area, area.x, y, "▌", Style::new().fg(color));
}

fn rule(buf: &mut Buffer, area: Rect, y: u16, theme: &Theme) {
    let line = "─".repeat(area.width as usize);
    put(buf, area, area.x, y, &line, Style::new().fg(theme.border));
}

fn header(app: &App, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    let muted = Style::new().fg(theme.muted);
    let x = put(
        buf,
        area,
        area.x + 1,
        area.y,
        "margin",
        Style::new()
            .fg(theme.foreground)
            .add_modifier(Modifier::BOLD),
    );
    let x = put(buf, area, x, area.y, " / ", muted);
    let name = text::label(&app.repo.name());
    let x = put(
        buf,
        area,
        x,
        area.y,
        &name,
        Style::new().fg(theme.foreground),
    );
    let counts = Counts::of(&app.comments);
    let files = app.changed.len();
    let mut right = format!(
        "{} · {files} {} · {} open",
        text::label(&app.scope.spec.label()),
        if files == 1 { "file" } else { "files" },
        counts.open
    );
    if counts.outdated > 0 {
        right.push_str(&format!(" · {} outdated", counts.outdated));
    }
    let room = (area.x + area.width).saturating_sub(x + 3) as usize;
    let right = text::truncate(&right, room);
    let rx = (area.x + area.width).saturating_sub(text::width(&right) as u16 + 1);
    put(buf, area, rx, area.y, &right, muted);
}

const HINTS: [(Context, &[(Action, &str)]); 6] = [
    (
        Context::Files,
        &[
            (Action::Select, "Open"),
            (Action::ToggleScope, "Changes/All"),
            (Action::Search, "Search"),
            (Action::FocusNext, "Focus"),
            (Action::Help, "Help"),
            (Action::Quit, "Quit"),
        ],
    ),
    (
        Context::Viewer,
        &[
            (Action::FocusNext, "Focus"),
            (Action::AddComment, "Comment"),
            (Action::SelectRange, "Select"),
            (Action::ToggleSource, "Diff/Source"),
            (Action::OpenEditor, "Editor"),
            (Action::Search, "Search"),
            (Action::Help, "Help"),
        ],
    ),
    (
        Context::Comments,
        &[
            (Action::Jump, "Jump"),
            (Action::Edit, "Edit"),
            (Action::ToggleResolution, "Resolve"),
            (Action::Delete, "Delete"),
            (Action::ToggleResolved, "Resolved"),
            (Action::Search, "Search"),
            (Action::Help, "Help"),
        ],
    ),
    (
        Context::CommentEditor,
        &[(Action::Submit, "Submit"), (Action::Cancel, "Cancel")],
    ),
    (
        Context::Search,
        &[
            (Action::Confirm, "Accept"),
            (Action::NextResult, "Next"),
            (Action::Cancel, "Cancel"),
        ],
    ),
    (
        Context::Dialog,
        &[(Action::Confirm, "Yes"), (Action::Cancel, "No")],
    ),
];

/// Draws the footer and returns the cursor position of a text prompt.
fn footer(app: &App, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
    let theme = &app.theme;
    let muted = Style::new().fg(theme.muted);
    let strong = Style::new().fg(theme.foreground);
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
        (None, None) if matches!(app.modal, Modal::Editor(_)) => {
            ("Unsaved draft".to_owned(), muted)
        }
        (None, None) => ("All saved".to_owned(), muted),
    };
    let status = text::truncate(&status, (area.width as usize * 3 / 5).max(12));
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
            x = put(buf, left, x, area.y, &text::label(&search.query), strong);
            cursor = Some((x, area.y));
            x += 2;
        }
        Modal::ConfirmDelete { id } => {
            let prompt = format!("Delete {id}? This cannot be undone.  ");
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
    let hints = HINTS
        .iter()
        .find(|(c, _)| *c == context)
        .map(|(_, hints)| *hints)
        .unwrap_or(&[]);
    for (action, label) in hints {
        let Some(key) = app.keymap.hint(context, *action) else {
            continue;
        };
        let needed = text::width(&key) + 1 + label.len() + 2;
        if x as usize + needed > (left.x + left.width) as usize {
            break;
        }
        x = put(buf, left, x, area.y, &key, strong);
        x = put(buf, left, x + 1, area.y, label, muted) + 2;
    }
    cursor
}

fn help_lines(keymap: &KeyMap, current: Context) -> Vec<(String, String, bool)> {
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
        lines.push((context.title().to_owned(), String::new(), true));
        for binding in keymap.bindings(context) {
            let keys: Vec<String> = binding.keys.iter().map(|key| key.label()).collect();
            let keys = if keys.is_empty() {
                "unbound".to_owned()
            } else {
                keys.join(", ")
            };
            lines.push((keys, binding.help.to_owned(), false));
        }
    }
    lines
}

fn help(app: &App, scroll: usize, area: Rect, buf: &mut Buffer) {
    let theme = &app.theme;
    clear(buf, area, theme);
    let context = match app.focus {
        Focus::Files => Context::Files,
        Focus::Viewer => Context::Viewer,
        Focus::Comments => Context::Comments,
    };
    let lines = help_lines(&app.keymap, context);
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
                area.x + 4,
                y,
                left,
                Style::new().fg(theme.foreground),
            );
            put(
                buf,
                area,
                area.x + 30,
                y,
                right,
                Style::new().fg(theme.muted),
            );
        }
    }
}

fn clear(buf: &mut Buffer, area: Rect, theme: &Theme) {
    let area = area.intersection(buf.area);
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            buf[(x, y)].reset();
        }
    }
    buf.set_style(area, Style::new().bg(theme.background).fg(theme.foreground));
}

fn viewer_notice(app: &App) -> Option<String> {
    let viewer = &app.viewer;
    if viewer.selection.is_some() {
        let (low, high) = viewer.selection_bounds();
        return Some(format!("Selecting {} rows", high - low + 1));
    }
    let data = viewer.data.as_ref()?;
    let short = |oid: &str| oid.chars().take(8).collect::<String>();
    match (&data.new, &data.old) {
        (None, Some(old)) => Some(format!(
            "Deleted file · showing historical content from {}",
            old.revision.as_deref().map(short).unwrap_or_default()
        )),
        (Some(new), _) => new.revision.as_deref().map(|oid| {
            format!(
                "Historical content from {} · not the working tree",
                short(oid)
            )
        }),
        _ => None,
    }
}

/// Renders the whole interface. Returns the terminal cursor position when a
/// text input is active. Call `App::prepare` first.
pub fn draw(app: &App, buf: &mut Buffer) -> Option<(u16, u16)> {
    let theme = &app.theme;
    let area = buf.area;
    buf.set_style(area, Style::new().bg(theme.background).fg(theme.foreground));
    let layout = app.layout();
    if area.height < 5 || area.width < 20 {
        put(
            buf,
            area,
            area.x,
            area.y,
            "Terminal too small",
            Style::new().fg(theme.muted),
        );
        return None;
    }
    header(app, layout.header, buf);
    rule(buf, area, layout.body.y - 1, theme);
    rule(buf, area, layout.body.y + layout.body.height, theme);
    for x in [layout.files_divider, layout.comments_divider]
        .into_iter()
        .flatten()
    {
        for y in layout.body.y..layout.body.y + layout.body.height {
            put(buf, area, x, y, "│", Style::new().fg(theme.border));
        }
    }
    let modal_open = !matches!(app.modal, Modal::None | Modal::Search(_));
    if let Some(files_area) = layout.files {
        files::render(
            &app.files,
            app.viewer.path(),
            app.focus == Focus::Files && !modal_open,
            theme,
            files_area,
            buf,
        );
    }
    if let Some(viewer_area) = app.viewer_area(&layout) {
        let markers = app.markers();
        viewer::View {
            state: &app.viewer,
            theme,
            markers: &markers,
            focused: app.focus == Focus::Viewer || matches!(app.modal, Modal::Editor(_)),
            line_numbers: app.config.ui.line_numbers,
            inline_comments: app.config.ui.inline_comments,
            notice: viewer_notice(app),
        }
        .render(viewer_area, buf);
    }
    if let Some(comments_area) = layout.comments {
        let visible = app.panel.visible(&app.comments);
        comments::render(
            &app.panel,
            &visible,
            Counts::of(&app.comments).open,
            app.focus == Focus::Comments && !modal_open,
            theme,
            comments_area,
            buf,
        );
    }
    let mut cursor = None;
    if let (Modal::Editor(editor), Some(editor_area)) = (&app.modal, app.editor_area(&layout)) {
        cursor = comment_editor::render(editor, theme, editor_area, buf);
    }
    if let Modal::Help { scroll } = app.modal {
        help(app, scroll, layout.body, buf);
    }
    footer(app, layout.footer, buf).or(cursor)
}

struct Screen {
    terminal: Terminal<CrosstermBackend<Stdout>>,
    mouse: bool,
}

fn enter(mouse: bool) -> Result<()> {
    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
    if mouse {
        execute!(stdout(), EnableMouseCapture)?;
    }
    Ok(())
}

fn leave() {
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = disable_raw_mode();
}

impl Screen {
    fn open(mouse: bool) -> Result<Screen> {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            leave();
            hook(info);
        }));
        enter(mouse)?;
        Ok(Screen {
            terminal: Terminal::new(CrosstermBackend::new(stdout()))?,
            mouse,
        })
    }

    /// Hands the terminal to a child process and takes it back afterwards,
    /// whatever the child did.
    fn suspend<T>(&mut self, run: impl FnOnce() -> T) -> Result<T> {
        leave();
        let result = run();
        enter(self.mouse)?;
        // A fresh handle redraws everything on the new alternate screen
        // without querying the terminal, which not every terminal answers.
        self.terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
        Ok(result)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        leave();
    }
}

pub fn run(repo: Repo, config: Config, spec: ScopeSpec, source: bool) -> Result<()> {
    let keymap = KeyMap::new(&config.keybindings)
        .map_err(|errors| anyhow!("invalid keybindings:\n  {}", errors.join("\n  ")))?;
    let env = |name: &str| std::env::var(name).ok();
    let themes = config::config_dir().map(|dir| dir.join("themes"));
    let theme = Theme::load(
        &config.ui.theme,
        themes.as_deref(),
        ColorDepth::detect(&env),
    )?;
    let (tx, rx) = mpsc::channel::<Msg>();
    let loader = Loader::threaded(&repo, &spec, config.diff.context_lines, tx.clone());
    let mouse = config.ui.mouse;
    let mut app = App::new(repo, config, theme, keymap, &spec, source, loader)?;
    let mut screen = Screen::open(mouse)?;
    let mut watcher = None;
    loop {
        if app.dirty {
            app.dirty = false;
            let size = screen.terminal.size()?;
            app.prepare(Rect::new(0, 0, size.width, size.height));
            screen.terminal.draw(|frame| {
                if let Some(position) = draw(&app, frame.buffer_mut()) {
                    frame.set_cursor_position(position);
                }
            })?;
        }
        // Started after the first frame so slow watcher setup never delays it.
        if watcher.is_none() {
            let started = watch::start(&app.repo, tx.clone());
            if let Err(err) = &started {
                app.warn(format!(
                    "File watching is unavailable ({err}); press r to refresh"
                ));
            }
            watcher = Some(started);
        }
        let wait = Duration::from_millis(if app.busy() { 16 } else { 100 });
        if event::poll(wait)? {
            loop {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => app.handle_key(key),
                    Event::Mouse(mouse) => app.handle_mouse(mouse),
                    Event::Paste(text) => app.handle_paste(&text),
                    Event::Resize(..) => app.dirty = true,
                    _ => {}
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        while let Ok(msg) = rx.try_recv() {
            app.handle_msg(msg);
        }
        app.tick(Instant::now());
        if let Some(command) = app.take_terminal_editor() {
            let root = app.repo.root.clone();
            let result = screen.suspend(|| editor::run_blocking(&command, &root))?;
            app.editor_finished(result);
        }
        if app.quit {
            break;
        }
    }
    app.save_ui();
    Ok(())
}
