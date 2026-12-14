use crate::document::highlight::slot;
use anyhow::{Context, Result, anyhow, bail};
use ratatui::style::Color;
use std::path::Path;

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorDepth {
    TrueColor,
    Indexed,
    Ansi,
}

impl ColorDepth {
    pub fn detect(env: &dyn Fn(&str) -> Option<String>) -> ColorDepth {
        let colorterm = env("COLORTERM").unwrap_or_default().to_lowercase();
        let term = env("TERM").unwrap_or_default().to_lowercase();
        if colorterm.contains("truecolor") || colorterm.contains("24bit") || term.contains("direct")
        {
            ColorDepth::TrueColor
        } else if ["256color", "kitty", "ghostty", "alacritty", "wezterm"]
            .iter()
            .any(|hint| term.contains(hint))
        {
            ColorDepth::Indexed
        } else {
            ColorDepth::Ansi
        }
    }
}

/// Semantic colours used by every component. `Color::Reset` as a background
/// means "leave the terminal's own background".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub background: Color,
    pub foreground: Color,
    pub muted: Color,
    pub border: Color,
    pub focus: Color,
    pub selection: Color,
    pub cursor: Color,
    /// Quiet background of bars, bands and comment blocks.
    pub surface: Color,
    /// Background under the pointer and of active controls.
    pub hover: Color,
    pub diff_added_bg: Color,
    pub diff_deleted_bg: Color,
    pub diff_added_fg: Color,
    pub diff_deleted_fg: Color,
    pub diff_added_emphasis: Color,
    pub diff_deleted_emphasis: Color,
    pub comment_marker: Color,
    pub comment_selected: Color,
    pub comment_resolved: Color,
    pub comment_outdated: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub search_match: Color,
    pub syntax: [Color; slot::COUNT],
}

/// The eight seed colours a palette is derived from, after the Convex themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    pub paper: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    pub progress: Rgb,
    pub secondary: Rgb,
    pub add: Rgb,
    pub remove: Rgb,
    pub keyword: Rgb,
}

const fn rgb(value: u32) -> Rgb {
    let [_, r, g, b] = value.to_be_bytes();
    (r, g, b)
}

#[rustfmt::skip]
const fn palette(name: &'static str, seeds: [u32; 8]) -> Palette {
    Palette {
        name,
        paper: rgb(seeds[0]), ink: rgb(seeds[1]), accent: rgb(seeds[2]), progress: rgb(seeds[3]),
        secondary: rgb(seeds[4]), add: rgb(seeds[5]), remove: rgb(seeds[6]), keyword: rgb(seeds[7]),
    }
}

#[rustfmt::skip]
pub const PALETTES: [Palette; 10] = [
    //                    paper     ink       accent    progress  secondary add       remove    keyword
    palette("sora",      [0xf9f9f8, 0x303d4b, 0x89c9ed, 0x006db8, 0x39688a, 0x257060, 0xa73d52, 0x5c5990]),
    palette("washi",     [0xf9f7f2, 0x343b36, 0x89a799, 0x386658, 0x3a6359, 0x386647, 0xa33d4a, 0x805447]),
    palette("sakura",    [0xfbf8f8, 0x47374e, 0xe397b9, 0xa93d6d, 0x7b4e76, 0x276960, 0xa33756, 0x60568d]),
    palette("fuji",      [0xf8f7fa, 0x332c43, 0x967ac2, 0x714da4, 0x644b86, 0x206957, 0xa03751, 0x365f84]),
    palette("ruri",      [0xf5f7f9, 0x182746, 0x305aa5, 0x2455a5, 0x395f7c, 0x176752, 0x9c3249, 0x684883]),
    palette("yozora",    [0x10151d, 0xdce6f1, 0x8ac6f4, 0x77bdf6, 0xa7c9dd, 0x87cdb8, 0xf1989f, 0xb7adf1]),
    palette("sumi",      [0x191919, 0xe7e2d9, 0xd4b994, 0xd7bb94, 0xbec7d1, 0xa8c9a2, 0xe9a198, 0xc7b5d9]),
    palette("hisui",     [0x101815, 0xe0eee6, 0x81cdb0, 0x77c8a6, 0xd9be91, 0xa6d59b, 0xf09b8f, 0xa6bfe3]),
    palette("shinonome", [0x242021, 0xf3e9e5, 0xf19580, 0xee9a80, 0xe7bf9e, 0x8dd1b9, 0xf08ca1, 0xc5b4e6]),
    palette("yamabuki",  [0x21201e, 0xf2ebd9, 0xf4c153, 0xebc05e, 0xafc9db, 0xb5d29e, 0xf0987e, 0xdbaab5]),
];

pub fn builtin_names() -> Vec<&'static str> {
    ["auto", "terminal"]
        .into_iter()
        .chain(PALETTES.iter().map(|p| p.name))
        .collect()
}

/// `amount` is the weight of `a`: 1.0 is all `a`, 0.0 is all `b`.
pub fn blend(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    let mix = |x: u8, y: u8| (f32::from(x) * amount + f32::from(y) * (1.0 - amount)).round() as u8;
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

pub fn is_light(color: Rgb) -> bool {
    0.299 * f32::from(color.0) + 0.587 * f32::from(color.1) + 0.114 * f32::from(color.2) > 140.0
}

fn cube_index(value: u8) -> u8 {
    match value {
        0..=47 => 0,
        48..=114 => 1,
        _ => (value - 35) / 40,
    }
}

fn to_indexed((r, g, b): Rgb) -> Color {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let (ri, gi, bi) = (cube_index(r), cube_index(g), cube_index(b));
    let cube = (
        LEVELS[ri as usize],
        LEVELS[gi as usize],
        LEVELS[bi as usize],
    );
    let average = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let gray_step = ((average.saturating_sub(3)) / 10).min(23) as u8;
    let gray = 8 + gray_step * 10;
    let distance = |c: Rgb| {
        let d = |x: u8, y: u8| (i32::from(x) - i32::from(y)).pow(2);
        d(c.0, r) + d(c.1, g) + d(c.2, b)
    };
    if distance((gray, gray, gray)) < distance(cube) {
        Color::Indexed(232 + gray_step)
    } else {
        Color::Indexed(16 + 36 * ri + 6 * gi + bi)
    }
}

fn to_ansi((r, g, b): Rgb) -> Color {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 24 {
        return match max {
            0..=70 => Color::Black,
            71..=150 => Color::DarkGray,
            151..=215 => Color::Gray,
            _ => Color::White,
        };
    }
    let on = |value: u8| value - min > (max - min) / 2;
    match (on(r), on(g), on(b)) {
        (true, false, false) => Color::Red,
        (false, true, false) => Color::Green,
        (true, true, false) => Color::Yellow,
        (false, false, true) => Color::Blue,
        (true, false, true) => Color::Magenta,
        (false, true, true) => Color::Cyan,
        _ => Color::Gray,
    }
}

fn adapt(color: Color, depth: ColorDepth, background: bool) -> Color {
    match (color, depth) {
        (Color::Rgb(r, g, b), ColorDepth::Indexed) => to_indexed((r, g, b)),
        (Color::Rgb(..), ColorDepth::Ansi) if background => Color::Reset,
        (Color::Rgb(r, g, b), ColorDepth::Ansi) => to_ansi((r, g, b)),
        (other, _) => other,
    }
}

const TOKENS: [&str; 32] = [
    "background",
    "foreground",
    "muted",
    "border",
    "focus",
    "selection",
    "cursor",
    "surface",
    "hover",
    "diff.added.background",
    "diff.deleted.background",
    "diff.added.foreground",
    "diff.deleted.foreground",
    "diff.added.emphasis",
    "diff.deleted.emphasis",
    "comment.marker",
    "comment.selected",
    "comment.resolved",
    "comment.outdated",
    "status.success",
    "status.warning",
    "status.error",
    "search.match",
    "syntax.text",
    "syntax.comment",
    "syntax.keyword",
    "syntax.punctuation",
    "syntax.constant",
    "syntax.function",
    "syntax.type",
    "syntax.string",
    "syntax.invalid",
];

impl Theme {
    /// Uses only the terminal's own sixteen colours and default background.
    pub fn terminal() -> Theme {
        Theme {
            name: "terminal".to_owned(),
            background: Color::Reset,
            foreground: Color::Reset,
            muted: Color::DarkGray,
            border: Color::DarkGray,
            focus: Color::Cyan,
            selection: Color::Reset,
            cursor: Color::Reset,
            surface: Color::Reset,
            hover: Color::Reset,
            diff_added_bg: Color::Reset,
            diff_deleted_bg: Color::Reset,
            diff_added_fg: Color::Green,
            diff_deleted_fg: Color::Red,
            diff_added_emphasis: Color::Reset,
            diff_deleted_emphasis: Color::Reset,
            comment_marker: Color::Yellow,
            comment_selected: Color::Cyan,
            comment_resolved: Color::DarkGray,
            comment_outdated: Color::Magenta,
            success: Color::Green,
            warning: Color::Yellow,
            error: Color::Red,
            search_match: Color::Reset,
            syntax: [
                Color::Reset,
                Color::DarkGray,
                Color::Magenta,
                Color::Reset,
                Color::Cyan,
                Color::Blue,
                Color::Yellow,
                Color::Green,
                Color::Red,
            ],
        }
    }

    /// The terminal theme once the terminal has reported its own colours:
    /// text stays in the sixteen ANSI colours, and the backgrounds that
    /// give the interface depth are blended from the reported pair.
    pub fn terminal_on(paper: Rgb, ink: Rgb) -> Theme {
        let base = Self::paper_palette(Some(paper));
        let shades = Self::from_palette(&Palette {
            paper,
            ink,
            ..*base
        });
        Theme {
            muted: shades.muted,
            border: shades.border,
            selection: shades.selection,
            cursor: shades.cursor,
            surface: shades.surface,
            hover: shades.hover,
            diff_added_bg: shades.diff_added_bg,
            diff_deleted_bg: shades.diff_deleted_bg,
            diff_added_emphasis: shades.diff_added_emphasis,
            diff_deleted_emphasis: shades.diff_deleted_emphasis,
            comment_resolved: shades.comment_resolved,
            search_match: shades.search_match,
            ..Theme::terminal()
        }
    }

    fn paper_palette(background: Option<Rgb>) -> &'static Palette {
        let light = background.is_some_and(is_light);
        PALETTES
            .iter()
            .find(|p| is_light(p.paper) == light)
            .expect("light and dark palettes")
    }

    pub fn from_palette(p: &Palette) -> Theme {
        let c = |(r, g, b): Rgb| Color::Rgb(r, g, b);
        let light = is_light(p.paper);
        let tint = |seed, weight| c(blend(seed, p.paper, weight));
        let ink = tint(p.ink, if light { 0.88 } else { 0.84 });
        let tone = |seed| tint(blend(seed, p.ink, 0.82), if light { 0.96 } else { 0.90 });
        let accent = blend(p.accent, p.progress, 0.55);
        let surface = blend(p.ink, p.secondary, 0.65);
        let focus = tone(p.progress);
        let warning = tone(blend(p.remove, p.secondary, 0.6));
        let added = tone(p.add);
        let deleted = tone(p.remove);
        let secondary = tone(p.secondary);
        let muted = tint(p.ink, if light { 0.72 } else { 0.68 });
        Theme {
            name: p.name.to_owned(),
            background: c(p.paper),
            foreground: ink,
            muted,
            border: tint(surface, 0.24),
            focus,
            selection: tint(accent, 0.21),
            cursor: tint(accent, 0.14),
            surface: tint(surface, 0.055),
            hover: tint(surface, 0.10),
            diff_added_bg: tint(p.add, 0.13),
            diff_deleted_bg: tint(p.remove, 0.13),
            diff_added_fg: added,
            diff_deleted_fg: deleted,
            diff_added_emphasis: tint(p.add, 0.24),
            diff_deleted_emphasis: tint(p.remove, 0.24),
            comment_marker: secondary,
            comment_selected: focus,
            comment_resolved: muted,
            comment_outdated: warning,
            success: added,
            warning,
            error: deleted,
            search_match: tint(p.keyword, 0.28),
            syntax: [
                ink,
                muted,
                tone(p.keyword),
                tint(p.ink, 0.78),
                secondary,
                focus,
                secondary,
                added,
                deleted,
            ],
        }
    }

    pub fn builtin(name: &str) -> Option<Theme> {
        let name = match name.to_ascii_lowercase().as_str() {
            "auto" => return Some(Self::from_palette(Self::paper_palette(None))),
            "dark" => "sumi".to_owned(),
            "light" => "washi".to_owned(),
            other => other.to_owned(),
        };
        if name == "terminal" {
            return Some(Theme::terminal());
        }
        PALETTES
            .iter()
            .find(|p| p.name == name)
            .map(Theme::from_palette)
    }

    fn token(&mut self, name: &str) -> Option<&mut Color> {
        Some(match name {
            "background" => &mut self.background,
            "foreground" => &mut self.foreground,
            "muted" => &mut self.muted,
            "border" => &mut self.border,
            "focus" => &mut self.focus,
            "selection" => &mut self.selection,
            "cursor" => &mut self.cursor,
            "surface" => &mut self.surface,
            "hover" => &mut self.hover,
            "diff.added.background" => &mut self.diff_added_bg,
            "diff.deleted.background" => &mut self.diff_deleted_bg,
            "diff.added.foreground" => &mut self.diff_added_fg,
            "diff.deleted.foreground" => &mut self.diff_deleted_fg,
            "diff.added.emphasis" => &mut self.diff_added_emphasis,
            "diff.deleted.emphasis" => &mut self.diff_deleted_emphasis,
            "comment.marker" => &mut self.comment_marker,
            "comment.selected" => &mut self.comment_selected,
            "comment.resolved" => &mut self.comment_resolved,
            "comment.outdated" => &mut self.comment_outdated,
            "status.success" => &mut self.success,
            "status.warning" => &mut self.warning,
            "status.error" => &mut self.error,
            "search.match" => &mut self.search_match,
            "syntax.text" => &mut self.syntax[slot::DEFAULT as usize],
            "syntax.comment" => &mut self.syntax[slot::COMMENT as usize],
            "syntax.keyword" => &mut self.syntax[slot::KEYWORD as usize],
            "syntax.punctuation" => &mut self.syntax[slot::PUNCTUATION as usize],
            "syntax.constant" => &mut self.syntax[slot::CONSTANT as usize],
            "syntax.function" => &mut self.syntax[slot::FUNCTION as usize],
            "syntax.type" => &mut self.syntax[slot::TYPE as usize],
            "syntax.string" => &mut self.syntax[slot::STRING as usize],
            "syntax.invalid" => &mut self.syntax[slot::INVALID as usize],
            _ => return None,
        })
    }

    /// Parses a custom theme file: an optional `base` built-in plus token
    /// overrides, written either as dotted keys or nested tables.
    pub fn from_toml(name: &str, text: &str) -> Result<Theme> {
        let table: toml::Table = toml::from_str(text)?;
        let base = match table.get("base") {
            None => "terminal",
            Some(toml::Value::String(base)) => base,
            Some(_) => bail!("base must be the name of a built-in theme"),
        };
        let mut theme = Theme::builtin(base).ok_or_else(|| {
            anyhow!(
                "unknown base theme \"{base}\" (built-in themes: {})",
                builtin_names().join(", ")
            )
        })?;
        theme.name = name.to_owned();
        let mut entries = Vec::new();
        flatten("", &table, &mut entries);
        for (key, value) in entries {
            if key == "base" {
                continue;
            }
            let toml::Value::String(value) = value else {
                bail!("{key}: expected a colour string");
            };
            let color = parse_color(value).ok_or_else(|| {
                anyhow!("{key}: invalid colour \"{value}\" (use #rrggbb, an ANSI colour name, 0-255, or \"default\")")
            })?;
            match theme.token(&key) {
                Some(slot) => *slot = color,
                None => bail!(
                    "{key}: unknown theme token (known tokens: {})",
                    TOKENS.join(", ")
                ),
            }
        }
        Ok(theme)
    }

    /// Resolves a theme by name: a file in `themes_dir` wins over a built-in.
    /// `terminal` holds the terminal's own background and foreground when
    /// it reported them.
    pub fn load(
        name: &str,
        themes_dir: Option<&Path>,
        depth: ColorDepth,
        terminal: Option<(Rgb, Rgb)>,
    ) -> Result<Theme> {
        let custom = themes_dir
            .map(|dir| dir.join(format!("{name}.toml")))
            .filter(|path| path.is_file());
        let theme = match custom {
            Some(path) => {
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?;
                Theme::from_toml(name, &text)
                    .with_context(|| format!("invalid theme {}", path.display()))?
            }
            None if name.eq_ignore_ascii_case("auto") => {
                if depth == ColorDepth::Ansi {
                    Theme::terminal()
                } else {
                    Self::from_palette(Self::paper_palette(terminal.map(|(bg, _)| bg)))
                }
            }
            None if name.eq_ignore_ascii_case("terminal") && terminal.is_some() => {
                let (paper, ink) = terminal.unwrap_or_default();
                Theme::terminal_on(paper, ink)
            }
            None => Theme::builtin(name).ok_or_else(|| {
                anyhow!(
                    "unknown theme \"{name}\" (built-in themes: {}; custom themes live in ~/.config/margin/themes/<name>.toml)",
                    builtin_names().join(", ")
                )
            })?,
        };
        Ok(theme.adapted(depth))
    }

    /// Degrades true-colour values for terminals that cannot show them.
    pub fn adapted(mut self, depth: ColorDepth) -> Theme {
        const BACKGROUNDS: [&str; 10] = [
            "surface",
            "hover",
            "background",
            "selection",
            "cursor",
            "diff.added.background",
            "diff.deleted.background",
            "diff.added.emphasis",
            "diff.deleted.emphasis",
            "search.match",
        ];
        for name in TOKENS {
            if let Some(color) = self.token(name) {
                *color = adapt(*color, depth, BACKGROUNDS.contains(&name));
            }
        }
        self
    }
}

fn flatten<'a>(prefix: &str, table: &'a toml::Table, out: &mut Vec<(String, &'a toml::Value)>) {
    for (key, value) in table {
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(inner) => flatten(&name, inner, out),
            other => out.push((name, other)),
        }
    }
}

pub fn parse_color(text: &str) -> Option<Color> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() != 6 {
            return None;
        }
        let value = u32::from_str_radix(hex, 16).ok()?;
        let (r, g, b) = rgb(value);
        return Some(Color::Rgb(r, g, b));
    }
    if let Ok(index) = text.parse::<u8>() {
        return Some(Color::Indexed(index));
    }
    Some(match text.replace(['-', '_', ' '], "").as_str() {
        "default" | "reset" | "none" => Color::Reset,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "gray" | "grey" | "white" => Color::Gray,
        "darkgray" | "darkgrey" | "brightblack" => Color::DarkGray,
        "brightred" | "lightred" => Color::LightRed,
        "brightgreen" | "lightgreen" => Color::LightGreen,
        "brightyellow" | "lightyellow" => Color::LightYellow,
        "brightblue" | "lightblue" => Color::LightBlue,
        "brightmagenta" | "lightmagenta" => Color::LightMagenta,
        "brightcyan" | "lightcyan" => Color::LightCyan,
        "brightwhite" => Color::White,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_theme_resolves() {
        for name in builtin_names().into_iter().filter(|n| *n != "auto") {
            assert_eq!(Theme::builtin(name).unwrap().name, name);
        }
        assert_eq!(Theme::builtin("dark").unwrap().name, "sumi");
        assert!(Theme::builtin("nope").is_none());
    }

    #[test]
    fn auto_matches_terminal_brightness_and_respects_colour_depth() {
        let light = Some(((249, 249, 249), (0, 0, 0)));
        let dark = Some(((15, 15, 15), (240, 240, 240)));
        for (background, expected) in [(light, "sora"), (dark, "yozora"), (None, "yozora")] {
            let theme = Theme::load("auto", None, ColorDepth::TrueColor, background).unwrap();
            assert_eq!(theme.name, expected);
            assert!(matches!(theme.background, Color::Rgb(..)));
        }
        let indexed = Theme::load("auto", None, ColorDepth::Indexed, light).unwrap();
        assert!(matches!(indexed.background, Color::Indexed(_)));
        assert_eq!(
            Theme::load("auto", None, ColorDepth::Ansi, light).unwrap(),
            Theme::terminal()
        );
    }

    #[test]
    fn palettes_derive_restrained_diff_tints() {
        let sumi = Theme::builtin("sumi").unwrap();
        assert_eq!(sumi.background, Color::Rgb(0x19, 0x19, 0x19));
        let Color::Rgb(r, g, b) = sumi.diff_added_bg else {
            panic!("expected rgb");
        };
        assert!(g > r && g > b && g < 0x50);
    }

    #[test]
    fn the_terminal_theme_gains_depth_from_reported_colours() {
        let flat = Theme::load("terminal", None, ColorDepth::TrueColor, None).unwrap();
        assert_eq!(flat, Theme::terminal());
        assert_eq!(flat.surface, Color::Reset);
        let paper = (0x10, 0x10, 0x10);
        let deep = Theme::load(
            "terminal",
            None,
            ColorDepth::TrueColor,
            Some((paper, (0xee, 0xee, 0xee))),
        )
        .unwrap();
        assert_eq!(deep.background, Color::Reset);
        assert_eq!(deep.syntax, flat.syntax);
        let Color::Rgb(r, g, b) = deep.surface else {
            panic!("expected rgb");
        };
        assert!(r > 0x10 && r < 0x30 && r.abs_diff(g) <= 3 && g.abs_diff(b) <= 3);
        let Color::Rgb(r, g, b) = deep.diff_added_bg else {
            panic!("expected rgb");
        };
        assert!(g > r && g > b && g < 0x50);
    }

    #[test]
    fn custom_themes_override_tokens_on_a_base() {
        let theme = Theme::from_toml(
            "mine",
            "base = \"sumi\"\nfocus = \"#ffcc00\"\n\"comment.marker\" = \"cyan\"\n[diff.added]\nbackground = \"22\"\n[syntax]\nkeyword = \"default\"\n",
        )
        .unwrap();
        assert_eq!(theme.name, "mine");
        assert_eq!(theme.focus, Color::Rgb(0xff, 0xcc, 0x00));
        assert_eq!(theme.comment_marker, Color::Cyan);
        assert_eq!(theme.diff_added_bg, Color::Indexed(22));
        assert_eq!(theme.syntax[slot::KEYWORD as usize], Color::Reset);
        assert_eq!(theme.foreground, Theme::builtin("sumi").unwrap().foreground);
    }

    #[test]
    fn custom_theme_errors_name_the_problem() {
        let unknown = Theme::from_toml("x", "glow = \"red\"\n").unwrap_err();
        assert!(unknown.to_string().contains("glow: unknown theme token"));
        let bad = Theme::from_toml("x", "focus = \"#12\"\n").unwrap_err();
        assert!(bad.to_string().contains("focus: invalid colour"));
    }

    #[test]
    fn colours_degrade_with_terminal_capability() {
        let sumi = Theme::builtin("sumi").unwrap();
        let indexed = sumi.clone().adapted(ColorDepth::Indexed);
        assert!(matches!(indexed.foreground, Color::Indexed(_)));
        assert!(matches!(indexed.diff_added_bg, Color::Indexed(_)));
        let ansi = sumi.adapted(ColorDepth::Ansi);
        assert_eq!(ansi.background, Color::Reset);
        assert_eq!(ansi.diff_added_bg, Color::Reset);
        assert_eq!(ansi.diff_deleted_fg, Color::Red);
        let env = |name: &str| (name == "COLORTERM").then(|| "truecolor".to_owned());
        assert_eq!(ColorDepth::detect(&env), ColorDepth::TrueColor);
        assert_eq!(ColorDepth::detect(&|_| None), ColorDepth::Ansi);
    }
}
