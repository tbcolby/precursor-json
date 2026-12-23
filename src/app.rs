//! Rendering and persistence for JSON Viewer. Parsing, the tree and the screen
//! state machine are in `json-viewer-core` (host-tested); this file maps
//! device state to those, saves the last input, and draws.

use gam::menu::{PixelColor, Point};
use gam::GlyphStyle;
use json_viewer_core::{Mode, Model, LoadError, Saved, Verdict, Viewport, MAX_INPUT_CHARS};
use precursor_appkit::keys::Key;
use precursor_appkit::layout::rows_that_fit;
use precursor_appkit::screen::{Screen, MARGIN};
use precursor_appkit::store::Store;

pub const DICT: &str = "json-viewer";
const INPUT_KEY: &str = "input";

/// Advance of one Monospace character in pixels.
const MONO_W: isize = 8;

#[derive(PartialEq, Eq)]
pub enum Action {
    Stay,
    Leave,
}

pub struct App {
    screen: Screen,
    store: Store,
    model: Model,
    /// Set when saved data couldn't be used; blocks saves so it isn't overwritten.
    read_only: bool,
    notice: String,
}

impl App {
    pub fn new(screen: Screen, store: Store) -> Self {
        let mut app = Self { screen, store, model: Model::new(), read_only: false, notice: String::new() };
        app.reload();
        app
    }

    pub fn screen(&self) -> &Screen { &self.screen }

    /// (Re)load the saved input. Called at start and whenever the set of open
    /// PDDB bases changes, so nothing from a just-locked basis stays on screen
    /// (the parsed tree is dropped too).
    pub fn reload(&mut self) {
        self.model = Model::new();
        self.read_only = false;
        self.notice.clear();
        match self.store.load::<Saved>(INPUT_KEY) {
            Ok(Some(saved)) => {
                if let Err(LoadError::NewerVersion(v)) = self.model.restore(saved) {
                    log::warn!("saved input version {} is newer than this app", v);
                    self.read_only = true;
                    self.notice = "Saved data is from a newer version".into();
                }
            }
            Ok(None) => {}
            Err(e) => {
                log::error!("couldn't load saved input: {:?}", e);
                self.read_only = true;
                self.notice = "Couldn't read saved data".into();
            }
        }
        self.draw();
    }

    fn save(&mut self) {
        if !self.model.dirty() || self.read_only {
            return;
        }
        match self.store.save(INPUT_KEY, &self.model.saved()) {
            Ok(()) => {
                self.model.mark_saved();
                self.notice.clear();
            }
            Err(e) => {
                log::error!("save failed: {:?}", e);
                self.notice = "Save failed".into();
            }
        }
    }

    pub fn on_key(&mut self, key: Key) -> Action {
        if self.model.on_key(key) == json_viewer_core::Out::Leave {
            self.save();
            return Action::Leave;
        }
        Action::Stay
    }

    pub fn on_foreground(&mut self) {
        self.screen.refresh_size();
        self.draw();
    }

    /// Save only if the input changed.
    pub fn on_background(&mut self) { self.save(); }

    pub fn draw(&mut self) {
        let s = &self.screen;
        s.clear();
        let top = s.header(&self.model.title());
        let bottom = s.footer(self.model.hint());

        let small_h = s.line_height(GlyphStyle::Small);
        let mono_h = s.line_height(GlyphStyle::Monospace);
        let row_h = s.line_height(GlyphStyle::Regular) + 4;
        let notice_h = if self.notice.is_empty() { 0 } else { small_h };
        let content_bottom = bottom - notice_h;
        let status_h = small_h;
        let avail = content_bottom - top;
        // One pixel less than the box: the typesetter wraps a line that fills it exactly.
        let cols = ((s.size().x - 2 * MARGIN - 1) / MONO_W).max(9) as usize;
        self.model.set_viewport(Viewport {
            list_rows: rows_that_fit(avail - status_h, row_h),
            text_rows: rows_that_fit(avail - small_h, mono_h),
            text_cols: cols,
        });

        match self.model.mode() {
            Mode::Input => {
                let rows = rows_that_fit(content_bottom - top - 4 * small_h - 16, mono_h);
                let view = self.model.input_view(cols - 2, rows);
                let boxed = top + 8 + mono_h * view.len().max(4) as isize;
                for (i, line) in view.iter().enumerate() {
                    let y = top + 5 + mono_h * i as isize;
                    s.text_in(Point::new(MARGIN + 6, y), Point::new(s.size().x - MARGIN - 2, y + mono_h), GlyphStyle::Monospace, line);
                }
                s.frame(Point::new(MARGIN, top + 2), Point::new(s.size().x - MARGIN, boxed), 1);
                let y = boxed + 8;
                let (sign, say) = match self.model.verdict() {
                    Verdict::Empty => (Sign::None, "Type some JSON, or press Enter for a sample to look at.".to_string()),
                    Verdict::Good(what) => (Sign::Tick, format!("Good JSON: {what}")),
                    Verdict::Unfinished(end) => (Sign::Dots, format!("Good so far. → adds {end}")),
                    Verdict::Going(what) => (Sign::Dots, format!("Good so far: {what}")),
                    Verdict::Wrong(what) => (Sign::Cross, what),
                };
                let left = if sign == Sign::None { MARGIN } else { MARGIN + 22 };
                self.draw_sign(sign, y + 1);
                s.text_in(Point::new(left, y), Point::new(s.size().x - MARGIN, content_bottom - small_h), GlyphStyle::Regular, &say);
                let n = self.model.input_text().chars().count();
                if n > MAX_INPUT_CHARS * 3 / 4 {
                    s.text(content_bottom - small_h, GlyphStyle::Small, &format!("{n} of {MAX_INPUT_CHARS} characters"));
                }
            }
            Mode::Samples => {
                s.list(top, content_bottom - status_h, &self.model.list_items(), self.model.list_state());
                s.text(content_bottom - status_h, GlyphStyle::Small, &self.model.status());
            }
            Mode::Tree => {
                self.draw_tree(top + 1, row_h);
                s.text(content_bottom - status_h, GlyphStyle::Small, &self.model.status());
            }
            Mode::Find => {
                let y = top + 4 + s.text(top + 4, GlyphStyle::Small, "A key or value, or a path such as $.user");
                let y = y + s.text(y, GlyphStyle::Monospace, &self.model.find_line());
                s.line(Point::new(MARGIN, y + 1), Point::new(s.size().x - MARGIN, y + 1));
                let room = rows_that_fit(content_bottom - y - 8 - small_h, small_h + 2);
                let (n, paths) = self.model.found_paths(room);
                let count = match n {
                    _ if self.model.find_line().len() <= 1 => String::new(),
                    0 => "Nothing matches".into(),
                    1 => "1 match".into(),
                    n => format!("{n} matches"),
                };
                let mut y = y + 6 + s.text(y + 6, GlyphStyle::Small, &count) + 2;
                for p in paths {
                    s.text(y, GlyphStyle::Small, &p.chars().take(60).collect::<String>());
                    y += small_h + 2;
                }
            }
            Mode::Detail => {
                let mut y = top;
                for line in self.model.detail_page() {
                    s.text(y, GlyphStyle::Monospace, line);
                    y += mono_h;
                }
                let label = self.model.detail_label();
                if !label.is_empty() {
                    s.text(content_bottom - small_h, GlyphStyle::Small, &label);
                }
            }
            Mode::Error => {
                let mut y = s.para(top, content_bottom, GlyphStyle::Regular, &self.model.error_text()) + 8;
                for line in self.model.error_excerpt(cols) {
                    s.text(y, GlyphStyle::Monospace, &line);
                    y += mono_h - 4;
                }
            }
        }
        if !self.notice.is_empty() {
            s.text(content_bottom, GlyphStyle::Small, &self.notice);
        }
        s.flush();
    }

    /// The tree with a line down from every open branch, keys in bold.
    fn draw_tree(&self, top: isize, row_h: isize) {
        let s = &self.screen;
        let right = s.size().x - MARGIN;
        let state = self.model.list_state();
        let rows = self.model.tree_rows();
        let x = |depth: usize| MARGIN + 4 + STEP * depth.min(MAX_STEPS) as isize;
        for (i, (row, hit)) in rows.iter().enumerate() {
            let y = top + i as isize * row_h;
            let mid = y + row_h / 2;
            for d in 0..row.depth.min(MAX_STEPS) {
                // Down to the next row, if that is still inside.
                let on = rows.get(i + 1).is_some_and(|(next, _)| next.depth > d);
                if d + 1 == row.depth || on {
                    let end = if on { y + row_h - 1 } else { mid };
                    s.fill_rects((y..=end).step_by(3).map(|y| (Point::new(x(d) + 4, y), Point::new(x(d) + 4, y))), PixelColor::Dark);
                }
            }
            let at = x(row.depth);
            match row.open {
                // Triangles: down for open, right for closed.
                Some(true) => s.fill_rects((0..5).map(|k| (Point::new(at + k, mid - 2 + k), Point::new(at + 8 - k, mid - 2 + k))), PixelColor::Dark),
                Some(false) => s.fill_rects((0..5).map(|k| (Point::new(at + 2 + k, mid - 4 + k), Point::new(at + 2 + k, mid + 4 - k))), PixelColor::Dark),
                None => s.fill(Point::new(at + 3, mid - 1), Point::new(at + 5, mid + 1), PixelColor::Dark),
            }
            let mut from = at + 14;
            if !row.label.is_empty() {
                s.text_in(Point::new(from, y + 2), Point::new(right - 8, y + row_h - 2), GlyphStyle::Bold, &row.label);
                from += bold_width(&row.label) + 8;
            }
            if from < right - 30 {
                s.text_in(Point::new(from, y + 2), Point::new(right - 8, y + row_h - 2), GlyphStyle::Regular, &row.summary);
            }
            if *hit {
                s.fill(Point::new(right - 5, mid - 3), Point::new(right + 1, mid + 3), PixelColor::Dark);
            }
            if state.top + i == state.selected {
                s.frame(Point::new(2, y), Point::new(s.size().x - 3, y + row_h - 1), 1);
            }
        }
        let small = s.line_height(GlyphStyle::Small);
        let more = |y: isize, sign: &str| {
            s.text_in(Point::new(s.size().x - 22, y), Point::new(s.size().x - 6, y + small), GlyphStyle::Small, sign);
        };
        if state.top > 0 {
            more(top + 3, "↑");
        }
        if state.top + rows.len() < self.model.tree_len() {
            more(top + (rows.len() as isize - 1) * row_h + 3, "↓");
        }
    }

    /// A tick, a cross, or three dots for something not finished.
    fn draw_sign(&self, sign: Sign, y: isize) {
        let s = &self.screen;
        let x = MARGIN + 2;
        let dot = |i: isize, j: isize| (Point::new(x + i, y + j), Point::new(x + i + 1, y + j + 2));
        match sign {
            Sign::None => {}
            Sign::Tick => s.fill_rects((0..12).map(|i| dot(i, if i < 4 { 6 + i } else { 13 - i })), PixelColor::Dark),
            Sign::Cross => s.fill_rects((0..11).flat_map(|i| [dot(i, i + 1), dot(i, 11 - i)]), PixelColor::Dark),
            Sign::Dots => s.fill_rects((0..3).map(|i| (Point::new(x + 5 * i, y + 8), Point::new(x + 5 * i + 2, y + 10))), PixelColor::Dark),
        }
    }
}

/// Pixels to the right per level, and the levels shown before they stop moving.
const STEP: isize = 14;
const MAX_STEPS: usize = 9;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Sign {
    None,
    Tick,
    Cross,
    Dots,
}

/// Widths of ` ` to `~` in the device's Bold font, one hex digit each.
const BOLD: &[u8; 95] = b"523859813355252564667666662256569666655664675a766665666a666353583665665662562a666655466a6663136";

/// Width of `text` in the Bold font, erring wide for what isn't ASCII.
fn bold_width(text: &str) -> isize {
    let one = |c: char| (c as usize).checked_sub(32).and_then(|i| BOLD.get(i)).map_or(if (c as u32) < 0x250 { 10 } else { 17 }, |d| (*d as char).to_digit(16).unwrap_or(10) as isize + 1);
    text.chars().map(one).sum()
}
