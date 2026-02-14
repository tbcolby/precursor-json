# JSON Explorer — Agent Evolution Report

## Agents Used
1. **ideation.md** — Feature scope, sample selection
2. **architecture.md** — Parser design, tree flattening, state machine
3. **encoding.md** — JSON string escape handling, number representation

## New Patterns
- **Recursive descent JSON parser**: Complete JSON parser in ~250 LOC without external crates. Handles all types, escape sequences, nested structures, error positions.
- **Number-as-string**: Stores numeric JSON values as String to avoid float parsing. Practical for display-only use on RISC-V.
- **Tree flattening for scrollable display**: Recursive tree → flat Vec<TreeNode> with depth field for indentation. Enables simple cursor/scroll navigation.
- **Sample documents**: Built-in test data for apps that process user input — lets users explore features without composing input on a tiny keyboard.

## Metrics
| Metric | Value |
|--------|-------|
| Source files | 4 |
| Estimated LOC | ~900 |
| States | 5 |
| JSON types | 6 |
| Sample docs | 5 |
| Toolkit agents used | 3 of 12 |
