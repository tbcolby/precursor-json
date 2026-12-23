//! Pure logic for JSON Viewer. Everything that can be tested without a device
//! lives here; the app crate only draws, persists and routes messages.
//!
//! * [`parser`]: strict RFC 8259 parser with a nesting limit, so hostile or
//!   mistyped input can neither be accepted wrongly nor overflow the stack.
//! * [`tree`]: arena tree with expand/collapse (no subtree clones).
//! * [`pretty`]: pretty printer producing lines for paging.
//! * [`model`]: the screen state machine, driven by `Key`s.

pub mod model;
pub mod parser;
pub mod pretty;
pub mod tree;

pub use model::{Mode, Model, Out, Saved, Viewport, LoadError, Verdict, MAX_INPUT_CHARS, SAMPLES, STATE_VERSION};
pub use parser::{parse, Parsed, ParseError, Value, MAX_DEPTH};
pub use tree::{Row, Tree};
