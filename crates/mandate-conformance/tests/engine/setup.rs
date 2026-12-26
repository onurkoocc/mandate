//! What a computer has before a case runs: the adapters, the files with their
//! portable parts, the bindings and the keys of the people.

use std::collections::{BTreeMap, BTreeSet};

use mandate_conformance::{Member, Source, World};
use mandate_engine::Settings;
use mandate_lang::canonical::digest;
use mandate_lang::ir::{Class, DefinitionKind, Feature, Program};
use mandate_lang::lock::{
    Assurance, Library, Package, Pin, Portable, Preparer, Retest, join, open_file, open_source,
    source,
};
use mandate_lang::{Problem, compile_ir, compile_text};
use mandate_ledger::time_text;
use mandate_runtime::Json;
use mandate_testkit::{Value, parse_json};

use super::outside::REVISION;

const SYSTEMS: [&str; 5] = [
    "linux-aarch64",
    "linux-x86_64",
    "macos-aarch64",
    "macos-x86_64",
    "windows-x86_64",
];
const SPKI: usize = 12;

/// A value of the runner as the engine reads it.
pub(crate) fn mine(value: &Value) -> Json {
    Json::read(mandate_testkit::canonicalize(value).as_bytes()).unwrap()
}

/// A value of the engine as the runner reads it.
pub(crate) fn given(json: &Json) -> Value {
    parse_json(json.to_canonical().as_bytes()).unwrap()
}

/// The 32 bytes of an Ed25519 key in SPKI.
pub(crate) fn raw(spki: &[u8]) -> [u8; 32] {
    spki[SPKI..].try_into().unwrap()
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(members.map(|(name, json)| (name.to_owned(), json)).into())
}

fn text(text: &str) -> Json {
    Json::Text(text.to_owned())
}

fn number(n: i64) -> Json {
    Json::Number(n.to_string())
}

fn str_of<'v>(value: &'v Value, member: &str) -> Option<&'v str> {
    value.get(member).and_then(Value::as_str)
}

fn members(value: Option<&Value>) -> impl Iterator<Item = (&str, &Value)> {
    let object = value.and_then(Value::as_object);
    object.into_iter().flat_map(mandate_testkit::Map::iter)
}

fn reason(problems: &[Problem]) -> String {
    problems[0].reason.to_owned()
}

/// The program of a source, or the reason why it is refused.
pub(crate) fn program(source: &Source) -> Result<Program, String> {
    let bytes = source.text.as_bytes();
    if source.is_ir {
        let (program, _) = compile_ir(bytes).map_err(|p| reason(&p))?;
        return Ok(program);
    }
    let (reading, _) = compile_text(bytes).map_err(|p| reason(&p))?;
    Ok(reading.program)
}

/// A package with its binding and its tariff.
pub(crate) struct Ready {
    pub(crate) package: Package,
    pub(crate) binding: Json,
    pub(crate) tariff: Option<Json>,
}

/// The computer of a case.
pub(crate) struct Setup {
    manifests: BTreeMap<String, Json>,
    changed: BTreeMap<String, String>,
}

impl Setup {
    pub(crate) fn of(world: &World<'_>) -> Setup {
        let case = world.case();
        let mut used: BTreeSet<(String, String)> = members(case.get("adapters"))
            .filter_map(|(operation, _)| operation.rsplit_once('.'))
            .map(|(adapter, operation)| (adapter.to_owned(), operation.to_owned()))
            .collect();
        for source in ["main", "other", "ir"].map(|name| case.source(name)) {
            let Some(Ok(program)) = source.map(program) else {
                continue;
            };
            for one in program.uses.iter() {
                if one.from.starts_with("adapters.") {
                    let names = one.names.iter().filter(|n| n.name != "sheet");
                    used.extend(names.map(|n| (one.from.clone(), n.name.clone())));
                }
            }
        }
        let names: BTreeSet<&String> = used.iter().map(|(adapter, _)| adapter).collect();
        let manifests = names
            .iter()
            .map(|name| ((*name).clone(), manifest(world, name, &used)))
            .collect();
        let changed = members(case.get("adapters"))
            .filter_map(|(operation, entry)| {
                let (adapter, _) = operation.rsplit_once('.')?;
                Some((adapter.to_owned(), str_of(entry, "changed")?.to_owned()))
            })
            .collect();
        Setup { manifests, changed }
    }

    /// The manifest that is installed. A changed one has another version of
    /// itself.
    pub(crate) fn installed(&self, adapter: &str) -> Option<Json> {
        let mut manifest = self.manifests.get(adapter)?.clone();
        if let (Some("manifest"), Json::Object(members)) = (self.changed(adapter), &mut manifest) {
            members.insert("version".to_owned(), text("1.0.1"));
        }
        Some(manifest)
    }

    /// What of an adapter is not the pinned one.
    pub(crate) fn changed(&self, adapter: &str) -> Option<&str> {
        self.changed.get(adapter).map(String::as_str)
    }

    /// Locks a program of the case and binds it to this computer.
    pub(crate) fn ready(&self, world: &World<'_>, from: &Source) -> Result<Ready, String> {
        let program = program(from)?;
        let std = Library::std_table();
        let mut portable = Portable {
            libraries: BTreeMap::new(),
            adapters: BTreeMap::new(),
            assurance: assurance(world.case().get("assurance")),
            lineage: None,
            signatures: Vec::new(),
        };
        for name in program.uses.iter().map(|one| &one.from) {
            let pin = |digest| Pin {
                version: "1.0.0".to_owned(),
                digest,
            };
            if let Some(manifest) = self.manifests.get(name) {
                let pin = pin(digest("mandate/adapter/1.0", manifest));
                portable.adapters.insert(name.clone(), pin);
            } else {
                let mut pin = pin(std.digest());
                pin.version.clone_from(&std.version);
                portable.libraries.insert(name.clone(), pin);
            }
        }
        if let Some(by) = world.case().get("signed_by").and_then(Value::as_str) {
            let at = time_text(world.now()).unwrap();
            let package = portable.package_digest(&mandate_lang::program_digest(&program));
            let (public_key, _) = world.signature(by, b"");
            let mut preparer = Preparer {
                at,
                public_key,
                signature: Vec::new(),
            };
            let statement = portable.statement(&package, &preparer.at, &preparer.key_id());
            (_, preparer.signature) = world.signature(by, &statement);
            portable.signatures.push(preparer);
        }
        let loaded = [std];
        let package = if from.is_ir {
            let whole = source(&program, &portable).to_canonical();
            open_source(whole.as_bytes(), &loaded)
        } else {
            open_file(join(&from.text, &portable).as_bytes(), &loaded)
        };
        let package = package.map_err(|p| reason(&p))?;
        let binding = binding(world, &package);
        Ok(Ready {
            package,
            binding,
            tariff: (world.case().get("tariff") != Some(&Value::Null)).then(tariff),
        })
    }
}

fn manifest(world: &World<'_>, adapter: &str, used: &BTreeSet<(String, String)>) -> Json {
    let case = world.case();
    let file = object([
        ("bytes", number(1)),
        ("digest", text(&format!("sha256:{}", "0".repeat(64)))),
    ]);
    let secrets = case.get("secrets").and_then(|s| s.get(adapter));
    let operations = used.iter().filter(|(a, _)| a == adapter).map(|(_, name)| {
        let entry = case.get("adapters");
        let entry = entry.and_then(|a| a.get(&format!("{adapter}.{name}")));
        (name.clone(), operation(name, entry))
    });
    object([
        ("format", text("mandate/adapter/1.0")),
        ("name", text(adapter)),
        ("version", text("1.0.0")),
        (
            "targets",
            Json::Object(SYSTEMS.map(|s| (s.to_owned(), file.clone())).into()),
        ),
        ("operations", Json::Object(operations.collect())),
        ("destinations", Json::List(Vec::new())),
        (
            "secrets",
            Json::List(members(secrets).map(|(name, _)| text(name)).collect()),
        ),
        ("isolation", text("defined")),
    ])
}

fn operation(name: &str, entry: Option<&Value>) -> Json {
    let differs = |member| entry.and_then(|e| str_of(e, member));
    let writes = name.starts_with("write_");
    let (effect, retry) = if writes {
        ("write", "non_retryable")
    } else {
        ("read_only", "read_only")
    };
    let words = |names: &[&str]| {
        let one = |name: &&str| ((*name).to_owned(), object([("type", text("string"))]));
        object([
            ("type", text("object")),
            ("properties", Json::Object(names.iter().map(one).collect())),
        ])
    };
    let input = match entry.and_then(|e| e.get("input_schema")) {
        Some(schema) => mine(schema),
        None if writes || differs("effect").is_some() => words(&["name", "output"]),
        None => words(&["input"]),
    };
    let or_null = |member| differs(member).map_or(Json::Null, text);
    object([
        ("effect", text(differs("effect").unwrap_or(effect))),
        ("retry", text(differs("retry").unwrap_or(retry))),
        ("key", or_null("key")),
        ("reconcile", or_null("reconcile")),
        (
            "touches",
            Json::List(vec![text(if writes { "output" } else { "input" })]),
        ),
        ("input_schema", input),
        ("output_schema", object([("type", text("object"))])),
        ("time_ms", number(60_000)),
        ("output_bytes", number(1_048_576)),
    ])
}

fn assurance(case: Option<&Value>) -> Assurance {
    let count = |member| {
        let count = case.and_then(|a| a.get(member)).and_then(Value::as_i64);
        count.map_or(0, |n| u64::try_from(n).unwrap())
    };
    Assurance {
        supervised_runs: count("supervised_runs"),
        sample_rows: count("sample_rows"),
        retest: match case.and_then(|a| str_of(a, "retest")) {
            Some("auto") => Retest::Auto,
            _ => Retest::Stop,
        },
    }
}

fn roles(program: &Program) -> Vec<String> {
    let role = |kind: &DefinitionKind| matches!(kind, DefinitionKind::Role { .. });
    let roles = program.defs.iter().filter(|(_, d)| role(&d.kind));
    roles.map(|(name, _)| name.clone()).collect()
}

fn holds(member: &Member, role: &str) -> bool {
    let roles = member.roles.as_ref();
    roles.is_none_or(|roles| roles.iter().any(|r| r == role))
}

fn binding(world: &World<'_>, package: &Package) -> Json {
    let people = world.people();
    let holders = roles(&package.program).into_iter().map(|role| {
        let bound = people.iter().filter(|m| m.bound && holds(m, &role));
        let keys: BTreeSet<&str> = bound.map(|m| m.key.as_str()).collect();
        (role, Json::List(keys.into_iter().map(text).collect()))
    });
    let (endpoint, destination) = match world.destination() {
        None => ("http://localhost:1", Json::Null),
        Some((company, country)) => (
            "https://models.example",
            object([("company", text(company)), ("country", text(country))]),
        ),
    };
    let model = object([
        ("provider", text("made_up")),
        ("endpoint", text(endpoint)),
        ("model", text("made-up-small")),
        ("revision", text(REVISION)),
        ("effort", Json::Null),
        ("max_output_tokens", number(2000)),
        ("secret", Json::Null),
        ("destination", destination),
    ]);
    let asks = package.program.features.contains(&Feature::Infer);
    let secrets = members(world.case().get("secrets"))
        .filter(|(adapter, _)| package.portable.adapters.contains_key(*adapter))
        .map(|(adapter, all)| {
            let entry = |(name, one): (&str, &Value)| {
                (name.to_owned(), text(str_of(one, "entry").unwrap()))
            };
            let entries = members(Some(all)).map(entry).collect();
            (adapter.to_owned(), Json::Object(entries))
        });
    object([
        ("format", text("mandate/binding/1.0")),
        ("package", text(package.package_digest.as_str())),
        ("model", if asks { model } else { Json::Null }),
        ("roles", Json::Object(holders.collect())),
        ("secrets", Json::Object(secrets.collect())),
    ])
}

fn tariff() -> Json {
    let price = || text("1");
    let band = object([
        ("from", number(0)),
        ("to", number(1440)),
        ("input", price()),
        ("output", price()),
        ("cache_read", price()),
        ("cache_write", price()),
    ]);
    object([
        ("format", text("mandate/tariff/1.0")),
        ("provider", text("made_up")),
        ("model", text("made-up-small")),
        ("currency", text("USD")),
        (
            "source",
            object([("kind", text("table")), ("ref", text("made-up"))]),
        ),
        ("as_of", text("2027-01-01T00:00:00.000Z")),
        ("bands", Json::List(vec![band])),
    ])
}

/// The settings of one worker.
pub(crate) fn settings(world: &World<'_>, worker: u32) -> Settings {
    let case = world.case();
    let sources = ["main", "other", "ir"].map(|name| case.source(name));
    let known: BTreeSet<String> = sources
        .into_iter()
        .flatten()
        .filter_map(|source| program(source).ok())
        .flat_map(|program| roles(&program))
        .collect();
    let keys = world.people().into_iter().map(|member| {
        let roles = member.roles.clone();
        let roles = roles.unwrap_or_else(|| known.iter().cloned().collect());
        let signs = member.alg == "ed25519";
        object([
            ("key", text(&member.key)),
            ("member", text(&member.id)),
            ("roles", Json::List(roles.iter().map(|r| text(r)).collect())),
            ("alg", text(&member.alg)),
            ("public_key", text(&member.public_key)),
            (
                "protection",
                text(if signs { "software" } else { "authenticator" }),
            ),
            (
                "rp_id",
                if signs {
                    Json::Null
                } else {
                    text(world.app().1)
                },
            ),
            ("until", Json::Null),
        ])
    });
    let sees = members(case.get("sees")).map(|(role, class)| {
        let class = match class.as_str() {
            Some("public") => Class::Public,
            Some("internal") => Class::Internal,
            _ => Class::Confidential,
        };
        (role.to_owned(), class)
    });
    Settings {
        locale: mandate_card::LOCALE.to_owned(),
        keys: keys.collect(),
        origin: Some(world.app().0.to_owned()),
        answer_within: world.answer_within(),
        sees: sees.collect(),
        assurance: None,
        retention_days: None,
        uncounted: BTreeSet::new(),
        worker: format!("worker-{worker}"),
    }
}
