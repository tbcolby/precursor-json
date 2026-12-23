# precursor-json: JSON Viewer

A JSON viewer for the [Precursor](https://precursor.dev): type or load a document, check it against the JSON standard, browse it as a collapsible tree, and read any value in full or as a paged, pretty-printed view. Everything runs on the device; there is no network access.

## Features

- **Strict parser (RFC 8259).** Numbers must match the grammar (`01`, `1.`, `+1`, `1e` are errors), strings decode `\" \\ \/ \b \f \n \r \t` and `\uXXXX` including surrogate pairs, raw control characters and unknown escapes are errors, and so are lone surrogates, trailing commas and trailing content. Any value is accepted at the top level.
- **Judged as you type.** Under the text: a tick and what kind of JSON it is, a cross with the first problem, or what is still missing. When only closing quotes and brackets are missing, → puts them in.
- **Bounded.** Nesting deeper than 64 levels is reported as an error instead of overflowing the stack. The input field holds at most 4000 characters.
- **Numbers stay text.** They are shown exactly as written; no floating point, nothing is rounded. If a program that reads numbers as 64-bit floats (JavaScript, for one) would change it, the full view says to what.
- **Collapsible tree.** Any depth is reachable. The first two levels start open; the selected row's path (`$.user.roles[1]`) is shown below the list. Documents with repeated keys in one object are accepted, and the count is shown.
- **Find** (F3). Any key or plain value containing the text, in any case, also in closed branches; N and B walk through the matches. Text starting with `$` is taken as a path, such as `$.user.roles[1]`.
- **Full value and pretty view.** Enter on a row shows a string, number or literal in full (long strings wrap), or a container pretty-printed with two-space indentation (at most ten steps to the right), paged with Up/Down.
- **Error position.** A parse error shows line, column and character index, shows the text around it with a `^` under the spot, and puts the text cursor there so you can fix it.
- **Samples.** Nine built-in documents (nesting, Unicode escapes, duplicate keys, numbers that do not fit).
- The last input is kept between runs.

## Keys

| Screen | Key | Action |
|---|---|---|
| Input | type | Insert at the cursor |
| | ← → | Move the cursor; → at the end closes what is open |
| | ↑ ↓ | Jump to start / end |
| | Backspace | Delete a character; on empty input, leave the app |
| | Enter | Parse (on empty input: open samples) |
| | F1 / F2 | Samples / clear |
| | F4 | Leave the app |
| Samples | ↑ ↓, Enter | Choose, load and parse |
| | Backspace / F4 | Back |
| Tree | ↑ ↓ | Move |
| | → | Expand; if open, step into the first child; on a scalar, open it |
| | ← | Collapse; if closed, go to the parent |
| | Enter | Open the value / pretty view |
| | F1 / F2 | Expand all / collapse all |
| | F3 or / | Find |
| | N / B | Next / previous match |
| | Space | A page down |
| | Backspace / F4 | Back to the input |
| Find | type | What to look for |
| | Enter | Go to the first match |
| | F4, or Backspace on empty text | Back, nothing marked |
| Detail | ↑ ← / ↓ → | Previous / next page |
| | Enter, Backspace, F4 | Back to the tree |
| Error | Enter, Backspace, F4 | Back to the input, cursor at the error |

The menu key `∴` opens the system menu; the app never sees it.

## Storage

PDDB dictionary `json-viewer`, key `input`: `{"version":1,"input":"<text>"}`. It is written only when the input changed, when the app goes to the background or you leave it. When a PDDB basis is locked or unlocked the saved input is reloaded and the parsed tree is dropped. Data that can't be read, or comes from a newer version, is left untouched and not overwritten.

## Limitations

- Typing is the only way in (4000 characters max). There is no paste, no file or PDDB import and no export.
- No JSONPath queries beyond a plain path in Find, no editing of the tree, no schema validation.
- Strings containing a lone `\uD800`-style surrogate are rejected, because they can't be represented as text.
- Control characters inside a string are shown by name in the full view (`<tab>`, `<CR>`, `<U+0000>`); a line feed starts a new line.
- Not tested on a real device. It was run on Xous in an emulator.

## Build and test

```bash
cd core && cargo test && cargo test --release           # host tests (release checks the 128 KiB stack figure)
cd ../xous-dev-toolkit
bin/integrate --xous-root <xous-core> --grade -v ../precursor-json
```

The app lives at `xous-core/apps/json-viewer/`; add the `manifest-fragment.json` entry to `apps/manifest.json` (`bin/integrate` does this). The manifest key, package name and `gam::APP_NAME_JSON_VIEWER` must match.

## Development

Developed with [xous-dev-toolkit](https://github.com/tbcolby/xous-dev-toolkit).

## Author

Made by Tyler Colby, [Colby's Data Movers, LLC](https://colbysdatamovers.com). Contact: [tyler@colbysdatamovers.com](mailto:tyler@colbysdatamovers.com) | [GitHub Issues](https://github.com/tbcolby/precursor-json/issues)

## License

Apache License, Version 2.0. See [LICENSE](LICENSE).
