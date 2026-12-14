use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const TAB_WIDTH: usize = 4;

/// Characters that must never reach the terminal as-is: control codes
/// (including ESC) and bidirectional overrides that can disguise source.
pub fn is_unsafe(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Single-line label text: unsafe characters and tabs become harmless.
pub fn label(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\t' => ' ',
            c if is_unsafe(c) => '·',
            c => c,
        })
        .collect()
}

pub fn width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Longest prefix that fits in `max` columns.
pub fn fit(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (index, c) in text.char_indices() {
        used += c.width().unwrap_or(0);
        if used > max {
            return &text[..index];
        }
    }
    text
}

pub fn truncate(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    format!("{}…", fit(text, max - 1))
}

/// Keeps the end of the text, which is the informative part of a path.
pub fn truncate_left(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut used = 0;
    let mut start = text.len();
    for (index, c) in text.char_indices().rev() {
        used += c.width().unwrap_or(0);
        if used > max - 1 {
            break;
        }
        start = index;
    }
    format!("…{}", &text[start..])
}

/// Word-wraps text to `max` columns, preserving explicit newlines and
/// hard-splitting words that are longer than a line.
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = label(paragraph);
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split(' ') {
            let mut word = word;
            let mut word_width = width(word);
            if used > 0 && used + 1 + word_width > max {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            while word_width > max {
                let head = fit(word, max);
                if head.is_empty() {
                    break;
                }
                lines.push(head.to_owned());
                word = &word[head.len()..];
                word_width = width(word);
            }
            if used > 0 {
                line.push(' ');
                used += 1;
            }
            line.push_str(word);
            used += word_width;
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_neutralize_control_sequences() {
        assert_eq!(label("a\x1b[31mb\tc\u{202e}d"), "a·[31mb c·d");
    }

    #[test]
    fn truncation_respects_display_width() {
        assert_eq!(truncate("src/cache.rs", 8), "src/cac…");
        assert_eq!(truncate_left("src/cache.rs", 8), "…ache.rs");
        assert_eq!(truncate("日本語のファイル", 7), "日本語…");
        assert_eq!(truncate("short", 10), "short");
    }

    #[test]
    fn wraps_words_and_splits_long_ones() {
        assert_eq!(
            wrap("Why clear the entire cache?", 14),
            ["Why clear the", "entire cache?"]
        );
        assert_eq!(wrap("a\n\nb", 10), ["a", "", "b"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    }
}
