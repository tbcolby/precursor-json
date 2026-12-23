use super::*;

fn ok(s: &str) -> Value { parse(s).unwrap_or_else(|e| panic!("{s:?} should parse: {e}")).value }
fn bad(s: &str) -> ParseError {
    match parse(s) {
        Ok(p) => panic!("{s:?} should be rejected, got {:?}", p.value),
        Err(e) => e,
    }
}

#[test]
fn accepts_valid_documents() {
    // JSONTestSuite "y_" style cases.
    for s in [
        "[]", "{}", "[1]", "[ ]", "[\"a\"]", "[null]", "[-0]", "[0]", "[-1]", "[1E22]", "[1e-2]", "[0.5e+3]",
        "[123e65]", "[0e+1]", "[1.5]", "[-0.0]", "123", "\"asd\"", "null", "true", "false", "-0",
        "  [ 1 , 2 ]  ", "\t\r\n[\n1\n]\n", "{\"\":0}", "{\"a\":1,\"a\":2}", "[[],[[]],{}]",
        "{\"a\":{\"b\":{\"c\":[1,{\"d\":null}]}}}", "[\"\\u0060\\u012a\\u12AB\"]", "[\"\\/\"]", "[\"\\\\\"]",
        "[\"\\\"\"]", "[\"\\u0000\"]", "[\"\\b\\f\\n\\r\\t\"]", "[\"\u{e9}\u{4e2d}\u{1f600}\"]", "[\" \"]",
        "[\"\\uD834\\uDd1e\"]", "[\"\\ud83d\\ude00\"]", "[\"\u{2028}\"]", "[\"\u{7f}\"]", "[1,2,3,4,5,6,7,8,9,10]",
        "{\"a\":[],\"b\":{}}", "[true,false,null]",
    ] {
        ok(s);
    }
}

#[test]
fn rejects_invalid_documents() {
    // JSONTestSuite "n_" style cases.
    for s in [
        "", "   ", "[", "]", "{", "}", "[1,]", "[,1]", "[1,,2]", "[1 2]", "{\"a\":1,}", "{,}", "{a:1}", "{'a':1}",
        "['a']", "{\"a\"}", "{\"a\":}", "{\"a\" 1}", "{1:1}", "{\"a\":1 \"b\":2}", "[\"a\" \"b\"]", "[01]", "[-01]",
        "[-]", "[.5]", "[1.]", "[2.e3]", "[1e]", "[1e+]", "[1e-]", "[+1]", "[0x1]", "[1-2]", "[--1]", "[1+2]",
        "[NaN]", "[Infinity]", "[-Infinity]", "[nan]", "[tru]", "[nul]", "[fals]", "[True]", "[NULL]", "[truefalse]",
        "[\"a", "[\"\\x\"]", "[\"\\u12\"]", "[\"\\u12G4\"]", "[\"\\\"]", "[\"\\", "[\"\t\"]", "[\"a\nb\"]", "[\"\u{1}\"]",
        "[\"\\q\"]", "[\"\\'\"]", "[\"\\U0041\"]", "[1]x", "[1]]", "{}{}", "[] []", "1 2", "[1]\u{c}", "\u{feff}[]",
        "\u{0}", "[\u{b}]", "[1,\u{a0}2]", "{\"a\":1}}", "\"abc", "abc", "{\"a\":1,\"b\"}", "[nullnull]",
        "[1.2.3]", "[1e5.5]", "{\"a\":\"b\":\"c\"}", "[\"\\u\"]", "[\"\\u00\"]",
    ] {
        bad(s);
    }
}

#[test]
fn number_grammar_is_exact_and_text_is_preserved() {
    for n in ["0", "-0", "7", "-12", "1.5", "-0.25", "1e5", "1E5", "1e+5", "1e-5", "12.5e-3", "0e0", "1234567890123456789012345678901234567890"] {
        assert_eq!(ok(n), Value::Number(n.into()), "{n}");
    }
    assert_eq!(ok("[1.0,1]"), Value::Array(vec![Value::Number("1.0".into()), Value::Number("1".into())]));
}

#[test]
fn escapes_decode() {
    assert_eq!(ok(r#""a\b\f\n\r\t\"\\\/z""#), Value::Str("a\u{8}\u{c}\n\r\t\"\\/z".into()));
    assert_eq!(ok(r#""\u0041\u00e9\u4e2d""#), Value::Str("A\u{e9}\u{4e2d}".into()));
    assert_eq!(ok(r#""\u00E9""#), ok(r#""\u00e9""#));
}

#[test]
fn surrogate_pairs() {
    assert_eq!(ok(r#""\ud834\udd1e""#), Value::Str("\u{1d11e}".into()));
    assert_eq!(ok(r#""\uD83D\uDE00""#), Value::Str("\u{1f600}".into()));
    assert_eq!(ok(r#""x\ud834\udd1ey""#), Value::Str("x\u{1d11e}y".into()));
    // Lone or mismatched surrogates cannot be represented: rejected, not mangled.
    assert!(bad(r#""\ud834""#).msg.contains("unpaired high"));
    assert!(bad(r#""\ud834x""#).msg.contains("unpaired high"));
    assert!(bad(r#""\udd1e""#).msg.contains("unpaired low"));
    assert!(bad(r#""\ud834\u0041""#).msg.contains("low surrogate"));
    assert!(bad(r#""\ud834\ud834""#).msg.contains("low surrogate"));
    // Escaped noncharacters that are valid scalar values are fine.
    assert_eq!(ok(r#""\uffff""#), Value::Str("\u{ffff}".into()));
}

#[test]
fn nesting_limit_is_enforced_without_stack_overflow() {
    let depth = |n: usize, open: &str, close: &str| format!("{}{}", open.repeat(n), close.repeat(n));
    assert!(parse(&depth(MAX_DEPTH, "[", "]")).is_ok());
    let e = bad(&depth(MAX_DEPTH + 1, "[", "]"));
    assert!(e.msg.contains("nesting deeper"), "{e}");
    // Objects count too.
    let obj = format!("{}1{}", "{\"a\":".repeat(MAX_DEPTH + 1), "}".repeat(MAX_DEPTH + 1));
    assert!(bad(&obj).msg.contains("nesting deeper"));
    // Hostile input: far deeper than any stack could take, and unterminated.
    bad(&"[".repeat(200_000));
    bad(&"{\"a\":".repeat(100_000));
}

#[test]
fn parse_drop_and_clone_fit_the_xous_default_stack() {
    // Xous gives a thread 128 KiB by default (kernel process.rs); the deepest
    // accepted document and a hostile one must both work inside that. Debug
    // builds use much bigger frames (unoptimised), so give them 4x; the
    // release run (`cargo test --release`) checks the real figure.
    let stack = if cfg!(debug_assertions) { 512 * 1024 } else { 128 * 1024 };
    let handle = std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            let deepest = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
            let v = parse(&deepest).unwrap().value;
            let c = v.clone();
            assert_eq!(v, c);
            drop(v);
            drop(c);
            assert!(parse(&"[".repeat(100_000)).is_err());
            let deep_obj = format!("{}1{}", "{\"k\":".repeat(MAX_DEPTH), "}".repeat(MAX_DEPTH));
            assert!(parse(&deep_obj).is_ok());
        })
        .unwrap();
    handle.join().unwrap();
}

#[test]
fn error_positions_have_line_and_column() {
    let e = bad("{\n  \"a\": 1,\n  \"b\": ?\n}");
    assert_eq!((e.line, e.col), (3, 8));
    assert_eq!(e.pos, 19);
    assert!(e.to_string().starts_with("line 3 col 8"));
    let e = bad("[1, 2");
    assert_eq!((e.line, e.col), (1, 6));
    assert!(e.msg.contains("end of input"));
    // Error position is where the problem is, not one past it.
    assert_eq!(bad("[1 2]").pos, 3);
    assert_eq!(bad("[\"a\tb\"]").pos, 3);
}

#[test]
fn duplicate_keys_are_counted_per_object() {
    assert_eq!(parse("{\"a\":1,\"a\":2,\"a\":3}").unwrap().duplicate_keys, 2);
    assert_eq!(parse("{\"a\":{\"x\":1},\"b\":{\"x\":2}}").unwrap().duplicate_keys, 0);
    assert_eq!(parse("[{\"a\":1,\"a\":1},{\"b\":1,\"b\":1}]").unwrap().duplicate_keys, 2);
}

#[test]
fn summary_escapes_and_truncates() {
    assert_eq!(Value::Str("a\nb".into()).summary(), "\"a\\nb\"");
    let long = Value::Str("x".repeat(100)).summary();
    assert_eq!(long.chars().count(), 37 + 3 + 2);
    assert_eq!(Value::Array(vec![Value::Null]).summary(), "[1 item]");
    assert_eq!(Value::Object(vec![]).summary(), "{0 keys}");
    assert_eq!(escape("\u{1}\u{7f}"), "\\u0001\\u007f");
}

#[test]
fn never_panics_on_arbitrary_mutations() {
    // Truncate / corrupt a valid document at every position.
    let doc = "{\"a\":[1,2.5e3,\"x\\u00e9\\ud834\\udd1e\",true,null,{\"b\":{}}],\"c\":\"\\n\"}";
    assert!(parse(doc).is_ok());
    let chars: Vec<char> = doc.chars().collect();
    for i in 0..=chars.len() {
        let trunc: String = chars[..i].iter().collect();
        let _ = parse(&trunc);
        for junk in ['"', '\\', ',', ':', '[', '{', '\u{0}', '\u{e9}', 'e', '-'] {
            let mut c = chars.clone();
            if i < c.len() {
                c[i] = junk;
            } else {
                c.push(junk);
            }
            let s: String = c.into_iter().collect();
            let _ = parse(&s);
        }
    }
}

#[test]
fn missing_ends_are_found() {
    for (text, end) in [
        ("[", Some("]")), ("{", Some("}")), ("[1", Some("]")), ("{\"a\":[1,{\"b\":2", Some("}]}")), ("\"x", Some("\"")), ("[\"x\\\"y", Some("\"]")),
        ("[1,", None), ("{\"a\"", None), ("[1]", None), ("]", None), ("[}", None), ("[tru", None), ("[\"\\", None), ("", None),
    ] {
        assert_eq!(missing_end(text).as_deref(), end, "{text}");
    }
    assert_eq!(missing_end(&"[".repeat(5000)), None);
    assert_eq!(missing_end(&"[".repeat(MAX_DEPTH)).map(|e| e.len()), Some(MAX_DEPTH));
}

#[test]
fn numbers_floats_cannot_hold() {
    // Checked with Python: repr(float("...")).
    for n in ["0", "-0", "1", "0.1", "1.50", "15e-1", "9007199254740992", "1e22", "-2.5E3", "0.000001", "100"] {
        assert_eq!(as_float(n), None, "{n}");
    }
    assert_eq!(as_float("9007199254740993").as_deref(), Some("9007199254740992"));
    assert_eq!(as_float("0.1000000000000000055").as_deref(), Some("0.1"));
    assert_eq!(as_float("1e400").as_deref(), Some("infinity"));
    assert_eq!(as_float("1e-400").as_deref(), Some("0"));
    assert_eq!(as_float("1e99999999999999999999").as_deref(), Some("infinity"));
}
