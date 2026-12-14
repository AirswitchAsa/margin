mod common;

use common::{Fixture, buffer, comment, find, has, press, screen, type_text};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use margin::app::{App, Modal, Msg};
use margin::config::Config;
use margin::document::{Pos, ViewMode};
use margin::review::{AnchorStatus, LineRange, Side};
use margin::tui::layout::Focus;

const WIDE: (u16, u16) = (110, 28);

fn wide(app: &mut App) -> Vec<String> {
    screen(app, WIDE.0, WIDE.1)
}

fn mouse(app: &mut App, kind: MouseEventKind, column: u16, row: u16) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn click(app: &mut App, column: u16, row: u16) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), column, row);
    mouse(app, MouseEventKind::Up(MouseButton::Left), column, row);
}

fn position(rows: &[String], needle: &str) -> (u16, u16) {
    let (y, row) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not on screen:\n{}", rows.join("\n")));
    let byte = row.find(needle).unwrap();
    (row[..byte].chars().count() as u16, y as u16)
}

/// Text of the Comments panel on each screen row.
fn panel_has(rows: &[String], needle: &str) -> bool {
    rows.iter()
        .filter_map(|row| row.rsplit_once('│'))
        .any(|(_, panel)| panel.contains(needle))
}

/// Text left of the Comments panel on each screen row.
fn viewer_has(rows: &[String], needle: &str) -> bool {
    rows.iter()
        .filter_map(|row| row.rsplit_once('│'))
        .any(|(rest, _)| rest.contains(needle))
}

fn cursor(app: &App) -> Pos {
    app.viewer.cursor_pos().expect("cursor on a source line")
}

fn new_line(line: u32) -> Pos {
    Pos {
        side: Side::New,
        line,
    }
}

#[test]
fn renders_three_panels_with_header_and_footer() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    let rows = wide(&mut app);
    assert!(rows[0].starts_with(" margin / project"));
    assert!(rows[0].ends_with("HEAD → working tree · 3 changed · 0 open"));
    assert!(rows[1].chars().all(|c| c == '─'));
    let titles = &rows[2];
    assert!(titles.contains("Changes  All"));
    assert!(titles.contains("src/cache.rs") && titles.contains("Diff  Split  File"));
    assert!(titles.contains("Comments") && titles.ends_with("0 open"));
    assert_eq!(titles.matches('│').count(), 2);
    assert!(
        find(&rows, "    cache.rs")
            .split('│')
            .next()
            .unwrap()
            .trim_end()
            .ends_with('M')
    );
    assert!(has(&rows, "client.rs") && has(&rows, "old.rs"));
    assert!(has(&rows, "@@ -2,7 +2,8 @@ pub struct Cache;"));
    assert!(has(&rows, " 5    -         fetch(key)"));
    assert!(has(&rows, "    5 +         self.lookup(key)"));
    assert!(has(&rows, "⋯ 3 unchanged lines"));
    assert!(has(&rows, "No comments yet"));
    let footer = rows.last().unwrap();
    assert!(footer.starts_with("  f  Comment") && footer.contains("d  Select"));
    assert!(footer.contains("?  Help") && footer.contains("q  Quit"));
    let footer = screen(&mut app, 160, 30).pop().unwrap();
    assert!(footer.contains("tab  Cycle tabs"));
    press(&mut app, &["d"]);
    let selected = screen(&mut app, 160, 30).pop().unwrap();
    for key in ["f  Comment", "d  ", "tab  Cycle tabs", "?  Help"] {
        assert_eq!(selected.find(key).unwrap(), footer.find(key).unwrap());
    }
}

#[test]
fn footer_commands_keep_their_columns_across_panes_and_disabled_states() {
    use ratatui::style::Modifier;
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    let initial = screen(&mut app, 160, 28).pop().unwrap();
    let column = |label: &str| initial.find(label).unwrap() as u16;
    for (pane, disabled) in [("1", false), ("2", false), ("3", true)] {
        press(&mut app, &[pane]);
        let footer = screen(&mut app, 160, 28).pop().unwrap();
        for label in [
            "/  Search",
            "tab  Cycle tabs",
            "d  Select",
            "?  Help",
            "q  Quit",
        ] {
            assert_eq!(footer.find(label), initial.find(label));
        }
        let frame = buffer(&mut app, 160, 28);
        assert_eq!(
            frame[(column("Cycle tabs"), 27)].fg,
            if disabled {
                app.theme.muted
            } else {
                app.theme.foreground
            }
        );
        assert_eq!(
            frame[(column("tab  Cycle tabs"), 27)]
                .modifier
                .contains(Modifier::DIM),
            disabled
        );
        assert!(
            !frame[(column("/  Search"), 27)]
                .modifier
                .contains(Modifier::DIM)
        );
    }
}

#[test]
fn focus_moves_between_panels_and_is_visible() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    assert_eq!(app.focus, Focus::Viewer);
    let title_color = |app: &mut App, needle: &str| {
        let rows = wide(app);
        let (x, y) = position(&rows, needle);
        buffer(app, WIDE.0, WIDE.1)[(x, y)].fg
    };
    assert_eq!(title_color(&mut app, "src/cache.rs"), app.theme.focus);
    assert_ne!(title_color(&mut app, "Comments"), app.theme.focus);

    press(&mut app, &["right"]);
    assert_eq!(app.focus, Focus::Comments);
    assert_eq!(title_color(&mut app, "Comments"), app.theme.focus);
    assert_ne!(title_color(&mut app, "src/cache.rs"), app.theme.focus);
    assert!(
        screen(&mut app, 160, 28)
            .last()
            .unwrap()
            .contains("Show resolved")
    );

    press(&mut app, &["right", "tab"]);
    assert_eq!(app.focus, Focus::Comments);
    press(&mut app, &["left", "left"]);
    assert_eq!(app.focus, Focus::Files);
    assert_eq!(title_color(&mut app, "Changes"), app.theme.focus);
    assert!(wide(&mut app).last().unwrap().contains("enter  Open"));
    press(&mut app, &["right"]);
    assert_eq!(app.focus, Focus::Viewer);
    press(&mut app, &["3"]);
    assert_eq!(app.focus, Focus::Comments);
    press(&mut app, &["1"]);
    assert_eq!(app.focus, Focus::Files);
    press(&mut app, &["2"]);
    assert_eq!(app.focus, Focus::Viewer);
}

#[test]
fn tab_cycles_available_views_within_the_viewer() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    screen(&mut app, 160, 30);
    press(&mut app, &["tab"]);
    screen(&mut app, 160, 30);
    assert!(app.viewer.split_active);
    press(&mut app, &["tab"]);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    press(&mut app, &["tab"]);
    assert_eq!(app.viewer.mode, ViewMode::Diff);
    assert!(!app.viewer.split);
    screen(&mut app, 54, 24);
    press(&mut app, &["tab"]);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    assert_eq!(app.focus, Focus::Viewer);
}

#[test]
fn files_panel_navigates_changes_and_all_files() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["1", "j"]);
    assert_eq!(app.viewer.path(), Some("src/client.rs"));
    assert_eq!(app.focus, Focus::Files);
    assert!(has(&wide(&mut app), " 1 + pub fn connect() {}"));

    press(&mut app, &["j"]);
    let rows = wide(&mut app);
    assert_eq!(app.viewer.path(), Some("src/old.rs"));
    assert!(has(&rows, " 1    - pub fn old() {}"));
    assert!(has(&rows, "Deleted file · base"));
    press(&mut app, &["2", "s"]);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    assert!(has(&wide(&mut app), " 1   pub fn old() {}"));

    press(&mut app, &["1", "tab"]);
    let rows = wide(&mut app);
    assert!(has(&rows, "lib.rs") && has(&rows, "README.md"));
    assert_eq!(app.files.selected_node().unwrap().path, "src/old.rs");
    press(&mut app, &["shift+g"]);
    assert_eq!(app.viewer.path(), Some("README.md"));
    assert_eq!(app.viewer.mode, ViewMode::Source);
    assert!(has(&wide(&mut app), " 1   # Project"));
    press(&mut app, &["enter"]);
    assert_eq!(app.focus, Focus::Viewer);
    press(&mut app, &["s"]);
    assert_eq!(app.viewer.mode, ViewMode::Source);

    press(&mut app, &["1", "g", "enter"]);
    assert!(!has(&wide(&mut app), "cache.rs  "));
    assert!(has(&wide(&mut app), "▸ src"));
    press(&mut app, &["enter"]);
    assert!(has(&wide(&mut app), "▾ src"));
    press(&mut app, &["tab"]);
    assert!(!app.files.all);
    assert!(app.files.nodes.iter().all(|node| node.path != "README.md"));
}

#[test]
fn comments_are_created_on_lines_ranges_and_files() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j", "f"]);
    assert!(matches!(app.modal, Modal::Editor(_)));
    let rows = wide(&mut app);
    assert!(has(&rows, "Comment on src/cache.rs:5"));
    for hint in ["enter  Save", "alt+enter  New line", "esc  Discard"] {
        assert!(rows.last().unwrap().contains(hint));
    }
    let (_, target) = position(&rows, "self.lookup(key)");
    let (_, editor) = position(&rows[4..], "Write a comment…");
    assert_eq!(editor + 4, target + 1, "the editor opens below its line");
    assert!(rows.last().unwrap().ends_with("Unsaved draft"));
    type_text(&mut app, "Why the fallback?\nq e 123");
    press(&mut app, &["enter"]);
    assert!(matches!(app.modal, Modal::None));
    assert_eq!(app.comments.len(), 1);
    let first = &app.comments[0];
    assert_eq!(
        (first.id.as_str(), first.body.as_str()),
        ("c_01", "Why the fallback?\nq e 123")
    );
    let anchor = first.anchor.as_ref().unwrap();
    assert_eq!(
        (anchor.side, anchor.current),
        (Side::New, Some(LineRange::new(5, 5)))
    );
    assert_eq!(anchor.selected_text, "        self.lookup(key)");
    assert_eq!(cursor(&app), new_line(5));

    press(&mut app, &["d", "j"]);
    assert!(has(&wide(&mut app), "Selecting 2 lines"));
    comment(&mut app, "Range feedback");
    assert_eq!(app.comments.len(), 2);
    assert!(app.viewer.selection.is_none());
    let range = app.comments.iter().find(|c| c.id == "c_02").unwrap();
    assert_eq!(
        range.anchor.as_ref().unwrap().current,
        Some(LineRange::new(5, 6))
    );

    press(&mut app, &["shift+f"]);
    assert!(has(&wide(&mut app), "Comment on file src/cache.rs"));
    type_text(&mut app, "About the file");
    press(&mut app, &["ctrl+s"]);
    let file = app.comments.iter().find(|c| c.id == "c_03").unwrap();
    assert!(file.anchor.is_none());

    press(&mut app, &["1", "tab", "shift+g", "enter"]);
    comment(&mut app, "On an unchanged file");
    let readme = app.comments.iter().find(|c| c.id == "c_04").unwrap();
    assert_eq!(readme.path, "README.md");
    assert_eq!(
        readme.anchor.as_ref().unwrap().current,
        Some(LineRange::new(1, 1))
    );

    let rows = wide(&mut app);
    assert!(rows[0].ends_with("4 open"));
    assert!(has(&rows, "c_04 README.md:1"));
    assert!(has(&rows, "c_01 src/cache.rs:5"));
    assert!(has(&rows, "c_02 src/cache.rs:5–6"));
    assert!(has(&rows, "Why the fallback?"));
    let node = app
        .files
        .nodes
        .iter()
        .find(|n| n.path == "README.md")
        .unwrap();
    assert_eq!(node.comments, 1);
    assert!(
        find(&rows, "  README.md")
            .split('│')
            .next()
            .unwrap()
            .trim_end()
            .ends_with('1')
    );
}

#[test]
fn invalid_comments_are_rejected_and_drafts_can_be_discarded() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["f"]);
    type_text(&mut app, "   ");
    press(&mut app, &["ctrl+s"]);
    assert!(matches!(app.modal, Modal::Editor(_)));
    assert!(
        wide(&mut app)
            .last()
            .unwrap()
            .contains("Write a comment before saving")
    );
    type_text(&mut app, "draft");
    press(&mut app, &["esc"]);
    assert!(matches!(app.modal, Modal::None));
    assert!(app.comments.is_empty());

    press(&mut app, &["d", "j", "f"]);
    assert!(matches!(app.modal, Modal::None));
    assert!(has(
        &wide(&mut app),
        "Select added or removed lines separately"
    ));
    press(&mut app, &["esc"]);
    assert!(app.viewer.selection.is_none());

    press(&mut app, &["k", "k", "k", "k", "k", "k", "k", "k"]);
    assert_eq!(app.viewer.cursor, 0);
    press(&mut app, &["f"]);
    assert!(matches!(app.modal, Modal::None));
    assert!(has(&wide(&mut app), "Choose a line of code"));
    assert!(app.comments.is_empty());
}

#[test]
fn removed_lines_are_commented_on_the_old_side() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["f"]);
    assert!(has(&wide(&mut app), "Comment on src/cache.rs:5 (old side)"));
    type_text(&mut app, "Why remove this?");
    press(&mut app, &["ctrl+s"]);
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.side, Side::Old);
    assert_eq!(anchor.selected_text, "        fetch(key)");
    assert!(anchor.original.revision.is_some());
    assert!(anchor.original.blob_oid.is_some());
    assert!(find(&wide(&mut app), "-         fetch(key)").contains('●'));
}

#[test]
fn comment_markers_show_in_the_gutter() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j", "d", "j"]);
    comment(&mut app, "Range");
    let rows = wide(&mut app);
    let first = find(&rows, "self.lookup(key)");
    let second = find(&rows, ".unwrap_or_else");
    let before_comments = |row: &str| row.rsplit_once('│').unwrap().0.trim_end().to_owned();
    assert!(before_comments(first).ends_with('●'));
    assert!(before_comments(second).ends_with('│'));
    assert!(!find(&rows, "pub fn get").contains('●'));

    press(&mut app, &["s"]);
    let rows = wide(&mut app);
    assert!(before_comments(find(&rows, "self.lookup(key)")).ends_with('●'));
}

#[test]
fn comments_are_shown_inline_and_fold() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "First thought\nwith a second line");
    let rows = wide(&mut app);
    let (_, code) = position(&rows, "self.lookup(key)");
    let (_, block) = position(&rows, "▾ c_01  line 5");
    assert_eq!(block, code + 1, "the comment sits below its line");
    assert!(viewer_has(&rows, "First thought") && viewer_has(&rows, "with a second line"));

    press(&mut app, &["d", "esc"]);
    assert!(app.viewer.selection.is_none());
    assert!(viewer_has(&wide(&mut app), "with a second line"));
    press(&mut app, &["z"]);
    let rows = wide(&mut app);
    assert!(viewer_has(&rows, "▸ c_01  First thought"));
    assert!(!viewer_has(&rows, "with a second line"));
    press(&mut app, &["j"]);
    assert_eq!(app.viewer.comment_at_cursor(), Some("c_01"));
    assert!(wide(&mut app).last().unwrap().contains("enter  Expand"));
    press(&mut app, &["enter"]);
    assert!(viewer_has(&wide(&mut app), "with a second line"));

    press(&mut app, &["esc"]);
    assert!(!viewer_has(&wide(&mut app), "with a second line"));
    press(&mut app, &["enter", "x"]);
    assert!(!app.comments[0].is_open());
    let rows = wide(&mut app);
    assert!(viewer_has(&rows, "▸ c_01  resolved  First thought"));
    assert!(!viewer_has(&rows, "with a second line"));
    press(&mut app, &["shift+z"]);
    assert!(viewer_has(&wide(&mut app), "with a second line"));
    press(&mut app, &["shift+z"]);
    assert!(!viewer_has(&wide(&mut app), "with a second line"));

    press(&mut app, &["f"]);
    type_text(&mut app, "!");
    press(&mut app, &["enter"]);
    assert_eq!(app.comments[0].body, "First thought\nwith a second line!");
    assert_eq!(app.viewer.comment_at_cursor(), Some("c_01"));
    press(&mut app, &["shift+d", "y"]);
    assert!(app.comments.is_empty());
    assert_eq!(cursor(&app), new_line(5));

    let mut config = Config::default();
    config.ui.inline_comments = false;
    let mut plain = fixture.app_with(config, None, false);
    press(&mut plain, &["j"]);
    comment(&mut plain, "Only in the panel");
    let rows = wide(&mut plain);
    assert!(!viewer_has(&rows, "c_01") && has(&rows, "Only in the panel"));
    press(&mut plain, &["j"]);
    assert_eq!(cursor(&plain), new_line(6));
}

#[test]
fn diffs_can_be_read_side_by_side() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["]", "t"]);
    let rows = wide(&mut app);
    let pair = find(&rows, "fetch(key)");
    assert!(
        pair.contains("5 -         fetch(key)") && pair.contains("5 +         self.lookup(key)")
    );
    let context = find(&rows, "impl Cache {");
    assert_eq!(context.matches("impl Cache {").count(), 2);
    assert!(find(&rows, ".unwrap_or_else").contains("6 +"));

    assert_eq!(
        cursor(&app),
        Pos {
            side: Side::Old,
            line: 5
        }
    );
    press(&mut app, &["alt+right"]);
    assert_eq!(cursor(&app), new_line(5));
    press(&mut app, &["k", "d", "j", "j"]);
    assert!(has(&wide(&mut app), "Selecting 3 lines"));
    comment(&mut app, "New side only");
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(
        (anchor.side, anchor.current),
        (Side::New, Some(LineRange::new(4, 6)))
    );
    press(&mut app, &["k", "alt+left"]);
    comment(&mut app, "Old side");
    assert_eq!(app.comments.len(), 2);
    let old = app.comments.iter().find(|c| c.body == "Old side").unwrap();
    assert_eq!(old.anchor.as_ref().unwrap().side, Side::Old);
    assert!(app.ui_state().split == Some(true));

    let rows = screen(&mut app, 56, 24);
    assert!(!find(&rows, "self.lookup(key)").contains("fetch(key)"));
    press(&mut app, &["t"]);
    assert!(!find(&wide(&mut app), "self.lookup(key)").contains("fetch(key)"));
    press(&mut app, &["1", "j", "2", "t"]);
    assert!(has(&wide(&mut app), "Split needs both file versions"));
}

#[test]
fn comments_panel_navigates_to_source_without_stealing_focus() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "First");
    press(&mut app, &["1", "j", "2"]);
    comment(&mut app, "On the new file");
    press(&mut app, &["1", "tab", "shift+g", "tab", "2"]);
    assert_eq!(app.viewer.path(), Some("README.md"));
    press(&mut app, &["j", "j"]);
    comment(&mut app, "On the readme");
    assert!(!app.files.all);

    press(&mut app, &["3", "g"]);
    assert_eq!(app.focus, Focus::Comments);
    press(&mut app, &["k", "k", "k"]);
    assert_eq!(app.panel.selected.as_deref(), Some("c_03"));
    assert_eq!(app.viewer.path(), Some("README.md"));
    assert!(app.files.all, "the file hidden by Changes is revealed");
    assert_eq!(app.files.selected_node().unwrap().path, "README.md");

    press(&mut app, &["j"]);
    assert_eq!(app.panel.selected.as_deref(), Some("c_01"));
    assert_eq!(app.viewer.path(), Some("src/cache.rs"));
    assert_eq!(cursor(&app), new_line(5));
    assert_eq!(app.focus, Focus::Comments);
    assert_eq!(app.files.selected_node().unwrap().path, "src/cache.rs");

    press(&mut app, &["j"]);
    assert_eq!(app.viewer.path(), Some("src/client.rs"));
    press(&mut app, &["k", "enter"]);
    assert_eq!(app.focus, Focus::Viewer);
    assert_eq!(app.viewer.path(), Some("src/cache.rs"));
    let rows = wide(&mut app);
    let (x, y) = position(&rows, "c_01");
    assert_eq!(buffer(&mut app, WIDE.0, WIDE.1)[(x, y)].fg, app.theme.focus);
}

#[test]
fn diff_and_source_share_one_logical_position() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j", "j"]);
    assert_eq!(cursor(&app), new_line(6));
    press(&mut app, &["s"]);
    let rows = wide(&mut app);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    assert_eq!(cursor(&app), new_line(6));
    assert!(!has(&rows, "@@ "));
    assert!(has(&rows, " 1   pub struct Cache;"));
    assert!(has(&rows, " 6 +             .unwrap_or_else"));
    assert!(has(&rows, "12   }"));
    press(&mut app, &["shift+g"]);
    assert_eq!(cursor(&app), new_line(12));
    press(&mut app, &["s"]);
    assert_eq!(app.viewer.mode, ViewMode::Diff);
    assert_eq!(
        cursor(&app),
        new_line(12),
        "the fold hiding line 12 is opened"
    );
    press(&mut app, &["g", "n"]);
    assert_eq!(
        cursor(&app),
        Pos {
            side: Side::Old,
            line: 5
        }
    );
    press(&mut app, &["n"]);
    assert!(has(&wide(&mut app), "No more changes below"));
}

#[test]
fn folded_context_expands_on_request() {
    let fixture = Fixture::new();
    let lib = fixture.read("src/lib.rs").replace("{ 20 }", "{ 2000 }");
    fixture.write("src/lib.rs", &lib);
    let mut app = fixture.app();
    let rows = wide(&mut app);
    assert!(has(&rows, "⋯ 16 unchanged lines"));
    assert!(has(&rows, "⋯ 17 unchanged lines"));
    press(&mut app, &["o"]);
    let rows = wide(&mut app);
    assert!(!has(&rows, "unchanged lines"));
    assert_eq!(
        cursor(&app),
        Pos {
            side: Side::Old,
            line: 20
        }
    );
    assert_eq!(app.viewer.rows.len(), 42);
}

#[test]
fn narrow_terminals_prioritize_the_viewer() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    let rows = screen(&mut app, 80, 24);
    assert!(rows[2].contains("Changes") && !rows[2].contains("Comments"));
    assert!(has(&rows, "self.lookup(key)"));
    let rows = screen(&mut app, 50, 24);
    assert!(!rows[2].contains("Changes") && !rows[2].contains("Comments"));
    assert!(rows[2].contains("Diff  Split  File"));
    press(&mut app, &["3"]);
    let rows = screen(&mut app, 50, 24);
    assert!(rows[2].contains("Comments") && !rows[2].contains("Diff  Split"));
    let rows = screen(&mut app, 110, 28);
    assert!(rows[2].contains("Changes") && rows[2].contains("Comments"));
    assert_eq!(screen(&mut app, 12, 3)[0], "Enlarge term");
}

#[test]
fn side_panels_can_be_hidden_and_reopened() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["[", "]"]);
    let rows = wide(&mut app);
    assert!(!rows[2].contains("Changes") && !rows[2].contains("Comments"));
    assert_eq!(rows[2].matches('│').count(), 0);
    press(&mut app, &["right"]);
    assert_eq!(app.focus, Focus::Comments);
    press(&mut app, &["left", "left"]);
    assert!(app.show_files && app.focus == Focus::Files);
    press(&mut app, &["["]);
    assert_eq!(app.focus, Focus::Viewer);
    press(&mut app, &["3"]);
    assert!(wide(&mut app)[2].contains("Comments"));
}

#[test]
fn wrapping_long_lines_keeps_anchors_correct() {
    let fixture = Fixture::new();
    let long = format!("let text = \"{}\";\nlet after = 1;\n", "word ".repeat(40));
    fixture.write("long.rs", &long);
    let mut app = fixture.app();
    assert!(app.viewer.wrap, "long lines wrap unless told otherwise");
    let rows = wide(&mut app);
    let (_, first) = position(&rows, "let text");
    let (_, after) = position(&rows, "let after");
    assert!(after - first >= 4, "the long line wraps over several rows");
    press(&mut app, &["j"]);
    comment(&mut app, "After the long line");
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.current, Some(LineRange::new(2, 2)));
    assert_eq!(anchor.selected_text, "let after = 1;");
    press(&mut app, &["w", "alt+right", "alt+right"]);
    assert_eq!(app.viewer.hscroll, 16);
    assert_eq!(cursor(&app), new_line(2));
}

#[test]
fn keybindings_can_be_overridden() {
    let fixture = Fixture::with_changes();
    let config = Config::parse(
        "[keybindings.viewer]\nmove_down = [\"n\"]\nnext_hunk = [\"j\"]\ntoggle_source = []\n\n[keybindings.global]\nquit = [\"ctrl+q\"]\n",
    )
    .unwrap();
    let mut app = fixture.app_with(config, None, false);
    let start = app.viewer.cursor;
    press(&mut app, &["n"]);
    assert_eq!(app.viewer.cursor, start + 1);
    press(&mut app, &["s"]);
    assert_eq!(app.viewer.mode, ViewMode::Diff);
    press(&mut app, &["q"]);
    assert!(!app.quit);
    press(&mut app, &["?"]);
    let rows = screen(&mut app, 110, 60);
    assert!(
        find(&rows, "Move cursor down")
            .trim_start()
            .starts_with('n')
    );
    assert!(find(&rows, "Switch between Diff and File").contains("unbound"));
    assert!(find(&rows, "Quit").contains("ctrl+q"));
    press(&mut app, &["esc", "ctrl+q"]);
    assert!(app.quit);
}

#[test]
fn text_input_suppresses_shortcuts() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j", "f"]);
    type_text(&mut app, "q 1 ? e [ ]");
    assert!(!app.quit && app.focus == Focus::Viewer && app.show_files);
    press(&mut app, &["ctrl+s"]);
    assert_eq!(app.comments[0].body, "q 1 ? e [ ]");
    app.handle_paste("pasted");
    assert_eq!(app.comments.len(), 1);
    press(&mut app, &["j", "f"]);
    app.handle_paste(" and\r\npasted\ttext");
    press(&mut app, &["enter"]);
    assert_eq!(app.comments[0].body, "q 1 ? e [ ] and\npasted    text");
    assert_eq!(app.comments[0].id, "c_01");
}

#[test]
fn comments_are_edited_resolved_and_deleted_from_the_panel() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "First");
    press(&mut app, &["j", "j"]);
    comment(&mut app, "Second");
    press(&mut app, &["3", "k", "f"]);
    assert!(has(&wide(&mut app), "Edit c_01 · src/cache.rs:5"));
    type_text(&mut app, " (edited)");
    press(&mut app, &["enter"]);
    assert_eq!(app.comments[0].body, "First (edited)");

    press(&mut app, &["x"]);
    assert!(!app.comments[0].is_open());
    assert_eq!(app.panel.selected.as_deref(), Some("c_02"));
    let rows = wide(&mut app);
    assert!(!panel_has(&rows, "First (edited)"));
    assert!(viewer_has(&rows, "▸ c_01  resolved  First (edited)"));
    assert!(rows[0].ends_with("1 open"));
    press(&mut app, &["a"]);
    let rows = wide(&mut app);
    assert!(panel_has(&rows, "First (edited)") && panel_has(&rows, "resolved"));
    press(&mut app, &["k", "x"]);
    assert!(app.comments[0].is_open());

    press(&mut app, &["shift+d"]);
    assert!(
        wide(&mut app)
            .last()
            .unwrap()
            .contains("Delete c_01? This cannot be undone.")
    );
    press(&mut app, &["n"]);
    assert_eq!(app.comments.len(), 2);
    press(&mut app, &["shift+d", "y"]);
    assert_eq!(app.comments.len(), 1);
    assert_eq!(app.panel.selected.as_deref(), Some("c_02"));
}

#[test]
fn external_changes_to_review_state_appear_in_a_running_app() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "Resolve me from the CLI");
    assert!(fixture.margin(&["resolve", "c_01"]).status.success());
    assert!(app.comments[0].is_open());
    app.handle_msg(Msg::StateChanged);
    assert!(!app.comments[0].is_open());
    let rows = wide(&mut app);
    assert!(rows[0].ends_with("0 open"));
    assert!(viewer_has(&rows, "▸ c_01  resolved  Resolve me"));
    assert!(panel_has(&rows, "No open comments"));
    assert!(fixture.margin(&["reopen", "c_01"]).status.success());
    app.handle_msg(Msg::StateChanged);
    assert!(app.comments[0].is_open());
    let rows = wide(&mut app);
    assert!(viewer_has(&rows, "▾ c_01  line 5") && panel_has(&rows, "Resolve me"));
}

#[test]
fn refreshing_relocates_anchors_and_keeps_the_view() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "Stay with this line");
    press(&mut app, &["j", "j", "j", "j"]);
    assert_eq!(cursor(&app), new_line(8));

    let current = fixture.read("src/cache.rs");
    fixture.write(
        "src/cache.rs",
        &format!("// added above\n// twice\n{current}"),
    );
    press(&mut app, &["r"]);
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.status, AnchorStatus::Relocated);
    assert_eq!(anchor.current, Some(LineRange::new(7, 7)));
    assert_eq!(cursor(&app), new_line(8));
    let rows = wide(&mut app);
    assert!(has(&rows, "c_01 src/cache.rs:7"));
    assert!(has(&rows, "moved from 5"));
    assert!(find(&rows, "self.lookup(key)").contains('●'));

    fixture.write("src/cache.rs", "pub struct Cache;\n");
    press(&mut app, &["r"]);
    assert_eq!(app.comments.len(), 1);
    assert!(app.comments[0].is_outdated() && app.comments[0].is_open());
    let rows = wide(&mut app);
    assert!(rows[0].ends_with("1 open · 1 outdated"));
    assert!(has(&rows, "outdated") && has(&rows, "│ self.lookup(key)"));
    press(&mut app, &["3", "enter"]);
    assert!(has(&wide(&mut app), "c_01 is outdated"));

    fixture.git(&["checkout", "-q", "--", "src/cache.rs"]);
    app.handle_msg(Msg::RepoChanged);
    app.tick(std::time::Instant::now() + std::time::Duration::from_secs(1));
    assert_eq!(app.changed.len(), 2);
    assert_eq!(app.viewer.mode, ViewMode::Source);
}

#[test]
fn search_works_in_every_panel() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["/"]);
    type_text(&mut app, "FETCH");
    assert!(wide(&mut app).last().unwrap().starts_with(" /FETCH"));
    press(&mut app, &["enter"]);
    assert!(wide(&mut app).last().unwrap().contains("no matches"));
    press(&mut app, &["esc", "g", "/"]);
    type_text(&mut app, "fetch");
    let removed = Pos {
        side: Side::Old,
        line: 5,
    };
    assert_eq!(cursor(&app), removed);
    let footer = wide(&mut app).pop().unwrap();
    assert!(footer.contains("up  Previous"));
    assert!(
        footer.starts_with(" /fetch")
            && footer.contains("1/2")
            && footer.contains("enter/down  Next"),
        "{footer}"
    );
    press(&mut app, &["enter"]);
    assert_eq!(cursor(&app), new_line(6));
    assert!(
        matches!(app.modal, Modal::Search(_)),
        "enter keeps searching"
    );
    press(&mut app, &["enter"]);
    assert_eq!(cursor(&app), removed, "the search wraps around");
    press(&mut app, &["up"]);
    assert_eq!(cursor(&app), new_line(6));
    press(&mut app, &["down", "esc"]);
    assert!(matches!(app.modal, Modal::None) && app.viewer.search.is_none());
    assert_eq!(cursor(&app), removed, "esc leaves the cursor on the match");
    press(&mut app, &["j", "/"]);
    type_text(&mut app, "zzz");
    press(&mut app, &["esc"]);
    assert_eq!(cursor(&app), new_line(5));
    comment(&mut app, "Lookup concerns");

    press(&mut app, &["1", "tab", "/"]);
    type_text(&mut app, "rdme");
    let rows = wide(&mut app);
    assert!(has(&rows, "README.md") && !has(&rows, "lib.rs"));
    press(&mut app, &["enter"]);
    assert_eq!(app.viewer.path(), Some("README.md"));
    assert!(app.files.filter.is_none());
    assert_eq!(app.files.selected_node().unwrap().path, "README.md");
    press(&mut app, &["2"]);
    comment(&mut app, "Readme wording");

    press(&mut app, &["3", "/"]);
    type_text(&mut app, "lookup");
    press(&mut app, &["enter"]);
    let rows = wide(&mut app);
    assert!(panel_has(&rows, "Lookup concerns") && !panel_has(&rows, "Readme wording"));
    assert!(rows[2].ends_with("/lookup"));
    press(&mut app, &["esc"]);
    assert!(panel_has(&wide(&mut app), "Readme wording"));
}

#[test]
fn historical_scopes_show_committed_content() {
    let fixture = Fixture::new();
    fixture.write("README.md", "# Project\n\nSecond version.\n");
    fixture.commit("second");
    fixture.write("README.md", "working tree\n");
    let mut app = fixture.app_with(Config::default(), Some("HEAD~1..HEAD"), false);
    let rows = wide(&mut app);
    assert!(rows[0].ends_with("HEAD~1..HEAD · 1 changed · 0 open"));
    assert!(has(&rows, "historical file"));
    assert!(has(&rows, "+ Second version."));
    assert!(!has(&rows, "+ working tree"));
    press(&mut app, &["j"]);
    comment(&mut app, "About the second version");
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.original.revision.as_deref(), app.scope.target_oid());
    assert_eq!(app.session.id, "s_01");
    let other = fixture.app();
    assert_eq!(other.session.id, "s_02");
    assert!(other.comments.is_empty());
}

#[test]
fn source_flag_opens_all_files_in_source_mode() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app_with(Config::default(), None, true);
    assert!(app.files.all);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    let rows = wide(&mut app);
    assert!(has(&rows, "lib.rs") && has(&rows, "README.md"));
    press(&mut app, &["s"]);
    assert_eq!(app.viewer.mode, ViewMode::Diff);
}

#[test]
fn empty_repositories_and_clean_trees_are_handled() {
    let clean = Fixture::new();
    let mut app = clean.app();
    assert!(app.files.all, "nothing changed, so all files are listed");
    let rows = wide(&mut app);
    assert!(rows[0].ends_with("0 changed · 0 open"));
    assert!(has(&rows, "README.md"));

    let empty = Fixture::empty();
    let mut app = empty.app();
    assert!(has(&wide(&mut app), "No file selected"));
    press(&mut app, &["d"]);
    assert!(has(&wide(&mut app), "No file selected"));
    empty.write("first.txt", "hello\n");
    press(&mut app, &["r"]);
    assert_eq!(app.changed.len(), 1);
    assert_eq!(app.viewer.path(), Some("first.txt"));
    assert!(has(&wide(&mut app), " 1 + hello"));
}

#[test]
fn mouse_selects_scrolls_and_resizes() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "Clickable");
    let rows = wide(&mut app);

    let (x, y) = position(&rows, "client.rs");
    click(&mut app, x, y);
    assert_eq!(app.focus, Focus::Files);
    assert_eq!(app.viewer.path(), Some("src/client.rs"));

    let (x, y) = position(&rows, "c_01 src/cache.rs:5");
    click(&mut app, x, y + 1);
    assert_eq!(app.focus, Focus::Comments);
    assert_eq!(app.viewer.path(), Some("src/cache.rs"));
    assert_eq!(cursor(&app), new_line(5));

    let rows = wide(&mut app);
    let (x, y) = position(&rows, "pub fn get");
    click(&mut app, x, y);
    assert_eq!(app.focus, Focus::Viewer);
    assert_eq!(cursor(&app), new_line(4));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x, y + 2);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), x, y + 5);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), x, y + 5);
    assert!(has(&wide(&mut app), "Selecting 2 lines"));
    assert_eq!(cursor(&app), new_line(6));
    press(&mut app, &["esc"]);

    let (x, y) = position(&rows, "▾ c_01");
    click(&mut app, x, y);
    assert!(viewer_has(&wide(&mut app), "▸ c_01  Clickable"));
    assert_eq!(app.panel.selected.as_deref(), Some("c_01"));
    press(&mut app, &["j"]);

    let (x, y) = position(&rows, " Split ");
    click(&mut app, x + 1, y);
    assert!(app.viewer.split && app.viewer.mode == ViewMode::Diff);
    let (x, y) = position(&rows, " File ");
    click(&mut app, x + 1, y);
    assert_eq!(app.viewer.mode, ViewMode::Source);
    let (x, y) = position(&rows, "All");
    click(&mut app, x, y);
    assert!(app.files.all);

    let top = app.viewer.top;
    mouse(&mut app, MouseEventKind::ScrollDown, 40, 10);
    assert_eq!(app.viewer.top, top + 3);
    assert_eq!(
        cursor(&app),
        new_line(6),
        "scrolling does not move the cursor"
    );

    let layout = app.layout();
    let divider = layout.files_divider.unwrap();
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        divider,
        10,
    );
    mouse(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        divider + 8,
        10,
    );
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        divider + 8,
        10,
    );
    assert_eq!(
        app.layout().files.unwrap().width,
        layout.files.unwrap().width + 8
    );
    assert_eq!(
        app.ui_state().file_panel_width,
        Some(layout.files.unwrap().width + 8)
    );
}

#[test]
fn editors_are_launched_with_substituted_arguments() {
    let fixture = Fixture::with_changes();
    let mut config = Config::default();
    config.editor.file = Some(vec!["true".into(), "{file}:{line}:{column}".into()]);
    config.editor.directory = Some(vec!["true".into(), "{directory}".into()]);
    config.editor.terminal = Some(true);
    let mut app = fixture.app_with(config.clone(), None, false);
    press(&mut app, &["j", "j", "e"]);
    let command = app
        .take_terminal_editor()
        .expect("terminal editor requested");
    assert!(command.terminal);
    assert_eq!(
        command.argv,
        [
            "true".to_owned(),
            format!("{}:6:1", fixture.path("src/cache.rs").display())
        ]
    );
    press(&mut app, &["shift+e"]);
    let command = app.take_terminal_editor().unwrap();
    assert_eq!(
        command.argv,
        ["true".to_owned(), fixture.root.display().to_string()]
    );

    press(&mut app, &["g", "n", "e"]);
    assert!(app.take_terminal_editor().is_some());
    press(&mut app, &["1", "j", "j", "e"]);
    assert!(app.take_terminal_editor().is_none());
    assert!(has(&wide(&mut app), "Missing from the working tree"));

    config.editor.terminal = Some(false);
    let mut gui = fixture.app_with(config.clone(), None, false);
    press(&mut gui, &["e"]);
    assert!(gui.take_terminal_editor().is_none());
    assert!(has(
        &wide(&mut gui),
        "Removed line: opened the nearest working-tree line 5"
    ));

    config.editor.file = Some(vec!["margin-test-no-such-editor".into(), "{file}".into()]);
    let mut missing = fixture.app_with(config, None, false);
    press(&mut missing, &["e"]);
    assert!(has(
        &wide(&mut missing),
        "Could not launch margin-test-no-such-editor"
    ));
}

#[test]
fn control_sequences_in_content_are_neutralized() {
    let fixture = Fixture::new();
    fixture.write(
        "evil.txt",
        "safe \x1b[2J\x1b]0;pwned\x07 text\n\ttabbed \u{202e}reversed\n",
    );
    fixture.write("bad\x1b[31mname.txt", "x\n");
    let mut app = fixture.app();
    app.open_path("evil.txt", None, None);
    let rows = wide(&mut app);
    assert!(
        rows.iter()
            .all(|row| !row.contains('\x1b') && !row.contains('\x07'))
    );
    assert!(has(&rows, "safe ·[2J·]0;pwned· text"));
    assert!(has(&rows, "+     tabbed ·reversed"));
    assert!(has(&rows, "bad·[31mname.txt"));
}

#[test]
fn interface_state_is_restored_on_restart() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["1", "g", "enter", "]", "2", "w"]);
    press(&mut app, &["1", "enter", "j", "2", "s"]);
    assert_eq!(app.viewer.path(), Some("src/cache.rs"));
    press(&mut app, &["shift+g"]);
    app.save_ui();
    assert!(fixture.path(".git/margin/ui-state.json").exists());

    let restored = fixture.app();
    assert_eq!(restored.viewer.path(), Some("src/cache.rs"));
    assert_eq!(restored.viewer.mode, ViewMode::Source);
    assert_eq!(restored.viewer.cursor_pos(), Some(new_line(12)));
    assert!(!restored.viewer.wrap);
    assert!(!restored.show_comments && restored.show_files);

    std::fs::write(fixture.path(".git/margin/ui-state.json"), "not json").unwrap();
    let mut fallback = fixture.app();
    assert!(has(&wide(&mut fallback), "ui-state.json is malformed"));
    fallback.save_ui();
    assert_eq!(
        std::fs::read_to_string(fixture.path(".git/margin/ui-state.json")).unwrap(),
        "not json"
    );
}

#[test]
fn palette_themes_tint_diff_lines_and_fill_the_background() {
    let fixture = Fixture::with_changes();
    let mut config = Config::default();
    config.ui.theme = "sumi".to_owned();
    let mut app = fixture.app_with(config, None, false);
    press(&mut app, &["g"]);
    let rows = wide(&mut app);
    let frame = buffer(&mut app, WIDE.0, WIDE.1);
    let theme = app.theme.clone();
    assert_eq!(frame[(0, 0)].bg, theme.surface);
    assert_eq!(frame[(0, WIDE.1 - 1)].bg, theme.surface);
    assert_eq!(frame[(1, 6)].bg, theme.background);
    let (x, y) = position(&rows, "self.lookup(key)");
    assert_eq!(frame[(x, y)].bg, theme.diff_added_bg);
    let (x, y) = position(&rows, "fetch(key)");
    assert_eq!(frame[(x, y)].bg, theme.diff_deleted_bg);
    let (x, y) = position(&rows, "pub fn get");
    assert_eq!(frame[(x, y)].bg, theme.background);
    assert_eq!(
        frame[(x, y)].fg,
        theme.syntax[2],
        "keywords use the keyword colour"
    );
}

#[test]
fn split_comment_rows_fill_the_viewer() {
    let fixture = Fixture::with_changes();
    let mut config = Config::default();
    config.ui.theme = "sumi".into();
    let mut app = fixture.app_with(config, None, false);
    screen(&mut app, 160, 30);
    press(&mut app, &["tab", "j", "f"]);
    let rows = screen(&mut app, 160, 30);
    assert!(app.viewer.split_active);
    let viewer = app.layout().viewer.unwrap();
    let (x, y) = position(&rows, "Write a comment…");
    assert_eq!(x, viewer.x + 4);
    let frame = buffer(&mut app, 160, 30);
    assert_eq!(frame[(viewer.right() - 1, y)].bg, app.theme.cursor);
    type_text(&mut app, "A full-width comment");
    let (draft_x, _) = position(&screen(&mut app, 160, 30), "A full-width comment");
    press(&mut app, &["enter"]);
    let rows = screen(&mut app, 160, 30);
    let viewer_rows: Vec<String> = rows
        .iter()
        .map(|row| row.chars().take(viewer.right() as usize).collect())
        .collect();
    let (x, y) = position(&viewer_rows, "A full-width comment");
    assert_eq!(x, draft_x);
    let frame = buffer(&mut app, 160, 30);
    assert_eq!(frame[(viewer.x, y)].bg, app.theme.surface);
    assert_eq!(frame[(viewer.right() - 1, y)].bg, app.theme.surface);
}

#[test]
fn pointer_motion_redraws_only_when_the_theme_shows_hover() {
    let fixture = Fixture::with_changes();
    let mut config = Config::default();
    config.ui.theme = "terminal".into();
    let mut app = fixture.app_with(config, None, false);
    app.dirty = false;
    mouse(&mut app, MouseEventKind::Moved, 30, 10);
    assert!(!app.dirty);
    mouse(&mut app, MouseEventKind::ScrollDown, 30, 10);
    assert!(app.dirty);

    let mut config = Config::default();
    config.ui.theme = "sumi".to_owned();
    let mut app = fixture.app_with(config, None, false);
    let rows = wide(&mut app);
    let theme = app.theme.clone();
    app.dirty = false;
    let (x, y) = position(&rows, "client.rs");
    mouse(&mut app, MouseEventKind::Moved, x, y);
    assert!(app.dirty);
    assert_eq!(buffer(&mut app, WIDE.0, WIDE.1)[(x, y)].bg, theme.hover);
    let (x, y) = position(&rows, "pub fn get");
    mouse(&mut app, MouseEventKind::Moved, x, y);
    let frame = buffer(&mut app, WIDE.0, WIDE.1);
    assert_eq!(frame[(x, y)].bg, theme.hover);
    assert_eq!(frame[(x, y + 4)].bg, theme.background);
    let (x, y) = position(&rows, " All ");
    assert_eq!(
        frame[(x - 3, y)].bg,
        theme.selection,
        "the active tab is filled"
    );
}

#[test]
fn every_panel_shows_how_to_quit_and_get_help() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    for key in ["1", "2", "3"] {
        press(&mut app, &[key]);
        for width in [WIDE.0, 70] {
            let footer = screen(&mut app, width, 24).pop().unwrap();
            assert!(
                footer.contains("?  Help") && footer.contains("q  Quit"),
                "{key} at {width}: {footer}"
            );
        }
    }
    press(&mut app, &["1"]);
    assert!(wide(&mut app).last().unwrap().contains("tab  Cycle tabs"));
    press(&mut app, &["?"]);
    let footer = wide(&mut app).pop().unwrap();
    assert!(footer.starts_with("  esc  Close") && footer.contains("j  Scroll"));
    press(&mut app, &["esc", "2", "j"]);
    comment(&mut app, "Doomed");
    press(&mut app, &["j", "shift+d"]);
    let footer = wide(&mut app).pop().unwrap();
    assert!(
        footer.contains("Delete c_01?")
            && footer.contains("y  Delete")
            && footer.contains("esc  Keep")
    );
}

#[test]
fn refresh_during_a_draft_keeps_the_reviewed_code() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j", "f"]);
    type_text(&mut app, "Keep this target");
    let source = fixture.read("src/cache.rs");
    fixture.write("src/cache.rs", &format!("// new header\n{source}"));
    app.request_scan();
    app.pump();
    press(&mut app, &["enter"]);
    let anchor = app.comments[0].anchor.as_ref().unwrap();
    assert_eq!(anchor.selected_text.trim(), "self.lookup(key)");
    assert_eq!(anchor.original.start_line, 5);
    assert_eq!(anchor.current, Some(LineRange::new(6, 6)));
}

#[test]
fn stale_edits_and_delete_confirmations_preserve_new_feedback() {
    let fixture = Fixture::with_changes();
    let mut first = fixture.app();
    comment(&mut first, "original");
    let mut second = fixture.app();
    press(&mut second, &["3", "f"]);
    type_text(&mut second, " draft");
    press(&mut first, &["3", "f"]);
    type_text(&mut first, " updated");
    press(&mut first, &["enter"]);
    second.handle_msg(Msg::StateChanged);
    press(&mut second, &["enter"]);
    assert!(matches!(second.modal, Modal::Editor(_)));
    assert!(has(&wide(&mut second), "original draft"));
    press(&mut second, &["esc", "shift+d"]);
    press(&mut first, &["f"]);
    type_text(&mut first, " again");
    press(&mut first, &["enter"]);
    press(&mut second, &["y"]);
    assert_eq!(fixture.app().comments[0].body, "original updated again");
}

#[test]
fn comment_actions_only_target_visible_results() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    comment(&mut app, "first");
    press(&mut app, &["j", "j"]);
    comment(&mut app, "second");
    press(&mut app, &["3", "/"]);
    type_text(&mut app, "first");
    press(&mut app, &["enter", "esc", "a", "x", "a", "shift+d", "y"]);
    assert_eq!(app.comments.len(), 1);
    assert_eq!(app.comments[0].body, "first");
    assert!(!app.comments[0].is_open());
}

#[test]
fn writing_from_a_side_panel_shows_the_editor_on_small_screens() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["1", "f"]);
    type_text(&mut app, "A file comment");
    assert!(has(&screen(&mut app, 40, 14), "A file comment"));
    press(&mut app, &["enter"]);
    assert_eq!(app.focus, Focus::Files);
    press(&mut app, &["3", "f"]);
    type_text(&mut app, " edited");
    assert!(has(&screen(&mut app, 40, 14), "A file comment edited"));
    press(&mut app, &["esc"]);
    assert_eq!(app.focus, Focus::Comments);
    assert!(has(&screen(&mut app, 40, 14), "A file comment"));
}

#[test]
fn split_context_targets_the_visible_side_and_falls_back_to_diff() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["]", "t"]);
    wide(&mut app);
    press(&mut app, &["k", "alt+left"]);
    comment(&mut app, "Old context");
    press(&mut app, &["alt+right"]);
    comment(&mut app, "New context");
    press(&mut app, &["alt+left", "x"]);
    let old = app.comments.iter().find(|c| !c.is_open()).unwrap();
    assert_eq!(old.body, "Old context");
    assert_eq!(cursor(&app).side, Side::Old);
    press(&mut app, &["s", "t"]);
    wide(&mut app);
    assert!(app.viewer.split_active);
    let rows = screen(&mut app, 55, 24);
    let (x, y) = position(&rows, "Diff");
    let frame = buffer(&mut app, 55, 24);
    assert_eq!(frame[(x, y)].bg, app.theme.selection);
}

#[test]
fn blank_space_below_the_file_does_not_activate_the_last_row() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    let rows = wide(&mut app);
    let (x, y) = position(&rows, "3 unchanged lines");
    let before = cursor(&app);
    click(&mut app, x, y + 1);
    assert_eq!(cursor(&app), before);
    assert!(has(&wide(&mut app), "3 unchanged lines"));
}

#[test]
fn file_search_opens_a_file_even_with_an_empty_query() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["1", "/", "enter"]);
    assert_eq!(app.focus, Focus::Viewer);
    assert!(app.viewer.data.as_ref().unwrap().note.is_none());
}

#[test]
fn unchanged_lines_on_the_old_side_open_at_the_matching_new_line() {
    let fixture = Fixture::with_changes();
    let mut config = Config::default();
    config.editor.file = Some(vec!["editor".into(), "{line}".into(), "{file}".into()]);
    config.editor.terminal = Some(true);
    let mut app = fixture.app_with(config, None, false);
    press(&mut app, &["]", "t"]);
    wide(&mut app);
    press(&mut app, &["j", "j", "alt+left", "f"]);
    assert!(has(&wide(&mut app), "src/cache.rs:6 (old side)"));
    type_text(&mut app, "Still here");
    press(&mut app, &["enter", "e"]);
    assert_eq!(app.take_terminal_editor().unwrap().argv[1], "7");
    assert!(has(&wide(&mut app), "line 6 (old side)"));
    press(&mut app, &["s"]);
    assert_eq!(cursor(&app), new_line(7));
}

#[test]
fn viewer_follows_a_second_rename_and_its_reversal() {
    let fixture = Fixture::new();
    fixture.git(&["mv", "src/cache.rs", "src/store.rs"]);
    let mut app = fixture.app();
    press(&mut app, &["shift+f"]);
    type_text(&mut app, "File feedback");
    press(&mut app, &["enter"]);
    for (from, to) in [
        ("src/store.rs", "src/final.rs"),
        ("src/final.rs", "src/cache.rs"),
    ] {
        fixture.git(&["mv", from, to]);
        press(&mut app, &["r"]);
        assert_eq!(app.viewer.path(), Some(to));
        assert_eq!(app.comments[0].path, to);
        assert!(viewer_has(&wide(&mut app), "File feedback"));
    }
}

#[test]
fn an_outdated_comment_can_be_reattached_without_losing_its_history() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "Keep my ID");
    let first = app.comments[0].clone();
    fixture.write("src/cache.rs", "fn replacement() {}\n");
    fixture.write("src/client.rs", "first\nsecond\n");
    press(&mut app, &["r", "3"]);
    assert!(app.comments[0].is_outdated());
    assert!(
        screen(&mut app, 160, 28)
            .last()
            .unwrap()
            .contains("m  Move")
    );
    press(&mut app, &["m", "esc"]);
    assert!(app.comments[0].is_outdated());
    assert!(app.moving.is_none());
    press(&mut app, &["3", "m", "1", "j", "enter", "d", "j"]);
    assert!(has(&wide(&mut app), "Moving c_01"));
    assert!(
        screen(&mut app, 160, 28)
            .last()
            .unwrap()
            .contains("m  Attach here")
    );
    press(&mut app, &["m"]);
    let reopened = fixture.app();
    let moved = &reopened.comments[0];
    assert_eq!(
        (&moved.id, &moved.body, &moved.created_at),
        (&first.id, &first.body, &first.created_at)
    );
    assert_eq!(moved.path, "src/client.rs");
    assert_eq!(moved.original_path(), "src/cache.rs");
    assert_eq!(
        moved.first_anchor.as_ref().unwrap().selected_text.trim(),
        "self.lookup(key)"
    );
    assert_eq!(
        moved.anchor.as_ref().unwrap().selected_text,
        "first\nsecond"
    );
    assert!(!moved.is_outdated());
    fixture.write("src/client.rs", "above\nfirst\nsecond\n");
    let export = common::stdout(&fixture.margin(&["comments", "--file", "src/cache.rs"]));
    assert!(export.contains("## [c_01] src/client.rs:2–3"));
    assert!(export.contains("    first\n    second"));
}

#[test]
fn reattaching_keeps_resolution_and_rejects_another_windows_move() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["j"]);
    comment(&mut app, "one");
    let mut second = fixture.app();
    press(&mut app, &["3", "m", "j", "j"]);
    press(&mut second, &["3", "m", "k"]);
    assert!(fixture.margin(&["resolve", "c_01"]).status.success());
    press(&mut app, &["m"]);
    press(&mut second, &["m"]);
    let stored = fixture.app().comments.remove(0);
    assert!(!stored.is_open());
    assert_eq!(stored.position(), 6);
    assert!(has(&wide(&mut second), "moved elsewhere"));
}

#[test]
fn moving_a_file_comment_keeps_it_file_level() {
    let fixture = Fixture::with_changes();
    let mut app = fixture.app();
    press(&mut app, &["shift+f"]);
    type_text(&mut app, "File feedback");
    press(&mut app, &["enter", "3", "m", "1", "j", "enter", "m"]);
    let current = fixture.app().comments.remove(0);
    assert_eq!(current.path, "src/client.rs");
    assert_eq!(current.original_path(), "src/cache.rs");
    assert!(current.anchor.is_none());
}
