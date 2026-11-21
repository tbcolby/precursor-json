# JSON Viewer: agent notes

Rebuilt 2026-11-20 on `precursor-appkit` (strategy R). Read `CLAUDE.md` for layout.
Invariants with tests in `core/`:

- The parser accepts exactly RFC 8259 JSON: invalid numbers (`01`, `1.`, `1e`, `+1`),
  bad escapes, lone surrogates, raw control characters, trailing commas and trailing
  content are errors.
- Nesting beyond 64 levels is an error, never a stack overflow (also checked on a
  128 KiB thread).
- The tree reaches every node at any depth; Detail shows the full value, not a
  truncated summary.
- Every screen exits on Backspace or F4.
