use std::collections::BTreeMap;
use std::sync::OnceLock;

use mandate_runtime::{Dec, Fault, Json};

use crate::bytes::{as_int, as_text, count, get, list, members, time_ms};

struct Shapes {
    documents: BTreeMap<&'static str, Json>,
    patterns: BTreeMap<String, Vec<Piece>>,
}

fn shapes() -> &'static Shapes {
    static SHAPES: OnceLock<Shapes> = OnceLock::new();
    SHAPES.get_or_init(|| {
        let read = |bytes: &[u8]| Json::read(bytes).unwrap_or(Json::Null);
        let documents = BTreeMap::from([
            (
                "decision.schema.json",
                read(include_bytes!("../../../spec/v1/decision.schema.json")),
            ),
            (
                "journal.schema.json",
                read(include_bytes!("../../../spec/v1/journal.schema.json")),
            ),
            (
                "lock.schema.json",
                read(include_bytes!("../../../spec/v1/lock.schema.json")),
            ),
        ]);
        let mut patterns = BTreeMap::new();
        for document in documents.values() {
            find_patterns(document, &mut patterns);
        }
        Shapes {
            documents,
            patterns,
        }
    })
}

fn find_patterns(schema: &Json, out: &mut BTreeMap<String, Vec<Piece>>) {
    if let Json::Text(pattern) = get(schema, "pattern") {
        out.insert(pattern.clone(), compile(pattern));
    }
    for (_, inner) in members(schema) {
        find_patterns(inner, out);
    }
    for inner in list(schema) {
        find_patterns(inner, out);
    }
}

/// Whether a schema has a definition of this name.
pub(crate) fn defines(file: &str, name: &str) -> bool {
    let document = shapes()
        .documents
        .get(format!("{file}.schema.json").as_str());
    document.is_some_and(|d| get(get(d, "$defs"), name) != &Json::Null)
}

/// Holds a value to a definition of `journal`, `decision` or `lock`, and
/// gives the reason when it does not fit.
pub(crate) fn fault(file: &str, name: &str, value: &Json) -> Option<&'static str> {
    let file = format!("{file}.schema.json");
    let Some((file, document)) = shapes().documents.get_key_value(file.as_str()) else {
        return Some("shape");
    };
    let schema = get(get(document, "$defs"), name);
    if schema == &Json::Null {
        return Some("shape");
    }
    check(file, schema, value)
}

fn check(file: &str, schema: &Json, value: &Json) -> Option<&'static str> {
    if let Some(target) = as_text(get(schema, "$ref")) {
        let (other, path) = target.split_once('#').unwrap_or((target, ""));
        let file = if other.is_empty() { file } else { other };
        let mut to = shapes().documents.get(file).unwrap_or(&Json::Null);
        for part in path.split('/').skip(1) {
            to = get(to, part);
        }
        if to == &Json::Null {
            return Some("shape");
        }
        let fault = check(file, to, value);
        if fault.is_some() {
            return fault;
        }
        let is_time = matches!(path, "/$defs/time" | "/$defs/Time");
        if is_time && as_text(value).and_then(time_ms).is_none() {
            return Some("time");
        }
        if path == "/$defs/decimal"
            && let Some(fault) = as_text(value).and_then(|text| Dec::parse(text).err())
        {
            return Some(Fault::name(fault));
        }
    }
    let plain = plain(schema, value)
        || match value {
            Json::List(items) => {
                count(items.len()) < as_int(get(schema, "minItems")).unwrap_or_default()
                    || (get(schema, "uniqueItems") == &Json::Bool(true) && repeats(items))
            }
            _ => false,
        };
    if plain {
        return Some("shape");
    }
    if get(schema, "items") != &Json::Null {
        let items = list(value).iter();
        if let Some(fault) = items
            .map(|v| check(file, get(schema, "items"), v))
            .find(Option::is_some)
        {
            return fault;
        }
    }
    if let Json::Object(_) = value
        && let Some(fault) = object(file, schema, value)
    {
        return Some(fault);
    }
    parts(file, schema, value)
}

fn plain(schema: &Json, value: &Json) -> bool {
    let kind = match value {
        Json::Null => "null",
        Json::Bool(_) => "boolean",
        Json::Number(_) => "integer",
        Json::Text(_) => "string",
        Json::List(_) => "array",
        Json::Object(_) => "object",
    };
    let is_const = match schema {
        Json::Object(schema) => schema.get("const").is_none_or(|c| c == value),
        _ => true,
    };
    let options = list(get(schema, "enum"));
    let small = as_int(value).is_some_and(|n| {
        as_int(get(schema, "minimum")).is_some_and(|min| n < min)
            || as_int(get(schema, "maximum")).is_some_and(|max| n > max)
    });
    let unlike = as_text(value).is_some_and(|text| {
        as_int(get(schema, "minLength")).is_some_and(|min| count(text.chars().count()) < min)
            || as_text(get(schema, "pattern")).is_some_and(|pattern| {
                let pieces = shapes().patterns.get(pattern);
                !pieces.is_some_and(|pieces| fits(pieces, pattern, text))
            })
    });
    as_text(get(schema, "type")).is_some_and(|wanted| wanted != kind)
        || !is_const
        || (!options.is_empty() && !options.contains(value))
        || small
        || unlike
}

fn repeats(items: &[Json]) -> bool {
    let mut texts: Vec<String> = items.iter().map(Json::to_canonical).collect();
    texts.sort_unstable();
    texts.windows(2).any(|pair| pair.first() == pair.last())
}

fn object(file: &str, schema: &Json, value: &Json) -> Option<&'static str> {
    let known = get(schema, "properties");
    let names = get(schema, "propertyNames");
    let more = get(schema, "additionalProperties");
    for (name, inner) in members(value) {
        if names != &Json::Null
            && let Some(fault) = check(file, names, &Json::Text(name.to_owned()))
        {
            return Some(fault);
        }
        let of_member = get(known, name);
        let fault = if of_member != &Json::Null {
            check(file, of_member, inner)
        } else if more == &Json::Bool(false) {
            Some("unknown_field")
        } else {
            check(file, more, inner)
        };
        if fault.is_some() {
            return fault;
        }
    }
    let lacks = list(get(schema, "required"))
        .iter()
        .filter_map(as_text)
        .any(|name| !members(value).any(|(have, _)| have == name));
    if lacks {
        return Some("missing_field");
    }
    let least = as_int(get(schema, "minProperties")).unwrap_or_default();
    (count(members(value).count()) < least).then_some("shape")
}

fn parts(file: &str, schema: &Json, value: &Json) -> Option<&'static str> {
    for part in list(get(schema, "allOf")) {
        if let Some(fault) = check(file, part, value) {
            return Some(fault);
        }
    }
    for name in ["anyOf", "oneOf"] {
        let choices = list(get(schema, name));
        let faults: Vec<_> = choices.iter().map(|c| check(file, c, value)).collect();
        if !faults.is_empty() && faults.iter().all(Option::is_some) {
            return faults.first().copied().flatten();
        }
    }
    let when = get(schema, "if");
    if when != &Json::Null && check(file, when, value).is_none() {
        return check(file, get(schema, "then"), value);
    }
    None
}

#[derive(Debug)]
enum What {
    One(Vec<(char, char)>),
    Any(Vec<Vec<Piece>>),
}

#[derive(Debug)]
struct Piece {
    what: What,
    least: usize,
    most: usize,
}

fn compile(pattern: &str) -> Vec<Piece> {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    let body = body.strip_suffix('$').unwrap_or(body);
    let mut rest = body.chars().peekable();
    choices(&mut rest).pop().unwrap_or_default()
}

type Rest<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn choices(rest: &mut Rest<'_>) -> Vec<Vec<Piece>> {
    let mut out = vec![];
    let mut now = vec![];
    while let Some(c) = rest.next() {
        let what = match c {
            ')' => break,
            '|' => {
                out.push(std::mem::take(&mut now));
                continue;
            }
            '(' => What::Any(choices(rest)),
            '[' => What::One(class(rest)),
            '\\' => What::One(rest.next().map(|c| (c, c)).into_iter().collect()),
            c => What::One(vec![(c, c)]),
        };
        let (least, most) = bounds(rest);
        now.push(Piece { what, least, most });
    }
    out.push(now);
    out
}

fn class(rest: &mut Rest<'_>) -> Vec<(char, char)> {
    let mut out: Vec<(char, char)> = vec![];
    while let Some(c) = rest.next() {
        match c {
            ']' => break,
            '-' if !out.is_empty() && rest.peek().is_some_and(|next| *next != ']') => {
                if let (Some(last), Some(to)) = (out.last_mut(), rest.next()) {
                    last.1 = to;
                }
            }
            c => out.push((c, c)),
        }
    }
    out
}

fn bounds(rest: &mut Rest<'_>) -> (usize, usize) {
    let bounds = match rest.peek() {
        Some('*') => (0, usize::MAX),
        Some('+') => (1, usize::MAX),
        Some('?') => (0, 1),
        Some('{') => {
            let inside: String = rest.by_ref().skip(1).take_while(|c| *c != '}').collect();
            let (least, most) = inside.split_once(',').unwrap_or((&inside, &inside));
            let least = least.parse().unwrap_or(0);
            return (least, most.parse().unwrap_or(usize::MAX));
        }
        _ => return (1, 1),
    };
    rest.next();
    bounds
}

fn fits(pieces: &[Piece], pattern: &str, text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let ends = follow(pieces, &text, vec![0]);
    if pattern.ends_with('$') {
        ends.contains(&text.len())
    } else {
        !ends.is_empty()
    }
}

fn follow(pieces: &[Piece], text: &[char], from: Vec<usize>) -> Vec<usize> {
    pieces.iter().fold(from, |from, piece| {
        let mut seen = if piece.least == 0 {
            from.clone()
        } else {
            vec![]
        };
        let mut now = from;
        for round in 1..=piece.most {
            now = match &piece.what {
                What::One(ranges) => now
                    .into_iter()
                    .filter(|at| {
                        text.get(*at)
                            .is_some_and(|c| ranges.iter().any(|(a, b)| a <= c && c <= b))
                    })
                    .map(|at| at.saturating_add(1))
                    .collect(),
                What::Any(choices) => {
                    let mut all: Vec<usize> = choices
                        .iter()
                        .flat_map(|choice| follow(choice, text, now.clone()))
                        .collect();
                    all.sort_unstable();
                    all.dedup();
                    all
                }
            };
            if now.is_empty() {
                break;
            }
            if round >= piece.least {
                seen.extend(&now);
            }
        }
        seen.sort_unstable();
        seen.dedup();
        seen
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> bool {
        fits(&compile(pattern), pattern, text)
    }

    #[test]
    fn a_pattern_is_read_as_the_schemas_write_it() {
        for (pattern, good, bad) in [
            ("^x_", vec!["x_", "x_note"], vec!["ax_", "x"]),
            ("^[0-9a-f]{4}$", vec!["09af"], vec!["09a", "09aff", "09aF"]),
            ("^[A-Za-z0-9_-]*$", vec!["", "a-_Z"], vec!["a+", "="]),
            (
                "^/[!-~]{0,3}$",
                vec!["/", "/a[0"],
                vec!["/a b", "/abcd", ""],
            ),
            (
                "^(0|[1-9][0-9]*)(\\.[0-9]{0,17}[1-9])?$",
                vec!["0", "10", "0.5", "12.034"],
                vec!["", "01", "0.50", "1.", ".5", "1x5"],
            ),
            (
                "^[a-z]{2,3}(-[A-Z][a-z]{3})?(-([A-Z]{2}|[0-9]{3}))?$",
                vec!["tr", "tr-TR", "zh-Hans-CN", "es-419"],
                vec!["t", "tr-", "tr-Tr", "tr-TR-TR"],
            ),
            (
                "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)+$",
                vec!["fs.write_new", "a.b.c"],
                vec!["fs", "fs.", "fs.1"],
            ),
        ] {
            for text in good {
                assert!(matches(pattern, text), "{pattern} {text}");
            }
            for text in bad {
                assert!(!matches(pattern, text), "{pattern} {text}");
            }
        }
    }

    #[test]
    fn the_schemas_are_read() {
        assert_eq!(shapes().documents.len(), 3);
        assert!(shapes().documents.values().all(|d| d != &Json::Null));
        assert!(shapes().patterns.len() > 20);
    }
}
