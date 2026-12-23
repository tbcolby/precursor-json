//! Rendering and persistence for JSON Viewer. Parsing, the tree and the screen
//! state machine are in `json-viewer-core` (host-tested); this file maps
//! device state to those, saves the last input, and draws.

use gam::GlyphStyle;
use json_viewer_core::{Mode, Model, LoadError, Saved, Viewport, MAX_INPUT_CHARS};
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
                let n = self.model.input_text().chars().count();
                let mut y = top;
                y += s.text(y, GlyphStyle::Small, &format!("JSON, {n} of {MAX_INPUT_CHARS} chars:"));
                let rows = rows_that_fit(content_bottom - y, mono_h);
                for line in self.model.input_view(cols, rows) {
                    s.text(y, GlyphStyle::Monospace, &line);
                    y += mono_h;
                }
                if n == 0 {
                    s.para(y + 8, content_bottom, GlyphStyle::Regular, "Type some JSON, or press Enter to pick a sample.");
                }
            }
            Mode::Samples | Mode::Tree => {
                let items = self.model.list_items();
                s.list(top, content_bottom - status_h, &items, self.model.list_state());
                s.text(content_bottom - status_h, GlyphStyle::Small, &self.model.status());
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
}
