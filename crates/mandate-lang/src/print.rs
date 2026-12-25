use mandate_runtime::Currency;

use crate::ir::{
    BinaryOp, Body, Capability, CapabilityKind, Criterion, Definition, DefinitionKind, Expr,
    ExprKind, Field, Method, Param, Part, Program, RecordItem, Side, Step, StepKind, Type, UnaryOp,
    Workflow,
};
use crate::parse::{MINUS, NOT, precedence};
use crate::write::{binary_sign, class_name, place_name, rounding_name};

const WIDTH: usize = 100;

/// The text of a program. Reading it back gives the same IR (IR-116).
/// Comments are no part of a program and do not come back.
#[must_use]
pub fn print(program: &Program) -> String {
    let mut out = format!(
        "mandate @ 1.0\nmodule {} @ {}\n",
        program.module, program.version
    );
    for u in &program.uses {
        let names: Vec<_> = u.names.iter().map(|n| n.name.as_str()).collect();
        out.push_str(&format!("use {}.{{{}}}\n", u.from, names.join(", ")));
    }
    let mut defs: Vec<_> = program.defs.iter().collect();
    defs.sort_by_key(|(_, d)| rank(&d.kind));
    let mut last = None;
    for (name, d) in defs {
        let rank = rank(&d.kind);
        if last != Some(rank) || rank > 5 {
            out.push('\n');
        }
        last = Some(rank);
        out.push_str(&definition(name, d));
        out.push('\n');
    }
    out
}

/// The text of one expression, on one line.
#[must_use]
pub fn print_expr(e: &Expr) -> String {
    expr(e, false, None)
}

/// The text of a type.
#[must_use]
pub fn print_type(ty: &Type) -> String {
    type_text(ty)
}

fn rank(kind: &DefinitionKind) -> u8 {
    match kind {
        DefinitionKind::Role { .. } => 0,
        DefinitionKind::Input { .. } => 1,
        DefinitionKind::Output { .. } => 2,
        DefinitionKind::Const { .. } => 3,
        DefinitionKind::Enum { .. } => 4,
        DefinitionKind::Record { .. } => 5,
        DefinitionKind::Contract { .. } => 6,
        DefinitionKind::Fn { .. } => 7,
        DefinitionKind::Workflow(_) => 8,
    }
}

fn definition(name: &str, d: &Definition) -> String {
    match &d.kind {
        DefinitionKind::Role { label } => format!("role {name} {}", quoted(label)),
        DefinitionKind::Input {
            place,
            label,
            class,
        } => format!(
            "input {name}: {} {} class {}",
            place_name(*place),
            quoted(label),
            class_name(*class)
        ),
        DefinitionKind::Output { label } => format!("output {name}: Folder {}", quoted(label)),
        DefinitionKind::Record { fields } => {
            let fields = fields.iter().map(field).collect();
            format!("type {name} = {}", block(fields, Some(0)))
        }
        DefinitionKind::Enum { values } => {
            let values = values
                .iter()
                .map(|v| format!("{}{}", v.name, optional("", v.label.as_deref())))
                .collect();
            format!("type {name} = enum {}", block(values, Some(0)))
        }
        DefinitionKind::Const { ty, value } => {
            format!(
                "const {name}: {} = {}",
                type_text(ty),
                expr(value, false, Some(0))
            )
        }
        DefinitionKind::Contract { params, accept } => {
            let accept: Vec<_> = accept.iter().map(criterion).collect();
            format!(
                "contract {name}{} {{\n  {}\n}}",
                params_text(params),
                accept.join("\n  ")
            )
        }
        DefinitionKind::Fn {
            params,
            returns,
            body: b,
        } => format!(
            "fn {name}{} -> {} {}",
            params_text(params),
            type_text(returns),
            body(b, Some(0))
        ),
        DefinitionKind::Workflow(w) => workflow(name, w),
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", escaped(text))
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('{', "\\{")
        .replace('\n', "\\n")
}

fn optional(word: &str, text: Option<&str>) -> String {
    text.map_or_else(String::new, |text| format!(" {word}{}", quoted(text)))
}

fn others(labels: &[String]) -> String {
    labels
        .iter()
        .map(|label| optional("or ", Some(label)))
        .collect()
}

fn field(f: &Field) -> String {
    let condition = f.condition.as_ref().map_or_else(String::new, |e| {
        format!(" where {}", expr(e, false, Some(2)))
    });
    let label = if f.other_labels.is_empty() {
        f.label.as_deref()
    } else {
        Some(f.header())
    };
    format!(
        "{}: {}{}{}{}{}{condition}",
        f.name,
        type_text(&f.ty),
        optional("", label),
        others(&f.other_labels),
        optional("currency ", f.currency_label.as_deref()),
        others(&f.other_currency_labels),
    )
}

fn type_text(t: &Type) -> String {
    let inner = match &t.currency {
        Some(currency) => currency.clone(),
        None if t.args.is_empty() => return t.name.clone(),
        None => t.args.iter().map(type_text).collect::<Vec<_>>().join(", "),
    };
    format!("{}<{inner}>", t.name)
}

fn params_text(params: &[Param]) -> String {
    let params: Vec<_> = params
        .iter()
        .map(|p| format!("{}: {}", p.name, type_text(&p.ty)))
        .collect();
    format!("({})", params.join(", "))
}

fn criterion(c: &Criterion) -> String {
    let by = match &c.by {
        Method::Static { test } => format!("static {}", expr(test, false, Some(2))),
        Method::Human { role } => format!("human.approve(role: {})", role.name),
    };
    format!("accept {} {} by {by}", c.name, quoted(&c.label))
}

fn workflow(name: &str, w: &Workflow) -> String {
    let caps: Vec<_> = w.caps.iter().map(cap).collect();
    let minutes = w.budget.time_minutes;
    let mut limits = vec![
        [(1440, 'd'), (60, 'h')]
            .into_iter()
            .find(|(unit, _)| minutes.is_multiple_of(*unit))
            .and_then(|(unit, letter)| {
                Some(format!("time: {}{letter}", minutes.checked_div(unit)?))
            })
            .unwrap_or_else(|| format!("time: {minutes}m")),
    ];
    limits.extend(w.budget.tokens.map(|n| {
        if n.is_multiple_of(1000) {
            format!("tokens: {}k", n.checked_div(1000).unwrap_or(n))
        } else {
            format!("tokens: {n}")
        }
    }));
    limits.extend(
        w.budget
            .spend
            .as_ref()
            .map(|s| format!("spend: {} {}", s.amount, s.currency)),
    );
    limits.extend(w.budget.asks.map(|n| format!("asks: {n}")));
    format!(
        "workflow {name}{} -> {}\n  owner {}\n  caps [{}]\n  budget {{ {} }}\n{}",
        params_text(&w.params),
        type_text(&w.returns),
        w.owner.name,
        caps.join(", "),
        limits.join(", "),
        body(&w.body, Some(0))
    )
}

fn cap(c: &Capability) -> String {
    match &c.kind {
        CapabilityKind::Read { place } => format!("fs.read({place})"),
        CapabilityKind::WriteNew { place } => format!("fs.write_new({place})"),
        CapabilityKind::Infer { max_class } => {
            format!("model.infer(max_class: {})", class_name(*max_class))
        }
    }
}

/// Where a line starts, or `None` for text on one line. Flat text holds a
/// line feed only where a body has steps, so that it never counts as fitting.
type Layout = Option<usize>;

fn fits(text: &str, layout: Layout) -> bool {
    let room = WIDTH.saturating_sub(layout.unwrap_or(0));
    layout.is_none() || (!text.contains('\n') && text.chars().count() <= room)
}

fn deeper(layout: Layout) -> Layout {
    layout.map(|indent| indent.saturating_add(2))
}

fn enclosed(open: &str, items: Vec<String>, close: &str, layout: Layout) -> String {
    let flat = format!("{open}{}{close}", items.join(", "));
    let (false, Some(indent)) = (fits(&flat, layout), layout) else {
        return flat;
    };
    let pad = " ".repeat(indent);
    let items: String = items
        .iter()
        .map(|item| format!("{pad}  {item},\n"))
        .collect();
    format!("{}\n{items}{pad}{}", open.trim_end(), close.trim_start())
}

fn block(items: Vec<String>, layout: Layout) -> String {
    enclosed("{ ", items, " }", layout)
}

fn body(b: &Body, layout: Layout) -> String {
    if b.steps.is_empty() {
        let flat = format!("{{ {} }}", expr(&b.result, false, None));
        if fits(&flat, layout) {
            return flat;
        }
    }
    let inner = deeper(layout);
    let mut lines = vec![expr(&b.result, false, inner)];
    for s in b.steps.iter().rev() {
        let next = lines.last().map_or("", String::as_str);
        let line = step(s, next, inner);
        lines.push(line);
    }
    lines.reverse();
    match layout {
        None => format!("{{ {} }}", lines.join("\n")),
        Some(indent) => {
            let pad = " ".repeat(indent);
            let lines: String = lines.iter().map(|l| format!("{pad}  {l}\n")).collect();
            format!("{{\n{lines}{pad}}}")
        }
    }
}

/// Whether a value before this line would read on into it.
fn goes_on(next: &str) -> bool {
    let word = next
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    next.starts_with(['(', '{', '-']) || Currency::parse(word).is_ok()
}

fn step(s: &Step, next: &str, layout: Layout) -> String {
    match &s.kind {
        StepKind::Let { name, value } => {
            let value = expr(value, false, layout);
            if goes_on(next) {
                format!("let {name} = ({value})")
            } else {
                format!("let {name} = {value}")
            }
        }
        StepKind::Verify { value } | StepKind::Write { value } => {
            let value = expr(value, false, layout);
            if next.starts_with('-') {
                format!("({value})")
            } else {
                value
            }
        }
        StepKind::Ignore { value, reason } => {
            format!("ignore({}, {})", expr(value, false, layout), quoted(reason))
        }
        StepKind::StopIf { cond, reason } => format!(
            "if {} {{ stop {} }}",
            expr(cond, true, layout),
            expr(reason, false, None)
        ),
    }
}

fn tightness(e: &ExprKind) -> u8 {
    match e {
        ExprKind::Binary { op, .. } => precedence(*op),
        ExprKind::Unary {
            op: UnaryOp::Not, ..
        } => NOT,
        ExprKind::Unary {
            op: UnaryOp::Minus, ..
        } => MINUS,
        ExprKind::If { .. }
        | ExprKind::Switch { .. }
        | ExprKind::Stop { .. }
        | ExprKind::Verify { .. }
        | ExprKind::Lambda { .. } => 0,
        _ => u8::MAX,
    }
}

fn operand(e: &Expr, least: u8, head: bool, layout: Layout) -> String {
    if tightness(&e.kind) < least {
        format!("({})", expr(e, false, layout))
    } else {
        expr(e, head, layout)
    }
}

/// `head` says that a `{` would open the block of an `if` or a `switch`.
fn expr(e: &Expr, head: bool, layout: Layout) -> String {
    if layout.is_some() {
        let flat = expr(e, head, None);
        if fits(&flat, layout) {
            return flat;
        }
    }
    let inner = deeper(layout);
    let items = |all: &[Expr]| all.iter().map(|e| expr(e, false, inner)).collect();
    match &e.kind {
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Dec(d) if d.contains('.') => d.clone(),
        ExprKind::Dec(d) => format!("{d}.0"),
        ExprKind::Text(t) => quoted(t),
        ExprKind::Money { amount, currency } => format!("{amount} {currency}"),
        ExprKind::Date(d) => format!("date(\"{d}\")"),
        ExprKind::Month(m) => format!("month(\"{m}\")"),
        ExprKind::Currency(name) | ExprKind::Name(name) | ExprKind::Contract(name) => name.clone(),
        ExprKind::Template(parts) => {
            let parts: String = parts
                .iter()
                .map(|part| match part {
                    Part::Text(t) => escaped(t),
                    Part::Expr(e) => format!("{{{}}}", expr(e, false, None).replace('\n', " ")),
                })
                .collect();
            format!("\"{parts}\"")
        }
        ExprKind::None => "None".to_owned(),
        ExprKind::Some(v) => format!("Some({})", expr(v, false, layout)),
        ExprKind::Enum { ty, value } => format!("{ty}.{value}"),
        ExprKind::List(all) => enclosed("[", items(all), "]", layout),
        ExprKind::Record { ty, fields } => {
            let fields = fields
                .iter()
                .map(|item| match item {
                    RecordItem::Field { name, value, .. } => {
                        format!("{name}: {}", expr(value, false, inner))
                    }
                    RecordItem::Spread(e) => format!("...{}", expr(e, false, inner)),
                })
                .collect();
            let name = ty.as_ref().map_or_else(String::new, |ty| format!("{ty} "));
            let record = format!("{name}{}", block(fields, layout));
            if head { format!("({record})") } else { record }
        }
        ExprKind::Field { of, name } => {
            format!("{}.{name}", operand(of, u8::MAX, head, layout))
        }
        ExprKind::Unary {
            op: UnaryOp::Not,
            value,
        } => format!("not {}", operand(value, NOT, head, layout)),
        ExprKind::Unary {
            op: UnaryOp::Minus,
            value,
        } => format!("-{}", operand(value, MINUS, head, layout)),
        ExprKind::Binary { op, left, right } => binary(*op, left, right, head, layout),
        ExprKind::If {
            cond,
            then,
            otherwise,
        } => {
            let other = match &otherwise.result.kind {
                ExprKind::If { .. } if otherwise.steps.is_empty() => {
                    expr(&otherwise.result, false, layout)
                }
                _ => body(otherwise, layout),
            };
            format!(
                "if {} {} else {other}",
                expr(cond, true, layout),
                body(then, layout)
            )
        }
        ExprKind::Switch { on, arms } => {
            let arms = arms
                .iter()
                .map(|a| {
                    let bind = a.bind.as_ref();
                    let bind = bind.map_or_else(String::new, |b| format!("({})", b.name));
                    format!("{}{bind} => {}", a.case, expr(&a.value, false, inner))
                })
                .collect();
            format!("switch {} {}", expr(on, true, layout), block(arms, layout))
        }
        ExprKind::Stop { reason } => format!("stop {}", expr(reason, false, None)),
        ExprKind::Verify {
            value,
            against,
            args,
        } => format!(
            "verify {} against {}",
            expr(value, head, layout),
            enclosed(&format!("{against}("), items(args), ")", layout)
        ),
        ExprKind::Call { name, args, named } => {
            let mut all: Vec<String> = items(args);
            all.extend(
                named
                    .iter()
                    .map(|(name, e)| format!("{name}: {}", expr(e, false, inner))),
            );
            enclosed(&format!("{name}("), all, ")", layout)
        }
        ExprKind::Lambda { params, body } => {
            let names: Vec<_> = params.iter().map(|p| p.name.as_str()).collect();
            let params = match names.as_slice() {
                [one] => (*one).to_owned(),
                all => format!("({})", all.join(", ")),
            };
            format!("{params} => {}", expr(body, false, layout))
        }
        ExprKind::Type(ty) => type_text(ty),
        ExprKind::Rounding(mode) => rounding_name(*mode).to_owned(),
        ExprKind::Side(Side::Left) => "left".to_owned(),
    }
}

fn binary(op: BinaryOp, left: &Expr, right: &Expr, head: bool, layout: Layout) -> String {
    let own = precedence(op);
    let tighter = own.saturating_add(1);
    let least = if own == crate::parse::COMPARE {
        tighter
    } else {
        own
    };
    format!(
        "{} {} {}",
        operand(left, least, head, layout),
        binary_sign(op),
        operand(right, tighter, head, layout)
    )
}
