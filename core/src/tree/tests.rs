use super::*;
use crate::parser::parse;

fn tree(s: &str) -> Tree {
    let p = parse(s).unwrap();
    Tree::new(p.value, p.duplicate_keys)
}

fn rows(t: &Tree) -> Vec<String> { t.visible().iter().map(|&i| t.row_label(i)).collect() }

#[test]
fn deep_nodes_are_reachable() {
    // The old app stopped at depth 2: "roles" elements were unreachable.
    let mut t = tree(r#"{"user":{"id":1,"roles":["admin","editor"]}}"#);
    assert_eq!(t.len(), 6);
    // Initial: root and "user" open, "roles" folded.
    assert_eq!(
        rows(&t),
        vec!["- {1 key}", "  - \"user\": {2 keys}", "      \"id\": 1", "    + \"roles\": [2 items]"]
    );
    let roles = t.visible()[3];
    t.expand(roles);
    assert_eq!(t.visible().len(), 6);
    assert_eq!(t.row_label(5), format!("{}[1]: \"editor\"", " ".repeat(8)));
    assert_eq!(t.path(5), "$.user.roles[1]");
    assert_eq!(t.value_at(5), &Value::Str("editor".into()));
}

#[test]
fn collapse_and_expand_all() {
    let mut t = tree(r#"[[1,[2,[3]]],[4]]"#);
    t.expand_all();
    assert_eq!(t.visible().len(), t.len());
    t.collapse_all();
    assert_eq!(t.visible().len(), 3); // root + two children
    let first = t.visible()[1];
    assert!(t.is_container(first) && !t.is_expanded(first));
    t.expand(first);
    assert_eq!(t.visible().len(), 5);
    t.collapse(first);
    assert_eq!(t.visible().len(), 3);
}

#[test]
fn reveal_expands_ancestors() {
    let mut t = tree(r#"{"a":{"b":{"c":{"d":1}}}}"#);
    t.collapse_all();
    let last = t.len() - 1;
    assert!(!t.visible().contains(&last));
    t.reveal(last);
    assert!(t.visible().contains(&last));
}

#[test]
fn paths_quote_odd_keys() {
    let t = tree(r#"{"a b":[{"x-y":1,"ok_1":2,"q\"":3}]}"#);
    let by_path: Vec<String> = (0..t.len()).map(|i| t.path(i)).collect();
    assert!(by_path.contains(&"$[\"a b\"][0][\"x-y\"]".to_string()), "{by_path:?}");
    assert!(by_path.contains(&"$[\"a b\"][0].ok_1".to_string()));
    assert!(by_path.contains(&"$[\"a b\"][0][\"q\\\"\"]".to_string()));
    assert_eq!(t.path(0), "$");
}

#[test]
fn scalar_root_and_empty_containers() {
    let t = tree("42");
    assert_eq!(rows(&t), vec!["  42"]);
    assert_eq!(t.first_child(0), None);
    let t = tree("[]");
    assert_eq!(rows(&t), vec!["- [0 items]"]);
    assert_eq!(t.first_child(0), None);
}

#[test]
fn long_keys_are_shortened_in_rows_but_not_in_paths() {
    let key = "k".repeat(60);
    let t = tree(&format!("{{\"{key}\":1}}"));
    assert!(t.row_label(1).contains("..."));
    assert!(t.path(1).contains(&key));
}

#[test]
fn indent_is_capped() {
    let s = format!("{}1{}", "[".repeat(30), "]".repeat(30));
    let mut t = tree(&s);
    t.expand_all();
    let last = t.row_label(t.len() - 1);
    assert!(last.len() < 30, "indent not capped: {last:?}");
}

#[test]
fn full_depth_document_builds_and_walks() {
    let s = format!("{}1{}", "[".repeat(64), "]".repeat(64));
    let mut t = tree(&s);
    t.expand_all();
    assert_eq!(t.len(), 65);
    assert_eq!(t.value_at(64), &Value::Number("1".into()));
    assert_eq!(t.path(64), format!("${}", "[0]".repeat(64)));
}
