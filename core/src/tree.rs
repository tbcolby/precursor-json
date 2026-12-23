//! Collapsible tree over a parsed document.
//!
//! Nodes live in one preorder arena (`subtree_end` marks where a node's
//! descendants stop), so showing or hiding a subtree is a skip, and no node
//! stores a clone of its children, or any text: a document of 2000 numbers must
//! fit next to everything else in 512 KB. The original [`Value`] is kept and looked
//! up by child-index path when a row is shown.

use crate::parser::{escape, Value};

const NO_PARENT: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
struct Node {
    parent: u32,
    /// Position among the parent's children.
    child_idx: u32,
    /// Index just past the last descendant.
    subtree_end: u32,
    depth: u8,
    container: bool,
}

/// What the screen shows of a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub depth: usize,
    /// Open or closed, for an array or object with something in it.
    pub open: Option<bool>,
    /// The key, `[3]`, or empty for the root.
    pub label: String,
    pub summary: String,
    pub container: bool,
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
const INITIAL_EXPAND_DEPTH: u8 = 2;

impl Tree {
    pub fn new(root: Value, duplicate_keys: usize) -> Self {
        let mut t = Tree { root, nodes: Vec::new(), expanded: Vec::new(), visible: Vec::new(), duplicate_keys };
        let root = std::mem::replace(&mut t.root, Value::Null);
        t.build(&root, NO_PARENT, 0, 0);
        t.root = root;
        t.expanded = t.nodes.iter().map(|n| n.container && n.depth < INITIAL_EXPAND_DEPTH).collect();
        t.rebuild_visible();
        t
    }

    fn build(&mut self, v: &Value, parent: u32, child_idx: usize, depth: u8) {
        let id = self.nodes.len();
        self.nodes.push(Node { parent, child_idx: child_idx as u32, depth, subtree_end: id as u32 + 1, container: v.is_container() });
        match v {
            Value::Array(items) => items.iter().enumerate().for_each(|(i, c)| self.build(c, id as u32, i, depth + 1)),
            Value::Object(pairs) => pairs.iter().enumerate().for_each(|(i, (_, c))| self.build(c, id as u32, i, depth + 1)),
            _ => {}
        }
        self.nodes[id].subtree_end = self.nodes.len() as u32;
    }

    fn rebuild_visible(&mut self) {
        self.visible.clear();
        let mut i = 0;
        while i < self.nodes.len() {
            self.visible.push(i);
            i = if self.nodes[i].container && !self.expanded[i] { self.nodes[i].subtree_end as usize } else { i + 1 };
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
        (p != NO_PARENT).then_some(p as usize)
    }

    /// First child of an expanded container, if any.
    pub fn first_child(&self, id: usize) -> Option<usize> {
        (self.nodes[id].container && self.nodes[id].subtree_end as usize > id + 1).then_some(id + 1)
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
            if !self.expanded[p as usize] {
                self.expanded[p as usize] = true;
                changed = true;
            }
            p = self.nodes[p as usize].parent;
        }
        if changed {
            self.rebuild_visible();
        }
    }

    pub fn row(&self, id: usize) -> Row {
        let n = self.nodes[id];
        let label = match (n.parent != NO_PARENT).then(|| self.value_at(n.parent as usize)) {
            Some(Value::Object(o)) => short_key(&o[n.child_idx as usize].0),
            Some(_) => format!("[{}]", n.child_idx),
            None => String::new(),
        };
        let open = self.first_child(id).map(|_| self.expanded[id]);
        Row { depth: n.depth as usize, open, label, summary: self.value_at(id).summary(), container: n.container }
    }

    /// Nodes whose key or plain value contains `needle`, in any case. One that starts
    /// with `$` is a path, and finds what is there and below.
    pub fn find(&self, needle: &str) -> Vec<usize> {
        if needle.is_empty() {
            return Vec::new();
        }
        if needle.starts_with('$') {
            return (0..self.nodes.len()).filter(|&id| self.path(id).starts_with(needle)).collect();
        }
        let needle = needle.to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&needle);
        let (mut out, mut id) = (Vec::new(), 0);
        fn walk(v: &Value, key: bool, id: &mut usize, has: &dyn Fn(&str) -> bool, out: &mut Vec<usize>) {
            let here = match v {
                Value::Str(s) => has(s),
                Value::Array(_) | Value::Object(_) => false,
                v => has(&v.summary()),
            };
            if key || here {
                out.push(*id);
            }
            *id += 1;
            match v {
                Value::Array(a) => a.iter().for_each(|c| walk(c, false, id, has, out)),
                Value::Object(o) => o.iter().for_each(|(k, c)| walk(c, has(k), id, has, out)),
                _ => {}
            }
        }
        walk(&self.root, false, &mut id, &has, &mut out);
        out
    }

    /// `$.user.roles[1]`-style path of a node, built from the real keys.
    pub fn path(&self, id: usize) -> String {
        let mut chain = Vec::new();
        let mut cur = id;
        while self.nodes[cur].parent != NO_PARENT {
            chain.push(self.nodes[cur].child_idx as usize);
            cur = self.nodes[cur].parent as usize;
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
            chain.push(self.nodes[cur].child_idx as usize);
            cur = self.nodes[cur].parent as usize;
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

/// Escaped key, shortened for the tree row.
fn short_key(k: &str) -> String {
    let esc = escape(k);
    if esc.is_empty() {
        "\"\"".into()
    } else if esc.chars().count() > 24 {
        let t: String = esc.chars().take(23).collect();
        format!("{t}…")
    } else {
        esc
    }
}

#[cfg(test)]
mod tests;
