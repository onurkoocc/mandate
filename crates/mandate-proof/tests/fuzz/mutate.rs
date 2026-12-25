//! Damage to an input: bytes, words and whole parts are changed, dropped,
//! repeated, moved and taken from other inputs.

use crate::random::Random;

const MOST: usize = 256 * 1024;
const WORDS: [&str; 40] = [
    "null",
    "true",
    "[]",
    "{}",
    "\"\"",
    "0",
    "-0",
    "-1",
    "1e3",
    "1.5",
    "0.1e-19",
    "9007199254740991",
    "9007199254740992",
    "-9007199254740992",
    "170141183460469231731687303715884105727",
    "99999999999999999999999999999999999999999999",
    "18446744073709551616",
    "\\u0000",
    "\\ud800",
    "\\ud83d\\ude00",
    "$dec",
    "$money",
    "$inferred",
    "0001-01-01",
    "9999-12-31",
    "2026-02-30",
    "TRY",
    "İ",
    "ı",
    "e\u{301}",
    "\u{202e}",
    "\u{feff}",
    "\r\n",
    "\n",
    "\t",
    ";",
    "&#x10FFFF;",
    "<!DOCTYPE a>",
    "]]>",
    "'",
];

/// The pieces of an input: words, runs of white space, and single signs.
fn pieces(input: &[u8]) -> Vec<(usize, usize)> {
    let kind = |b: u8| match b {
        b if b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80 => 1,
        b if b.is_ascii_whitespace() => 2,
        _ => 0,
    };
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (at, byte) in input.iter().enumerate() {
        match out.last_mut() {
            Some((start, end)) if kind(*byte) != 0 && kind(input[*start]) == kind(*byte) => {
                *end = at + 1;
            }
            _ => out.push((at, at + 1)),
        }
    }
    out
}

fn range(random: &mut Random, length: usize) -> (usize, usize) {
    let start = random.below(length + 1);
    let most = if random.one_in(4) { length } else { 16 };
    (start, (start + random.below(most) + 1).min(length))
}

fn change_bytes(random: &mut Random, input: &mut Vec<u8>, other: &[u8]) {
    let (start, end) = range(random, input.len());
    match random.below(6) {
        0 if start < end => input[start] ^= 1 << random.below(8),
        1 if start < end => input[start] = *random.pick(&[0, 9, 10, 32, 0x7f, 0x80, 0xff, b'"']),
        2 => drop(input.drain(start..end)),
        3 => {
            let again = input[start..end].to_vec();
            input.splice(start..start, again);
        }
        4 => input.truncate(start),
        _ => {
            let (from, to) = range(random, other.len());
            input.splice(start..end, other[from..to].iter().copied());
        }
    }
}

fn change_pieces(random: &mut Random, input: &mut Vec<u8>, other: &[u8]) {
    let own = pieces(input);
    if own.is_empty() {
        return;
    }
    let first = random.below(own.len());
    let last = (first + random.below(8)).min(own.len() - 1);
    let (start, end) = own[first];
    let far = own[last].1;
    match random.below(7) {
        0 => drop(input.splice(start..end, random.pick(&WORDS).bytes())),
        1 => drop(input.splice(start..start, random.pick(&WORDS).bytes())),
        2 => drop(input.drain(start..far)),
        3 => {
            let again = input[start..far].repeat(1 + random.below(3));
            input.splice(start..start, again);
        }
        4 => {
            let moved: Vec<u8> = input.drain(start..far).collect();
            let to = random.below(input.len() + 1);
            input.splice(to..to, moved);
        }
        5 => {
            let (from, to) = *random.pick(&own);
            let same = input[from..to].to_vec();
            input.splice(start..end, same);
        }
        _ => {
            let theirs = pieces(other);
            if !theirs.is_empty() {
                let (from, to) = *random.pick(&theirs);
                input.splice(start..end, other[from..to].iter().copied());
            }
        }
    }
}

/// One of the inputs, damaged in one to four places.
pub fn mutate(random: &mut Random, inputs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = random.pick(inputs).clone();
    for _ in 0..1 + random.below(4) {
        let other = random.pick(inputs);
        if random.one_in(3) {
            change_bytes(random, &mut out, other);
        } else {
            change_pieces(random, &mut out, other);
        }
    }
    out.truncate(MOST);
    out
}
