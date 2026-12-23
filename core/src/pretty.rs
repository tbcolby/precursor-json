//! Pretty printer: two-space indentation, one value per line, as a list of
//! lines so the UI can page through it. Recursion depth is bounded by the
//! parser's [`MAX_DEPTH`](crate::parser::MAX_DEPTH).

use crate::parser::{escape, Value};

/// Steps to the right at most. Without it a long list 60 levels down is mostly
/// spaces, too many of them for the memory an app has.
const MAX_INDENT: usize = 10;

/// Pretty-print `v` as lines (no trailing newline characters).
pub fn lines(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    emit(v, 0, String::new(), false, &mut out);
    out
}

fn emit(v: &Value, indent: usize, prefix: String, comma: bool, out: &mut Vec<String>) {
    let pad = " ".repeat(indent.min(MAX_INDENT) * 2);
    let tail = if comma { "," } else { "" };
    match v {
        Value::Array(a) if a.is_empty() => out.push(format!("{pad}{prefix}[]{tail}")),
        Value::Object(o) if o.is_empty() => out.push(format!("{pad}{prefix}{{}}{tail}")),
        Value::Array(a) => {
            out.push(format!("{pad}{prefix}["));
            for (i, item) in a.iter().enumerate() {
                emit(item, indent + 1, String::new(), i + 1 < a.len(), out);
            }
            out.push(format!("{pad}]{tail}"));
        }
        Value::Object(o) => {
            out.push(format!("{pad}{prefix}{{"));
            for (i, (k, item)) in o.iter().enumerate() {
                emit(item, indent + 1, format!("\"{}\": ", escape(k)), i + 1 < o.len(), out);
            }
            out.push(format!("{pad}}}{tail}"));
        }
        Value::Str(s) => out.push(format!("{pad}{prefix}\"{}\"{tail}", escape(s))),
        Value::Number(n) => out.push(format!("{pad}{prefix}{n}{tail}")),
        Value::Bool(b) => out.push(format!("{pad}{prefix}{b}{tail}")),
        Value::Null => out.push(format!("{pad}{prefix}null{tail}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn pp(s: &str) -> String { lines(&parse(s).unwrap().value).join("\n") }

    #[test]
    fn scalars_and_empties() {
        assert_eq!(pp("null"), "null");
        assert_eq!(pp("[]"), "[]");
        assert_eq!(pp("{}"), "{}");
        assert_eq!(pp("\"a\\nb\""), "\"a\\nb\"");
    }

    #[test]
    fn nested_layout() {
        assert_eq!(
            pp(r#"{"a":[1,2],"b":{"c":null},"d":[]}"#),
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {\n    \"c\": null\n  },\n  \"d\": []\n}"
        );
    }

    #[test]
    fn output_reparses_to_same_value() {
        let src = r#"{"k":[true,false,{"x":"é𝄞","n":-1.5e+3}],"":{}}"#;
        let v = parse(src).unwrap().value;
        let again = parse(&lines(&v).join("\n")).unwrap().value;
        assert_eq!(v, again);
    }
}
