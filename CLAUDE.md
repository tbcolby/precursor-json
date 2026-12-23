# JSON Viewer: build notes

## Architecture
- `core/` (`json-viewer-core`, no Xous deps, host-tested):
  - `parser`: strict RFC 8259 parser over chars. Depth limit `MAX_DEPTH` = 64,
    exact number grammar (text kept, no floats), `\uXXXX` with surrogate pairing,
    raw control chars and unknown escapes rejected, duplicate keys counted.
  - `tree`: preorder arena with `subtree_end`; expand/collapse is a skip, nodes
    hold no text and never clone subtrees; only the rows on screen are made; the `Value` is looked up by child-index path.
  - `pretty`: pretty printer returning lines.
  - `model`: screen state machine (Input, Samples, Tree, Find, Detail, Error) driven by
    `precursor_appkit_core::keys::Key`; exposes what to draw.
- `src/main.rs` routes GAM messages (template pattern, no pump: nothing ticks).
  `src/app.rs` saves the last input (only if dirty), reloads on basis change, draws
  with `appkit::screen::Screen`.
- PDDB dict `json-viewer`, key `input`: `{"version":1,"input":"..."}`.

## Rules worth remembering
- Never raise `MAX_DEPTH` without re-running `cargo test --release`
  (`parse_drop_and_clone_fit_the_xous_default_stack` uses a 128 KiB stack, the
  Xous thread default). Debug builds use 4x.
- Any parser change needs a case in `core/src/parser/tests.rs` (JSONTestSuite-style
  accept/reject tables).

## Test / gate
```bash
cd core && cargo test && cargo test --release
cd ../xous-dev-toolkit && bin/integrate --xous-root <xous-core> --grade -v ../precursor-json
```
