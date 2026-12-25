use std::collections::BTreeMap;

use mandate_runtime::{Date, Dec, Fault, Json, Money, Month};

use crate::ir::{
    Arm, At, Body, Budget, Capability, CapabilityKind, Class, Criterion, Definition,
    DefinitionKind, EnumValue, Expr, ExprKind, Feature, Field, Method, Named, Param, Part, Place,
    Program, RecordItem, Rounding, Side, Spend, Step, StepKind, Type, UnaryOp, Use, Workflow,
};
use crate::node::{
    MAX_BYTES, MAX_DEPTH, MAX_INT, Node, Result, Value, depth, fault, sorted, too_deep, too_large,
    unsupported_feature,
};
use crate::refusal::shown;
use crate::write::{BINARY, FORMAT, capability};
use crate::{Refusal, characters, names};

pub(crate) const MAX_DEFINITIONS: usize = 256;

pub(crate) const CLASSES: [(&str, Class); 4] = [
    ("public", Class::Public),
    ("internal", Class::Internal),
    ("confidential", Class::Confidential),
    ("restricted", Class::Restricted),
];
pub(crate) const MODEL_CLASSES: [(&str, Class); 3] = [
    ("public", Class::Public),
    ("internal", Class::Internal),
    ("confidential", Class::Confidential),
];
pub(crate) const PLACES: [(&str, Place); 2] = [("File", Place::File), ("Folder", Place::Folder)];
pub(crate) const MODES: [(&str, Rounding); 3] = [
    ("down", Rounding::Down),
    ("half_even", Rounding::HalfEven),
    ("half_up", Rounding::HalfUp),
];
pub(crate) const KEPT_KINDS: [(&str, &str); 7] = [
    ("agent", "agent"),
    ("connector", "http_connector"),
    ("effect", "effect"),
    ("query", "sql_query"),
    ("rule", "learned_rule"),
    ("schedule", "schedule"),
    ("wasm", "wasm_step"),
];
const KEPT_FEATURES: [&str; 12] = [
    "http_connector",
    "schedule",
    "sql_query",
    "learned_rule",
    "wasm_step",
    "agent",
    "effect",
    "blind_reread",
    "role_escalation",
    "parallel",
    "module_export",
    "adapter_operation",
];

/// Reads a program from the bytes of its IR.
///
/// # Errors
///
/// The first rule of shape, name, order, size, depth, character or literal
/// that it breaks.
pub fn read_ir(bytes: &[u8]) -> Result<Program> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large("A program"));
    }
    read_json(&json(bytes)?)
}

/// The refusal of unreadable JSON has a byte offset; every later one has the
/// number of the value, as [`crate::place::in_json`] counts them.
pub(crate) fn json(bytes: &[u8]) -> Result<Json> {
    Json::read_located(bytes)
        .map_err(|(f, offset)| fault(f, At(u32::try_from(offset).unwrap_or(u32::MAX))))
}

pub(crate) fn read_json(json: &Json) -> Result<Program> {
    read_node(json, &Node::new(json))
}

pub(crate) fn read_node(json: &Json, node: &Node) -> Result<Program> {
    if depth(json) > MAX_DEPTH {
        return Err(too_deep(node.at));
    }
    node.format(FORMAT)?;
    if let Some(Node {
        value: Value::List(items),
        ..
    }) = node.maybe("features")?
    {
        for item in items {
            feature(item)?;
        }
    }
    node.only(&["defs", "features", "format", "module", "uses", "version"])?;
    let features = items(node.need("features")?, feature)?;
    sorted(
        features
            .iter()
            .zip(node.need("features")?.list()?)
            .map(|(x, n)| (crate::write::feature_name(*x), n.at)),
    )?;
    let uses = items(node.need("uses")?, one_use)?;
    sorted(uses.iter().map(|u| (u.from.as_str(), u.at)))?;
    let defs = node.need("defs")?;
    if defs.members()?.len() > MAX_DEFINITIONS {
        return Err(too_many_definitions(defs.at));
    }
    Ok(Program {
        module: node
            .need("module")?
            .shaped(names::is_path, names::PATH)?
            .to_owned(),
        version: node
            .need("version")?
            .shaped(names::is_version, names::VERSION)?
            .to_owned(),
        features,
        uses,
        defs: defs
            .members()?
            .iter()
            .map(|(name, d)| Ok((name.clone(), definition(name, d)?)))
            .collect::<Result<_>>()?,
    })
}

pub(crate) fn too_many_definitions(at: At) -> Refusal {
    Refusal::new(
        "too_many_definitions",
        at,
        "A program must not have more than 256 definitions.",
    )
}

fn items<T>(node: &Node, read: impl Fn(&Node) -> Result<T>) -> Result<Vec<T>> {
    node.list()?.iter().map(read).collect()
}

fn filled<T>(node: &Node, read: impl Fn(&Node) -> Result<T>) -> Result<Vec<T>> {
    node.filled_list()?.iter().map(read).collect()
}

fn feature(node: &Node) -> Result<Feature> {
    match node.text()? {
        "approve" => Ok(Feature::Approve),
        "ask" => Ok(Feature::Ask),
        "infer" => Ok(Feature::Infer),
        other if KEPT_FEATURES.contains(&other) => Err(unsupported_feature(other, node.at)),
        other => Err(Refusal::new(
            "unsupported_feature",
            node.at,
            format!(
                "This version does not know the feature `{}`; it has approve, ask and infer.",
                shown(other)
            ),
        )
        .naming(other)),
    }
}

fn named(node: &Node) -> Result<Named> {
    Ok(Named {
        at: node.at,
        name: node.name()?,
    })
}

fn one_use(node: &Node) -> Result<Use> {
    node.only(&["from", "names"])?;
    let names = filled(node.need("names")?, named)?;
    sorted(names.iter().map(|n| (n.name.as_str(), n.at)))?;
    Ok(Use {
        at: node.at,
        from: node
            .need("from")?
            .shaped(names::is_path, names::PATH)?
            .to_owned(),
        names,
    })
}

fn plain(node: &Node) -> Result<String> {
    let text = node.text()?;
    match characters::refused(text) {
        Some((_, c)) => Err(characters::text_control(c, node.at)),
        None => Ok(text.to_owned()),
    }
}

fn label(node: &Node) -> Result<String> {
    if node.filled()?.trim().is_empty() {
        return Err(node.wrong("a text that is more than white space"));
    }
    plain(node)
}

pub(crate) fn check_definition_name(name: &str, kind: &DefinitionKind, at: At) -> Result<()> {
    let (fits, expected) = match kind {
        DefinitionKind::Record { .. }
        | DefinitionKind::Enum { .. }
        | DefinitionKind::Contract { .. }
        | DefinitionKind::Workflow(_) => (names::is_type_name(name), names::TYPE_NAME),
        DefinitionKind::Const { .. } => (names::is_value_name(name), names::VALUE_NAME),
        _ => (names::is_name(name), names::NAME),
    };
    if fits {
        Ok(())
    } else {
        Err(Refusal::new(
            "wrong_shape",
            at,
            format!(
                "Rename the definition `{}`; this kind takes {expected}.",
                shown(name)
            ),
        )
        .naming(name))
    }
}

fn definition(name: &str, node: &Node) -> Result<Definition> {
    let kind = node.tag("kind")?;
    if let Some((_, feature)) = KEPT_KINDS.iter().find(|(k, _)| *k == kind) {
        return Err(unsupported_feature(feature, node.at));
    }
    let only = |known: &[&str]| node.only_or_kept(known, &[("export", "module_export")]);
    let params = || items(node.need("params")?, param);
    let kind = match kind {
        "role" => {
            node.only_or_kept(
                &["kind", "label"],
                &[("export", "module_export"), ("escalate", "role_escalation")],
            )?;
            DefinitionKind::Role {
                label: label(node.need("label")?)?,
            }
        }
        "input" => {
            only(&["class", "kind", "label", "type"])?;
            DefinitionKind::Input {
                place: node.need("type")?.one_of(&PLACES)?,
                label: label(node.need("label")?)?,
                class: node.need("class")?.one_of(&CLASSES)?,
            }
        }
        "output" => {
            only(&["kind", "label", "type"])?;
            node.need("type")?.one_of(&[("Folder", ())])?;
            DefinitionKind::Output {
                label: label(node.need("label")?)?,
            }
        }
        "record" => {
            only(&["fields", "kind"])?;
            DefinitionKind::Record {
                fields: filled(node.need("fields")?, field)?,
            }
        }
        "enum" => {
            only(&["kind", "values"])?;
            DefinitionKind::Enum {
                values: filled(node.need("values")?, enum_value)?,
            }
        }
        "const" => {
            only(&["kind", "type", "value"])?;
            DefinitionKind::Const {
                ty: type_of(node.need("type")?)?,
                value: expr(node.need("value")?)?,
            }
        }
        "contract" => {
            only(&["accept", "kind", "params"])?;
            DefinitionKind::Contract {
                params: params()?,
                accept: filled(node.need("accept")?, criterion)?,
            }
        }
        "fn" => {
            only(&["body", "kind", "params", "returns"])?;
            DefinitionKind::Fn {
                params: params()?,
                returns: type_of(node.need("returns")?)?,
                body: body(node.need("body")?)?,
            }
        }
        "workflow" => {
            only(&[
                "body", "budget", "caps", "kind", "owner", "params", "returns",
            ])?;
            DefinitionKind::Workflow(Workflow {
                params: params()?,
                returns: type_of(node.need("returns")?)?,
                owner: named(node.need("owner")?)?,
                caps: caps(node.need("caps")?)?,
                budget: budget(node.need("budget")?)?,
                body: body(node.need("body")?)?,
            })
        }
        other => {
            return Err(unknown(
                "unknown_kind",
                node,
                other,
                "kind of definition",
                "role, input, output, record, enum, const, contract, fn and workflow",
            ));
        }
    };
    check_definition_name(name, &kind, node.at)?;
    Ok(Definition { at: node.at, kind })
}

fn unknown(reason: &'static str, node: &Node, name: &str, what: &str, known: &str) -> Refusal {
    Refusal::new(
        reason,
        node.at,
        format!("There is no {what} `{}`; use one of {known}.", shown(name)),
    )
    .naming(name)
}

fn optional<T>(node: &Node, name: &str, read: impl Fn(&Node) -> Result<T>) -> Result<Option<T>> {
    node.maybe(name)?.map(read).transpose()
}

fn field(node: &Node) -> Result<Field> {
    node.only(&[
        "currency_label",
        "label",
        "name",
        "other_currency_labels",
        "other_labels",
        "type",
        "where",
    ])?;
    let others = |name| {
        let labels = optional(node, name, |list| filled(list, label))?;
        Ok(labels.unwrap_or_default())
    };
    Ok(Field {
        at: node.at,
        name: node.need("name")?.name()?,
        ty: type_of(node.need("type")?)?,
        label: optional(node, "label", label)?,
        other_labels: others("other_labels")?,
        currency_label: optional(node, "currency_label", label)?,
        other_currency_labels: others("other_currency_labels")?,
        condition: optional(node, "where", expr)?,
    })
}

fn enum_value(node: &Node) -> Result<EnumValue> {
    node.only(&["label", "name"])?;
    Ok(EnumValue {
        at: node.at,
        name: node.need("name")?.name()?,
        label: optional(node, "label", label)?,
    })
}

fn param(node: &Node) -> Result<Param> {
    node.only(&["name", "type"])?;
    Ok(Param {
        at: node.at,
        name: node.need("name")?.name()?,
        ty: type_of(node.need("type")?)?,
    })
}

fn criterion(node: &Node) -> Result<Criterion> {
    node.only(&["by", "label", "name"])?;
    let by = node.need("by")?;
    let method = match by.tag("method")? {
        "static" => {
            by.only(&["method", "test"])?;
            Method::Static {
                test: expr(by.need("test")?)?,
            }
        }
        "human" => {
            by.only(&["method", "role"])?;
            Method::Human {
                role: named(by.need("role")?)?,
            }
        }
        "reread" => return Err(unsupported_feature("blind_reread", by.at)),
        other => {
            return Err(unknown(
                "unknown_method",
                by,
                other,
                "method of a criterion",
                "static and human",
            ));
        }
    };
    Ok(Criterion {
        at: node.at,
        name: node.need("name")?.name()?,
        label: label(node.need("label")?)?,
        by: method,
    })
}

fn caps(node: &Node) -> Result<Vec<Capability>> {
    let caps = items(node, one_cap)?;
    sorted_caps(&caps)?;
    Ok(caps)
}

pub(crate) fn sorted_caps(caps: &[Capability]) -> Result<()> {
    let texts: Vec<_> = caps
        .iter()
        .map(|c| (capability(c).to_canonical(), c.at))
        .collect();
    sorted(texts.iter().map(|(text, at)| (text.as_str(), *at)))
}

fn one_cap(node: &Node) -> Result<Capability> {
    let place = || {
        node.only(&["cap", "place"])?;
        node.need("place")?.name()
    };
    let kind = match node.tag("cap")? {
        "fs.read" => CapabilityKind::Read { place: place()? },
        "fs.write_new" => CapabilityKind::WriteNew { place: place()? },
        "model.infer" => {
            node.only(&["cap", "max_class"])?;
            CapabilityKind::Infer {
                max_class: node.need("max_class")?.one_of(&MODEL_CLASSES)?,
            }
        }
        other => return Err(unknown_capability(node.at, other)),
    };
    Ok(Capability { at: node.at, kind })
}

pub(crate) fn unknown_capability(at: At, name: &str) -> Refusal {
    Refusal::new(
        "unknown_capability",
        at,
        format!(
            "There is no capability `{}`; use fs.read, fs.write_new or model.infer.",
            shown(name)
        ),
    )
    .naming(name)
}

fn budget(node: &Node) -> Result<Budget> {
    node.only_or_kept(
        &["asks", "spend", "time_minutes", "tokens"],
        &[("parallel", "parallel")],
    )?;
    let count = |n: &Node| n.count(1, MAX_INT);
    let spend = |n: &Node| {
        n.only(&["amount", "currency"])?;
        money(n).and_then(|(amount, currency)| spend(n.need("amount")?.at, amount, currency))
    };
    Ok(Budget {
        at: node.at,
        time_minutes: count(node.need("time_minutes")?)?,
        tokens: optional(node, "tokens", count)?,
        spend: optional(node, "spend", spend)?,
        asks: optional(node, "asks", count)?,
    })
}

pub(crate) fn spend(at: At, amount: String, currency: String) -> Result<Spend> {
    if amount == "0" {
        return Err(Refusal::new(
            "wrong_shape",
            at,
            "Write a limit for `spend` that is more than zero.",
        ));
    }
    Ok(Spend { amount, currency })
}

fn type_of(node: &Node) -> Result<Type> {
    node.only(&["args", "currency", "name"])?;
    Ok(Type {
        at: node.at,
        name: node.need("name")?.type_name()?,
        currency: optional(node, "currency", currency)?,
        args: optional(node, "args", |args| filled(args, type_of))?.unwrap_or_default(),
    })
}

fn currency(node: &Node) -> Result<String> {
    literal(node.at, node.text()?, |t| {
        mandate_runtime::Currency::parse(t).map(|_| ())
    })
}

pub(crate) fn literal(
    at: At,
    text: &str,
    check: impl Fn(&str) -> std::result::Result<(), Fault>,
) -> Result<String> {
    check(text).map_err(|f| fault(f, at).naming(text))?;
    Ok(text.to_owned())
}

fn negative(at: At) -> Refusal {
    Refusal::new(
        "negative_literal",
        at,
        "A literal must not be negative; write a `unary` node with `-` around the positive number.",
    )
}

fn decimal(node: &Node) -> Result<String> {
    let text = node.text()?;
    let value = Dec::parse(text).map_err(|f| fault(f, node.at).naming(text))?;
    if value.is_negative() {
        return Err(negative(node.at));
    }
    Ok(text.to_owned())
}

fn money(node: &Node) -> Result<(String, String)> {
    let amount = node.need("amount")?;
    let currency = currency(node.need("currency")?)?;
    let written = decimal(amount)?;
    literal(amount.at, &written, |t| {
        Money::parse(t, &currency).map(|_| ())
    })
    .map(|amount| (amount, currency))
}

fn body(node: &Node) -> Result<Body> {
    node.only(&["result", "steps"])?;
    Ok(Body {
        steps: items(node.need("steps")?, step)?,
        result: Box::new(expr(node.need("result")?)?),
    })
}

fn step(node: &Node) -> Result<Step> {
    let value = || expr(node.need("value")?);
    let kind = match node.tag("do")? {
        "let" => {
            node.only(&["do", "name", "value"])?;
            StepKind::Let {
                name: node.need("name")?.name()?,
                value: value()?,
            }
        }
        "verify" => {
            node.only(&["do", "value"])?;
            let value = value()?;
            if !matches!(value.kind, ExprKind::Verify { .. }) {
                return Err(node.wrong("a `verify` expression as the value of this step"));
            }
            StepKind::Verify { value }
        }
        "write" => {
            node.only(&["do", "value"])?;
            let value = value()?;
            if !matches!(&value.kind, ExprKind::Call { name, .. } if crate::library::writes(name)) {
                return Err(node.wrong("a call of a function that writes a file"));
            }
            StepKind::Write { value }
        }
        "ignore" => {
            node.only(&["do", "reason", "value"])?;
            StepKind::Ignore {
                value: value()?,
                reason: label(node.need("reason")?)?,
            }
        }
        "stop_if" => {
            node.only(&["cond", "do", "reason"])?;
            StepKind::StopIf {
                cond: expr(node.need("cond")?)?,
                reason: message(node.need("reason")?)?,
            }
        }
        other => {
            return Err(unknown(
                "unknown_step",
                node,
                other,
                "step",
                "let, verify, write, ignore and stop_if",
            ));
        }
    };
    Ok(Step { at: node.at, kind })
}

fn message(node: &Node) -> Result<Expr> {
    let e = expr(node)?;
    if matches!(e.kind, ExprKind::Text(_) | ExprKind::Template(_)) {
        Ok(e)
    } else {
        Err(node.wrong("a `text` or a `template`"))
    }
}

/// Whether an expression stands only as an argument of a call.
pub(crate) fn is_argument_only(e: &ExprKind) -> bool {
    matches!(
        e,
        ExprKind::Lambda { .. }
            | ExprKind::Type(_)
            | ExprKind::Contract(_)
            | ExprKind::Rounding(_)
            | ExprKind::Side(_)
    )
}

pub(crate) fn wrong_place(at: At) -> Refusal {
    Refusal::new(
        "wrong_place",
        at,
        "Put a value here; a function value, a type, a contract, a side or a rounding mode stands only as an argument of a call.",
    )
}

fn expr(node: &Node) -> Result<Expr> {
    let e = argument(node)?;
    if is_argument_only(&e.kind) {
        return Err(wrong_place(e.at));
    }
    Ok(e)
}

fn boxed(node: &Node, name: &str) -> Result<Box<Expr>> {
    expr(node.need(name)?).map(Box::new)
}

fn argument(node: &Node) -> Result<Expr> {
    let value = || node.need("value");
    let op = node.tag("op")?;
    let kind = match op {
        "bool" => {
            node.only(&["op", "value"])?;
            match value()?.value {
                Value::Bool(b) => ExprKind::Bool(b),
                _ => return Err(value()?.wrong("true or false")),
            }
        }
        "int" => {
            node.only(&["op", "value"])?;
            match value()?.value {
                Value::Int(n) if n < 0 => return Err(negative(node.at)),
                _ => ExprKind::Int(value()?.count(0, MAX_INT)?),
            }
        }
        "dec" => {
            node.only(&["op", "value"])?;
            ExprKind::Dec(decimal(value()?)?)
        }
        "text" => {
            node.only(&["op", "value"])?;
            ExprKind::Text(plain(value()?)?)
        }
        "date" => {
            node.only(&["op", "value"])?;
            ExprKind::Date(literal(value()?.at, value()?.text()?, |t| {
                Date::parse(t).map(|_| ())
            })?)
        }
        "month" => {
            node.only(&["op", "value"])?;
            ExprKind::Month(literal(value()?.at, value()?.text()?, |t| {
                Month::parse(t).map(|_| ())
            })?)
        }
        "some" => {
            node.only(&["op", "value"])?;
            ExprKind::Some(boxed(node, "value")?)
        }
        "none" => {
            node.only(&["op"])?;
            ExprKind::None
        }
        "money" => {
            node.only(&["amount", "currency", "op"])?;
            let (amount, currency) = money(node)?;
            ExprKind::Money { amount, currency }
        }
        "currency" => {
            node.only(&["code", "op"])?;
            ExprKind::Currency(currency(node.need("code")?)?)
        }
        "template" => {
            node.only(&["op", "parts"])?;
            ExprKind::Template(parts(node.need("parts")?)?)
        }
        "enum" => {
            node.only(&["op", "type", "value"])?;
            ExprKind::Enum {
                ty: node.need("type")?.type_name()?,
                value: value()?.name()?,
            }
        }
        "name" => {
            node.only(&["name", "op"])?;
            ExprKind::Name(
                node.need("name")?
                    .shaped(names::is_value_name, names::VALUE_NAME)?
                    .to_owned(),
            )
        }
        "list" => {
            node.only(&["items", "op"])?;
            ExprKind::List(items(node.need("items")?, expr)?)
        }
        "record" => {
            node.only(&["fields", "op", "type"])?;
            ExprKind::Record {
                ty: optional(node, "type", Node::type_name)?,
                fields: filled(node.need("fields")?, record_item)?,
            }
        }
        "field" => {
            node.only(&["name", "of", "op"])?;
            ExprKind::Field {
                of: boxed(node, "of")?,
                name: node.need("name")?.name()?,
            }
        }
        "unary" => {
            node.only(&["fn", "op", "value"])?;
            ExprKind::Unary {
                op: node
                    .need("fn")?
                    .one_of(&[("-", UnaryOp::Minus), ("not", UnaryOp::Not)])?,
                value: boxed(node, "value")?,
            }
        }
        "binary" => {
            node.only(&["fn", "left", "op", "right"])?;
            ExprKind::Binary {
                op: node.need("fn")?.one_of(&BINARY)?,
                left: boxed(node, "left")?,
                right: boxed(node, "right")?,
            }
        }
        "if" => {
            node.only(&["cond", "else", "op", "then"])?;
            ExprKind::If {
                cond: boxed(node, "cond")?,
                then: body(node.need("then")?)?,
                otherwise: body(node.need("else")?)?,
            }
        }
        "switch" => {
            node.only(&["arms", "on", "op"])?;
            ExprKind::Switch {
                on: boxed(node, "on")?,
                arms: filled(node.need("arms")?, arm)?,
            }
        }
        "stop" => {
            node.only(&["op", "reason"])?;
            ExprKind::Stop {
                reason: Box::new(message(node.need("reason")?)?),
            }
        }
        "verify" => {
            node.only(&["against", "args", "op", "value"])?;
            ExprKind::Verify {
                value: boxed(node, "value")?,
                against: node.need("against")?.type_name()?,
                args: filled(node.need("args")?, expr)?,
            }
        }
        "call" => call(node)?,
        "lambda" => {
            node.only(&["body", "op", "params"])?;
            ExprKind::Lambda {
                params: filled(node.need("params")?, named)?,
                body: boxed(node, "body")?,
            }
        }
        "type" => {
            node.only(&["op", "type"])?;
            ExprKind::Type(type_of(node.need("type")?)?)
        }
        "contract" => {
            node.only(&["name", "op"])?;
            ExprKind::Contract(node.need("name")?.type_name()?)
        }
        "rounding" => {
            node.only(&["mode", "op"])?;
            ExprKind::Rounding(node.need("mode")?.one_of(&MODES)?)
        }
        "side" => {
            node.only(&["op", "side"])?;
            ExprKind::Side(node.need("side")?.one_of(&[("left", Side::Left)])?)
        }
        other => {
            return Err(Refusal::new(
                "unknown_op",
                node.at,
                format!("There is no expression `{}` in IR 1.0; use an `op` of the table in spec/v1/ir.md.", shown(other)),
            )
            .naming(other));
        }
    };
    Ok(Expr { at: node.at, kind })
}

fn parts(node: &Node) -> Result<Vec<Part>> {
    let form = |at, message: &str| Err(Refusal::new("template_form", at, message));
    let mut parts: Vec<Part> = Vec::new();
    for item in node.filled_list()? {
        parts.push(if matches!(item.value, Value::Text(_)) {
            let text = plain(item)?;
            if text.is_empty() {
                return form(item.at, "Leave out the empty text of this template.");
            }
            if matches!(parts.last(), Some(Part::Text(_))) {
                return form(item.at, "Join this text with the text before it.");
            }
            Part::Text(text)
        } else {
            Part::Expr(expr(item)?)
        });
    }
    if parts.iter().any(|p| matches!(p, Part::Expr(_))) {
        Ok(parts)
    } else {
        form(
            node.at,
            "Write a `text` node; a template needs at least one expression.",
        )
    }
}

fn record_item(node: &Node) -> Result<RecordItem> {
    if let Some(spread) = node.maybe("spread")? {
        node.only(&["spread"])?;
        return expr(spread).map(RecordItem::Spread);
    }
    node.only(&["name", "value"])?;
    Ok(RecordItem::Field {
        at: node.at,
        name: node.need("name")?.name()?,
        value: expr(node.need("value")?)?,
    })
}

fn arm(node: &Node) -> Result<Arm> {
    node.only(&["bind", "case", "value"])?;
    Ok(Arm {
        at: node.at,
        case: node
            .need("case")?
            .shaped(is_case, "Some, None or the name of an enum value")?
            .to_owned(),
        bind: optional(node, "bind", named)?,
        value: expr(node.need("value")?)?,
    })
}

pub(crate) fn is_case(text: &str) -> bool {
    matches!(text, "Some" | "None") || names::is_name(text)
}

fn call(node: &Node) -> Result<ExprKind> {
    node.only(&["args", "fn", "named", "op"])?;
    let named = match node.maybe("named")? {
        None => BTreeMap::new(),
        Some(named) => {
            let members = named.members()?;
            if members.is_empty() {
                return Err(named.wrong("at least one named argument, or leave `named` out,"));
            }
            members
                .iter()
                .map(|(name, e)| {
                    if !names::is_name(name) {
                        return Err(e.wrong(names::NAME).naming(name));
                    }
                    Ok((name.clone(), argument(e)?))
                })
                .collect::<Result<_>>()?
        }
    };
    Ok(ExprKind::Call {
        name: node.need("fn")?.name()?,
        args: items(node.need("args")?, argument)?,
        named,
    })
}
