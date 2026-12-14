use super::Span;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use syntect::easy::HighlightLines;
use syntect::highlighting::{
    Color, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Syntax colour slots. The highlighter records slots rather than colours so
/// cached results stay valid across themes.
pub mod slot {
    pub const DEFAULT: u8 = 0;
    pub const COMMENT: u8 = 1;
    pub const KEYWORD: u8 = 2;
    pub const PUNCTUATION: u8 = 3;
    pub const CONSTANT: u8 = 4;
    pub const FUNCTION: u8 = 5;
    pub const TYPE: u8 = 6;
    pub const STRING: u8 = 7;
    pub const INVALID: u8 = 8;
    pub const COUNT: usize = 9;
}

const MAX_BYTES: usize = 768 * 1024;
const MAX_LINE_BYTES: usize = 4_000;
const BUDGET: Duration = Duration::from_millis(1_500);

const SCOPES: [(&str, u8); 8] = [
    ("comment, punctuation.definition.comment", slot::COMMENT),
    ("keyword, storage, entity.name.tag", slot::KEYWORD),
    ("keyword.operator, punctuation", slot::PUNCTUATION),
    (
        "constant, variable.language, constant.character.escape",
        slot::CONSTANT,
    ),
    (
        "entity.name.function, support.function, variable.function",
        slot::FUNCTION,
    ),
    (
        "entity.name.type, support.type, support.class, entity.other.attribute-name",
        slot::TYPE,
    ),
    ("string, markup.inserted", slot::STRING),
    ("invalid, markup.deleted", slot::INVALID),
];

struct Engine {
    syntaxes: SyntaxSet,
    theme: Theme,
}

fn slot_color(slot: u8) -> Color {
    Color {
        r: slot,
        g: 0,
        b: 0,
        a: 255,
    }
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let scopes = SCOPES
            .iter()
            .filter_map(|(selector, slot)| {
                Some(ThemeItem {
                    scope: selector.parse::<ScopeSelectors>().ok()?,
                    style: StyleModifier {
                        foreground: Some(slot_color(*slot)),
                        ..Default::default()
                    },
                })
            })
            .collect();
        Engine {
            syntaxes: two_face::syntax::extra_newlines(),
            theme: Theme {
                settings: ThemeSettings {
                    foreground: Some(slot_color(slot::DEFAULT)),
                    ..Default::default()
                },
                scopes,
                ..Default::default()
            },
        }
    })
}

fn syntax_for<'a>(set: &'a SyntaxSet, path: &str, first_line: &str) -> Option<&'a SyntaxReference> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map(|(_, ext)| ext);
    set.find_syntax_by_extension(name)
        .or_else(|| extension.and_then(|ext| set.find_syntax_by_extension(ext)))
        .or_else(|| set.find_syntax_by_first_line(first_line))
}

/// Highlights a complete snapshot so multi-line constructs keep their state.
/// Returns one span list per line; lines past the work budget are left plain.
pub fn highlight(path: &str, lines: &[String]) -> Vec<Vec<Span>> {
    let total: usize = lines.iter().map(|line| line.len() + 1).sum();
    if total > MAX_BYTES || lines.iter().any(|line| line.len() > MAX_LINE_BYTES) {
        return Vec::new();
    }
    let engine = engine();
    let first = lines.first().map(String::as_str).unwrap_or_default();
    let Some(syntax) = syntax_for(&engine.syntaxes, path, first) else {
        return Vec::new();
    };
    let mut highlighter = HighlightLines::new(syntax, &engine.theme);
    let started = Instant::now();
    let mut out = Vec::with_capacity(lines.len());
    let mut buffer = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index % 64 == 0 && started.elapsed() > BUDGET {
            break;
        }
        buffer.clear();
        buffer.push_str(line);
        buffer.push('\n');
        let Ok(regions) = highlighter.highlight_line(&buffer, &engine.syntaxes) else {
            break;
        };
        let mut spans: Vec<Span> = Vec::new();
        let mut offset = 0u32;
        for (style, text) in regions {
            let end = (offset + text.len() as u32).min(line.len() as u32);
            let slot = style.foreground.r;
            if slot != slot::DEFAULT && end > offset {
                match spans.last_mut() {
                    Some(last) if last.slot == slot && last.end == offset => last.end = end,
                    _ => spans.push(Span {
                        start: offset,
                        end,
                        slot,
                    }),
                }
            }
            offset += text.len() as u32;
        }
        out.push(spans);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(path: &str, source: &str) -> Vec<Vec<(String, u8)>> {
        let lines: Vec<String> = source.lines().map(String::from).collect();
        highlight(path, &lines)
            .iter()
            .zip(&lines)
            .map(|(spans, line)| {
                spans
                    .iter()
                    .map(|s| (line[s.start as usize..s.end as usize].to_owned(), s.slot))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn assigns_slots_by_scope() {
        let out = slots("src/x.rs", "fn main() { let s = \"hi\"; } // done");
        let line = &out[0];
        assert!(line.contains(&("fn".to_owned(), slot::KEYWORD)));
        assert!(line.contains(&("main".to_owned(), slot::FUNCTION)));
        assert!(
            line.iter()
                .any(|(t, s)| t.contains("hi") && *s == slot::STRING)
        );
        assert!(
            line.iter()
                .any(|(t, s)| t.contains("done") && *s == slot::COMMENT)
        );
    }

    #[test]
    fn keeps_state_across_lines() {
        let out = slots("a.rs", "/* open\nstill comment\n*/ fn f() {}");
        assert!(out[1].iter().all(|(_, s)| *s == slot::COMMENT));
        assert!(!out[1].is_empty());
    }

    #[test]
    fn unknown_types_are_left_plain() {
        assert!(highlight("data.unknownext", &["plain text".to_owned()]).is_empty());
    }
}
