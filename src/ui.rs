//! UI rendering for JSON Explorer.

extern crate alloc;
use alloc::format;
use alloc::string::String;

use gam::{Gam, Point, Line, TextView, TextBounds, GlyphStyle};

use crate::app::{JsonApp, AppState, SAMPLES};

const SCREEN_W: i16 = 336;
const HEADER_H: i16 = 30;
const FOOTER_Y: i16 = 490;

fn draw_header(gam: &Gam, title: &str) {
    gam.draw_rectangle(Point::new(0, 0), Point::new(SCREEN_W, HEADER_H)).ok();
    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(8, 2), Point::new(SCREEN_W - 8, HEADER_H)),
    );
    tv.style = GlyphStyle::Bold;
    tv.invert = true;
    tv.text = String::from(title);
    gam.post_textview(&mut tv).ok();
}

fn draw_footer(gam: &Gam, text: &str) {
    gam.draw_line(Line::new(Point::new(0, FOOTER_Y), Point::new(SCREEN_W, FOOTER_Y))).ok();
    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(8, FOOTER_Y + 4), Point::new(SCREEN_W - 8, FOOTER_Y + 40)),
    );
    tv.style = GlyphStyle::Small;
    tv.text = String::from(text);
    gam.post_textview(&mut tv).ok();
}

pub fn draw(gam: &Gam, app: &JsonApp) {
    gam.clear().ok();

    match app.state {
        AppState::Input => draw_input(gam, app),
        AppState::Tree => draw_tree(gam, app),
        AppState::Detail => draw_detail(gam, app),
        AppState::Error => draw_error(gam, app),
        AppState::Samples => draw_samples(gam, app),
    }

    gam.redraw().ok();
}

fn draw_input(gam: &Gam, app: &JsonApp) {
    draw_header(gam, "JSON Explorer");

    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(8, 40), Point::new(SCREEN_W - 8, 60)),
    );
    tv.style = GlyphStyle::Small;
    tv.text = String::from("Enter JSON (or press Enter for samples):");
    gam.post_textview(&mut tv).ok();

    // Input area
    gam.draw_line(Line::new(Point::new(4, 65), Point::new(SCREEN_W - 4, 65))).ok();
    gam.draw_line(Line::new(Point::new(4, 250), Point::new(SCREEN_W - 4, 250))).ok();

    let display = if app.input.is_empty() {
        String::from("_")
    } else {
        let mut s = app.input.clone();
        s.push('_');
        s
    };

    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(8, 68), Point::new(SCREEN_W - 8, 248)),
    );
    tv.style = GlyphStyle::Small;
    tv.text = display;
    gam.post_textview(&mut tv).ok();

    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(8, 260), Point::new(SCREEN_W - 8, 340)),
    );
    tv.style = GlyphStyle::Small;
    tv.text = String::from("Type JSON text.\nEnter: parse\nUp: view samples\nBackspace: delete");
    gam.post_textview(&mut tv).ok();

    draw_footer(gam, "Menu: quit");
}

fn draw_tree(gam: &Gam, app: &JsonApp) {
    draw_header(gam, &format!("JSON Tree — {} nodes", app.tree.len()));

    let start_y: i16 = 38;
    let line_h: i16 = 28;
    let visible = 15;

    for i in 0..visible {
        let idx = app.scroll + i;
        if idx >= app.tree.len() { break; }

        let node = &app.tree[idx];
        let y = start_y + (i as i16) * line_h;
        let selected = idx == app.cursor;

        if selected {
            gam.draw_rectangle(
                Point::new(4, y - 1),
                Point::new(SCREEN_W - 4, y + line_h - 4),
            ).ok();
        }

        let indent = (node.depth as i16) * 12;
        let prefix = if let Some(ref k) = node.key {
            format!("\"{}\":", k)
        } else if let Some(i) = node.index {
            format!("[{}]", i)
        } else {
            String::new()
        };

        let arrow = if node.has_children { "> " } else { "  " };
        let label = format!("{}{}{} {}", arrow, prefix, if prefix.is_empty() { "" } else { " " }, node.value.summary());

        let mut tv = TextView::new(
            TextBounds::BoundingBox(
                Point::new(8 + indent, y),
                Point::new(SCREEN_W - 8, y + line_h),
            ),
        );
        tv.style = GlyphStyle::Small;
        if selected { tv.invert = true; }
        tv.text = label;
        gam.post_textview(&mut tv).ok();
    }

    draw_footer(gam, "Up/Down: navigate  Enter: detail  Left: back");
}

fn draw_detail(gam: &Gam, app: &JsonApp) {
    draw_header(gam, "Value Detail");

    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(12, 50), Point::new(SCREEN_W - 12, FOOTER_Y - 10)),
    );
    tv.style = GlyphStyle::Regular;
    tv.text = app.detail_text.clone();
    gam.post_textview(&mut tv).ok();

    draw_footer(gam, "Any key: back to tree");
}

fn draw_error(gam: &Gam, app: &JsonApp) {
    draw_header(gam, "Parse Error");

    let mut tv = TextView::new(
        TextBounds::BoundingBox(Point::new(12, 60), Point::new(SCREEN_W - 12, 200)),
    );
    tv.style = GlyphStyle::Regular;
    tv.text = app.error_text.clone();
    gam.post_textview(&mut tv).ok();

    draw_footer(gam, "Any key: back to input");
}

fn draw_samples(gam: &Gam, app: &JsonApp) {
    draw_header(gam, "JSON Samples");

    let start_y: i16 = 45;
    let line_h: i16 = 50;

    for (i, (name, json)) in SAMPLES.iter().enumerate() {
        let y = start_y + (i as i16) * line_h;
        let selected = i == app.sample_cursor;

        if selected {
            gam.draw_rectangle(
                Point::new(4, y - 2),
                Point::new(SCREEN_W - 4, y + line_h - 6),
            ).ok();
        }

        let mut tv = TextView::new(
            TextBounds::BoundingBox(
                Point::new(12, y),
                Point::new(SCREEN_W - 12, y + 20),
            ),
        );
        tv.style = GlyphStyle::Regular;
        if selected { tv.invert = true; }
        tv.text = String::from(*name);
        gam.post_textview(&mut tv).ok();

        // Preview (truncated)
        let preview: String = json.chars().take(40).collect();
        let mut tv = TextView::new(
            TextBounds::BoundingBox(
                Point::new(16, y + 20),
                Point::new(SCREEN_W - 12, y + line_h),
            ),
        );
        tv.style = GlyphStyle::Small;
        if selected { tv.invert = true; }
        tv.text = preview;
        gam.post_textview(&mut tv).ok();
    }

    draw_footer(gam, "Up/Down: browse  Enter: load  Left: back");
}
