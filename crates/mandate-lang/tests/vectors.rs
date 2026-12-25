//! The stored vectors of `vectors/v1/`: canonical, ir and lock.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by a panic"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use mandate_lang::adapter::Adapter;
use mandate_lang::binding::{Binding, Needs, model_steps};
use mandate_lang::canonical::{
    Digest, commitment, digest, from_base64url, is_time, raw_digest, read_commitment, signed_bytes,
};
use mandate_lang::lock::{
    Assurance, Library, Pin, Portable, check_pins, open_file, open_source, sample,
};
use mandate_lang::tariff::Tariff;
use mandate_lang::{
    Problem, compile_ir, compile_text, definition_digest, print, program_digest, read_ir,
    read_text, signature, to_json,
};
use mandate_runtime::{Int, Json, Value};

struct Case(BTreeMap<String, Json>);

impl Case {
    fn new(json: &Json) -> Case {
        match json {
            Json::Object(members) => Case(members.clone()),
            _ => panic!("a case is an object"),
        }
    }
    fn get(&self, name: &str) -> &Json {
        self.0
            .get(name)
            .unwrap_or_else(|| panic!("no {name} in {}", self.name()))
    }
    fn name(&self) -> String {
        self.maybe("name").unwrap_or_default()
    }
    fn maybe(&self, name: &str) -> Option<String> {
        match self.0.get(name) {
            Some(Json::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }
    /// The text with as many spaces after it as `padding` says.
    fn padded(&self, mut text: String) -> Vec<u8> {
        if self.0.contains_key("padding") {
            let spaces = usize::try_from(self.number("padding")).unwrap();
            text.push_str(&" ".repeat(spaces));
        }
        text.into_bytes()
    }
    fn text(&self, name: &str) -> String {
        self.maybe(name)
            .unwrap_or_else(|| panic!("no text {name} in {}", self.name()))
    }
    fn number(&self, name: &str) -> i64 {
        match self.get(name) {
            Json::Number(n) => n.parse().unwrap(),
            _ => panic!("{name} is no number"),
        }
    }
    /// The member `name`, or the bytes that `base64` stands for.
    fn bytes(&self, name: &str) -> Vec<u8> {
        match self.maybe(name) {
            Some(text) => text.into_bytes(),
            None => {
                let base64 = self.text("base64").replace('+', "-").replace('/', "_");
                from_base64url(base64.trim_end_matches('=')).unwrap()
            }
        }
    }
    /// Compares what the case expects with what came out.
    fn holds(&self, got: Result<(), &'static str>) {
        assert_eq!(
            got.err().map(str::to_owned),
            self.maybe("refused"),
            "{}",
            self.name()
        );
    }
}

fn cases(path: &str) -> Vec<Case> {
    let file =
        Json::read(&mandate_testkit::read_bytes(&format!("vectors/v1/{path}.json")).unwrap())
            .unwrap();
    list(Case::new(&file).get("cases"))
        .iter()
        .map(Case::new)
        .collect()
}

fn list(json: &Json) -> &[Json] {
    match json {
        Json::List(items) => items,
        _ => panic!("a list expected"),
    }
}

fn first(problems: Vec<Problem>) -> &'static str {
    problems[0].reason
}

#[test]
fn canonical_bytes() {
    for case in cases("canonical/read") {
        let got = Json::read(&case.bytes("input"));
        if let Ok(json) = &got {
            assert_eq!(json.to_canonical(), case.text("canonical"));
        }
        case.holds(got.map(|_| ()).map_err(|f| f.name()));
    }
    for case in cases("canonical/bytes") {
        let got = Json::read_canonical(&case.bytes("input"));
        case.holds(got.map(|_| ()).map_err(|f| f.name()));
    }
    for case in cases("canonical/times") {
        case.holds(is_time(&case.text("time")).then_some(()).ok_or("time"));
    }
}

#[test]
fn digests_and_commitments() {
    for case in cases("canonical/digests") {
        let expected = case.text("digest");
        if let Some(document) = case.0.get("document") {
            let format = Case::new(document).text("format");
            assert_eq!(digest(&format, document).as_str(), expected);
        } else if let Some(bytes) = case.maybe("bytes") {
            assert_eq!(raw_digest(bytes.as_bytes()).as_str(), expected);
        } else {
            case.holds(Digest::parse(&expected).map(|_| ()).ok_or("digest"));
        }
    }
    for case in cases("canonical/commitments") {
        let got = Json::read(&case.bytes("input"))
            .map_err(|f| f.name())
            .and_then(|json| read_commitment(&json).map_err(|r| r.reason));
        if let Ok(digest) = &got {
            assert_eq!(digest.as_str(), case.text("digest"));
        }
        case.holds(got.map(|_| ()));
    }
    for case in cases("canonical/values") {
        let value = case.get("value");
        let got = Value::from_json(value);
        if got.is_ok() {
            let digest = commitment("test", &"0".repeat(64), value.clone()).unwrap();
            assert_eq!(digest.as_str(), case.text("commitment"), "{}", case.name());
        }
        case.holds(got.map(|_| ()).map_err(|f| f.name()));
    }
}

#[test]
fn signatures() {
    for case in cases("canonical/signatures") {
        let statement = case.get("statement");
        let bytes = signed_bytes(&Case::new(statement).text("format"), statement);
        let key = from_base64url(&case.text("public_key"));
        let signature = from_base64url(&case.text("signature"));
        let got = match (key, signature) {
            (Some(key), Some(signature)) => {
                if let Some(id) = case.maybe("key_id") {
                    assert_eq!(raw_digest(&key).as_str(), id);
                }
                signature::verify(&key, &signature, &bytes)
                    .then_some(())
                    .ok_or("signature_invalid")
            }
            _ => Err("base64url"),
        };
        case.holds(got);
    }
}

#[test]
fn programs() {
    for case in cases("ir/programs") {
        let bytes = case.get("program").to_canonical();
        let got = compile_ir(&case.padded(bytes.clone()));
        if let (Ok((program, _)), None) = (&got, case.maybe("refused")) {
            assert_eq!(to_json(program).to_canonical(), bytes);
            assert_eq!(program_digest(program).as_str(), case.text("digest"));
            let digests = Case::new(case.get("definitions"));
            assert_eq!(digests.0.len(), program.defs.len());
            for (name, d) in &program.defs {
                assert_eq!(definition_digest(name, d).as_str(), digests.text(name));
            }
        }
        case.holds(got.map(|_| ()).map_err(first));
    }
}

#[test]
fn texts() {
    for case in cases("ir/texts") {
        let bytes = match case.0.get("padding") {
            Some(_) => "a"
                .repeat(usize::try_from(case.number("padding")).unwrap())
                .into_bytes(),
            None => case.bytes("text"),
        };
        let got = compile_text(&bytes);
        if let Ok((reading, _)) = &got {
            let ir = to_json(&reading.program);
            let digest = program_digest(&reading.program);
            assert_eq!(digest.as_str(), case.text("digest"), "{}", case.name());
            if let Some(program) = case.0.get("program") {
                assert_eq!(ir.to_canonical(), program.to_canonical());
            }
        }
        case.holds(got.map(|_| ()).map_err(first));
    }
}

fn stable(name: &str, text: &[u8]) {
    let first = read_text(text).unwrap_or_else(|r| panic!("{name}: {r:?}"));
    let printed = print(&first.program);
    let second =
        read_text(printed.as_bytes()).unwrap_or_else(|r| panic!("{name}: {r:?}\n{printed}"));
    let ir = to_json(&first.program).to_canonical();
    assert_eq!(
        ir,
        to_json(&second.program).to_canonical(),
        "{name}\n{printed}"
    );
    assert_eq!(printed, print(&second.program), "{name}");
    assert_eq!(first.program, read_ir(ir.as_bytes()).unwrap(), "{name}");
}

#[test]
fn text_and_ir_give_each_other() {
    let mut count = 0;
    for case in cases("ir/programs") {
        if case.maybe("refused").is_none() {
            let program = read_ir(case.get("program").to_canonical().as_bytes()).unwrap();
            let printed = print(&program);
            let again = read_text(printed.as_bytes())
                .unwrap_or_else(|r| panic!("{}: {r:?}\n{printed}", case.name()));
            assert_eq!(program, again.program, "{}\n{printed}", case.name());
            count += 1;
        }
    }
    for case in cases("ir/texts") {
        if case.maybe("refused").is_none() {
            stable(&case.name(), &case.bytes("text"));
            count += 1;
        }
    }
    let mut folders = vec![mandate_testkit::path("conformance/run")];
    folders.extend(std::env::var_os("MANDATE_LANG_PROGRAMS").map(PathBuf::from));
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.display().to_string();
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".mdt") {
                let text = std::fs::read(&path).unwrap();
                if let Err(refusal) = read_text(&text) {
                    expects(&path, refusal.reason);
                    continue;
                }
                stable(&name, &text);
                if let Err(problems) = compile_text(&text) {
                    println!("{name}: check: {problems:?}");
                }
                count += 1;
            } else if name.ends_with(".ir.json") {
                let program = match read_ir(&std::fs::read(&path).unwrap()) {
                    Ok(program) => program,
                    Err(refusal) => {
                        expects(&path, refusal.reason);
                        continue;
                    }
                };
                let printed = print(&program);
                let again = read_text(printed.as_bytes());
                let again = again.unwrap_or_else(|r| panic!("{name}: {r:?}\n{printed}"));
                assert_eq!(program, again.program, "{name}\n{printed}");
                count += 1;
            }
        }
    }
    println!("{count} programs");
    assert!(count > 150, "{count}");
}

/// A program that the reader refuses belongs to a case about that refusal.
fn expects(program: &std::path::Path, reason: &str) {
    let case = std::fs::read_to_string(program.with_file_name("case.json")).unwrap();
    let expected = format!("\"refused\": \"{reason}\"");
    assert!(case.contains(&expected), "{}: {reason}", program.display());
    println!("{}: {reason}", program.display());
}

#[test]
fn files_and_sources() {
    let loaded = [Library::std_table()];
    for case in cases("lock/files") {
        let got = open_file(&case.padded(case.text("text")), &loaded);
        if let Ok(package) = &got {
            assert_eq!(package.program_digest.as_str(), case.text("program_digest"));
            assert_eq!(package.package_digest.as_str(), case.text("package_digest"));
            let text = mandate_lang::lock::join(&print(&package.program), &package.portable);
            let again = open_file(text.as_bytes(), &loaded).unwrap();
            assert_eq!(again.package_digest, package.package_digest);
            let source = mandate_lang::lock::source(&package.program, &package.portable);
            let again = open_source(source.to_canonical().as_bytes(), &loaded).unwrap();
            assert_eq!(again.package_digest, package.package_digest);
        }
        case.holds(got.map(|_| ()).map_err(first));
    }
    for case in cases("lock/sources") {
        let got = open_source(case.get("document").to_canonical().as_bytes(), &loaded);
        if let Ok(package) = &got {
            assert_eq!(package.program_digest.as_str(), case.text("program_digest"));
            assert_eq!(package.package_digest.as_str(), case.text("package_digest"));
        }
        case.holds(got.map(|_| ()).map_err(first));
    }
    for case in cases("lock/packages") {
        let document = case.get("document");
        assert_eq!(
            digest("mandate/package/1.0", document).as_str(),
            case.text("package_digest")
        );
    }
}

#[test]
fn libraries_and_adapters() {
    for case in cases("lock/libraries") {
        let got = Library::read(case.get("library"));
        if let Ok(library) = &got {
            assert_eq!(library.digest().as_str(), case.text("digest"));
        }
        case.holds(got.map(|_| ()).map_err(|r| r.reason));
    }
    for case in cases("lock/adapters") {
        let got = Adapter::read(case.get("manifest"));
        if let Ok(adapter) = &got {
            assert_eq!(adapter.digest.as_str(), case.text("digest"));
        }
        case.holds(got.map(|_| ()).map_err(|r| r.reason));
    }
    for case in cases("lock/closure") {
        let loaded: Vec<_> = list(case.get("loaded"))
            .iter()
            .map(|l| Library::read(l).unwrap())
            .collect();
        let pins = Case::new(case.get("pins"));
        let libraries = pins.0.iter().map(|(name, pin)| {
            let pin = Case::new(pin);
            let pin = Pin {
                version: pin.text("version"),
                digest: Digest::parse(&pin.text("digest")).unwrap(),
            };
            (name.clone(), pin)
        });
        let portable = Portable {
            libraries: libraries.collect(),
            adapters: BTreeMap::new(),
            assurance: Assurance::read(&settings()).unwrap(),
            lineage: None,
            signatures: Vec::new(),
        };
        let uses = list(case.get("uses")).iter().map(|u| match u {
            Json::Text(text) => text.as_str(),
            _ => panic!("a name expected"),
        });
        case.holds(check_pins(uses, &portable, &loaded).map_err(|r| r.reason));
    }
}

#[test]
fn steps_and_samples() {
    let as_list = |shown: Vec<String>| format!("[{}]", shown.join(","));
    for case in cases("lock/steps") {
        let (reading, _) = compile_text(case.text("text").as_bytes()).unwrap();
        let steps = model_steps(&reading.program);
        let steps = steps.iter().map(|step| format!("\"{step}\"")).collect();
        assert_eq!(as_list(steps), case.text("steps"), "{}", case.name());
    }
    for case in cases("lock/sample") {
        let count = |name| usize::try_from(case.number(name)).unwrap();
        let shown = sample(&case.text("run"), count("rows"), count("sample_rows"));
        let shown = shown.iter().map(ToString::to_string).collect();
        assert_eq!(as_list(shown), case.text("shown"), "{}", case.name());
    }
}

fn settings() -> Json {
    Json::read(br#"{"retest":"auto","sample_rows":0,"supervised_runs":0}"#).unwrap()
}

#[test]
fn settings_bindings_and_tariffs() {
    for case in cases("lock/settings") {
        let strictest = list(case.get("settings"))
            .iter()
            .map(|s| Assurance::read(s).unwrap())
            .reduce(Assurance::strictest)
            .unwrap();
        assert_eq!(strictest.to_json().to_canonical(), case.text("in_force"));
    }
    for case in cases("lock/bindings") {
        let needs = Case::new(case.get("needs"));
        let names = |json: &Json| {
            list(json)
                .iter()
                .map(|n| match n {
                    Json::Text(text) => text.clone(),
                    _ => panic!("a name expected"),
                })
                .collect::<Vec<_>>()
        };
        let needs = Needs {
            package: Digest::parse(&needs.text("package")).unwrap(),
            model: names(needs.get("features")).contains(&"infer".to_owned()),
            steps: needs.0.get("steps").map(names).unwrap_or_default(),
            roles: names(needs.get("roles")),
            secrets: Case::new(needs.get("adapter_secrets"))
                .0
                .iter()
                .map(|(adapter, secrets)| (adapter.clone(), names(secrets)))
                .collect(),
        };
        let got = Binding::read(case.get("binding"), &needs);
        if let Ok(binding) = &got {
            assert_eq!(binding.digest.as_str(), case.text("digest"));
        }
        case.holds(got.map(|_| ()).map_err(|r| r.reason));
    }
    for case in cases("lock/tariffs") {
        let got = Tariff::read(case.get("tariff"));
        if let Ok(tariff) = &got {
            assert_eq!(tariff.digest.as_str(), case.text("digest"));
            let micros = |name| u64::try_from(case.number(name)).unwrap();
            if !case.0.contains_key("by_kind") {
                let tokens = |name| Int::new(case.number(name)).unwrap();
                let reserved = tariff.reserve(tokens("tokens_in"), tokens("tokens_out"));
                assert_eq!(reserved, Ok(micros("reserved_micros")), "{}", case.name());
                case.holds(got.map(|_| ()).map_err(|r| r.reason));
                continue;
            }
            let kinds = Case::new(case.get("by_kind"));
            let count = |name| Int::new(kinds.number(name)).unwrap();
            let used = ["input", "cache_read", "cache_write", "output"].map(count);
            let cost = tariff.cost(case.number("minute"), used);
            assert_eq!(cost, Ok(micros("cost_micros")), "{}", case.name());
        }
        case.holds(got.map(|_| ()).map_err(|r| r.reason));
    }
    for case in cases("lock/separate") {
        let tariff = Tariff::read(case.get("tariff")).unwrap();
        assert_eq!(tariff.digest.as_str(), case.text("T"));
    }
}
