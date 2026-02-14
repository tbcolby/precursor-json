# JSON Explorer — Build Notes

## What This Is
JSON parser and tree viewer for Precursor. Type or paste JSON, browse as indented tree.

## Key Decisions
- **Custom recursive descent parser**: No serde/serde_json (too heavy for no_std). Hand-rolled parser handles all JSON types.
- **Numbers as strings**: JsonValue::Number stores the original string to avoid float parsing on RISC-V.
- **Tree flattening**: Parsed tree flattened to Vec<TreeNode> for scrollable display. Each node tracks depth, key/index, expand state.
- **Auto-expand 2 levels**: First 2 depth levels auto-expanded for immediate visibility.
- **Sample documents**: 5 built-in JSON samples for quick testing without typing.

## Architecture
- 5 states: Input, Tree, Detail, Error, Samples
- parser.rs is self-contained, testable without Xous
- Up to 2000 chars input (generous for a handheld)
