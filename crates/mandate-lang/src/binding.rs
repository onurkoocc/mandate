//! The local binding of a package (LOCK-50 to LOCK-57).

use std::collections::BTreeMap;

use mandate_runtime::Json;

use crate::adapter::{country, is_secret};
use crate::canonical::{Digest, digest, digest_of};
use crate::ir::{At, DefinitionKind, Feature, Program};
use crate::lock::{Package, keyed};
use crate::node::{MAX_INT, Node, Result, sorted};
use crate::write::body_json;
use crate::{Refusal, names};

const BINDING: &str = "mandate/binding/1.0";

/// What a package needs from the computer it runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needs {
    /// K.
    pub package: Digest,
    /// Whether the program calls a model.
    pub model: bool,
    /// The names of the steps that call it, as [`model_steps`] gives them.
    pub steps: Vec<String>,
    /// The roles of the program, sorted.
    pub roles: Vec<String>,
    /// The secrets of each adapter that has some, sorted.
    pub secrets: BTreeMap<String, Vec<String>>,
}

impl Needs {
    /// What `package` needs, with the manifests of its adapters.
    #[must_use]
    pub fn of(package: &Package, adapters: &[crate::adapter::Adapter]) -> Needs {
        let program = &package.program;
        let role = |kind: &DefinitionKind| matches!(kind, DefinitionKind::Role { .. });
        Needs {
            package: package.package_digest.clone(),
            model: program.features.contains(&Feature::Infer),
            steps: model_steps(program),
            roles: program
                .defs
                .iter()
                .filter(|(_, d)| role(&d.kind))
                .map(|(name, _)| name.clone())
                .collect(),
            secrets: adapters
                .iter()
                .filter(|a| !a.secrets.is_empty())
                .map(|a| (a.name.clone(), a.secrets.clone()))
                .collect(),
        }
    }
}

/// The names that `let` gives to the steps that call a model, in the order of
/// the text (LOCK-57). Two branches may use one name.
#[must_use]
pub fn model_steps(program: &Program) -> Vec<String> {
    let mut out = Vec::new();
    for one in program.defs.values() {
        if let DefinitionKind::Workflow(workflow) = &one.kind {
            collect(&body_json(&workflow.body), &mut out);
        }
    }
    out
}

fn collect(json: &Json, out: &mut Vec<String>) {
    let members = match json {
        Json::Object(members) => members,
        Json::List(items) => {
            items.iter().for_each(|item| collect(item, out));
            return;
        }
        _ => return,
    };
    let is = |members: &BTreeMap<String, Json>, name: &str, word: &str| matches!(members.get(name), Some(Json::Text(text)) if text == word);
    if is(members, "do", "let")
        && let Some(Json::Object(value)) = members.get("value")
        && is(value, "fn", "infer_each")
        && let Some(Json::Text(name)) = members.get("name")
    {
        out.push(name.clone());
    }
    let order: &[&str] = if matches!(members.get("steps"), Some(Json::List(_))) {
        &["steps", "result"]
    } else if is(members, "op", "if") {
        &["cond", "then", "else"]
    } else {
        members.values().for_each(|value| collect(value, out));
        return;
    };
    for name in order {
        if let Some(value) = members.get(*name) {
            collect(value, out);
        }
    }
}

/// A binding that keeps every rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// K.
    pub package: Digest,
    /// The model, if the program calls one.
    pub model: Option<Model>,
    /// The models of single steps, by the name of the step.
    pub models_by_step: BTreeMap<String, Model>,
    /// The key ids of those who hold each role.
    pub roles: BTreeMap<String, Vec<Digest>>,
    /// For each adapter, its secret's name and the entry in this computer's
    /// safe.
    pub secrets: BTreeMap<String, BTreeMap<String, String>>,
    /// B.
    pub digest: Digest,
}

/// The model that a binding names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// The kind of service.
    pub provider: String,
    /// Its address.
    pub endpoint: String,
    /// The model's name.
    pub model: String,
    /// The most exact name of what answers.
    pub revision: Option<String>,
    /// The effort it is asked for.
    pub effort: Option<String>,
    /// The limit of one answer.
    pub max_output_tokens: u64,
    /// The entry in this computer's safe.
    pub secret: Option<String>,
    /// The company and the country the data goes to; `None` for a model on
    /// this computer.
    pub destination: Option<(String, String)>,
}

fn wrong(at: At, message: &str) -> Refusal {
    Refusal::new("binding", at, message)
}

impl Binding {
    /// Reads a binding for a package that needs `needs`.
    ///
    /// # Errors
    ///
    /// Any difference from its shape, `binding_package` or `binding`.
    pub fn read(json: &Json, needs: &Needs) -> Result<Binding> {
        let node = Node::new(json);
        node.format(BINDING)?;
        node.only(&[
            "format",
            "model",
            "models_by_step",
            "package",
            "roles",
            "secrets",
        ])?;
        let package = digest_of(node.need("package")?)?;
        if package != needs.package {
            return Err(Refusal::new(
                "binding_package",
                node.need("package")?.at,
                "Make a new binding for this package; this one belongs to another.",
            )
            .naming(package.as_str()));
        }
        let model = node.need("model")?.unless_null(model)?;
        if model.is_some() != needs.model {
            return Err(wrong(
                node.need("model")?.at,
                if needs.model {
                    "Name a model; the program calls one."
                } else {
                    "Set `model` to null; the program calls none."
                },
            ));
        }
        let models_by_step = match node.maybe("models_by_step")? {
            Some(node) => by_step(node, &needs.steps)?,
            None => BTreeMap::new(),
        };
        let roles = keyed(node.need("roles")?, names::is_name, names::NAME, holders)?;
        if !roles.keys().eq(&needs.roles) {
            return Err(wrong(
                node.need("roles")?.at,
                "Name exactly the roles of the program, each with those who hold it.",
            ));
        }
        let secrets = keyed(
            node.need("secrets")?,
            names::is_path,
            "the name of an adapter",
            entries,
        )?;
        let named: BTreeMap<String, Vec<String>> = secrets
            .iter()
            .map(|(adapter, all)| (adapter.clone(), all.keys().cloned().collect()))
            .collect();
        if named != needs.secrets {
            return Err(wrong(
                node.need("secrets")?.at,
                "Name exactly the adapters that need secrets, with all of their names.",
            ));
        }
        Ok(Binding {
            package,
            model,
            models_by_step,
            roles,
            secrets,
            digest: digest(BINDING, json),
        })
    }
}

fn by_step(node: &Node, steps: &[String]) -> Result<BTreeMap<String, Model>> {
    let models = keyed(node, names::is_name, names::NAME, model)?;
    let once = |name: &String| steps.iter().filter(|step| *step == name).count() == 1;
    if models.is_empty() || !models.keys().all(once) {
        return Err(wrong(
            node.at,
            "Name at least one step that calls a model, each by the name that its `let` gives it and that no other such step has.",
        ));
    }
    if models.len() == steps.len() {
        return Err(wrong(
            node.at,
            "Leave at least one step to `model`; no step would use it.",
        ));
    }
    Ok(models)
}

fn holders(node: &Node) -> Result<Vec<Digest>> {
    let keys: Vec<_> = node
        .list()?
        .iter()
        .map(|n| Ok((digest_of(n)?, n.at)))
        .collect::<Result<_>>()?;
    let in_order = sorted(keys.iter().map(|(key, at)| (key.as_str(), *at))).is_ok();
    if keys.is_empty() || !in_order {
        return Err(wrong(
            node.at,
            "Give the role at least one key id, sorted and each once.",
        ));
    }
    Ok(keys.into_iter().map(|(key, _)| key).collect())
}

fn entries(node: &Node) -> Result<BTreeMap<String, String>> {
    let entries = keyed(node, is_secret, "a name in capitals", |n| {
        n.filled().map(str::to_owned)
    })?;
    if entries.is_empty() {
        return Err(node.wrong("at least one secret"));
    }
    Ok(entries)
}

pub(crate) fn is_provider(text: &str) -> bool {
    crate::canonical::is_purpose(text)
}

fn model(node: &Node) -> Result<Model> {
    node.only(&[
        "destination",
        "effort",
        "endpoint",
        "max_output_tokens",
        "model",
        "provider",
        "revision",
        "secret",
    ])?;
    let filled = |n: &Node| n.filled().map(str::to_owned);
    let maybe = |name| node.need(name)?.unless_null(filled);
    let endpoint = node.need("endpoint")?;
    let local = is_local(endpoint.filled()?).ok_or_else(|| {
        wrong(
            endpoint.at,
            "Write an https address, or http on localhost, without a user name, a query or a fragment.",
        )
    })?;
    let destination = node.need("destination")?;
    if destination.is_null() != local {
        return Err(wrong(
            destination.at,
            if local {
                "Set `destination` to null; the model is on this computer."
            } else {
                "Name the company and the country that the data goes to."
            },
        ));
    }
    Ok(Model {
        provider: node
            .need("provider")?
            .shaped(is_provider, "a name of small letters, digits and _")?
            .to_owned(),
        endpoint: filled(endpoint)?,
        model: filled(node.need("model")?)?,
        revision: maybe("revision")?,
        effort: maybe("effort")?,
        max_output_tokens: node.need("max_output_tokens")?.count(1, MAX_INT)?,
        secret: maybe("secret")?,
        destination: destination.unless_null(|n| {
            n.only(&["company", "country"])?;
            Ok((filled(n.need("company")?)?, country(n)?))
        })?,
    })
}

/// Whether the address is of this computer, or `None` when it is not
/// accepted (LOCK-51).
fn is_local(address: &str) -> Option<bool> {
    let (scheme, rest) = address.split_once("://")?;
    if address
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
    {
        return None;
    }
    let authority = rest.split('/').next()?;
    let end = authority.rfind(']').map_or(0, |i| i.saturating_add(1));
    let (host, port) = match authority.get(end..)?.split_once(':') {
        Some((before, port)) => (
            authority.get(..end.saturating_add(before.len()))?,
            Some(port),
        ),
        None => (authority, None),
    };
    let digits = |port: &str| port.bytes().all(|b| b.is_ascii_digit());
    if port.is_some_and(|port| !digits(port) || port.parse::<u16>().is_err()) {
        return None;
    }
    let fits = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(inner) => inner.parse::<core::net::Ipv6Addr>().is_ok(),
        None => {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        }
    };
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    (fits && (scheme == "https" || (scheme == "http" && local))).then_some(local)
}
