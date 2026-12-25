//! The manifest of an adapter (LOCK-40 to LOCK-46).

use std::collections::BTreeMap;

use mandate_runtime::Json;

use crate::canonical::{Digest, digest, digest_of};
use crate::ir::At;
use crate::lock::{is_adapter, keyed, version};
use crate::node::{MAX_INT, Node, Result, Value, sorted};
use crate::{Refusal, names};

const ADAPTER: &str = "mandate/adapter/1.0";
const TYPES: [&str; 6] = ["array", "boolean", "integer", "null", "object", "string"];
const TARGETS: [&str; 5] = [
    "linux-aarch64",
    "linux-x86_64",
    "macos-aarch64",
    "macos-x86_64",
    "windows-x86_64",
];

/// A manifest that keeps every rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The program for each system.
    pub targets: BTreeMap<String, Target>,
    /// What it can do.
    pub operations: BTreeMap<String, Operation>,
    /// Outside parties that data goes to.
    pub destinations: Vec<Destination>,
    /// Names of the secrets it needs.
    pub secrets: Vec<String>,
    /// The digest that a package pins.
    pub digest: Digest,
}

/// The program of an adapter for one system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The size of the file.
    pub bytes: u64,
    /// The raw digest of the file.
    pub digest: Digest,
}

/// An outside party.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    /// The host.
    pub host: String,
    /// The company behind it.
    pub company: String,
    /// Two capitals.
    pub country: String,
}

/// What an operation does to the outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing.
    ReadOnly,
    /// A write.
    Write,
    /// A write that cannot be taken back.
    Irreversible,
}

/// What may happen after a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// It reads; it may run again.
    ReadOnly,
    /// It may run again under the same key.
    Idempotent,
    /// Another operation says whether it happened.
    Reconcilable,
    /// It must not run again.
    NonRetryable,
}

/// One operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    /// What it does to the outside.
    pub effect: Effect,
    /// What may happen after a failure.
    pub retry: Retry,
    /// The member of the input that carries the business key.
    pub key: Option<String>,
    /// The operation that says whether this one happened.
    pub reconcile: Option<String>,
    /// Whether it is given a place to read.
    pub touches_input: bool,
    /// Whether it is given a place to write.
    pub touches_output: bool,
    /// The schema of its input.
    pub input_schema: Json,
    /// The schema of its output.
    pub output_schema: Json,
    /// The limit of its time.
    pub time_ms: u64,
    /// The limit of its output.
    pub output_bytes: u64,
}

/// `isolation`, of which 1.0 has one step (LOCK-12).
pub(crate) fn isolation(node: &Node) -> Result<()> {
    let isolation = node.need("isolation")?;
    if isolation.text()? == "isolated" {
        return Err(Refusal::new(
            "unavailable_isolation",
            isolation.at,
            "This version cannot isolate a program; it has only `defined`.",
        )
        .naming("isolated"));
    }
    isolation.one_of(&[("defined", ())])
}

pub(crate) fn is_secret(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn is_country(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|b| b.is_ascii_uppercase())
}

fn is_host(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}

impl Adapter {
    /// Reads a manifest.
    ///
    /// # Errors
    ///
    /// Any difference from its shape, `unavailable_isolation` or `operation`.
    pub fn read(json: &Json) -> Result<Adapter> {
        let node = Node::new(json);
        node.format(ADAPTER)?;
        node.only(&[
            "destinations",
            "format",
            "isolation",
            "name",
            "operations",
            "secrets",
            "targets",
            "version",
        ])?;
        isolation(&node)?;
        let targets = keyed(
            node.need("targets")?,
            |name| TARGETS.contains(&name),
            "a system such as windows-x86_64",
            target,
        )?;
        let operations = keyed(
            node.need("operations")?,
            names::is_name,
            names::NAME,
            operation,
        )?;
        for (member, empty) in [
            ("targets", targets.is_empty()),
            ("operations", operations.is_empty()),
        ] {
            if empty {
                return Err(node
                    .need(member)?
                    .wrong("an object with at least one member"));
            }
        }
        for (name, o) in &operations {
            let at = node.need("operations")?.need(name)?.at;
            check_operation(name, o, &operations, at)?;
        }
        Ok(Adapter {
            name: node
                .need("name")?
                .shaped(is_adapter, "a dotted name that starts with adapters.")?
                .to_owned(),
            version: version(&node)?,
            targets,
            operations,
            destinations: destinations(node.need("destinations")?)?,
            secrets: secrets(node.need("secrets")?)?,
            digest: digest(ADAPTER, json),
        })
    }
}

fn target(node: &Node) -> Result<Target> {
    node.only(&["bytes", "digest"])?;
    Ok(Target {
        bytes: node.need("bytes")?.count(1, MAX_INT)?,
        digest: digest_of(node.need("digest")?)?,
    })
}

fn destinations(node: &Node) -> Result<Vec<Destination>> {
    let items = node.list()?;
    let read = items
        .iter()
        .map(|n| {
            n.only(&["company", "country", "host"])?;
            Ok(Destination {
                host: n
                    .need("host")?
                    .shaped(is_host, "a host name in small letters")?
                    .to_owned(),
                company: n.need("company")?.filled()?.to_owned(),
                country: country(n)?,
            })
        })
        .collect::<Result<_>>()?;
    let texts: Vec<_> = items
        .iter()
        .map(|n| (n.to_json().to_canonical(), n.at))
        .collect();
    sorted(texts.iter().map(|(text, at)| (text.as_str(), *at)))?;
    Ok(read)
}

pub(crate) fn country(node: &Node) -> Result<String> {
    node.need("country")?
        .shaped(is_country, "a country code of two capitals")
        .map(str::to_owned)
}

fn secrets(node: &Node) -> Result<Vec<String>> {
    let read: Vec<_> = node
        .list()?
        .iter()
        .map(|n| Ok((n.shaped(is_secret, "a name in capitals")?, n.at)))
        .collect::<Result<_>>()?;
    sorted(read.iter().copied())?;
    Ok(read.into_iter().map(|(name, _)| name.to_owned()).collect())
}

fn operation(node: &Node) -> Result<Operation> {
    node.only(&[
        "effect",
        "input_schema",
        "key",
        "output_bytes",
        "output_schema",
        "reconcile",
        "retry",
        "time_ms",
        "touches",
    ])?;
    let touches: Vec<_> = node
        .need("touches")?
        .list()?
        .iter()
        .map(|n| {
            n.one_of(&[("input", "input"), ("output", "output")])
                .map(|t| (t, n.at))
        })
        .collect::<Result<_>>()?;
    sorted(touches.iter().copied())?;
    let schema = |name| {
        let schema = node.need(name)?;
        schema.members()?;
        check_schema(schema)?;
        Ok::<_, Refusal>(schema.to_json())
    };
    Ok(Operation {
        effect: node.need("effect")?.one_of(&[
            ("read_only", Effect::ReadOnly),
            ("write", Effect::Write),
            ("irreversible", Effect::Irreversible),
        ])?,
        retry: node.need("retry")?.one_of(&[
            ("read_only", Retry::ReadOnly),
            ("idempotent", Retry::Idempotent),
            ("reconcilable", Retry::Reconcilable),
            ("non_retryable", Retry::NonRetryable),
        ])?,
        key: node.need("key")?.unless_null(Node::name)?,
        reconcile: node.need("reconcile")?.unless_null(Node::name)?,
        touches_input: touches.iter().any(|(t, _)| *t == "input"),
        touches_output: touches.iter().any(|(t, _)| *t == "output"),
        input_schema: schema("input_schema")?,
        output_schema: schema("output_schema")?,
        time_ms: node.need("time_ms")?.count(1, MAX_INT)?,
        output_bytes: node.need("output_bytes")?.count(1, MAX_INT)?,
    })
}

/// Holds a schema and those inside it to the words of LOCK-46.
fn check_schema(schema: &Node) -> Result<()> {
    let wrong = |at: At, message: &str| Refusal::new("adapter_schema", at, message);
    let Value::Object(members) = &schema.value else {
        return Err(wrong(schema.at, "Write an object as a schema."));
    };
    for (word, node) in members {
        let is_int = |least: i64| node.int(least, MAX_INT).is_ok();
        let fits = match (word.as_str(), &node.value) {
            ("type", Value::Text(name)) => TYPES.contains(&name.as_str()),
            ("properties", Value::Object(all)) => {
                all.values().try_for_each(check_schema)?;
                true
            }
            ("items", _) => {
                check_schema(node)?;
                true
            }
            ("required", Value::List(names)) => {
                names.iter().all(|one| matches!(one.value, Value::Text(_)))
            }
            ("enum", Value::List(values)) => !values.is_empty(),
            ("const", _) => !members.contains_key("enum"),
            ("additionalProperties", Value::Bool(_)) => true,
            ("minimum" | "maximum", _) => is_int(-MAX_INT),
            ("minLength" | "maxLength" | "minItems" | "maxItems", _) => is_int(0),
            ("title" | "description", Value::Text(_)) => true,
            _ => false,
        };
        if !fits {
            let message = "Use only the words of LOCK-46 with the values that it lists.";
            return Err(wrong(node.at, message).naming(word));
        }
    }
    Ok(())
}

fn has_property(schema: &Json, name: &str) -> bool {
    let Json::Object(schema) = schema else {
        return false;
    };
    matches!(schema.get("properties"), Some(Json::Object(all)) if all.contains_key(name))
}

fn check_operation(
    name: &str,
    o: &Operation,
    all: &BTreeMap<String, Operation>,
    at: At,
) -> Result<()> {
    let reads = o.effect == Effect::ReadOnly;
    let keyed = matches!(o.retry, Retry::Idempotent | Retry::Reconcilable);
    let known = |key: &String| has_property(&o.input_schema, key);
    let reader = |other: &String| {
        all.get(other)
            .is_some_and(|other| other.effect == Effect::ReadOnly)
    };
    let wrong = if reads != (o.retry == Retry::ReadOnly) {
        "set `retry` to read_only exactly when `effect` is read_only"
    } else if o.key.is_some() != keyed {
        "set `key` exactly when `retry` is idempotent or reconcilable"
    } else if o.key.as_ref().is_some_and(|key| !known(key)) {
        "let `key` name a property of `input_schema`"
    } else if o.reconcile.is_some() != (o.retry == Retry::Reconcilable) {
        "set `reconcile` exactly when `retry` is reconcilable"
    } else if o.reconcile.as_ref().is_some_and(|other| !reader(other)) {
        "let `reconcile` name a read_only operation of this manifest"
    } else if reads && o.touches_output {
        "remove `output` from `touches`, or let `effect` say that it writes"
    } else {
        return Ok(());
    };
    Err(Refusal::new(
        "operation",
        at,
        format!("In the operation `{name}`, {wrong}."),
    )
    .naming(name))
}
