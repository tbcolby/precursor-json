use super::*;

fn type_str(m: &mut Model, s: &str) {
    for c in s.chars() {
        m.on_key(Key::Char(c));
    }
}

fn parsed(src: &str) -> Model {
    let mut m = Model::new();
    type_str(&mut m, src);
    m.on_key(Key::Enter);
    m
}

#[test]
fn every_sample_parses() {
    for (name, src) in SAMPLES {
        assert!(parser::parse(src).is_ok(), "sample {name} must parse");
    }
    for i in 0..SAMPLES.len() {
        let mut m = Model::new();
        m.on_key(Key::Enter); // empty input -> samples
        assert_eq!(m.mode(), Mode::Samples);
        for _ in 0..i {
            m.on_key(Key::Down);
        }
        m.on_key(Key::Enter);
        assert_eq!(m.mode(), Mode::Tree, "sample {i}");
    }
}

#[test]
fn type_parse_browse_and_view() {
    let mut m = parsed(r#"{"user":{"id":1,"roles":["admin","editor"]}}"#);
    assert_eq!(m.mode(), Mode::Tree);
    assert_eq!(m.tree_len(), 4);
    // Move to "roles" (index 3), expand with Right, step into the children.
    for _ in 0..3 {
        m.on_key(Key::Down);
    }
    assert_eq!(m.status(), "$.user.roles");
    m.on_key(Key::Right);
    assert_eq!(m.tree_len(), 6);
    m.on_key(Key::Right); // already open: go to first child
    assert_eq!(m.status(), "$.user.roles[0]");
    m.on_key(Key::Down);
    assert_eq!(m.status(), "$.user.roles[1]");
    // Enter shows the full value.
    m.on_key(Key::Enter);
    assert_eq!(m.mode(), Mode::Detail);
    assert_eq!(m.detail_page()[0], "string, 6 chars");
    assert_eq!(m.detail_page()[1], "editor");
    m.on_key(Key::Backspace);
    assert_eq!(m.mode(), Mode::Tree);
    // Left goes to the parent, then collapses it.
    m.on_key(Key::Left);
    assert_eq!(m.status(), "$.user.roles");
    m.on_key(Key::Left);
    assert_eq!(m.tree_len(), 4);
    m.on_key(Key::Left);
    assert_eq!(m.status(), "$.user");
}

#[test]
fn detail_shows_full_untruncated_string() {
    let long = "w".repeat(100);
    let mut m = parsed(&format!("[\"{long}\"]"));
    m.set_viewport(Viewport { list_rows: 10, text_rows: 14, text_cols: 36 });
    m.on_key(Key::Down);
    m.on_key(Key::Enter);
    let all: String = m.detail_page().iter().skip(1).cloned().collect();
    assert_eq!(all, long);
    assert!(m.detail_page()[0].contains("100 chars"));
}

#[test]
fn detail_pretty_prints_containers_and_pages() {
    let items: Vec<String> = (0..40).map(|i| i.to_string()).collect();
    let mut m = parsed(&format!("[{}]", items.join(",")));
    m.set_viewport(Viewport { list_rows: 10, text_rows: 10, text_cols: 36 });
    m.on_key(Key::Enter); // root
    assert_eq!(m.mode(), Mode::Detail);
    assert_eq!(m.detail_page().len(), 10);
    assert_eq!(m.detail_label(), "Page 1/5");
    assert_eq!(m.detail_page()[1], "[");
    m.on_key(Key::Down);
    assert_eq!(m.detail_label(), "Page 2/5");
    for _ in 0..10 {
        m.on_key(Key::Down);
    }
    assert_eq!(m.detail_label(), "Page 5/5");
    assert!(m.detail_page().last().unwrap() == "]");
    m.on_key(Key::Up);
    assert_eq!(m.detail_label(), "Page 4/5");
}

#[test]
fn resizing_the_viewport_rewraps_detail() {
    let mut m = parsed(&format!("[\"{}\"]", "z".repeat(60)));
    m.on_key(Key::Down);
    m.on_key(Key::Enter);
    m.set_viewport(Viewport { list_rows: 10, text_rows: 14, text_cols: 20 });
    assert_eq!(m.detail_page().len(), 1 + 3);
    m.set_viewport(Viewport { list_rows: 10, text_rows: 14, text_cols: 60 });
    assert_eq!(m.detail_page().len(), 2);
}

#[test]
fn tree_scrolls_with_selection() {
    let items: Vec<String> = (0..50).map(|i| i.to_string()).collect();
    let mut m = parsed(&format!("[{}]", items.join(",")));
    m.set_viewport(Viewport { list_rows: 8, text_rows: 14, text_cols: 36 });
    for _ in 0..30 {
        m.on_key(Key::Down);
    }
    let st = m.list_state();
    assert_eq!(st.selected, 30);
    assert!(st.top <= 30 && 30 < st.top + 8, "selection must be inside the window: {st:?}");
    assert_eq!(m.status(), "$[29]");
    // Never past the end.
    for _ in 0..100 {
        m.on_key(Key::Down);
    }
    assert_eq!(m.list_state().selected, 50);
}

#[test]
fn expand_all_and_collapse_all_keep_selection() {
    let mut m = parsed(r#"{"a":{"b":{"c":[1,2]}}}"#);
    m.on_key(Key::F(1));
    assert_eq!(m.tree_len(), 6);
    for _ in 0..3 {
        m.on_key(Key::Down);
    }
    assert_eq!(m.status(), "$.a.b.c");
    m.on_key(Key::F(2));
    // Selection climbs to the nearest visible ancestor.
    assert_eq!(m.tree_len(), 2);
    assert_eq!(m.status(), "$.a");
}

#[test]
fn error_screen_places_cursor_at_the_problem() {
    let mut m = parsed("[1, 2, ?]");
    assert_eq!(m.mode(), Mode::Error);
    assert!(m.error_text().contains("line 1 col 8"));
    m.on_key(Key::Enter);
    assert_eq!(m.mode(), Mode::Input);
    // Cursor sits before the '?': typing a digit fixes it.
    m.on_key(Key::Char('3'));
    m.on_key(Key::Right);
    m.on_key(Key::Backspace);
    assert_eq!(m.input_text(), "[1, 2, 3]");
    m.on_key(Key::Enter);
    assert_eq!(m.mode(), Mode::Tree);
}

#[test]
fn deep_input_is_an_error_not_a_crash() {
    let mut m = parsed(&"[".repeat(2000));
    assert_eq!(m.mode(), Mode::Error);
    assert!(m.error_text().contains("nesting deeper"));
    m.on_key(Key::Backspace);
    assert_eq!(m.mode(), Mode::Input);
}

#[test]
fn every_screen_can_be_left() {
    // Input: Backspace on empty, or F4.
    let mut m = Model::new();
    assert_eq!(m.on_key(Key::Backspace), Out::Leave);
    let mut m = Model::new();
    type_str(&mut m, "[1]");
    assert_eq!(m.on_key(Key::Backspace), Out::Stay); // deletes a char
    assert_eq!(m.on_key(Key::F(4)), Out::Leave);
    // Samples / Tree / Detail / Error step back to Input with Backspace or F4.
    for back in [Key::Backspace, Key::F(4)] {
        let mut m = Model::new();
        m.on_key(Key::F(1));
        assert_eq!(m.mode(), Mode::Samples);
        assert_eq!(m.on_key(back), Out::Stay);
        assert_eq!(m.mode(), Mode::Input);

        let mut m = parsed("[1]");
        m.on_key(Key::Down);
        m.on_key(Key::Enter);
        assert_eq!(m.mode(), Mode::Detail);
        m.on_key(back);
        assert_eq!(m.mode(), Mode::Tree);
        m.on_key(back);
        assert_eq!(m.mode(), Mode::Input);

        let mut m = parsed("[");
        assert_eq!(m.mode(), Mode::Error);
        m.on_key(back);
        assert_eq!(m.mode(), Mode::Input);
        assert_eq!(m.on_key(Key::F(4)), Out::Leave);
    }
}

#[test]
fn input_limit_and_editing() {
    let mut m = Model::new();
    type_str(&mut m, &"x".repeat(MAX_INPUT_CHARS + 50));
    assert_eq!(m.input_text().chars().count(), MAX_INPUT_CHARS);
    m.on_key(Key::F(2));
    assert_eq!(m.input_text(), "");
    // Cursor editing is char-based: multi-byte input is safe.
    type_str(&mut m, "[\"\u{e9}\u{4e2d}\"]");
    m.on_key(Key::Left);
    m.on_key(Key::Left);
    m.on_key(Key::Backspace);
    assert_eq!(m.input_text(), "[\"\u{e9}\"]");
}

#[test]
fn input_view_keeps_cursor_visible() {
    let mut m = Model::new();
    type_str(&mut m, &"a".repeat(100));
    let v = m.input_view(20, 3);
    assert_eq!(v.len(), 3);
    assert!(v.last().unwrap().ends_with('|'));
    m.on_key(Key::Up); // home
    let v = m.input_view(20, 3);
    assert!(v[0].starts_with('|'));
}

#[test]
fn dirty_tracks_input_changes_only() {
    let mut m = Model::new();
    assert!(!m.dirty());
    m.on_key(Key::Left);
    assert!(!m.dirty());
    type_str(&mut m, "[1]");
    assert!(m.dirty());
    m.mark_saved();
    m.on_key(Key::Enter); // parsing does not change the input
    m.on_key(Key::Down);
    assert!(!m.dirty());
}

#[test]
fn saved_state_round_trips_and_respects_versions() {
    let mut m = Model::new();
    type_str(&mut m, "{\"a\":1}");
    let s = m.saved();
    let json = serde_json::to_string(&s).unwrap();
    assert_eq!(json, r#"{"version":1,"input":"{\"a\":1}"}"#);
    let mut m2 = Model::new();
    m2.restore(serde_json::from_str(&json).unwrap()).unwrap();
    assert_eq!(m2.input_text(), "{\"a\":1}");
    assert!(!m2.dirty());
    let newer = Saved { version: STATE_VERSION + 1, input: "x".into() };
    assert_eq!(m2.restore(newer), Err(LoadError::NewerVersion(STATE_VERSION + 1)));
    assert_eq!(m2.input_text(), "{\"a\":1}");
}

#[test]
fn restore_truncates_oversized_saved_input() {
    let mut m = Model::new();
    m.restore(Saved { version: 1, input: "y".repeat(MAX_INPUT_CHARS * 2) }).unwrap();
    assert_eq!(m.input_text().chars().count(), MAX_INPUT_CHARS);
}

#[test]
fn duplicate_key_warning_shows_in_status() {
    let m = parsed(r#"{"a":1,"a":2}"#);
    assert!(m.status().contains("1 duplicate key"));
}

#[test]
fn error_excerpt_points_at_the_character() {
    let m = parsed("[1, 2, ?]");
    assert_eq!(m.error_excerpt(40), vec!["[1, 2, ?]", "       ^"]);
    // Broken off at the end: no "char 10 of 9".
    let m = parsed("{\"a\":[1,2");
    assert_eq!(m.error_excerpt(40), vec!["{\"a\":[1,2", "         ^"]);
    assert!(m.error_text().ends_with("(at the end, after 9 chars)"), "{}", m.error_text());
    // Wherever the error is, and whatever is around it, the mark fits and is under it.
    for pad in 0..90 {
        for (fill, w) in [("0,", 1), ("\"\u{4e2d}\",", 3)] {
            let m = parsed(&format!("[{}?{}]", fill.repeat(pad), ",1".repeat(pad)));
            let v = m.error_excerpt(40);
            let mark = v[1].chars().count() - 1;
            let mut at = 0;
            let hit = v[0].chars().find(|&c| {
                let here = at == mark;
                at += if (c as u32) < 0x250 { 1 } else { 3 };
                here
            });
            assert_eq!(hit, Some('?'), "{pad} {w} {v:?}");
            assert!(at <= 40);
        }
    }
}

#[test]
fn control_characters_in_a_string_are_shown_by_name() {
    let mut m = parsed(r#""a\tb\u0000c\r\nd""#);
    m.on_key(Key::Enter);
    assert_eq!(m.detail_page()[1..], ["a<tab>b<U+0000>c<CR>", "d"]);
    assert_eq!(m.detail_page()[0], "string, 8 chars");
}

#[test]
fn wide_characters_wrap_sooner() {
    let mut m = parsed(&format!("\"{}\"", "\u{4e2d}".repeat(30)));
    m.set_viewport(Viewport { list_rows: 10, text_rows: 20, text_cols: 40 });
    m.on_key(Key::Enter);
    assert!(m.detail_page()[1..].iter().all(|l| l.chars().count() * 3 <= 40));
    assert_eq!(m.detail_page()[1..].concat().chars().count(), 30);
    m.on_key(Key::Backspace);
    m.on_key(Key::Backspace);
    for _ in 0..20 {
        assert!(m.input_view(40, 1)[0].contains('|'));
        m.on_key(Key::Left);
    }
}

#[test]
fn typing_is_judged_as_it_goes() {
    let mut m = Model::new();
    let mut see = |c: &str| {
        c.chars().for_each(|c| {
            m.on_key(Key::Char(c));
        });
        m.verdict()
    };
    assert_eq!(see(""), Verdict::Empty);
    assert_eq!(see("{"), Verdict::Unfinished("}".into()));
    assert_eq!(see("\"a"), Verdict::Going("unterminated string".into()));
    assert_eq!(see("\":[1"), Verdict::Unfinished("]}".into()));
    assert!(matches!(see(",]"), Verdict::Wrong(w) if w.starts_with("Line 1, column 9")));
    let mut m = Model::new();
    for c in "[\"x".chars() {
        m.on_key(Key::Char(c));
    }
    m.on_key(Key::Right);
    assert_eq!(m.input_text(), "[\"x\"]");
    assert_eq!(m.verdict(), Verdict::Good("a list with 1 item".into()));
    m.on_key(Key::Right);
    assert_eq!(m.input_text(), "[\"x\"]");
}

fn opened(text: &str) -> Model {
    let mut m = Model::new();
    m.input.set(text);
    m.on_key(Key::Enter);
    m
}

#[test]
fn find_goes_to_matches_in_closed_branches() {
    let mut m = opened(r#"{"a":{"b":{"c":"Deep Blue"}},"blue":1,"n":[10,20,{"x":"no"}]}"#);
    m.on_key(Key::F(2));
    assert_eq!(m.tree_len(), 4);
    m.on_key(Key::F(3));
    for c in "blue".chars() {
        m.on_key(Key::Char(c));
    }
    assert_eq!(m.found_paths(5), (2, vec!["$.a.b.c = \"Deep Blue\"".into(), "$.blue = 1".into()]));
    m.on_key(Key::Enter);
    assert_eq!((m.mode(), m.status().as_str(), m.title().as_str()), (Mode::Tree, "$.a.b.c", "1 of 2 with \u{201c}blue\u{201d}"));
    m.on_key(Key::Char('n'));
    assert_eq!(m.status(), "$.blue");
    m.on_key(Key::Char('n'));
    assert_eq!(m.status(), "$.a.b.c");
    m.on_key(Key::Char('b'));
    assert_eq!(m.status(), "$.blue");
    // A path finds what is there and below.
    m.on_key(Key::F(3));
    for _ in 0..4 {
        m.on_key(Key::Backspace);
    }
    for c in "$.n[2]".chars() {
        m.on_key(Key::Char(c));
    }
    assert_eq!(m.found_paths(9).0, 2);
    // Nothing found: Enter stays, Backspace leaves with nothing marked.
    for c in "zz".chars() {
        m.on_key(Key::Char(c));
    }
    m.on_key(Key::Enter);
    assert_eq!(m.mode(), Mode::Find);
    m.on_key(Key::F(4));
    assert_eq!((m.mode(), m.title().as_str()), (Mode::Tree, "10 values"));
}

#[test]
fn numbers_that_lose_digits_say_so() {
    let mut m = opened("12345678901234567890");
    m.on_key(Key::Enter);
    let text = m.detail_page().join(" ");
    assert!(text.contains("Careful") && text.contains("12345678901234567000") || text.contains("12345678901234567168"), "{text}");
    let mut m = opened("0.1");
    m.on_key(Key::Enter);
    assert!(!m.detail_page().join(" ").contains("Careful"));
}

/// The worst that fits in the input: one long list, and one at the bottom of 60 others.
#[test]
fn the_biggest_documents_stay_small() {
    let list = format!("[{}1]", "1,".repeat((MAX_INPUT_CHARS - 4) / 2));
    let deep = format!("{}{}1{}", "[".repeat(60), "1,".repeat((MAX_INPUT_CHARS - 122) / 2), "]".repeat(60));
    for text in [list, deep] {
        assert!(text.len() <= MAX_INPUT_CHARS);
        let mut m = opened(&text);
        assert_eq!(m.mode(), Mode::Tree);
        m.on_key(Key::F(1));
        assert!(m.tree_rows().len() <= m.viewport.list_rows);
        m.on_key(Key::Up);
        m.on_key(Key::Enter);
        let chars: usize = m.detail.iter().map(|l| l.len() + 12).sum();
        assert!(chars < 100_000, "{chars}");
    }
}
