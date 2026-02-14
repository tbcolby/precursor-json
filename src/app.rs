//! State machine for JSON Explorer.
//!
//! States:
//!   Input     — paste/type JSON text
//!   Tree      — navigate parsed JSON tree
//!   Detail    — view a leaf value's full content
//!   Error     — display parse error
//!   Samples   — pre-loaded JSON samples

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::format;

use crate::parser::{self, JsonValue};

const KEY_UP: char = '\u{F700}';
const KEY_DOWN: char = '\u{F701}';
const KEY_LEFT: char = '\u{F702}';
const KEY_RIGHT: char = '\u{F703}';
const KEY_ENTER: char = '\u{000D}';
const KEY_BACKSPACE: char = '\u{0008}';
const KEY_MENU: char = '\u{2234}';

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AppState {
    Input,
    Tree,
    Detail,
    Error,
    Samples,
}

/// A flattened tree node for display.
#[derive(Debug, Clone)]
pub struct TreeNode {
    pub depth: usize,
    pub key: Option<String>,    // key name for object entries
    pub index: Option<usize>,   // index for array entries
    pub value: JsonValue,
    pub expanded: bool,
    pub has_children: bool,
}

pub const SAMPLES: &[(&str, &str)] = &[
    ("Simple Object", r#"{"name":"Precursor","cpu":"RV32IMAC","mhz":100}"#),
    ("Nested", r#"{"user":{"id":1,"name":"Alice","roles":["admin","editor"]}}"#),
    ("Array", r#"[1,2,3,"hello",true,null,{"key":"value"}]"#),
    ("Config", r#"{"display":{"width":336,"height":536,"bpp":1},"keyboard":true}"#),
    ("Empty", r#"{}"#),
];

pub struct JsonApp {
    pub state: AppState,
    pub needs_redraw: bool,

    pub input: String,
    pub tree: Vec<TreeNode>,
    pub cursor: usize,
    pub scroll: usize,
    pub detail_text: String,
    pub error_text: String,
    pub sample_cursor: usize,
}

impl JsonApp {
    pub fn new() -> Self {
        Self {
            state: AppState::Input,
            needs_redraw: true,
            input: String::new(),
            tree: Vec::new(),
            cursor: 0,
            scroll: 0,
            detail_text: String::new(),
            error_text: String::new(),
            sample_cursor: 0,
        }
    }

    fn parse_and_flatten(&mut self) {
        match parser::parse(&self.input) {
            Ok(value) => {
                self.tree.clear();
                self.flatten(&value, 0, None, None);
                self.cursor = 0;
                self.scroll = 0;
                self.state = AppState::Tree;
            }
            Err(e) => {
                self.error_text = e;
                self.state = AppState::Error;
            }
        }
    }

    fn flatten(&mut self, value: &JsonValue, depth: usize, key: Option<String>, index: Option<usize>) {
        let has_children = value.child_count() > 0;
        self.tree.push(TreeNode {
            depth,
            key,
            index,
            value: value.clone(),
            expanded: depth < 2, // auto-expand first 2 levels
            has_children,
        });

        if depth < 2 {
            match value {
                JsonValue::Object(pairs) => {
                    for (k, v) in pairs {
                        self.flatten(v, depth + 1, Some(k.clone()), None);
                    }
                }
                JsonValue::Array(items) => {
                    for (i, v) in items.iter().enumerate() {
                        self.flatten(v, depth + 1, None, Some(i));
                    }
                }
                _ => {}
            }
        }
    }

    pub fn handle_key(&mut self, key: char) -> bool {
        self.needs_redraw = true;
        match self.state {
            AppState::Input => self.handle_input(key),
            AppState::Tree => self.handle_tree(key),
            AppState::Detail => self.handle_detail(key),
            AppState::Error => self.handle_error(key),
            AppState::Samples => self.handle_samples(key),
        }
    }

    fn handle_input(&mut self, key: char) -> bool {
        match key {
            KEY_MENU => return false,
            KEY_BACKSPACE => { self.input.pop(); }
            KEY_ENTER => {
                if self.input.is_empty() {
                    self.state = AppState::Samples;
                } else {
                    self.parse_and_flatten();
                }
            }
            KEY_UP => {
                self.state = AppState::Samples;
            }
            c if c >= ' ' && c <= '~' => {
                if self.input.len() < 2000 {
                    self.input.push(c);
                }
            }
            _ => {}
        }
        true
    }

    fn handle_tree(&mut self, key: char) -> bool {
        match key {
            KEY_MENU | KEY_LEFT => {
                self.state = AppState::Input;
            }
            KEY_UP => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    if self.cursor < self.scroll {
                        self.scroll = self.cursor;
                    }
                }
            }
            KEY_DOWN => {
                if self.cursor < self.tree.len().saturating_sub(1) {
                    self.cursor += 1;
                }
            }
            KEY_ENTER | KEY_RIGHT => {
                if self.cursor < self.tree.len() {
                    let node = &self.tree[self.cursor];
                    if node.has_children {
                        // Toggle expand (simplified: just show detail for now)
                        self.detail_text = format!("{}", node.value.summary());
                        self.state = AppState::Detail;
                    } else {
                        // Show detail for leaf
                        self.detail_text = node.value.summary();
                        self.state = AppState::Detail;
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn handle_detail(&mut self, key: char) -> bool {
        match key {
            KEY_MENU | KEY_LEFT | KEY_ENTER => {
                self.state = AppState::Tree;
            }
            _ => {}
        }
        true
    }

    fn handle_error(&mut self, key: char) -> bool {
        match key {
            KEY_MENU | KEY_LEFT | KEY_ENTER => {
                self.state = AppState::Input;
            }
            _ => {}
        }
        true
    }

    fn handle_samples(&mut self, key: char) -> bool {
        match key {
            KEY_MENU | KEY_LEFT => {
                self.state = AppState::Input;
            }
            KEY_UP => {
                if self.sample_cursor > 0 {
                    self.sample_cursor -= 1;
                }
            }
            KEY_DOWN => {
                if self.sample_cursor < SAMPLES.len() - 1 {
                    self.sample_cursor += 1;
                }
            }
            KEY_ENTER => {
                self.input = String::from(SAMPLES[self.sample_cursor].1);
                self.parse_and_flatten();
            }
            _ => {}
        }
        true
    }
}
