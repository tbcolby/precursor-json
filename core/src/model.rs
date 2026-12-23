//! Screen state machine for JSON Viewer. The shell maps device keys to
//! [`Key`], calls [`Model::on_key`], and draws from the accessors.
//!
//! Screens: `Input` (type JSON) -> `Tree` (browse, expand/collapse) ->
//! `Detail` (full value or pretty-printed subtree, paged). `Samples` loads a
//! built-in document and `Error` shows where parsing failed.

use precursor_appkit_core::keys::Key;
use precursor_appkit_core::layout::ListState;
use precursor_appkit_core::text::{wrap, Pager, TextField};
use serde::{Deserialize, Serialize};

use crate::parser::{self, missing_end, ParseError, Value};
use crate::pretty;
use crate::tree::{Row, Tree};

/// Bump when the stored format changes.
pub const STATE_VERSION: u32 = 1;
/// Longest document the input field accepts, in characters.
pub const MAX_INPUT_CHARS: usize = 4000;
/// Longest text to look for.
const MAX_FIND: usize = 40;

pub const SAMPLES: &[(&str, &str)] = &[
    ("Simple object", r#"{"name":"Precursor","cpu":"RV32IMAC","mhz":100}"#),
    ("Nested", r#"{"user":{"id":1,"name":"Alice","roles":["admin","editor"]}}"#),
    ("Array of mixed", r#"[1,2.5,-3e2,"hello",true,null,{"key":"value"}]"#),
    ("Config", r#"{"display":{"cols":42,"rows":16,"bpp":1},"keyboard":true}"#),
    ("Unicode escapes", r#"{"accent":"café","clef":"𝄞","tab":"a\tb"}"#),
    ("Duplicate keys", r#"{"a":1,"a":2,"b":{"c":1,"c":2}}"#),
    ("Weather station", r#"{"station":"Lighthouse","at":[53.5,-2.25],"days":[{"day":"Mon","high":11.5,"rain":true},{"day":"Tue","high":13,"rain":false},{"day":"Wed","high":9.25,"rain":true}],"note":null}"#),
    ("Numbers that don't fit", r#"{"id":12345678901234567890,"big":1e400,"small":0.1,"exact":9007199254740993}"#),
    ("Empty", "{}"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub version: u32,
    pub input: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// Written by a newer version of the app; don't overwrite it.
    NewerVersion(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Input,
    Samples,
    Tree,
    /// Typing what to look for in the tree.
    Find,
    Detail,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Stay,
    Leave,
}

/// The text so far, judged on every key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Empty,
    /// It is JSON: what kind.
    Good(String),
    /// Only these closing signs are missing.
    Unfinished(String),
    /// Fine up to here, but something else must come.
    Going(String),
    Wrong(String),
}

/// Sizes the shell measured from the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    /// Rows a list can show.
    pub list_rows: usize,
    /// Text lines per page on the detail screen.
    pub text_rows: usize,
    /// Characters per text line (conservative: lines are never wider).
    pub text_cols: usize,
}

impl Default for Viewport {
    fn default() -> Self { Viewport { list_rows: 10, text_rows: 14, text_cols: 36 } }
}

pub struct Model {
    mode: Mode,
    input: TextField,
    samples: ListState,
    tree: Option<Tree>,
    tree_list: ListState,
    find: TextField,
    /// Nodes that match `find`, in document order.
    found: Vec<usize>,
    detail_title: String,
    detail: Vec<String>,
    detail_node: Option<usize>,
    pager: Pager,
    error: Option<ParseError>,
    viewport: Viewport,
    dirty: bool,
}

impl Default for Model {
    fn default() -> Self { Self::new() }
}

impl Model {
    pub fn new() -> Self {
        Model {
            mode: Mode::Input,
            input: TextField::with_max(MAX_INPUT_CHARS),
            samples: ListState::default(),
            tree: None,
            tree_list: ListState::default(),
            find: TextField::with_max(MAX_FIND),
            found: Vec::new(),
            detail_title: String::new(),
            detail: Vec::new(),
            detail_node: None,
            pager: Pager::new(0, 1),
            error: None,
            viewport: Viewport::default(),
            dirty: false,
        }
    }

    pub fn mode(&self) -> Mode { self.mode }

    pub fn input_text(&self) -> &str { self.input.as_str() }

    // ----- persistence ---------------------------------------------------

    /// True when the input changed since the last [`Model::mark_saved`].
    pub fn dirty(&self) -> bool { self.dirty }

    pub fn mark_saved(&mut self) { self.dirty = false; }

    pub fn saved(&self) -> Saved { Saved { version: STATE_VERSION, input: self.input.as_str().to_string() } }

    /// Restore the input text (not parsed). Refuses data from a newer version.
    pub fn restore(&mut self, s: Saved) -> Result<(), LoadError> {
        if s.version > STATE_VERSION {
            return Err(LoadError::NewerVersion(s.version));
        }
        self.input.set(&s.input);
        self.dirty = false;
        Ok(())
    }

    // ----- viewport ------------------------------------------------------

    pub fn set_viewport(&mut self, v: Viewport) {
        let v = Viewport { list_rows: v.list_rows.max(1), text_rows: v.text_rows.max(1), text_cols: v.text_cols.max(8) };
        if v == self.viewport {
            return;
        }
        self.viewport = v;
        if self.mode == Mode::Detail {
            if let Some(id) = self.detail_node {
                self.build_detail(id);
                self.pager.resize(self.detail.len(), v.text_rows);
            }
        }
        self.clamp_lists();
    }

    fn clamp_lists(&mut self) {
        let n = self.tree.as_ref().map_or(0, |t| t.visible().len());
        self.tree_list.clamp(n, self.viewport.list_rows);
        self.samples.clamp(SAMPLES.len(), self.viewport.list_rows);
    }

    // ----- keys ----------------------------------------------------------

    pub fn on_key(&mut self, key: Key) -> Out {
        match self.mode {
            Mode::Input => self.key_input(key),
            Mode::Samples => self.key_samples(key),
            Mode::Tree => self.key_tree(key),
            Mode::Find => self.key_find(key),
            Mode::Detail => self.key_detail(key),
            Mode::Error => self.key_error(key),
        }
    }

    fn key_input(&mut self, key: Key) -> Out {
        match key {
            Key::Char(c) => {
                if self.input.insert(c) {
                    self.dirty = true;
                }
            }
            Key::Left => self.input.left(),
            Key::Right if self.input.cursor() < self.input.len() => self.input.right(),
            Key::Right => {
                // At the end: put in the brackets that are missing.
                for c in missing_end(self.input.as_str()).unwrap_or_default().chars() {
                    self.dirty |= self.input.insert(c);
                }
            }
            Key::Up => self.input.home(),
            Key::Down => self.input.end(),
            Key::Backspace => {
                if self.input.is_empty() {
                    return Out::Leave;
                }
                if self.input.backspace() {
                    self.dirty = true;
                }
            }
            Key::Enter => {
                if self.input.is_empty() {
                    self.mode = Mode::Samples;
                } else {
                    self.parse_input();
                }
            }
            Key::F(1) => self.mode = Mode::Samples,
            Key::F(2) => {
                if !self.input.is_empty() {
                    self.input.clear();
                    self.dirty = true;
                }
            }
            Key::F(4) => return Out::Leave,
            Key::F(_) => {}
        }
        Out::Stay
    }

    fn parse_input(&mut self) {
        match parser::parse(self.input.as_str()) {
            Ok(p) => {
                self.find.clear();
                self.found.clear();
                self.tree = Some(Tree::new(p.value, p.duplicate_keys));
                self.tree_list = ListState::default();
                self.error = None;
                self.mode = Mode::Tree;
                self.clamp_lists();
            }
            Err(e) => {
                // Put the cursor where the parser stopped.
                self.input.home();
                for _ in 0..e.pos {
                    self.input.right();
                }
                self.error = Some(e);
                self.mode = Mode::Error;
            }
        }
    }

    fn key_samples(&mut self, key: Key) -> Out {
        let rows = self.viewport.list_rows;
        match key {
            Key::Up => self.samples.step(-1, SAMPLES.len(), rows),
            Key::Down => self.samples.step(1, SAMPLES.len(), rows),
            Key::Enter => {
                self.input.set(SAMPLES[self.samples.selected].1);
                self.dirty = true;
                self.parse_input();
            }
            k if k.is_back() => self.mode = Mode::Input,
            _ => {}
        }
        Out::Stay
    }

    fn selected_node(&self) -> Option<usize> {
        self.tree.as_ref().and_then(|t| t.visible().get(self.tree_list.selected).copied())
    }

    /// Point the selection at node `id`, climbing to a visible ancestor if needed.
    fn select_node(&mut self, mut id: usize) {
        let rows = self.viewport.list_rows;
        let Some(tree) = self.tree.as_ref() else { return };
        while tree.visible().binary_search(&id).is_err() {
            match tree.parent(id) {
                Some(p) => id = p,
                None => break,
            }
        }
        let pos = tree.visible().binary_search(&id).unwrap_or(0);
        let len = tree.visible().len();
        self.tree_list.selected = pos;
        self.tree_list.clamp(len, rows);
    }

    fn key_tree(&mut self, key: Key) -> Out {
        let rows = self.viewport.list_rows;
        let Some(sel) = self.selected_node() else {
            self.mode = Mode::Input;
            return Out::Stay;
        };
        let len = self.tree.as_ref().map_or(0, |t| t.visible().len());
        match key {
            Key::Up => self.tree_list.step(-1, len, rows),
            Key::Down => self.tree_list.step(1, len, rows),
            Key::Right => {
                let tree = self.tree.as_mut().expect("tree present");
                if !tree.is_container(sel) {
                    self.open_detail(sel);
                } else if !tree.is_expanded(sel) {
                    tree.expand(sel);
                    self.select_node(sel);
                } else if let Some(c) = tree.first_child(sel) {
                    self.select_node(c);
                }
            }
            Key::Left => {
                let tree = self.tree.as_mut().expect("tree present");
                if tree.is_container(sel) && tree.is_expanded(sel) && tree.parent(sel).is_some() {
                    tree.collapse(sel);
                    self.select_node(sel);
                } else if let Some(p) = tree.parent(sel) {
                    self.select_node(p);
                }
            }
            Key::Enter => self.open_detail(sel),
            Key::F(3) | Key::Char('/') => self.mode = Mode::Find,
            Key::Char(c @ ('n' | 'N' | 'b' | 'B')) => self.next_found(sel, matches!(c, 'n' | 'N')),
            Key::Char(' ') => self.tree_list.step(rows.max(2) as isize - 1, len, rows),
            Key::F(1) => {
                self.tree.as_mut().expect("tree present").expand_all();
                self.select_node(sel);
            }
            Key::F(2) => {
                self.tree.as_mut().expect("tree present").collapse_all();
                self.select_node(sel);
            }
            k if k.is_back() => self.mode = Mode::Input,
            _ => {}
        }
        Out::Stay
    }

    fn key_find(&mut self, key: Key) -> Out {
        match key {
            Key::Char(c) => {
                self.find.insert(c);
            }
            Key::Left => self.find.left(),
            Key::Right => self.find.right(),
            Key::Backspace if !self.find.is_empty() => {
                self.find.backspace();
            }
            Key::Enter if !self.found.is_empty() => {
                self.go_to(self.found[0]);
                self.mode = Mode::Tree;
            }
            k if k.is_back() => {
                self.find.clear();
                self.mode = Mode::Tree;
            }
            _ => {}
        }
        self.found = self.tree.as_ref().map_or(Vec::new(), |t| t.find(self.find.as_str()));
        Out::Stay
    }

    /// Open what `id` is inside of, and choose it.
    fn go_to(&mut self, id: usize) {
        if let Some(t) = self.tree.as_mut() {
            t.reveal(id);
        }
        self.select_node(id);
    }

    /// The next match after the chosen row, or the one before it; round the end.
    fn next_found(&mut self, sel: usize, forward: bool) {
        let to = if forward {
            self.found.iter().find(|&&f| f > sel).or(self.found.first())
        } else {
            self.found.iter().rev().find(|&&f| f < sel).or(self.found.last())
        };
        if let Some(&id) = to {
            self.go_to(id);
        }
    }

    fn open_detail(&mut self, id: usize) {
        self.detail_node = Some(id);
        self.build_detail(id);
        self.pager = Pager::new(self.detail.len(), self.viewport.text_rows);
        self.mode = Mode::Detail;
    }

    fn build_detail(&mut self, id: usize) {
        let cols = self.viewport.text_cols;
        let Some(tree) = self.tree.as_ref() else { return };
        self.detail_title = tree.path(id);
        let v = tree.value_at(id);
        let mut lines = Vec::new();
        match v {
            Value::Str(s) => {
                let n = s.chars().count();
                lines.push(format!("string, {n} char{}", if n == 1 { "" } else { "s" }));
                for l in s.split('\n') {
                    chunk(&show_controls(l), cols, &mut lines);
                }
            }
            Value::Array(_) | Value::Object(_) => {
                lines.push(format!("{}, {}", v.type_name(), v.summary().trim_matches(|c| c == '[' || c == ']' || c == '{' || c == '}')));
                for l in pretty::lines(v) {
                    chunk(&l, cols, &mut lines);
                }
            }
            other => {
                lines.push(other.type_name().to_string());
                chunk(&other.summary(), cols, &mut lines);
                if let Value::Number(n) = other {
                    if let Some(f) = parser::as_float(n) {
                        lines.push(String::new());
                        lines.extend(wrap("Careful: JavaScript, and most programs that read it as a 64-bit float, would make this", cols));
                        chunk(&f, cols, &mut lines);
                    }
                }
            }
        }
        self.detail = lines;
    }

    fn key_detail(&mut self, key: Key) -> Out {
        match key {
            Key::Up | Key::Left => {
                self.pager.prev_page();
            }
            Key::Down | Key::Right => {
                self.pager.next_page();
            }
            Key::Enter => self.mode = Mode::Tree,
            k if k.is_back() => self.mode = Mode::Tree,
            _ => {}
        }
        Out::Stay
    }

    fn key_error(&mut self, key: Key) -> Out {
        if key.is_back() || key.is_select() {
            self.mode = Mode::Input;
        }
        Out::Stay
    }

    // ----- what to draw --------------------------------------------------

    pub fn title(&self) -> String {
        match self.mode {
            Mode::Input => "JSON Viewer".into(),
            Mode::Samples => "Samples".into(),
            Mode::Find => "Find".into(),
            Mode::Tree if !self.found.is_empty() => {
                let at = self.selected_node().and_then(|id| self.found.binary_search(&id).ok());
                let of = format!("{} with \u{201c}{}\u{201d}", self.found.len(), self.find.as_str());
                at.map_or(of.clone(), |i| format!("{} of {of}", i + 1))
            }
            Mode::Tree => match &self.tree {
                Some(t) if t.len() == 1 => "1 value".into(),
                Some(t) => format!("{} values", t.len()),
                None => "JSON".into(),
            },
            Mode::Detail => self.detail_title.clone(),
            Mode::Error => "Parse error".into(),
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.mode {
            Mode::Input => "⏎ open it · F1 samples · F2 clear · F4 exit",
            Mode::Find => "⏎ go there · Backspace on empty: back",
            Mode::Samples => "↑↓ move · ⏎ load · Backspace back",
            Mode::Tree if !self.found.is_empty() => "N next · B before · F3 find · ⏎ view · F4 back",
            Mode::Tree => "←→ fold · ⏎ view · F3 find · F1 all · F2 none",
            Mode::Detail => "↑↓ page · Backspace back",
            Mode::Error => "⏎ or Backspace: fix it",
        }
    }

    /// Rows for the samples screen.
    pub fn list_items(&self) -> Vec<&'static str> { SAMPLES.iter().map(|(n, _)| *n).collect() }

    /// Rows of the tree there are, on screen or not.
    pub fn tree_len(&self) -> usize { self.tree.as_ref().map_or(0, |t| t.visible().len()) }

    /// The rows on screen, and whether each is a match. Only these are made: a big
    /// document has 2000.
    pub fn tree_rows(&self) -> Vec<(Row, bool)> {
        let Some(t) = &self.tree else { return Vec::new() };
        let shown = self.tree_list.visible_range(t.visible().len(), self.viewport.list_rows);
        t.visible()[shown].iter().map(|&id| (t.row(id), self.found.binary_search(&id).is_ok())).collect()
    }

    pub fn find_line(&self) -> String { self.find.display_with_cursor('|') }

    /// How many match, and where the first few are.
    pub fn found_paths(&self, n: usize) -> (usize, Vec<String>) {
        let t = self.tree.as_ref();
        (self.found.len(), t.map_or(Vec::new(), |t| self.found.iter().take(n).map(|&id| format!("{} = {}", t.path(id), t.row(id).summary)).collect()))
    }

    /// What the text is so far, for the line under it while typing.
    pub fn verdict(&self) -> Verdict {
        let text = self.input.as_str();
        if text.trim().is_empty() {
            return Verdict::Empty;
        }
        match parser::parse(text) {
            Ok(p) => Verdict::Good(match &p.value {
                Value::Array(a) if a.len() == 1 => "a list with 1 item".into(),
                Value::Array(a) => format!("a list with {} items", a.len()),
                Value::Object(o) if o.len() == 1 => "an object with 1 key".into(),
                Value::Object(o) => format!("an object with {} keys", o.len()),
                v => format!("a {}", if v.type_name() == "bool" { "true or false" } else { v.type_name() }),
            }),
            Err(e) => match missing_end(text) {
                Some(end) => Verdict::Unfinished(end),
                None if e.pos >= self.input.len() => Verdict::Going(e.msg),
                None => Verdict::Wrong(format!("Line {}, column {}: {}", e.line, e.col, e.msg)),
            },
        }
    }

    pub fn list_state(&self) -> &ListState {
        if self.mode == Mode::Samples {
            &self.samples
        } else {
            &self.tree_list
        }
    }

    /// One-line context under the list: node path, duplicate-key warning, or sample preview.
    pub fn status(&self) -> String {
        match self.mode {
            Mode::Tree => {
                let (Some(t), Some(id)) = (self.tree.as_ref(), self.selected_node()) else { return String::new() };
                if t.duplicate_keys() > 0 {
                    format!("{}  ({} duplicate key{}: most programs keep the last)", t.path(id), t.duplicate_keys(), if t.duplicate_keys() == 1 { "" } else { "s" })
                } else {
                    t.path(id)
                }
            }
            Mode::Samples => SAMPLES[self.samples.selected.min(SAMPLES.len() - 1)].1.chars().take(60).collect(),
            _ => String::new(),
        }
    }

    /// Lines on the current detail page.
    pub fn detail_page(&self) -> &[String] { &self.detail[self.pager.range()] }

    pub fn detail_label(&self) -> String { self.pager.label() }

    pub fn error_text(&self) -> String {
        match &self.error {
            Some(e) if e.pos >= self.input.len() => format!("{e}\n(at the end, after {} chars)", self.input.len()),
            Some(e) => format!("{e}\n(char {} of {})", e.pos + 1, self.input.len()),
            None => String::new(),
        }
    }

    /// The text around the error, as two lines: the text and a `^` under the
    /// character where the parser stopped. For a fixed-width font.
    pub fn error_excerpt(&self, cols: usize) -> Vec<String> {
        let Some(e) = &self.error else { return Vec::new() };
        let chars: Vec<char> = self.input.as_str().chars().collect();
        let pos = e.pos.min(chars.len());
        let cols = cols.max(20);
        // Up to 3/5 of the line for what came before, and room for "..." at both ends.
        let (mut from, mut used) = (pos, 0);
        while from > 0 && used + cell(chars[from - 1]) <= cols * 3 / 5 {
            from -= 1;
            used += cell(chars[from]);
        }
        let mut line = String::from(if from > 0 { "..." } else { "" });
        let mut mark = String::new();
        for i in from..=chars.len() {
            if i == pos {
                mark = " ".repeat(cells(&line));
                mark.push('^');
            }
            let Some(&c) = chars.get(i) else { break };
            if cells(&line) + cell(c) + 3 > cols {
                line.push_str("...");
                break;
            }
            line.push(if c.is_control() { ' ' } else { c });
        }
        vec![line, mark]
    }

    /// The input as hard-wrapped lines of `cols` chars with a `|` cursor,
    /// windowed to `rows` lines so the cursor is always visible.
    pub fn input_view(&self, cols: usize, rows: usize) -> Vec<String> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let text = self.input.display_with_cursor('|');
        let mut lines = Vec::new();
        chunk(&text, cols, &mut lines);
        // The line the cursor mark landed on.
        let (mut seen, mut cursor_line) = (0, 0);
        for (i, l) in lines.iter().enumerate() {
            seen += l.chars().count();
            if self.input.cursor() < seen {
                cursor_line = i;
                break;
            }
        }
        let first = (cursor_line + 1).saturating_sub(rows);
        lines.into_iter().skip(first).take(rows).collect()
    }
}

/// Columns a character takes in the fixed-width font. The device draws what
/// that font lacks (CJK, emoji, arrows) from a font with much wider glyphs.
fn cell(c: char) -> usize {
    if (c as u32) < 0x250 {
        1
    } else {
        3
    }
}

fn cells(s: &str) -> usize { s.chars().map(cell).sum() }

/// Make control characters visible: they have no glyph of their own.
fn show_controls(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' => out.push_str("<tab>"),
            '\r' => out.push_str("<CR>"),
            c if c.is_control() => out.push_str(&format!("<U+{:04X}>", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Hard-wrap `line` at `cols` columns (keeps indentation, unlike word wrap).
fn chunk(line: &str, cols: usize, out: &mut Vec<String>) {
    let (mut cur, mut used) = (String::new(), 0);
    for c in line.chars() {
        if used + cell(c) > cols && used > 0 {
            out.push(std::mem::take(&mut cur));
            used = 0;
        }
        cur.push(c);
        used += cell(c);
    }
    if !cur.is_empty() || line.is_empty() {
        out.push(cur);
    }
}

#[cfg(test)]
mod tests;
