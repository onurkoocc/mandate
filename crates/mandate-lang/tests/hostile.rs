//! Input made to exhaust the readers: no panic, no overflow of the stack, no
//! time that grows faster than the input.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by a panic"
)]

use mandate_lang::lock::{Library, open_file, open_source, split};
use mandate_lang::{print, read_ir, read_text, to_json};
use mandate_runtime::Json;
use mandate_testkit::{read_bytes, read_text as file};

const HEAD: &str = "mandate @ 1.0\nmodule a.b @ 1.0\n";
const MIB: usize = 1_048_576;

fn constant(value: &str) -> String {
    format!("{HEAD}const x: Int = {value}")
}

fn reason(text: &str) -> &'static str {
    match read_text(text.as_bytes()) {
        Ok(_) => "",
        Err(refusal) => refusal.reason,
    }
}

#[test]
fn deep_text_is_refused() {
    let many = 100_000;
    for open in [
        "(",
        "[",
        "{ a: ",
        "not ",
        "-",
        "f(",
        "Some(",
        "x => ",
        "(x, y) => ",
        "if a { ",
        "if ",
        "switch ",
        "switch a { b => ",
        "verify ",
        "T { a: ",
        "f(a: ",
        "f(\"\", ",
        "\"{",
        "\"a{",
        "if a { b } else ",
        "if a { let b = ",
        "if a { ignore(",
        "{ ...",
        "1 + (",
        "1 * -",
        "[1, [",
        "a.b(",
        "not (",
    ] {
        let got = reason(&constant(&open.repeat(many * 6 / open.len())));
        assert!(matches!(got, "depth" | "syntax"), "{open}: {got}");
    }
    for link in [" + a", " * a", " and a", " or a", ".a", " - 1", " + a * b"] {
        let got = reason(&constant(&format!("a{}", link.repeat(many))));
        assert_eq!(got, "depth", "{link}");
    }
    let types = format!("{HEAD}const x: {}", "List<".repeat(many));
    assert_eq!(reason(&types), "depth");
}

#[test]
fn a_chain_is_as_long_as_the_depth_allows() {
    let chain = |n: usize| constant(&format!("a{}", " + a * b".repeat(n)));
    let longest = (1..60)
        .take_while(|n| reason(&chain(*n)).is_empty())
        .count();
    assert!((50..60).contains(&longest), "{longest}");
    let program = read_text(chain(longest).as_bytes()).unwrap().program;
    assert_eq!(
        read_ir(to_json(&program).to_canonical().as_bytes()),
        Ok(program)
    );
    assert_eq!(
        reason(&constant(&format!("{}1{}", "(".repeat(50), ")".repeat(50)))),
        ""
    );
}

#[test]
fn wide_text_takes_its_time_once() {
    for (open, item, close) in [
        ("[", "1,", "]"),
        ("f(", "a, ", ")"),
        ("(", "a, ", "a) => 1"),
        ("{ ", "a: 1, ", "}"),
        ("\"", "a", "\""),
        ("\"", "{a}", "\""),
        ("1 // ", "a", ""),
        ("", "\n", "1"),
        ("", "// a\n", "1"),
        ("", "9", ""),
        ("0.", "9", ""),
        ("", "a", ""),
    ] {
        let count = (MIB - 100) / item.len();
        let _ = reason(&constant(&format!("{open}{}{close}", item.repeat(count))));
    }
    let roles: String = (0..60_000).map(|i| format!("role a{i} \"a\"\n")).collect();
    assert_eq!(reason(&format!("{HEAD}{roles}")), "too_many_definitions");
    assert_eq!(reason(&"a".repeat(MIB + 1)), "size");
    let line = "--- mandat\n".repeat(MIB / 12);
    assert_eq!(split(line.as_bytes()).unwrap().portable, None);
}

#[test]
fn deep_ir_is_refused() {
    let deep = |open: &str, close: &str, n: usize| {
        let program = read_text(constant("1").as_bytes()).unwrap().program;
        let ir = to_json(&program).to_canonical();
        let one = r#"{"op":"int","value":1}"#;
        ir.replace(one, &format!("{}{one}{}", open.repeat(n), close.repeat(n)))
    };
    let some = |n| deep(r#"{"op":"some","value":"#, "}", n);
    assert_eq!(read_ir(some(55).as_bytes()).map(|_| ()), Ok(()));
    for ir in [some(56), some(100_000 / 4), deep("[", "]", 200_000)] {
        let got = read_ir(ir.as_bytes()).unwrap_err().reason;
        assert_eq!(got, "depth");
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(n.max(1)).unwrap()).unwrap()
    }
}

/// Where one word, number, sign or run of spaces ends and the next starts.
fn cuts(text: &str) -> Vec<usize> {
    let kind = |c: char| match c {
        c if c.is_alphanumeric() || c == '_' => 0,
        c if c.is_whitespace() => 1,
        _ => 2,
    };
    let mut cuts = vec![0];
    let mut last = None;
    for (i, c) in text.char_indices() {
        if last.is_some_and(|l| l != kind(c) || kind(c) == 2) {
            cuts.push(i);
        }
        last = Some(kind(c));
    }
    cuts.push(text.len());
    cuts
}

fn changed(text: &str, random: &mut Random) -> String {
    let cuts = cuts(text);
    let piece = |random: &mut Random, long: usize| {
        let i = random.below(cuts.len() - 1);
        let j = (i + 1 + random.below(long)).min(cuts.len() - 1);
        (cuts[i], cuts[j])
    };
    let (a, b) = piece(random, 6);
    let (c, d) = piece(random, 6);
    match random.below(3) {
        0 => format!("{}{}", &text[..a], &text[b..]),
        1 => format!("{}{}{}", &text[..a], &text[c..d], &text[a..]),
        _ => format!("{}{}{}", &text[..a], &text[c..d], &text[b..]),
    }
}

fn is_stable(text: &str) -> bool {
    let Ok(first) = read_text(text.as_bytes()) else {
        return false;
    };
    let printed = print(&first.program);
    let second = read_text(printed.as_bytes())
        .unwrap_or_else(|r| panic!("{r:?}\nfrom\n{text}\nprinted\n{printed}"));
    assert_eq!(
        first.program, second.program,
        "from\n{text}\nprinted\n{printed}"
    );
    let ir = to_json(&first.program).to_canonical();
    assert_eq!(
        read_ir(ir.as_bytes()).as_ref(),
        Ok(&first.program),
        "{text}"
    );
    true
}

#[test]
fn a_changed_program_is_refused_or_stable() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut accepted = 0;
    for name in ["freight", "tour"] {
        let text = file(&format!("vectors/v1/ir/{name}.mdt")).unwrap();
        for _ in 0..4_000 {
            let mut now = changed(&text, &mut random);
            if random.below(2) == 0 {
                now = changed(&now, &mut random);
            }
            if is_stable(&now) {
                accepted += 1;
            }
        }
    }
    assert!(accepted > 500, "{accepted}");
}

#[test]
fn changed_documents_do_not_panic() {
    let loaded = [Library::std_table()];
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    for path in ["vectors/v1/lock/files.json", "vectors/v1/lock/sources.json"] {
        let bytes = read_bytes(path).unwrap();
        for _ in 0..200 {
            let mut now = bytes.clone();
            let from = random.below(now.len());
            now.drain(..from);
            now.truncate(random.below(20_000));
            let _ = open_file(&now, &loaded).map(|_| ());
            let _ = open_source(&now, &loaded).map(|_| ());
        }
    }
    let program = read_text(file("vectors/v1/ir/tour.mdt").unwrap().as_bytes()).unwrap();
    let ir = to_json(&program.program).to_canonical();
    for _ in 0..4_000 {
        let now = changed(&ir, &mut random);
        if let Ok(program) = read_ir(now.as_bytes()) {
            assert_eq!(to_json(&program).to_canonical(), now);
            let _ = print(&program);
        }
    }
}

/// Nodes of the IR around another one, which `@` stands for.
fn layers(one: &str) -> Vec<String> {
    let binary = |sign: &str, left: &str, right: &str| {
        format!(r#"{{"fn":"{sign}","left":{left},"op":"binary","right":{right}}}"#)
    };
    let unary =
        |sign: &str, value: &str| format!(r#"{{"fn":"{sign}","op":"unary","value":{value}}}"#);
    let choice = |cond: &str, then: &str, other: &str| {
        let body = |e: &str| format!(r#"{{"result":{e},"steps":[]}}"#);
        let (then, other) = (body(then), body(other));
        format!(r#"{{"cond":{cond},"else":{other},"op":"if","then":{then}}}"#)
    };
    let arm = |on: &str, value: &str| {
        format!(r#"{{"arms":[{{"case":"a","value":{value}}}],"on":{on},"op":"switch"}}"#)
    };
    vec![
        binary("-", one, "@"),
        binary("-", "@", one),
        binary("*", &binary("+", "@", one), one),
        binary("*", one, &binary("+", one, "@")),
        binary("<", one, &binary("<", "@", one)),
        unary("not", &binary("and", "@", one)),
        binary("==", &unary("not", "@"), one),
        unary("-", "@"),
        unary("-", &binary("+", one, "@")),
        format!(
            r#"{{"name":"a","of":{},"op":"field"}}"#,
            binary("+", "@", one)
        ),
        r#"{"op":"some","value":@}"#.to_owned(),
        r#"{"items":[@],"op":"list"}"#.to_owned(),
        r#"{"fields":[{"name":"a","value":@}],"op":"record"}"#.to_owned(),
        r#"{"fields":[{"spread":@}],"op":"record"}"#.to_owned(),
        r#"{"op":"template","parts":[@]}"#.to_owned(),
        r#"{"args":[@],"fn":"f","op":"call"}"#.to_owned(),
        r#"{"args":[{"body":@,"op":"lambda","params":["x"]}],"fn":"f","op":"call"}"#.to_owned(),
        choice("@", one, one),
        choice(one, one, "@"),
        choice(one, &unary("-", "@"), one),
        choice(one, r#"{"items":[],"op":"list"}"#, one).replacen(
            r#""steps":[]"#,
            r#""steps":[{"do":"let","name":"x","value":@}]"#,
            1,
        ),
        choice(one, &unary("-", "@"), one).replacen(
            r#""steps":[]"#,
            &format!(r#""steps":[{{"do":"let","name":"x","value":{one}}},{{"do":"verify","value":{{"against":"C","args":[{one}],"op":"verify","value":{one}}}}}]"#),
            1,
        ),
        arm("@", one),
        arm(one, "@"),
        format!(r#"{{"against":"C","args":[{one}],"op":"verify","value":@}}"#),
    ]
}

/// Whatever the check of the depth lets through can be written as text and
/// read again (IR-116).
#[test]
fn a_program_at_the_limit_of_the_depth_has_a_text() {
    let ir = to_json(&read_text(constant("1").as_bytes()).unwrap().program).to_canonical();
    let one = r#"{"op":"int","value":1}"#;
    let layers = layers(one);
    let reread = |picks: &[usize]| {
        let mut deepest = 0;
        for n in 1..picks.len() {
            let inner = picks[picks.len() - n..].iter();
            let e = inner.fold(one.to_owned(), |e, i| layers[*i].replace('@', &e));
            let Ok(json) = Json::read(ir.replace(one, &e).as_bytes()) else {
                break;
            };
            match read_ir(json.to_canonical().as_bytes()) {
                Ok(program) => {
                    let text = print(&program);
                    let again = read_text(text.as_bytes())
                        .unwrap_or_else(|r| panic!("{picks:?}, {n}: {r:?}\n{text}"));
                    assert_eq!(again.program, program, "{picks:?}, {n}\n{text}");
                    deepest = n;
                }
                Err(refusal) => {
                    assert_eq!(refusal.reason, "depth", "{picks:?}, {n}: {refusal:?}");
                    break;
                }
            }
        }
        assert!(deepest > 5, "{picks:?}: {deepest}");
    };
    for i in 0..layers.len() {
        reread(&[i; 60]);
    }
    let mut random = Random(0x1234_5678_9abc_def1);
    for _ in 0..300 {
        let picks: Vec<usize> = (0..60).map(|_| random.below(layers.len())).collect();
        reread(&picks);
    }
}

#[test]
fn parentheses_are_not_the_depth_of_a_program() {
    let right = |n: usize| constant(&format!("{}a{}", "a - (".repeat(n), ")".repeat(n)));
    assert_eq!(reason(&right(54)), "");
    assert_eq!(reason(&right(60)), "depth");
    let left = |n: usize| constant(&format!("{}a{}", "(".repeat(n), " + a) * a".repeat(n)));
    assert_eq!(reason(&left(27)), "");
    assert_eq!(reason(&left(40)), "depth");
}

#[test]
fn a_field_called_const_is_no_definition() {
    let program =
        "\ntype Kind = enum { a }\nfn f(r: Int) -> Int {\n  let x = r.const\n  Kind.a\n}\n";
    assert!(is_stable(&format!("{HEAD}{program}")));
    let limit = "\nconst A: Int = B.const\nconst B: Int = 1\nconst C: Int = \"{r.const}\"";
    assert!(is_stable(&format!("{HEAD}{limit}")));
    let read = read_text(format!("{HEAD}{limit}").as_bytes())
        .unwrap()
        .program;
    assert!(
        to_json(&read)
            .to_canonical()
            .contains(r#""of":{"name":"B","op":"name"}"#)
    );
}
