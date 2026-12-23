//! Screen state machine for JSON Viewer. The shell maps device keys to
//! [`Key`], calls [`Model::on_key`], and draws from the accessors.
//!
//! Screens: `Input` (type JSON) -> `Tree` (browse, expand/collapse) ->
//! `Detail` (full value or pretty-printed subtree, paged). `Samples` loads a
//! built-in document and `Error` shows where parsing failed.

use precursor_appkit_core::keys::Key;
use precursor_appkit_core::layout::ListState;
use precursor_appkit_core::text::{Pager, TextField};
use serde::{Deserialize, Serialize};

use crate::parser::{self, ParseError, Value};
use crate::pretty;
use crate::tree::Tree;

/// Bump when the stored format changes.
pub const STATE_VERSION: u32 = 1;
/// Longest document the input field accepts, in characters.
pub const MAX_INPUT_CHARS: usize = 4000;

pub const SAMPLES: &[(&str, &str)] = &[
    ("Simple object", r#"{"name":"Precursor","cpu":"RV32IMAC","mhz":100}"#),
    ("Nested", r#"{"user":{"id":1,"name":"Alice","roles":["admin","editor"]}}"#),
    ("Array of mixed", r#"[1,2.5,-3e2,"hello",true,null,{"key":"value"}]"#),
    ("Config", r#"{"display":{"cols":42,"rows":16,"bpp":1},"keyboard":true}"#),
    ("Unicode escapes", r#"{"accent":"café","clef":"𝄞","tab":"a\tb"}"#),
    ("Duplicate keys", r#"{"a":1,"a":2,"b":{"c":1,"c":2}}"#),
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
    Detail,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Stay,
    Leave,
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
            Key::Right => self.input.right(),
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
            Mode::Tree => match &self.tree {
                Some(t) => format!("{} nodes", t.len()),
                None => "JSON".into(),
            },
            Mode::Detail => self.detail_title.clone(),
            Mode::Error => "Parse error".into(),
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.mode {
            Mode::Input => "⏎ parse · F1 samples · F2 clear · F4 exit",
            Mode::Samples => "↑↓ move · ⏎ load · Backspace back",
            Mode::Tree => "↑↓ move · ←→ fold · ⏎ view · F1 all · F2 none · F4 back",
            Mode::Detail => "↑↓ page · Backspace back",
            Mode::Error => "⏎ or Backspace: fix it",
        }
    }

    /// Rows for the list screens (Samples, Tree).
    pub fn list_items(&self) -> Vec<String> {
        match self.mode {
            Mode::Samples => SAMPLES.iter().map(|(n, _)| n.to_string()).collect(),
            Mode::Tree => self
                .tree
                .as_ref()
                .map(|t| t.visible().iter().map(|&id| t.row_label(id)).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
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
                    format!("{}  ({} duplicate key{})", t.path(id), t.duplicate_keys(), if t.duplicate_keys() == 1 { "" } else { "s" })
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
