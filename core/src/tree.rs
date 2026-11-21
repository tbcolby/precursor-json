//! Collapsible tree over a parsed document.
//!
//! Nodes live in one preorder arena (`subtree_end` marks where a node's
//! descendants stop), so showing or hiding a subtree is a skip, and no node
//! stores a clone of its children. The original [`Value`] is kept and looked
//! up by child-index path when a node's full content is needed.

use crate::parser::{escape, Value};

const NO_PARENT: usize = usize::MAX;

#[derive(Debug, Clone)]
struct Node {
    parent: usize,
    /// Position among the parent's children.
    child_idx: usize,
    depth: usize,
    /// `"key"`, `[3]`, or empty for the root.
    label: String,
    /// Index just past the last descendant.
    subtree_end: usize,
    container: bool,
    summary: String,
}

#[derive(Debug, Clone)]
pub struct Tree {
    root: Value,
    nodes: Vec<Node>,
    expanded: Vec<bool>,
    visible: Vec<usize>,
    duplicate_keys: usize,
}

/// Levels expanded when a document is first shown.
const INITIAL_EXPAND_DEPTH: usize = 2;
/// Deeper levels are indented no further than this many steps.
const MAX_INDENT_STEPS: usize = 8;

impl Tree {
    pub fn new(root: Value, duplicate_keys: usize) -> Self {
        let mut t = Tree { root, nodes: Vec::new(), expanded: Vec::new(), visible: Vec::new(), duplicate_keys };
        let root = std::mem::replace(&mut t.root, Value::Null);
        t.build(&root, NO_PARENT, 0, 0, String::new());
        t.root = root;
        t.expanded = t.nodes.iter().map(|n| n.container && n.depth < INITIAL_EXPAND_DEPTH).collect();
        t.rebuild_visible();
        t
    }

    fn build(&mut self, v: &Value, parent: usize, child_idx: usize, depth: usize, label: String) {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent,
            child_idx,
            depth,
            label,
            subtree_end: id + 1,
            container: v.is_container(),
            summary: v.summary(),
        });
        match v {
            Value::Array(items) => {
                for (i, c) in items.iter().enumerate() {
                    self.build(c, id, i, depth + 1, format!("[{i}]"));
                }
            }
            Value::Object(pairs) => {
                for (i, (k, c)) in pairs.iter().enumerate() {
                    self.build(c, id, i, depth + 1, short_key(k));
                }
            }
            _ => {}
        }
        self.nodes[id].subtree_end = self.nodes.len();
    }

    fn rebuild_visible(&mut self) {
        self.visible.clear();
        let mut i = 0;
        while i < self.nodes.len() {
            self.visible.push(i);
            i = if self.nodes[i].container && !self.expanded[i] { self.nodes[i].subtree_end } else { i + 1 };
        }
    }

    /// Total nodes, visible or not.
    pub fn len(&self) -> usize { self.nodes.len() }

    pub fn is_empty(&self) -> bool { self.nodes.is_empty() }

    pub fn duplicate_keys(&self) -> usize { self.duplicate_keys }

    /// Node ids currently on screen, in order.
    pub fn visible(&self) -> &[usize] { &self.visible }

    pub fn is_container(&self, id: usize) -> bool { self.nodes[id].container }

    pub fn is_expanded(&self, id: usize) -> bool { self.expanded[id] }

    pub fn parent(&self, id: usize) -> Option<usize> {
        let p = self.nodes[id].parent;
        (p != NO_PARENT).then_some(p)
    }

    /// First child of an expanded container, if any.
    pub fn first_child(&self, id: usize) -> Option<usize> {
        (self.nodes[id].container && self.nodes[id].subtree_end > id + 1).then_some(id + 1)
    }

    pub fn expand(&mut self, id: usize) {
        if self.nodes[id].container && !self.expanded[id] {
            self.expanded[id] = true;
            self.rebuild_visible();
        }
    }

    pub fn collapse(&mut self, id: usize) {
        if self.nodes[id].container && self.expanded[id] {
            self.expanded[id] = false;
            self.rebuild_visible();
        }
    }

    pub fn expand_all(&mut self) {
        for (i, n) in self.nodes.iter().enumerate() {
            self.expanded[i] = n.container;
        }
        self.rebuild_visible();
    }

    /// Collapse everything below the root (the root itself stays open).
    pub fn collapse_all(&mut self) {
        for (i, n) in self.nodes.iter().enumerate() {
            self.expanded[i] = n.container && n.depth == 0;
        }
        self.rebuild_visible();
    }

    /// Make `id` visible by expanding its ancestors.
    pub fn reveal(&mut self, id: usize) {
        let mut p = self.nodes[id].parent;
        let mut changed = false;
        while p != NO_PARENT {
            if !self.expanded[p] {
                self.expanded[p] = true;
                changed = true;
            }
            p = self.nodes[p].parent;
        }
        if changed {
            self.rebuild_visible();
        }
    }

    /// The tree row text: indent, fold marker, label, summary.
    pub fn row_label(&self, id: usize) -> String {
        let n = &self.nodes[id];
        let indent = " ".repeat(n.depth.min(MAX_INDENT_STEPS) * 2);
        let marker = if !n.container {
            "  "
        } else if self.expanded[id] {
            "- "
        } else {
            "+ "
        };
        if n.label.is_empty() {
            format!("{indent}{marker}{}", n.summary)
        } else {
            format!("{indent}{marker}{}: {}", n.label, n.summary)
        }
    }

    /// `$.user.roles[1]`-style path of a node, built from the real keys.
    pub fn path(&self, id: usize) -> String {
        let mut chain = Vec::new();
        let mut cur = id;
        while self.nodes[cur].parent != NO_PARENT {
            chain.push(self.nodes[cur].child_idx);
            cur = self.nodes[cur].parent;
        }
        let mut out = String::from("$");
        let mut v = &self.root;
        for &i in chain.iter().rev() {
            match v {
                Value::Array(a) => {
                    out.push_str(&format!("[{i}]"));
                    v = &a[i];
                }
                Value::Object(o) => {
                    let key = &o[i].0;
                    if is_ident(key) {
                        out.push('.');
                        out.push_str(key);
                    } else {
                        out.push_str(&format!("[\"{}\"]", escape(key)));
                    }
                    v = &o[i].1;
                }
                _ => break,
            }
        }
        out
    }

    /// The value a node stands for, found by walking child indices from the root.
    pub fn value_at(&self, id: usize) -> &Value {
        let mut chain = Vec::new();
        let mut cur = id;
        while self.nodes[cur].parent != NO_PARENT {
            chain.push(self.nodes[cur].child_idx);
            cur = self.nodes[cur].parent;
        }
        let mut v = &self.root;
        for &i in chain.iter().rev() {
            v = match v {
                Value::Array(a) => &a[i],
                Value::Object(o) => &o[i].1,
                _ => unreachable!("tree path leads through a scalar"),
            };
        }
        v
    }
}

fn is_ident(s: &str) -> bool {
    let mut it = s.chars();
    matches!(it.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && it.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Quoted, escaped key, shortened for the tree row.
fn short_key(k: &str) -> String {
    let esc = escape(k);
    if esc.chars().count() > 24 {
        let t: String = esc.chars().take(21).collect();
        format!("\"{t}...\"")
    } else {
        format!("\"{esc}\"")
    }
}

#[cfg(test)]
mod tests;
