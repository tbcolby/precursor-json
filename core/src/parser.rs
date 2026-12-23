//! Strict JSON parser (RFC 8259).
//!
//! * Numbers follow the grammar exactly and are kept as their source text, so
//!   no floating point is involved and nothing is rounded.
//! * Strings decode `\" \\ \/ \b \f \n \r \t \uXXXX`, pair UTF-16 surrogates,
//!   and reject raw control characters, unknown escapes and lone surrogates.
//! * Nesting deeper than [`MAX_DEPTH`] is an error, not a stack overflow. The
//!   limit also bounds `Drop`/`Clone` recursion on the result.
//! * Positions are in characters, reported with line and column.
//! * Duplicate object keys are accepted (RFC 8259 allows it) but counted.

use std::fmt;

/// Deepest allowed nesting of arrays/objects.
pub const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// Source text of the number, validated against the JSON grammar.
    Number(String),
    Str(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::Str(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    pub fn child_count(&self) -> usize {
        match self {
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        }
    }

    pub fn is_container(&self) -> bool { matches!(self, Value::Array(_) | Value::Object(_)) }

    /// One-line description for the tree. Strings are escaped (so control
    /// characters can't wreck the layout) and cut at 40 characters.
    pub fn summary(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.clone(),
            Value::Str(s) => {
                let esc = escape(s);
                if esc.chars().count() > 40 {
                    let t: String = esc.chars().take(37).collect();
                    format!("\"{t}...\"")
                } else {
                    format!("\"{esc}\"")
                }
            }
            Value::Array(a) => format!("[{} item{}]", a.len(), if a.len() == 1 { "" } else { "s" }),
            Value::Object(o) => format!("{{{} key{}}}", o.len(), if o.len() == 1 { "" } else { "s" }),
        }
    }
}

/// JSON-escape `s` (without the surrounding quotes). Non-ASCII text is kept.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Character offset where the problem was detected.
    pub pos: usize,
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {} col {}: {}", self.line, self.col, self.msg)
    }
}

/// A successful parse.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub value: Value,
    /// Number of object members whose key repeated an earlier key in the same object.
    pub duplicate_keys: usize,
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    duplicate_keys: usize,
}

type R<T> = Result<T, ParseError>;

impl Parser {
    fn err<T>(&self, pos: usize, msg: impl Into<String>) -> R<T> {
        let (mut line, mut col) = (1, 1);
        for c in self.chars.iter().take(pos) {
            if *c == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        Err(ParseError { pos, line, col, msg: msg.into() })
    }

    fn peek(&self) -> Option<char> { self.chars.get(self.pos).copied() }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn describe(c: Option<char>) -> String {
        match c {
            None => "end of input".into(),
            Some(c) if c.is_control() => format!("U+{:04X}", c as u32),
            Some(c) => format!("'{c}'"),
        }
    }

    fn expect(&mut self, want: char) -> R<()> {
        match self.peek() {
            Some(c) if c == want => {
                self.pos += 1;
                Ok(())
            }
            other => self.err(self.pos, format!("expected '{want}', found {}", Self::describe(other))),
        }
    }

    fn value(&mut self, depth: usize) -> R<Value> {
        self.skip_ws();
        match self.peek() {
            Some('"') => self.string().map(Value::Str),
            Some('{') => self.object(depth),
            Some('[') => self.array(depth),
            Some('t') => self.literal("true", Value::Bool(true)),
            Some('f') => self.literal("false", Value::Bool(false)),
            Some('n') => self.literal("null", Value::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            other => self.err(self.pos, format!("unexpected {}", Self::describe(other))),
        }
    }

    fn literal(&mut self, word: &str, v: Value) -> R<Value> {
        for (i, w) in word.chars().enumerate() {
            if self.chars.get(self.pos + i) != Some(&w) {
                return self.err(self.pos, format!("invalid literal, expected '{word}'"));
            }
        }
        self.pos += word.chars().count();
        Ok(v)
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some('0'..='9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// `-? (0 | [1-9][0-9]*) (\.[0-9]+)? ([eE][+-]?[0-9]+)?`
    fn number(&mut self) -> R<Value> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        match self.peek() {
            Some('0') => self.pos += 1,
            Some('1'..='9') => {
                self.digits();
            }
            other => return self.err(self.pos, format!("expected a digit, found {}", Self::describe(other))),
        }
        if self.peek() == Some('.') {
            self.pos += 1;
            if self.digits() == 0 {
                return self.err(self.pos, "expected a digit after '.'");
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return self.err(self.pos, "expected a digit in the exponent");
            }
        }
        Ok(Value::Number(self.chars[start..self.pos].iter().collect()))
    }

    fn hex4(&mut self) -> R<u32> {
        let mut v = 0u32;
        for _ in 0..4 {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    v = v * 16 + d;
                    self.pos += 1;
                }
                None => return self.err(self.pos, "expected 4 hex digits after \\u"),
            }
        }
        Ok(v)
    }

    fn string(&mut self) -> R<String> {
        self.expect('"')?;
        let mut s = String::new();
        loop {
            let at = self.pos;
            let Some(c) = self.peek() else {
                return self.err(self.pos, "unterminated string");
            };
            self.pos += 1;
            match c {
                '"' => return Ok(s),
                '\\' => {
                    let Some(e) = self.peek() else {
                        return self.err(self.pos, "unterminated escape");
                    };
                    self.pos += 1;
                    match e {
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        '/' => s.push('/'),
                        'b' => s.push('\u{8}'),
                        'f' => s.push('\u{c}'),
                        'n' => s.push('\n'),
                        'r' => s.push('\r'),
                        't' => s.push('\t'),
                        'u' => {
                            let hi = self.hex4()?;
                            let cp = match hi {
                                0xD800..=0xDBFF => {
                                    if self.peek() == Some('\\') && self.chars.get(self.pos + 1) == Some(&'u') {
                                        self.pos += 2;
                                        let lo = self.hex4()?;
                                        if !(0xDC00..=0xDFFF).contains(&lo) {
                                            return self.err(at, "high surrogate not followed by a low surrogate");
                                        }
                                        0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                                    } else {
                                        return self.err(at, "unpaired high surrogate");
                                    }
                                }
                                0xDC00..=0xDFFF => return self.err(at, "unpaired low surrogate"),
                                n => n,
                            };
                            match char::from_u32(cp) {
                                Some(ch) => s.push(ch),
                                None => return self.err(at, "invalid code point"),
                            }
                        }
                        other => return self.err(self.pos - 1, format!("invalid escape '\\{other}'")),
                    }
                }
                c if (c as u32) < 0x20 => {
                    return self.err(at, format!("raw control character U+{:04X} in string (escape it)", c as u32))
                }
                c => s.push(c),
            }
        }
    }

    fn enter(&self, depth: usize) -> R<usize> {
        if depth >= MAX_DEPTH {
            self.err(self.pos, format!("nesting deeper than {MAX_DEPTH} levels"))
        } else {
            Ok(depth + 1)
        }
    }

    fn array(&mut self, depth: usize) -> R<Value> {
        let depth = self.enter(depth)?;
        self.expect('[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some(']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                other => return self.err(self.pos, format!("expected ',' or ']', found {}", Self::describe(other))),
            }
        }
    }

    fn object(&mut self, depth: usize) -> R<Value> {
        let depth = self.enter(depth)?;
        self.expect('{')?;
        let mut pairs: Vec<(String, Value)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Ok(Value::Object(pairs));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return self.err(self.pos, format!("expected a string key, found {}", Self::describe(self.peek())));
            }
            let key = self.string()?;
            self.skip_ws();
            self.expect(':')?;
            let val = self.value(depth)?;
            if pairs.iter().any(|(k, _)| *k == key) {
                self.duplicate_keys += 1;
            }
            pairs.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    return Ok(Value::Object(pairs));
                }
                other => return self.err(self.pos, format!("expected ',' or '}}', found {}", Self::describe(other))),
            }
        }
    }
}

/// Parse a complete JSON document (any value at the top level, as RFC 8259 allows).
pub fn parse(input: &str) -> Result<Parsed, ParseError> {
    let mut p = Parser { chars: input.chars().collect(), pos: 0, duplicate_keys: 0 };
    let value = p.value(0)?;
    p.skip_ws();
    if p.pos < p.chars.len() {
        return p.err(p.pos, format!("unexpected {} after the value", Parser::describe(p.peek())));
    }
    Ok(Parsed { value, duplicate_keys: p.duplicate_keys })
}

/// The quote and brackets that would finish `text`, if that is all it needs:
/// `}` for `{"a":1` and `"]` for `["x`.
pub fn missing_end(text: &str) -> Option<String> {
    let (mut open, mut quoted, mut escaped) = (Vec::new(), false, false);
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '{' => open.push('}'),
            '[' => open.push(']'),
            '}' | ']' if open.pop() != Some(c) => return None,
            _ => {}
        }
        if open.len() > MAX_DEPTH {
            return None;
        }
    }
    let end: String = quoted.then_some('"').into_iter().chain(open.into_iter().rev()).collect();
    (!end.is_empty() && parse(&format!("{text}{end}")).is_ok()).then_some(end)
}

/// What a program that keeps numbers as 64-bit floating point (JavaScript, and
/// many others) makes of `number`, when that is not the same number.
pub fn as_float(number: &str) -> Option<String> {
    let f: f64 = number.parse().ok()?;
    if f.is_infinite() {
        return Some("infinity".into());
    }
    let shown = format!("{f}");
    (plain(&shown) != plain(number)).then(|| if shown.len() > 40 { format!("{f:e}") } else { shown })
}

/// A number as its digits without outer zeros and the power of ten behind them,
/// so that `1.50`, `15e-1` and `1.5` are the same.
fn plain(n: &str) -> (bool, String, i64) {
    let (neg, n) = n.strip_prefix('-').map_or((false, n), |r| (true, r));
    let (mant, exp) = n.split_once(['e', 'E']).unwrap_or((n, "0"));
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut digits = format!("{int}{frac}");
    let mut power = exp.parse::<i64>().unwrap_or(0) - frac.len() as i64;
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
        power += 1;
    }
    let digits = digits.trim_start_matches('0').to_string();
    if digits.is_empty() { (false, digits, 0) } else { (neg, digits, power) }
}

#[cfg(test)]
mod tests;
