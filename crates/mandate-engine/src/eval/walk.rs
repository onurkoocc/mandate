use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::rc::Rc;

use mandate_card::Sight;
use mandate_lang::check::{Checked, Shape};
use mandate_lang::ir::{
    Arm, At, BinaryOp, Body, Class, DefinitionKind, Expr, ExprKind, Part, Program, RecordItem,
    StepKind, UnaryOp,
};
use mandate_runtime::{
    Currency, Date, Dec, Enum, Fault, Int, Json, Money, Month, Origin, Record, Value, ops,
};

use super::line::Line;
use super::noted::Noted;
use super::show;
use super::types::{Known, inferred, is_marked, released};
use crate::seam::{Ended, Returned, Stop, Write};

/// Why the walk does not go on.
#[derive(Debug)]
pub(super) struct Halt(Box<Stop>);

impl Halt {
    pub(super) fn into_stop(self) -> Stop {
        *self.0
    }

    pub(super) fn name(self) -> String {
        match *self.0 {
            Stop::Fault(fault) => fault.name,
            Stop::Core(_) => "internal".to_owned(),
        }
    }

    pub(super) fn named(name: &str) -> Halt {
        Halt::from(Stop::fault(name))
    }
}

impl From<Stop> for Halt {
    fn from(stop: Stop) -> Halt {
        Halt(Box::new(stop))
    }
}

impl From<Fault> for Halt {
    fn from(fault: Fault) -> Halt {
        Halt::from(Stop::from(fault))
    }
}

pub(super) type Out<T> = Result<T, Halt>;

/// A step from a place in the program to one inside it. No two places of a
/// program may give one path, so a word of the engine has a mark that no name
/// of a program can have.
#[derive(Clone, Copy)]
pub(super) enum Seg<'p> {
    /// A word of the engine.
    Fixed(&'static str),
    /// A name of the program.
    Name(&'p str),
    Nth(usize),
}

impl fmt::Display for Seg<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Seg::Fixed(word) => write!(f, ".{word}"),
            Seg::Name(name) => f.write_str(name),
            Seg::Nth(n) => write!(f, "{n}"),
        }
    }
}

/// A value under a name, or a field of one: large tables are looked at where
/// they are and not copied.
pub(super) struct Held<'p> {
    root: Rc<Value>,
    fields: Vec<&'p str>,
}

impl Held<'_> {
    pub(super) fn get(&self) -> Result<&Value, Fault> {
        let mut value = &*self.root;
        for name in &self.fields {
            value = inner(value, name).ok_or(Fault::UnknownRecordField)?;
        }
        Ok(value)
    }

    fn take(self) -> Result<Value, Fault> {
        if self.fields.is_empty() {
            return Ok(Rc::try_unwrap(self.root).unwrap_or_else(|root| (*root).clone()));
        }
        self.get().cloned()
    }
}

fn inner<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    match value {
        Value::Record(fields) => fields.get(name),
        Value::Row(row) => row.fields.get(name),
        _ => None,
    }
}

/// A field of a value that has none of its own to point at.
fn field(value: &Value, name: &str) -> Result<Value, Fault> {
    let found = match value {
        Value::Inferred(value) => match field(value, name)? {
            origin @ Value::Source(_) if inner(value, name).is_none() => origin,
            found => inferred(found),
        },
        value => match value.field(name) {
            Err(Fault::UnknownRecordField) if name == "source" => return Err(Fault::Origin),
            found => found?,
        },
    };
    Ok(found)
}

/// Passed evidence: its id and the origins of what was judged.
pub(super) struct Evidence {
    pub(super) id: String,
    pub(super) origins: BTreeSet<Origin>,
}

/// A row that a contract accepted and no person decided.
pub(super) struct Accepted {
    pub(super) value: Value,
    /// Its canonical text.
    pub(super) text: String,
    pub(super) shape: Shape,
    pub(super) class: Class,
}

pub(super) struct Eval<'p> {
    pub(super) program: &'p Program,
    pub(super) checked: Option<&'p Checked>,
    pub(super) line: Option<Line>,
    pub(super) names: Vec<(&'p str, Rc<Value>)>,
    base: usize,
    /// How many functions and function values the walk is in. They are pure.
    pure: usize,
    path: Vec<Seg<'p>>,
    /// The name of the `let` that the walk is in.
    pub(super) step: &'p str,
    constants: BTreeMap<&'p str, Rc<Value>>,
    pub(super) shapes: BTreeMap<usize, Rc<Shape>>,
    pub(super) records: BTreeMap<&'p str, Rc<Vec<Known<'p>>>>,
    pub(super) readings: BTreeMap<String, bool>,
    pub(super) writes: Vec<Write>,
    pub(super) evidence: Vec<Evidence>,
    pub(super) undecided: Vec<Accepted>,
    pub(super) noted: Vec<Noted>,
}

impl<'p> Eval<'p> {
    pub(super) fn new(
        program: &'p Program,
        checked: Option<&'p Checked>,
        line: Option<Line>,
    ) -> Eval<'p> {
        Eval {
            program,
            checked,
            line,
            names: Vec::new(),
            base: 0,
            pure: 0,
            path: Vec::new(),
            step: "",
            constants: BTreeMap::new(),
            shapes: BTreeMap::new(),
            records: BTreeMap::new(),
            readings: BTreeMap::new(),
            writes: Vec::new(),
            evidence: Vec::new(),
            undecided: Vec::new(),
            noted: Vec::new(),
        }
    }

    /// The body of the workflow (IR-65).
    pub(super) fn workflow(&mut self, input: &Json) -> Out<Ended> {
        let (_, workflow) =
            super::workflow(self.program).ok_or_else(|| Halt::named("workflow_count"))?;
        for param in &workflow.params {
            let Json::Object(given) = input else {
                return Err(Halt::named("wrong_input"));
            };
            let json = given
                .get(&param.name)
                .ok_or_else(|| Halt::named("missing_input"))?;
            let shape = self.shape(&param.ty);
            let value = self.outside(Value::from_json(json)?, &shape)?;
            self.names.push((&param.name, Rc::new(value)));
        }
        let shape = self.shape(&workflow.returns);
        let result = match self.outer(&workflow.body)? {
            Returned::Receipt(place) => Returned::Receipt(place),
            Returned::Value(value, _) => {
                if is_marked(&value) {
                    return Err(Fault::NotAccepted.into());
                }
                let value = self.typed(value, &shape)?;
                let class = self.checked.map_or(Class::Restricted, |c| c.result);
                Returned::Value(value, class)
            }
        };
        let mut undecided: Vec<(Sight, Class)> = Vec::new();
        let mut places = BTreeMap::new();
        for row in std::mem::take(&mut self.undecided) {
            let place = *places.entry(row.text).or_insert(undecided.len());
            match undecided.get_mut(place) {
                Some((_, class)) => *class = row.class.max(*class),
                None => undecided.push((self.sight(&row.value, &row.shape)?, row.class)),
            }
        }
        Ok(Ended {
            writes: std::mem::take(&mut self.writes),
            result,
            undecided,
        })
    }

    /// A body whose result may be that of the workflow.
    fn outer(&mut self, body: &'p Body) -> Out<Returned> {
        let mark = self.names.len();
        self.steps(body)?;
        self.path.push(Seg::Fixed("result"));
        let result = self.outer_result(&body.result);
        self.path.pop();
        self.names.truncate(mark);
        result
    }

    fn outer_result(&mut self, e: &'p Expr) -> Out<Returned> {
        match &e.kind {
            ExprKind::Call { name, .. } if mandate_lang::library::writes(name) => {
                self.write(e)?;
                let place = self.writes.len().saturating_sub(1);
                Ok(Returned::Receipt(place))
            }
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => {
                let holds = self.inside(Seg::Fixed("if"), |eval| eval.condition(cond))?;
                let (seg, body) = if holds {
                    ("then", then)
                } else {
                    ("else", otherwise)
                };
                self.inside(Seg::Fixed(seg), |eval| eval.outer(body))
            }
            ExprKind::Switch { on, arms } => {
                self.arm(on, arms, |eval, arm| eval.outer_result(&arm.value))
            }
            _ => Ok(Returned::Value(self.eval(e)?, Class::Restricted)),
        }
    }

    pub(super) fn inside<T>(
        &mut self,
        seg: Seg<'p>,
        walk: impl FnOnce(&mut Self) -> Out<T>,
    ) -> Out<T> {
        self.path.push(seg);
        let out = walk(self);
        self.path.pop();
        out
    }

    /// The id of the command at this place in the program.
    pub(super) fn command(&self) -> String {
        let mut out = String::new();
        for seg in &self.path {
            let _ = write!(out, "/{seg}");
        }
        out
    }

    /// The core, for a step that is not pure (IR-44).
    pub(super) fn line(&self) -> Out<&Line> {
        match &self.line {
            Some(line) if self.pure == 0 => Ok(line),
            _ => Err(Halt::named("not_pure")),
        }
    }

    /// A definition of its own: it sees these names and no others.
    pub(super) fn frame<T>(
        &mut self,
        names: Vec<(&'p str, Rc<Value>)>,
        walk: impl FnOnce(&mut Self) -> Out<T>,
    ) -> Out<T> {
        let (base, pure, mark) = (self.base, self.pure, self.names.len());
        self.base = mark;
        self.pure = pure.saturating_add(1);
        self.names.extend(names);
        let out = walk(self);
        self.names.truncate(mark);
        self.base = base;
        self.pure = pure;
        out
    }

    /// What a function value gives.
    pub(super) fn apply(&mut self, f: &'p Expr, args: Vec<Value>) -> Out<Value> {
        let ExprKind::Lambda { params, body } = &f.kind else {
            return Err(Halt::named("wrong_argument"));
        };
        if params.len() != args.len() {
            return Err(Halt::named("wrong_argument"));
        }
        let (pure, mark) = (self.pure, self.names.len());
        self.pure = pure.saturating_add(1);
        for (param, arg) in params.iter().zip(args) {
            self.names.push((&param.name, Rc::new(arg)));
        }
        let out = self.eval(body);
        self.names.truncate(mark);
        self.pure = pure;
        out
    }

    fn steps(&mut self, body: &'p Body) -> Out<()> {
        for (i, step) in body.steps.iter().enumerate() {
            let seg = match &step.kind {
                StepKind::Let { name, .. } if self.path.is_empty() => Seg::Name(name),
                _ => Seg::Nth(i),
            };
            self.path.push(seg);
            match &step.kind {
                StepKind::Let { name, value } => {
                    let outer = std::mem::replace(&mut self.step, name);
                    let held = self.held(value)?;
                    self.step = outer;
                    let value = if held.fields.is_empty() {
                        held.root
                    } else {
                        Rc::new(held.take()?)
                    };
                    self.names.push((name, value));
                }
                StepKind::Verify { value } | StepKind::Ignore { value, .. } => {
                    self.held(value)?;
                }
                StepKind::Write { value } => self.write(value)?,
                StepKind::StopIf { cond, reason } => {
                    if self.inside(Seg::Fixed("if"), |eval| eval.condition(cond))? {
                        return Err(self.stopped(reason)?);
                    }
                }
            }
            self.path.pop();
        }
        Ok(())
    }

    pub(super) fn body(&mut self, body: &'p Body) -> Out<Value> {
        let mark = self.names.len();
        self.steps(body)?;
        let result = self.sub(Seg::Fixed("result"), &body.result);
        self.names.truncate(mark);
        result
    }

    /// The stop that the program asks for, with its reason.
    pub(super) fn stopped(&mut self, reason: &'p Expr) -> Out<Halt> {
        let text = self.inside(Seg::Fixed("reason"), |eval| eval.text(reason))?;
        Ok(self.stopped_with(text, reason.at))
    }

    pub(super) fn stopped_with(&self, reason: String, at: At) -> Halt {
        let class = self
            .checked
            .and_then(|c| c.reasons.get(&at.0))
            .copied()
            .unwrap_or(Class::Restricted);
        Halt::from(Stop::Fault(crate::seam::Fault {
            name: "stopped".to_owned(),
            command: None,
            detail: Some(Box::new((Value::Text(reason), class))),
        }))
    }

    fn lookup(&mut self, name: &'p str) -> Out<Rc<Value>> {
        let own = self.names.get(self.base..).unwrap_or_default();
        if let Some((_, value)) = own.iter().rev().find(|(known, _)| *known == name) {
            return Ok(Rc::clone(value));
        }
        if let Some(value) = self.constants.get(name) {
            return Ok(Rc::clone(value));
        }
        let program = self.program;
        let Some(DefinitionKind::Const { ty, value }) = program.defs.get(name).map(|d| &d.kind)
        else {
            return Err(Halt::named("unresolved_name"));
        };
        let shape = self.shape(ty);
        let value = self.frame(Vec::new(), |eval| eval.eval(value))?;
        let value = Rc::new(self.typed(value, &shape)?);
        self.constants.insert(name, Rc::clone(&value));
        Ok(value)
    }

    /// A value, without a copy where it has a name.
    pub(super) fn held(&mut self, e: &'p Expr) -> Out<Held<'p>> {
        let root = match &e.kind {
            ExprKind::Name(name) => self.lookup(name)?,
            ExprKind::Field { of, name } => {
                let mut held = self.held(of)?;
                let value = held.get()?;
                if inner(value, name).is_some() {
                    held.fields.push(name);
                    return Ok(held);
                }
                Rc::new(field(value, name)?)
            }
            _ => Rc::new(self.eval(e)?),
        };
        Ok(Held {
            root,
            fields: Vec::new(),
        })
    }

    pub(super) fn sub(&mut self, seg: Seg<'p>, e: &'p Expr) -> Out<Value> {
        self.inside(seg, |eval| eval.eval(e))
    }

    pub(super) fn sub_held(&mut self, seg: Seg<'p>, e: &'p Expr) -> Out<Held<'p>> {
        self.inside(seg, |eval| eval.held(e))
    }

    pub(super) fn eval(&mut self, e: &'p Expr) -> Out<Value> {
        Ok(match &e.kind {
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Int(n) => {
                let n = i64::try_from(*n).ok().and_then(Int::new);
                Value::Int(n.ok_or(Fault::Overflow)?)
            }
            ExprKind::Dec(text) => Value::Dec(Dec::parse(text)?),
            ExprKind::Text(text) => Value::Text(text.clone()),
            ExprKind::Money { amount, currency } => Value::Money(Money::parse(amount, currency)?),
            ExprKind::Date(text) => Value::Date(Date::parse(text)?),
            ExprKind::Month(text) => Value::Month(Month::parse(text)?),
            ExprKind::Currency(code) => Value::Currency(Currency::parse(code)?),
            ExprKind::None => Value::Option(None),
            ExprKind::Some(value) => {
                Value::Option(Some(Box::new(self.sub(Seg::Fixed("some"), value)?)))
            }
            ExprKind::Enum { ty, value } => Value::Enum(Enum::new(ty, value)?),
            ExprKind::Name(_) | ExprKind::Field { .. } => self.held(e)?.take()?,
            ExprKind::Template(parts) => self.template(parts)?,
            ExprKind::List(items) => {
                let items = items.iter().enumerate();
                Value::List(
                    items
                        .map(|(i, item)| self.sub(Seg::Nth(i), item))
                        .collect::<Out<_>>()?,
                )
            }
            ExprKind::Record { ty, fields } => self.record(ty.as_deref(), fields)?,
            ExprKind::Unary { op, value } => match op {
                UnaryOp::Minus => {
                    let held = self.sub_held(Seg::Nth(0), value)?;
                    ops::negate(held.get()?)?
                }
                UnaryOp::Not => {
                    Value::Bool(!self.inside(Seg::Nth(0), |eval| eval.condition(value))?)
                }
            },
            ExprKind::Binary { op, left, right } => self.binary(*op, left, right)?,
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => {
                if self.inside(Seg::Fixed("if"), |eval| eval.condition(cond))? {
                    self.inside(Seg::Fixed("then"), |eval| eval.body(then))?
                } else {
                    self.inside(Seg::Fixed("else"), |eval| eval.body(otherwise))?
                }
            }
            ExprKind::Switch { on, arms } => {
                self.arm(on, arms, |eval, arm| eval.eval(&arm.value))?
            }
            ExprKind::Stop { reason } => return Err(self.stopped(reason)?),
            ExprKind::Verify {
                value,
                against,
                args,
            } => self.verify(e.at, value, against, args)?,
            ExprKind::Call { name, args, named } => self.call(e.at, name, args, named)?,
            ExprKind::Lambda { .. }
            | ExprKind::Type(_)
            | ExprKind::Contract(_)
            | ExprKind::Rounding(_)
            | ExprKind::Side(_) => return Err(Halt::named("wrong_place")),
        })
    }

    /// IR-74: nothing but a `Bool` is a condition.
    pub(super) fn condition(&mut self, e: &'p Expr) -> Out<bool> {
        let held = self.held(e)?;
        truth(held.get()?).map_err(Halt::from)
    }

    fn template(&mut self, parts: &'p [Part]) -> Out<Value> {
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Expr(e) => {
                    let held = self.sub_held(Seg::Nth(i), e)?;
                    out.push_str(&show::text(self.program, held.get()?)?);
                }
            }
        }
        Ok(Value::Text(out))
    }

    fn binary(&mut self, op: BinaryOp, left: &'p Expr, right: &'p Expr) -> Out<Value> {
        let (first, second) = (Seg::Nth(0), Seg::Nth(1));
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let holds = self.inside(first, |eval| eval.condition(left))?;
            if holds == (op == BinaryOp::Or) {
                return Ok(Value::Bool(holds));
            }
            let holds = self.inside(second, |eval| eval.condition(right))?;
            return Ok(Value::Bool(holds));
        }
        let left = self.sub_held(first, left)?;
        let right = self.sub_held(second, right)?;
        let (a, b) = (left.get()?, right.get()?);
        Ok(match op {
            BinaryOp::Add => match (a, b) {
                (Value::Inferred(x), Value::Inferred(y)) if both_lists(x, y) => {
                    inferred(ops::add(x, y)?)
                }
                (Value::Inferred(x), y @ Value::List(_)) if both_lists(x, y) => {
                    inferred(ops::add(x, &released(y.clone()))?)
                }
                (x @ Value::List(_), Value::Inferred(y)) if both_lists(x, y) => {
                    inferred(ops::add(&released(x.clone()), y)?)
                }
                _ => ops::add(a, b)?,
            },
            BinaryOp::Subtract => ops::sub(a, b)?,
            BinaryOp::Multiply => ops::mul(a, b)?,
            BinaryOp::Equal => Value::Bool(ops::equal(a, b)?),
            BinaryOp::NotEqual => Value::Bool(!ops::equal(a, b)?),
            BinaryOp::Less => Value::Bool(ops::compare(a, b)?.is_lt()),
            BinaryOp::LessOrEqual => Value::Bool(ops::compare(a, b)?.is_le()),
            BinaryOp::Greater => Value::Bool(ops::compare(a, b)?.is_gt()),
            BinaryOp::GreaterOrEqual => Value::Bool(ops::compare(a, b)?.is_ge()),
            BinaryOp::In => match b {
                Value::List(items) => Value::Bool(ops::is_in(a, items)?),
                Value::Inferred(_) => return Err(Fault::NotAccepted.into()),
                _ => return Err(Fault::TypeError.into()),
            },
            BinaryOp::And | BinaryOp::Or => return Err(Fault::TypeError.into()),
        })
    }

    fn arm<T>(
        &mut self,
        on: &'p Expr,
        arms: &'p [Arm],
        walk: impl FnOnce(&mut Self, &'p Arm) -> Out<T>,
    ) -> Out<T> {
        let on = self.sub_held(Seg::Fixed("on"), on)?;
        let (case, inside) = match on.get()? {
            Value::Option(None) => ("None", None),
            Value::Option(Some(value)) => ("Some", Some(Rc::new((**value).clone()))),
            Value::Enum(value) => (value.name(), None),
            Value::Inferred(_) => return Err(Fault::NotAccepted.into()),
            _ => return Err(Fault::TypeError.into()),
        };
        let arm = arms
            .iter()
            .find(|arm| arm.case == case)
            .ok_or_else(|| Halt::named("switch_cases"))?;
        let mark = self.names.len();
        if let (Some(bind), Some(inside)) = (&arm.bind, inside) {
            self.names.push((&bind.name, inside));
        }
        let out = self.inside(Seg::Name(&arm.case), |eval| walk(eval, arm));
        self.names.truncate(mark);
        out
    }

    /// IR-75.
    fn record(&mut self, ty: Option<&'p str>, items: &'p [RecordItem]) -> Out<Value> {
        let written: BTreeSet<&str> = items
            .iter()
            .filter_map(|item| match item {
                RecordItem::Field { name, .. } => Some(name.as_str()),
                RecordItem::Spread(_) => None,
            })
            .collect();
        let known = ty.map(|ty| self.known(ty)).transpose()?;
        let mut fields: BTreeMap<String, Value> = BTreeMap::new();
        for (i, item) in items.iter().enumerate() {
            match item {
                RecordItem::Field { name, value, .. } => {
                    let value = self.sub(Seg::Nth(i), value)?;
                    if fields.insert(name.clone(), value).is_some() {
                        return Err(Halt::named("duplicate_record_field"));
                    }
                }
                RecordItem::Spread(e) => {
                    let held = self.sub_held(Seg::Nth(i), e)?;
                    for (name, value) in spread(held.get()?)? {
                        let taken = known
                            .as_ref()
                            .is_none_or(|known| known.iter().any(|k| k.field.name == name));
                        if !taken || written.contains(name.as_str()) {
                            continue;
                        }
                        if fields.insert(name, value).is_some() {
                            return Err(Halt::named("duplicate_record_field"));
                        }
                    }
                }
            }
        }
        let Some(known) = known else {
            return Ok(Value::Record(Record::new(fields)?));
        };
        let mut typed = Vec::new();
        for one in known.iter() {
            let name = &one.field.name;
            let value = fields
                .remove(name)
                .ok_or_else(|| Halt::named("missing_record_field"))?;
            typed.push((name.clone(), self.typed(value, &one.shape)?));
        }
        if !fields.is_empty() {
            return Err(Fault::UnknownRecordField.into());
        }
        let record = Record::new(typed)?;
        if self.unmet(&known, &record)?.is_some() {
            return Err(Halt::named("refinement_failed"));
        }
        Ok(Value::Record(record))
    }
}

pub(super) fn truth(value: &Value) -> Result<bool, Fault> {
    match value {
        Value::Bool(holds) => Ok(*holds),
        Value::Inferred(_) => Err(Fault::NotAccepted),
        _ => Err(Fault::TypeError),
    }
}

fn both_lists(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::List(_), Value::List(_)))
}

fn spread(value: &Value) -> Result<Vec<(String, Value)>, Fault> {
    let all = |fields: &Record| {
        let fields = fields.iter();
        fields
            .map(|(name, value)| (name.to_owned(), value.clone()))
            .collect()
    };
    match value {
        Value::Record(fields) => Ok(all(fields)),
        Value::Row(row) => Ok(all(&row.fields)),
        Value::Inferred(value) => Ok(spread(value)?
            .into_iter()
            .map(|(name, value)| (name, inferred(value)))
            .collect()),
        _ => Err(Fault::TypeError),
    }
}
