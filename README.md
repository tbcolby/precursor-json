# JSON Explorer

A JSON parser and tree viewer for the [Precursor](https://precursor.dev) handheld, with text input, parsed tree navigation, and sample documents on the 336×536 monochrome 1-bit display.

## Features

- **Custom JSON parser** — Hand-rolled recursive descent parser, no external crates
- **Tree view** — Navigate parsed JSON as an indented tree with depth indicators
- **Numbers as strings** — Avoids floating-point on RISC-V
- **5 built-in samples** — Simple Object, Nested, Array, Config, Empty
- **Error reporting** — Parse errors with position information

## Controls

| Key | Action |
|-----|--------|
| Type | Enter JSON characters |
| Backspace | Delete last character |
| Enter | Parse / load sample / view detail |
| Up/Down | Navigate tree / browse samples |
| Left/Menu | Back / quit |

## Architecture

- `parser.rs` — Recursive descent JSON parser, JsonValue enum (Null/Bool/Number/String/Array/Object), escape handling, error reporting
- `app.rs` — 5-state machine (Input → Tree → Detail → Error → Samples), tree flattening with depth tracking
- `ui.rs` — Input area, indented tree view, value detail, error display, samples browser
- `main.rs` — Standard Xous event loop

---

## Development

This app was developed using the methodology described in [xous-dev-toolkit](https://github.com/tbcolby/xous-dev-toolkit) — an LLM-assisted approach to Precursor app development on macOS ARM64.

---

## Author

Made by Tyler Colby — [Colby's Data Movers, LLC](https://colbysdatamovers.com)

Contact: [tyler@colbysdatamovers.com](mailto:tyler@colbysdatamovers.com) | [GitHub Issues](https://github.com/tbcolby/precursor-json/issues)

---

## License

Licensed under the Apache License, Version 2.0.

See [LICENSE](LICENSE) for the full text.
