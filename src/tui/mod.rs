pub mod comment_editor;
pub mod comments;
pub mod files;
pub mod layout;
mod shortcuts;
pub mod text;
pub mod theme;
pub mod viewer;
pub mod watch;

use crate::action::{Action, KeyMap};
use crate::app::{App, Loader, Modal, Msg};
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
use shortcuts::{footer, help};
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

/// How the user is engaging with a side panel.
#[derive(Clone, Copy, Debug)]
pub struct Attention {
    pub focused: bool,
    pub hover: Option<(u16, u16)>,
}

pub fn fill(buf: &mut Buffer, rect: Rect, color: Color) {
    if color != Color::Reset {
        buf.set_style(rect.intersection(buf.area), Style::new().bg(color));
    }
}

/// A tab or toggle. `state` is (active, under the pointer, in the focused
/// panel). Returns the next column.
pub fn chip(
    buf: &mut Buffer,
    clip: Rect,
    (x, y): (u16, u16),
    label: &str,
    (active, hovered, focused): (bool, bool, bool),
    theme: &Theme,
) -> u16 {
    let style = match (active, focused) {
        (true, true) => Style::new().fg(theme.focus).add_modifier(Modifier::BOLD),
        (true, false) => Style::new()
            .fg(theme.foreground)
            .add_modifier(Modifier::BOLD),
        (false, _) => Style::new().fg(theme.muted),
    };
    let background = if active {
        theme.selection
    } else if hovered {
        theme.hover
    } else {
        Color::Reset
    };
    let end = put(buf, clip, x, y, label, style);
    fill(buf, Rect::new(x, y, end.saturating_sub(x), 1), background);
    end
}

/// Marks a selected list row: a bar at the left edge and, when the theme
/// has one, a background that is stronger in the focused panel.
pub fn bar(buf: &mut Buffer, area: Rect, y: u16, focused: bool, theme: &Theme) {
    let background = if focused {
        theme.selection
    } else {
        theme.surface
    };
    fill(buf, Rect::new(area.x, y, area.width, 1), background);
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
    fill(buf, area, theme.surface);
    let x = put(
        buf,
        area,
        area.x + 1,
        area.y,
        "margin",
        Style::new().fg(theme.focus).add_modifier(Modifier::BOLD),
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
    let mut parts = vec![
        (text::label(&app.scope.spec.label()), theme.foreground),
        (format!("{files} changed"), theme.muted),
        (
            format!("{} open", counts.open),
            if counts.open > 0 {
                theme.comment_marker
            } else {
                theme.muted
            },
        ),
    ];
    if counts.outdated > 0 {
        parts.push((
            format!("{} outdated", counts.outdated),
            theme.comment_outdated,
        ));
    }
    let width: usize = parts.iter().map(|(part, _)| text::width(part) + 3).sum();
    let room = (area.x + area.width).saturating_sub(x + 2) as usize;
    if width > room + 2 {
        if room < 10 {
            return;
        }
        let scope = text::truncate(&parts[0].0, room.saturating_sub(1));
        let rx = (area.x + area.width).saturating_sub(text::width(&scope) as u16 + 1);
        put(buf, area, rx, area.y, &scope, muted);
        return;
    }
    let mut rx = (area.x + area.width).saturating_sub(width as u16 - 2);
    for (index, (part, color)) in parts.iter().enumerate() {
        if index > 0 {
            rx = put(buf, area, rx, area.y, " · ", muted);
        }
        rx = put(buf, area, rx, area.y, part, Style::new().fg(*color));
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
    if let Modal::Editor(editor) = &app.modal {
        return Some(editor.title.clone());
    }
    if let Some(comment) = &app.moving {
        let target = if comment.anchor.is_some() {
            "Choose a line or range"
        } else {
            "Choose a file"
        };
        return Some(format!("Moving {} · {target}", comment.id));
    }
    if viewer.selection.is_some() {
        let (low, high) = viewer.selection_bounds();
        let lines = (low..=high)
            .filter(|index| {
                viewer.rows.get(*index).is_some_and(|r| r.is_source()) && viewer.is_selected(*index)
            })
            .count();
        return Some(format!(
            "Selecting {lines} {}",
            if lines == 1 { "line" } else { "lines" }
        ));
    }
    let data = viewer.data.as_ref()?;
    let short = |oid: &str| oid.chars().take(8).collect::<String>();
    match (&data.new, &data.old) {
        (None, Some(old)) => Some(format!(
            "Deleted file · base {}",
            old.revision.as_deref().map(short).unwrap_or_default()
        )),
        (Some(new), _) => new
            .revision
            .as_deref()
            .map(|oid| format!("Revision {} · historical file", short(oid))),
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
    if area.height < 7 || area.width < 20 {
        put(
            buf,
            area,
            area.x,
            area.y,
            "Enlarge terminal",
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
            Attention {
                focused: app.focus == Focus::Files && !modal_open,
                hover: app.hover,
            },
            theme,
            files_area,
            buf,
        );
    }
    let mut cursor = None;
    if let Some(viewer_area) = layout.viewer {
        let editor = match &app.modal {
            Modal::Editor(editor) => Some(editor),
            _ => None,
        };
        cursor = viewer::View {
            state: &app.viewer,
            theme,
            focused: app.focus == Focus::Viewer || editor.is_some(),
            line_numbers: app.config.ui.line_numbers,
            notice: viewer_notice(app),
            selected: app.panel.selected.as_deref(),
            hover: app.hover,
            editor,
        }
        .render(viewer_area, buf);
    }
    if let Some(comments_area) = layout.comments {
        let visible = app.panel.visible(&app.comments);
        comments::render(
            &app.panel,
            &visible,
            Counts::of(&app.comments),
            Attention {
                focused: app.focus == Focus::Comments && !modal_open,
                hover: app.hover,
            },
            theme,
            comments_area,
            buf,
        );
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
        enter(mouse)
            .and_then(|()| {
                Ok(Screen {
                    terminal: Terminal::new(CrosstermBackend::new(stdout()))?,
                    mouse,
                })
            })
            .inspect_err(|_| leave())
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

fn terminal_colors(theme: &str) -> Option<(theme::Rgb, theme::Rgb)> {
    if !theme.eq_ignore_ascii_case("terminal") && !theme.eq_ignore_ascii_case("auto") {
        return None;
    }
    let mut options = terminal_colorsaurus::QueryOptions::default();
    options.timeout = Duration::from_millis(200);
    let palette = terminal_colorsaurus::color_palette(options).ok()?;
    Some((
        palette.background.scale_to_8bit(),
        palette.foreground.scale_to_8bit(),
    ))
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
        terminal_colors(&config.ui.theme),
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
                let hint = app
                    .keymap
                    .hint(app.context(), Action::Refresh)
                    .map(|key| format!("Press {key} to refresh. "))
                    .unwrap_or_default();
                app.warn(format!("File watching unavailable. {hint}{err}"));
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
