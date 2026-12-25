use mandate_runtime::Json;

use crate::canonical::{Digest, digest};
use crate::ir::{
    Arm, BinaryOp, Body, Budget, Capability, CapabilityKind, Class, Criterion, Definition,
    DefinitionKind, EnumValue, Expr, ExprKind, Feature, Field, Method, Param, Part, Place, Program,
    RecordItem, Rounding, Side, Step, StepKind, Type, UnaryOp, Use, Workflow,
};

pub(crate) const FORMAT: &str = "mandate/program/1.0";

pub(crate) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn text(value: &str) -> Json {
    Json::Text(value.to_owned())
}

fn number(value: u64) -> Json {
    Json::Number(value.to_string())
}

fn list<T>(items: &[T], item: impl Fn(&T) -> Json) -> Json {
    Json::List(items.iter().map(item).collect())
}

fn with(mut json: Json, name: &str, value: Option<Json>) -> Json {
    if let (Json::Object(members), Some(value)) = (&mut json, value) {
        members.insert(name.to_owned(), value);
    }
    json
}

/// The IR document of a program.
#[must_use]
pub fn to_json(program: &Program) -> Json {
    let defs = program
        .defs
        .iter()
        .map(|(name, d)| (name.clone(), definition(d)))
        .collect();
    object([
        ("format", text(FORMAT)),
        ("module", text(&program.module)),
        ("version", text(&program.version)),
        (
            "features",
            list(&program.features, |x| text(feature_name(*x))),
        ),
        ("uses", list(&program.uses, one_use)),
        ("defs", Json::Object(defs)),
    ])
}

/// The program digest P (IR-2).
#[must_use]
pub fn program_digest(program: &Program) -> Digest {
    digest(FORMAT, &to_json(program))
}

/// The digest of one definition (IR-2).
#[must_use]
pub fn definition_digest(name: &str, d: &Definition) -> Digest {
    const DEFINITION: &str = "mandate/definition/1.0";
    let document = object([
        ("format", text(DEFINITION)),
        ("name", text(name)),
        ("definition", definition(d)),
    ]);
    digest(DEFINITION, &document)
}

pub(crate) fn feature_name(feature: Feature) -> &'static str {
    match feature {
        Feature::Approve => "approve",
        Feature::Ask => "ask",
        Feature::Infer => "infer",
    }
}

fn one_use(u: &Use) -> Json {
    object([
        ("from", text(&u.from)),
        ("names", list(&u.names, |n| text(&n.name))),
    ])
}

fn definition(d: &Definition) -> Json {
    match &d.kind {
        DefinitionKind::Role { label } => object([("kind", text("role")), ("label", text(label))]),
        DefinitionKind::Input {
            place,
            label,
            class,
        } => object([
            ("kind", text("input")),
            ("type", text(place_name(*place))),
            ("label", text(label)),
            ("class", text(class_name(*class))),
        ]),
        DefinitionKind::Output { label } => object([
            ("kind", text("output")),
            ("type", text(place_name(Place::Folder))),
            ("label", text(label)),
        ]),
        DefinitionKind::Record { fields } => {
            object([("kind", text("record")), ("fields", list(fields, field))])
        }
        DefinitionKind::Enum { values } => {
            object([("kind", text("enum")), ("values", list(values, enum_value))])
        }
        DefinitionKind::Const { ty, value } => object([
            ("kind", text("const")),
            ("type", type_json(ty)),
            ("value", expr(value)),
        ]),
        DefinitionKind::Contract { params, accept } => object([
            ("kind", text("contract")),
            ("params", list(params, param)),
            ("accept", list(accept, criterion)),
        ]),
        DefinitionKind::Fn {
            params,
            returns,
            body,
        } => object([
            ("kind", text("fn")),
            ("params", list(params, param)),
            ("returns", type_json(returns)),
            ("body", body_json(body)),
        ]),
        DefinitionKind::Workflow(w) => workflow(w),
    }
}

pub(crate) fn place_name(place: Place) -> &'static str {
    match place {
        Place::File => "File",
        Place::Folder => "Folder",
    }
}

pub(crate) fn class_name(class: Class) -> &'static str {
    match class {
        Class::Public => "public",
        Class::Internal => "internal",
        Class::Confidential => "confidential",
        Class::Restricted => "restricted",
    }
}

fn field(f: &Field) -> Json {
    let json = object([("name", text(&f.name)), ("type", type_json(&f.ty))]);
    let others = |labels: &[String]| {
        let labels: Vec<_> = labels.iter().map(|label| text(label)).collect();
        (!labels.is_empty()).then_some(Json::List(labels))
    };
    let json = with(json, "label", f.label.as_deref().map(text));
    let json = with(json, "other_labels", others(&f.other_labels));
    let json = with(
        json,
        "currency_label",
        f.currency_label.as_deref().map(text),
    );
    let json = with(
        json,
        "other_currency_labels",
        others(&f.other_currency_labels),
    );
    with(json, "where", f.condition.as_ref().map(expr))
}

fn enum_value(v: &EnumValue) -> Json {
    with(
        object([("name", text(&v.name))]),
        "label",
        v.label.as_deref().map(text),
    )
}

fn param(p: &Param) -> Json {
    object([("name", text(&p.name)), ("type", type_json(&p.ty))])
}

fn criterion(c: &Criterion) -> Json {
    let by = match &c.by {
        Method::Static { test } => object([("method", text("static")), ("test", expr(test))]),
        Method::Human { role } => object([("method", text("human")), ("role", text(&role.name))]),
    };
    object([
        ("name", text(&c.name)),
        ("label", text(&c.label)),
        ("by", by),
    ])
}

fn workflow(w: &Workflow) -> Json {
    object([
        ("kind", text("workflow")),
        ("params", list(&w.params, param)),
        ("returns", type_json(&w.returns)),
        ("owner", text(&w.owner.name)),
        ("caps", list(&w.caps, capability)),
        ("budget", budget(&w.budget)),
        ("body", body_json(&w.body)),
    ])
}

pub(crate) fn capability(c: &Capability) -> Json {
    match &c.kind {
        CapabilityKind::Read { place } => {
            object([("cap", text("fs.read")), ("place", text(place))])
        }
        CapabilityKind::WriteNew { place } => {
            object([("cap", text("fs.write_new")), ("place", text(place))])
        }
        CapabilityKind::Infer { max_class } => object([
            ("cap", text("model.infer")),
            ("max_class", text(class_name(*max_class))),
        ]),
    }
}

fn budget(b: &Budget) -> Json {
    let json = object([("time_minutes", number(b.time_minutes))]);
    let json = with(json, "tokens", b.tokens.map(number));
    let spend = b
        .spend
        .as_ref()
        .map(|s| object([("amount", text(&s.amount)), ("currency", text(&s.currency))]));
    let json = with(json, "spend", spend);
    with(json, "asks", b.asks.map(number))
}

fn type_json(t: &Type) -> Json {
    let json = object([("name", text(&t.name))]);
    let json = with(json, "currency", t.currency.as_deref().map(text));
    let args = (!t.args.is_empty()).then(|| list(&t.args, type_json));
    with(json, "args", args)
}

pub(crate) fn body_json(b: &Body) -> Json {
    object([("steps", list(&b.steps, step)), ("result", expr(&b.result))])
}

fn step(s: &Step) -> Json {
    match &s.kind {
        StepKind::Let { name, value } => object([
            ("do", text("let")),
            ("name", text(name)),
            ("value", expr(value)),
        ]),
        StepKind::Verify { value } => object([("do", text("verify")), ("value", expr(value))]),
        StepKind::Write { value } => object([("do", text("write")), ("value", expr(value))]),
        StepKind::Ignore { value, reason } => object([
            ("do", text("ignore")),
            ("value", expr(value)),
            ("reason", text(reason)),
        ]),
        StepKind::StopIf { cond, reason } => object([
            ("do", text("stop_if")),
            ("cond", expr(cond)),
            ("reason", expr(reason)),
        ]),
    }
}

/// The IR of one expression, whose canonical text IR-99 compares.
#[must_use]
pub fn expr(e: &Expr) -> Json {
    let op = |name| ("op", text(name));
    let value = |name, v: Json| object([op(name), ("value", v)]);
    match &e.kind {
        ExprKind::Bool(b) => value("bool", Json::Bool(*b)),
        ExprKind::Int(n) => value("int", number(*n)),
        ExprKind::Dec(d) => value("dec", text(d)),
        ExprKind::Text(t) => value("text", text(t)),
        ExprKind::Date(d) => value("date", text(d)),
        ExprKind::Month(m) => value("month", text(m)),
        ExprKind::Some(v) => value("some", expr(v)),
        ExprKind::Money { amount, currency } => object([
            op("money"),
            ("amount", text(amount)),
            ("currency", text(currency)),
        ]),
        ExprKind::Currency(code) => object([op("currency"), ("code", text(code))]),
        ExprKind::Template(parts) => object([
            op("template"),
            (
                "parts",
                list(parts, |part| match part {
                    Part::Text(t) => text(t),
                    Part::Expr(e) => expr(e),
                }),
            ),
        ]),
        ExprKind::None => object([op("none")]),
        ExprKind::Enum { ty, value } => {
            object([op("enum"), ("type", text(ty)), ("value", text(value))])
        }
        ExprKind::Name(name) => object([op("name"), ("name", text(name))]),
        ExprKind::List(items) => object([op("list"), ("items", list(items, expr))]),
        ExprKind::Record { ty, fields } => with(
            object([op("record"), ("fields", list(fields, record_item))]),
            "type",
            ty.as_deref().map(text),
        ),
        ExprKind::Field { of, name } => {
            object([op("field"), ("of", expr(of)), ("name", text(name))])
        }
        ExprKind::Unary { op: sign, value } => object([
            op("unary"),
            ("fn", text(unary_sign(*sign))),
            ("value", expr(value)),
        ]),
        ExprKind::Binary {
            op: sign,
            left,
            right,
        } => object([
            op("binary"),
            ("fn", text(binary_sign(*sign))),
            ("left", expr(left)),
            ("right", expr(right)),
        ]),
        ExprKind::If {
            cond,
            then,
            otherwise,
        } => object([
            op("if"),
            ("cond", expr(cond)),
            ("then", body_json(then)),
            ("else", body_json(otherwise)),
        ]),
        ExprKind::Switch { on, arms } => {
            object([op("switch"), ("on", expr(on)), ("arms", list(arms, arm))])
        }
        ExprKind::Stop { reason } => object([op("stop"), ("reason", expr(reason))]),
        ExprKind::Verify {
            value,
            against,
            args,
        } => object([
            op("verify"),
            ("value", expr(value)),
            ("against", text(against)),
            ("args", list(args, expr)),
        ]),
        ExprKind::Call { name, args, named } => {
            let named = (!named.is_empty())
                .then(|| Json::Object(named.iter().map(|(n, e)| (n.clone(), expr(e))).collect()));
            with(
                object([op("call"), ("fn", text(name)), ("args", list(args, expr))]),
                "named",
                named,
            )
        }
        ExprKind::Lambda { params, body } => object([
            op("lambda"),
            ("params", list(params, |p| text(&p.name))),
            ("body", expr(body)),
        ]),
        ExprKind::Type(ty) => object([op("type"), ("type", type_json(ty))]),
        ExprKind::Contract(name) => object([op("contract"), ("name", text(name))]),
        ExprKind::Rounding(mode) => object([op("rounding"), ("mode", text(rounding_name(*mode)))]),
        ExprKind::Side(Side::Left) => object([op("side"), ("side", text("left"))]),
    }
}

fn record_item(item: &RecordItem) -> Json {
    match item {
        RecordItem::Field { name, value, .. } => {
            object([("name", text(name)), ("value", expr(value))])
        }
        RecordItem::Spread(e) => object([("spread", expr(e))]),
    }
}

fn arm(a: &Arm) -> Json {
    with(
        object([("case", text(&a.case)), ("value", expr(&a.value))]),
        "bind",
        a.bind.as_ref().map(|b| text(&b.name)),
    )
}

pub(crate) fn unary_sign(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Minus => "-",
        UnaryOp::Not => "not",
    }
}

pub(crate) const BINARY: [(&str, BinaryOp); 12] = [
    ("+", BinaryOp::Add),
    ("-", BinaryOp::Subtract),
    ("*", BinaryOp::Multiply),
    ("==", BinaryOp::Equal),
    ("!=", BinaryOp::NotEqual),
    ("<", BinaryOp::Less),
    ("<=", BinaryOp::LessOrEqual),
    (">", BinaryOp::Greater),
    (">=", BinaryOp::GreaterOrEqual),
    ("in", BinaryOp::In),
    ("and", BinaryOp::And),
    ("or", BinaryOp::Or),
];

pub(crate) fn binary_sign(op: BinaryOp) -> &'static str {
    BINARY
        .iter()
        .find(|(_, x)| *x == op)
        .map_or("", |(sign, _)| *sign)
}

pub(crate) fn rounding_name(mode: Rounding) -> &'static str {
    match mode {
        Rounding::Down => "down",
        Rounding::HalfEven => "half_even",
        Rounding::HalfUp => "half_up",
    }
}
