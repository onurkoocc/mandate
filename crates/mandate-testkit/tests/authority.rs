//! The library crates hold no ambient authority: their sources name none of
//! `std::fs`, `std::env`, `std::process`, `std::net`, `std::os`, `std::path`
//! (whose `Path` methods such as `exists`, `metadata` and `read_dir` touch
//! the file system; a compiler library treats a path as text), `SystemTime`,
//! `Instant`, the standard streams (`stdin`, `stdout`, `stderr`) and the
//! macros that write to them (`print!`, `println!`, `eprint!`, `eprintln!`,
//! `dbg!`); nor do they rename `std` (`use std as s`) or glob it
//! (`use std::*`), which would hide the rest. So they read no file,
//! environment variable or clock, write nothing out, start no process and
//! open no connection; what they work on is given to them.
//!
//! The sources are scanned as text, with comments, strings (raw and byte
//! strings too) and character literals left out, and a `std::{...}` group is
//! looked into. Every crate of `crates/` is scanned, found by listing the
//! directory, so that a new crate is checked by default; a `src/main.rs` is
//! not library code and is exempted, and a crate that holds such authority on
//! purpose is named in `EXCLUDED`.
//!
//! `std::net` has no such exemption: only `mandate-net` may name it. In every
//! other crate all code outside `tests/` is scanned for it, with `main.rs`,
//! `build.rs` and the crates of `EXCLUDED`. `Cargo.lock` is read as well: only
//! `mandate-net` depends on the HTTP and TLS crates, and no crate that would
//! bring OpenSSL or a second network stack is in it.
//!
//! The workspace has no `clippy.toml`, so no `disallowed-methods` rule backs
//! this up.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]

use mandate_testkit::{files, read_text, subdirectories};

/// The crates of `crates/` that are checked for the network alone, because
/// they hold the other authority on purpose. A new crate is checked for all of
/// it until it is put here.
const EXCLUDED: &[&str] = &[
    // The test kit reads the repository's files and its environment: it is
    // what gives the other crates' tests the inputs the crates must not read.
    "mandate-testkit",
    // The ledger is a file that several processes share: it makes the file,
    // looks at its permissions and its drive, and waits for other writers.
    "mandate-ledger",
    // The host is what opens the files of a run and starts its adapters.
    "mandate-host",
    // The proofs are tests alone: there is no library to check.
    "mandate-proof",
    // The headless product is the outside of the engine: its files, its clock,
    // its processes and the terminal of a person.
    "mandate-app",
];

/// What a crate that is checked may name all the same.
const GRANTED: &[(&str, &[&str])] = &[
    // The network gate: its connections, and the clock of their time limits.
    // It may not name the environment, so it reads no proxy from it.
    ("mandate-net", &["std::net", "Instant"]),
];

/// The crates that reach the network, with all that may depend on each.
const CARRIERS: &[(&str, &[&str])] = &[
    ("aws-lc-rs", &["rustls", "rustls-webpki"]),
    ("rcgen", &["mandate-net"]),
    // Locked for a feature that is off; no build holds it.
    ("ring", &["rustls-webpki"]),
    ("rustls", &["mandate-net", "ureq"]),
    ("secret-service", &["mandate-vault"]),
    ("ureq", &["mandate-net"]),
    ("ureq-proto", &["ureq"]),
    ("webpki-roots", &["mandate-net", "ureq"]),
    ("windows-native-keyring-store", &["mandate-vault"]),
    ("zbus", &["secret-service"]),
];

/// The crates that must not be in `Cargo.lock`.
const ABSENT: &[&str] = &[
    "curl",
    "hyper",
    "native-tls",
    "openssl",
    "openssl-sys",
    "reqwest",
    "tokio",
];

/// The files under a crate's `src/` that are not library code: the `main.rs`
/// of a command (a binary may read files and start processes).
const NOT_LIBRARY: &[&str] = &["main.rs"];

/// The modules of `std` that give ambient authority.
const MODULES: [&str; 6] = ["fs", "env", "process", "net", "os", "path"];

/// The names that give it wherever they are named from: the clocks, the
/// standard streams, and the macros that write to them.
const NAMES: [&str; 13] = [
    "SystemTime",
    "Instant",
    "stdin",
    "stdout",
    "stderr",
    "Stdin",
    "Stdout",
    "Stderr",
    "print!",
    "println!",
    "eprint!",
    "eprintln!",
    "dbg!",
];

/// The `.rs` files under the repository directory `dir`, relative to it.
fn rust_files(dir: &str) -> Vec<String> {
    let mut out: Vec<String> = files(dir)
        .expect("a source directory")
        .into_iter()
        .filter(|f| f.ends_with(".rs"))
        .collect();
    for sub in subdirectories(dir).expect("a source directory") {
        let inner = rust_files(&format!("{dir}/{sub}"));
        out.extend(inner.into_iter().map(|f| format!("{sub}/{f}")));
    }
    out
}

fn ident(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || *c == '_')
}

/// The code of a Rust source with comments, strings and character literals
/// replaced by spaces (line feeds kept, so that lines keep their numbers).
fn code_only(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut out = String::with_capacity(src.len());
    let blank = |out: &mut String, c: char| out.push(if c == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while let Some(c) = at(i) {
        let next = at(i + 1);
        if c == '/' && next == Some('/') {
            while at(i).is_some_and(|c| c != '\n') {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while let Some(c) = at(i) {
                let pair = (c, at(i + 1));
                if pair == ('/', Some('*')) || pair == ('*', Some('/')) {
                    depth = if c == '/' { depth + 1 } else { depth - 1 };
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, c);
                    i += 1;
                }
            }
        } else if c == 'r'
            && matches!(next, Some('"' | '#'))
            && (!ident(chars.get(i.wrapping_sub(1)))
                || (matches!(at(i.wrapping_sub(1)), Some('b' | 'c'))
                    && !ident(chars.get(i.wrapping_sub(2)))))
        {
            // A raw string, r"..." or r#"..."#, and the raw byte and C
            // strings br"..." and cr#"..."#.
            let mut j = i + 1;
            while at(j) == Some('#') {
                j += 1;
            }
            if at(j) != Some('"') {
                out.push(c);
                i += 1;
                continue;
            }
            let hashes = j - i - 1;
            for _ in i..=j {
                out.push(' ');
            }
            i = j + 1;
            while let Some(c) = at(i) {
                if c == '"' && (1..=hashes).all(|h| at(i + h) == Some('#')) {
                    for _ in 0..=hashes {
                        out.push(' ');
                    }
                    i += hashes + 1;
                    break;
                }
                blank(&mut out, c);
                i += 1;
            }
        } else if c == '"' || (c == '\'' && (next == Some('\\') || at(i + 2) == Some('\''))) {
            // A string, or a character literal ('x', '\n'), not a lifetime.
            out.push(' ');
            i += 1;
            while let Some(d) = at(i) {
                blank(&mut out, d);
                i += 1;
                if d == '\\' {
                    if let Some(e) = at(i) {
                        blank(&mut out, e);
                        i += 1;
                    }
                } else if d == c {
                    break;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The words of `code` with their lines; `::`, `{`, `}` and `,` are words,
/// `*` is kept, and a macro's name keeps its `!`.
fn words(code: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in code.lines().enumerate() {
        let kept: String = line
            .chars()
            .map(|c| {
                if ident(Some(&c)) || ":{},!*".contains(c) {
                    c
                } else {
                    ' '
                }
            })
            .collect();
        let spaced = kept
            .replace("::", " :: ")
            .replace('{', " { ")
            .replace('}', " } ")
            .replace(',', " , ")
            .replace('*', " * ");
        out.extend(
            spaced
                .split_whitespace()
                .map(|w| w.trim_start_matches('!'))
                .filter(|w| !w.is_empty())
                .map(|w| (n + 1, w.to_owned())),
        );
    }
    out
}

/// The ambient authority `code` names, as `line: what`.
fn findings(code: &str) -> Vec<String> {
    let words = words(code);
    let mut out = Vec::new();
    for (k, (line, w)) in words.iter().enumerate() {
        if NAMES.contains(&w.as_str()) {
            out.push(format!("{line}: {w}"));
        }
        let next = words.get(k + 1).map(|(_, w)| w.as_str());
        if w == "std" && next == Some("as") {
            out.push(format!("{line}: std renamed"));
        }
        if w != "std" || next != Some("::") {
            continue;
        }
        // `std::x` or `std::{a, b::c, d::{e}}`: the first segment of each path.
        let (mut depth, mut first) = (0, true);
        for (_, w) in &words[k + 2..] {
            match w.as_str() {
                "{" => {
                    depth += 1;
                    first = depth == 1;
                }
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                "," => first = depth == 1,
                "::" => {}
                segment => {
                    if first && (MODULES.contains(&segment) || segment == "*") {
                        out.push(format!("{line}: std::{segment}"));
                    }
                    if first && segment == "self" {
                        out.push(format!("{line}: std renamed"));
                    }
                    first = false;
                    if depth == 0 {
                        break;
                    }
                }
            }
        }
    }
    out
}

/// What the crate `krate` must not name, of what is found in its file `file`,
/// a path from the directory of the crate.
fn problems(krate: &str, file: &str, src: &str) -> Vec<String> {
    let granted = GRANTED
        .iter()
        .find(|(name, _)| *name == krate)
        .map_or(&[][..], |(_, granted)| granted);
    let library = !EXCLUDED.contains(&krate)
        && file
            .strip_prefix("src/")
            .is_some_and(|f| !NOT_LIBRARY.contains(&f));
    // The last two would hide `std::net`.
    let network = ["std::net", "std::*", "std renamed"];
    findings(&code_only(src))
        .into_iter()
        .filter(|f| {
            let what = f.split_once(": ").map_or(f.as_str(), |(_, what)| what);
            !granted.contains(&what) && (library || network.contains(&what))
        })
        .collect()
}

/// The packages of a `Cargo.lock`, each with the names it depends on.
fn locked(lock: &str) -> Vec<(&str, Vec<&str>)> {
    lock.split("[[package]]")
        .skip(1)
        .map(|package| {
            let name = package
                .lines()
                .find_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"'))
                .expect("a name");
            // `"name"`, or `"name version"` when two versions are locked.
            let needs = package
                .lines()
                .filter_map(|l| l.strip_prefix(" \"")?.strip_suffix("\","))
                .filter_map(|l| l.split(' ').next())
                .collect();
            (name, needs)
        })
        .collect()
}

/// What `lock` holds against `CARRIERS` and `ABSENT`.
fn lock_problems(lock: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (name, needs) in locked(lock) {
        if ABSENT.contains(&name) {
            out.push(format!("{name} is locked"));
        }
        for (carrier, holders) in CARRIERS {
            if needs.contains(carrier) && !holders.contains(&name) {
                out.push(format!("{name} depends on {carrier}"));
            }
        }
    }
    out
}

#[test]
fn only_the_network_gate_may_name_std_net() {
    let net = "use std::net::TcpStream;";
    for krate in EXCLUDED.iter().copied().chain(["mandate-models"]) {
        for file in ["src/lib.rs", "src/main.rs", "src/a/b.rs", "build.rs"] {
            assert_eq!(problems(krate, file, net), ["1: std::net"], "{krate}");
        }
    }
    let app = |src: &str| problems("mandate-app", "src/a.rs", src);
    assert_eq!(app("use std::*;"), ["1: std::*"]);
    assert_eq!(app("use std::{self as s};"), ["1: std renamed"]);
    assert!(app("use std::fs;").is_empty());
    let gate = |src: &str| problems("mandate-net", "src/a.rs", src);
    assert!(gate(net).is_empty());
    assert_eq!(gate("use std::{env, net};"), ["1: std::env"]);
}

#[test]
fn only_the_network_gate_depends_on_the_network_crates() {
    let package = |name: &str, needs: &str| {
        format!("[[package]]\nname = \"{name}\"\ndependencies = [\n \"{needs}\",\n]\n")
    };
    assert_eq!(
        lock_problems(&package("mandate-app", "ureq")),
        ["mandate-app depends on ureq"]
    );
    assert_eq!(
        lock_problems(&package("mandate-app", "rustls 0.23.49")),
        ["mandate-app depends on rustls"]
    );
    assert_eq!(
        lock_problems(&package("openssl-sys", "libc")),
        ["openssl-sys is locked"]
    );
    assert!(lock_problems(&package("mandate-net", "ureq")).is_empty());

    let lock = read_text("Cargo.lock")
        .expect("Cargo.lock")
        .replace('\r', "");
    let names: Vec<&str> = locked(&lock).into_iter().map(|(name, _)| name).collect();
    for (carrier, _) in CARRIERS {
        assert!(names.contains(carrier), "{carrier} is not locked");
    }
    let problems = lock_problems(&lock);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scan_finds_what_it_looks_for() {
    let found = |src: &str| findings(&code_only(src));
    assert_eq!(found("use std::fs;"), ["1: std::fs"]);
    assert_eq!(found("let x = std::env::var(\"A\");"), ["1: std::env"]);
    assert_eq!(
        found("use std::{\n  collections::HashMap,\n  process::Command, net};"),
        ["1: std::process", "1: std::net"]
    );
    assert_eq!(found("use std::time::{Duration, Instant};"), ["1: Instant"]);
    assert_eq!(found("\nlet t = SystemTime::now();"), ["2: SystemTime"]);
    assert_eq!(found("use std::path::Path;"), ["1: std::path"]);
    assert_eq!(found("use std::{fmt, path};"), ["1: std::path"]);
    assert_eq!(found("use std::os::unix::ffi::OsStrExt;"), ["1: std::os"]);
    assert_eq!(found("let s = std::io::stdout();"), ["1: stdout"]);
    assert_eq!(found("use std::io::{self, Stdin};"), ["1: Stdin"]);
    assert_eq!(found("if !*stderr {}"), ["1: stderr"]);
    assert_eq!(
        found("println!(\"x\"); dbg!(y);\nprint!(\"a\"); eprint!(\"b\"); eprintln!();"),
        [
            "1: println!",
            "1: dbg!",
            "2: print!",
            "2: eprint!",
            "2: eprintln!"
        ]
    );
    assert_eq!(found("use std as s;"), ["1: std renamed"]);
    assert_eq!(found("extern crate std as s;"), ["1: std renamed"]);
    assert_eq!(found("use std::*;"), ["1: std::*"]);
    assert_eq!(found("use std::{io, *};"), ["1: std::*"]);
    // After a raw byte string with a backslash in it, the code is still scanned.
    assert_eq!(found("let b = br\"\\\"; use std::fs;"), ["1: std::fs"]);
    assert_eq!(found("let b = br#\"\\\"#; use std::env;"), ["1: std::env"]);
    assert_eq!(found("let c = cr\"\\\"; use std::net;"), ["1: std::net"]);
    assert!(found("let b = br\"std::fs\"; let x = a!=b; let y = *p;").is_empty());
    // Not code: comments, strings, characters; nor other modules of std.
    assert!(found("// std::fs\n/* std::env /* */ */ let s = \"std::process\";").is_empty());
    assert!(found("let c = '\"'; let s = r#\"std::fs\"#; let q = '\\''; use std::fmt;").is_empty());
    assert!(
        found("use std::collections::{HashMap, btree_map::{self, Entry}}; fn f<'a>(x: &'a str) {}")
            .is_empty()
    );
}

#[test]
fn library_crates_hold_no_ambient_authority() {
    let mut found = Vec::new();
    let mut scanned = 0;
    for krate in subdirectories("crates").expect("the crates directory") {
        let dir = format!("crates/{krate}");
        for file in rust_files(&dir) {
            if file.starts_with("tests/") {
                continue;
            }
            scanned += 1;
            let rel = format!("{dir}/{file}");
            let src = read_text(&rel).expect("a source file");
            found.extend(
                problems(&krate, &file, &src)
                    .into_iter()
                    .map(|f| format!("{rel}:{f}")),
            );
        }
    }
    println!("ambient authority: {scanned} source files scanned");
    assert!(scanned > 0, "no source file was scanned");
    assert!(
        found.is_empty(),
        "code names ambient authority:\n{}",
        found.join("\n")
    );
}
