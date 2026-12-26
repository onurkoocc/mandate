use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mandate_card::{AnswerForm, Choice, Shown};
use mandate_lang::check::{Place, Shape};
use mandate_lang::ir::{
    self, At, CapabilityKind, Class, Criterion, DefinitionKind, Expr, ExprKind, Method, Param, Type,
};
use mandate_lang::library;
use mandate_runtime::table::{self, Many, SumOf};
use mandate_runtime::{
    Currency, Date, Dec, Fault, Int, Json, Money, Month, Origin, Record, Rounding, Value, convert,
    days_between, ops, portion, text, turkish, workdays,
};

use super::line::{Given, Need};
use super::noted::Noted;
use super::types::{enum_values, inferred, is_marked, released};
use super::walk::{Accepted, Eval, Evidence, Halt, Held, Out, Seg, truth};
use super::{answers, files};
use crate::seam::{Approval, Ask, Judged, Proof, Stop};

type Named<'p> = &'p BTreeMap<String, Expr>;

/// The rows of a table, looked at where they are. The number of the rows of
/// one that a model wrote is model output itself.
struct Rows<'p> {
    held: Held<'p>,
    marked: Option<Vec<Value>>,
}

impl Rows<'_> {
    fn get(&self) -> Result<&[Value], Fault> {
        match (&self.marked, self.held.get()?) {
            (Some(rows), _) => Ok(rows),
            (None, Value::List(rows)) => Ok(rows),
            _ => Err(Fault::TypeError),
        }
    }

    /// The rows of a table that may be counted (IR-100).
    fn counted(&self) -> Result<&[Value], Fault> {
        if self.marked.is_some() {
            return Err(Fault::NotAccepted);
        }
        self.get()
    }

    /// Rows that were made or chosen from these.
    fn like(&self, rows: Vec<Value>) -> Value {
        match self.marked {
            Some(_) => inferred(Value::List(rows)),
            None => Value::List(rows),
        }
    }
}

fn named<'p>(named: Named<'p>, name: &str) -> Out<&'p Expr> {
    named.get(name).ok_or_else(|| Halt::named("argument_count"))
}

fn mode(e: &Expr) -> Out<Rounding> {
    match e.kind {
        ExprKind::Rounding(ir::Rounding::Down) => Ok(Rounding::Down),
        ExprKind::Rounding(ir::Rounding::HalfEven) => Ok(Rounding::HalfEven),
        ExprKind::Rounding(ir::Rounding::HalfUp) => Ok(Rounding::HalfUp),
        _ => Err(Halt::named("wrong_argument")),
    }
}

fn currency(e: &Expr) -> Out<Currency> {
    match &e.kind {
        ExprKind::Currency(code) => Ok(Currency::parse(code)?),
        _ => Err(Halt::named("wrong_argument")),
    }
}

fn constant(e: &Expr) -> Out<&str> {
    match &e.kind {
        ExprKind::Text(text) => Ok(text),
        _ => Err(Halt::named("wrong_argument")),
    }
}

fn name_of(e: &Expr) -> Out<&str> {
    match &e.kind {
        ExprKind::Name(name) => Ok(name),
        _ => Err(Halt::named("wrong_argument")),
    }
}

fn type_of(e: &Expr) -> Out<&Type> {
    match &e.kind {
        ExprKind::Type(ty) => Ok(ty),
        _ => Err(Halt::named("wrong_argument")),
    }
}

fn wrong(value: &Value) -> Fault {
    match value {
        Value::Inferred(_) => Fault::NotAccepted,
        _ => Fault::TypeError,
    }
}

fn record<const N: usize>(fields: [(&str, Value); N]) -> Out<Value> {
    let fields = fields.map(|(name, value)| (name.to_owned(), value));
    Ok(Value::Record(Record::new(fields)?))
}

fn option(value: Option<Value>) -> Value {
    Value::Option(value.map(Box::new))
}

/// The origins of everything a value holds.
fn origins(value: &Value, out: &mut BTreeSet<Origin>) {
    if let Some(sources) = value.sources() {
        out.extend(sources.origins().iter().cloned());
    }
    match value {
        Value::Inferred(value) | Value::Option(Some(value)) => origins(value, out),
        Value::List(items) => items.iter().for_each(|item| origins(item, out)),
        Value::Record(fields) => fields.iter().for_each(|(_, value)| origins(value, out)),
        Value::Row(row) => row.fields.iter().for_each(|(_, value)| origins(value, out)),
        _ => {}
    }
}

fn origins_of(value: &Value) -> BTreeSet<Origin> {
    let mut out = BTreeSet::new();
    origins(value, &mut out);
    out
}

/// Every record that a value is or holds, as canonical text.
fn records(value: &Value, out: &mut BTreeSet<String>) {
    if let Value::Record(_) | Value::Row(_) = value {
        out.insert(value.to_canonical());
    }
    match value {
        Value::Inferred(value) | Value::Option(Some(value)) => records(value, out),
        Value::List(items) => items.iter().for_each(|item| records(item, out)),
        Value::Record(fields) => fields.iter().for_each(|(_, value)| records(value, out)),
        Value::Row(row) => row.fields.iter().for_each(|(_, value)| records(value, out)),
        _ => {}
    }
}

impl<'p> Eval<'p> {
    pub(super) fn text(&mut self, e: &'p Expr) -> Out<String> {
        match self.eval(e)? {
            Value::Text(text) => Ok(text),
            other => Err(wrong(&other).into()),
        }
    }

    /// An argument of a function whose types are always the same.
    fn arg(&mut self, i: usize, e: &'p Expr) -> Out<Value> {
        self.sub(Seg::Nth(i), e)
    }

    fn arg_text(&mut self, i: usize, e: &'p Expr) -> Out<String> {
        self.inside(Seg::Nth(i), |eval| eval.text(e))
    }

    fn arg_int(&mut self, i: usize, e: &'p Expr) -> Out<Int> {
        match self.arg(i, e)? {
            Value::Int(n) => Ok(n),
            other => Err(wrong(&other).into()),
        }
    }

    fn arg_dec(&mut self, i: usize, e: &'p Expr) -> Out<Dec> {
        match self.arg(i, e)? {
            Value::Int(n) => Ok(n.into()),
            Value::Dec(n) => Ok(n),
            other => Err(wrong(&other).into()),
        }
    }

    fn arg_money(&mut self, i: usize, e: &'p Expr) -> Out<Money> {
        match self.arg(i, e)? {
            Value::Money(m) => Ok(m),
            other => Err(wrong(&other).into()),
        }
    }

    fn arg_date(&mut self, i: usize, e: &'p Expr) -> Out<Date> {
        match self.arg(i, e)? {
            Value::Date(d) => Ok(d),
            other => Err(wrong(&other).into()),
        }
    }

    fn arg_month(&mut self, i: usize, e: &'p Expr) -> Out<Month> {
        match self.arg(i, e)? {
            Value::Month(m) => Ok(m),
            other => Err(wrong(&other).into()),
        }
    }

    fn arg_option(&mut self, i: usize, e: &'p Expr) -> Out<Option<Value>> {
        match self.arg(i, e)? {
            Value::Option(inside) => Ok(inside.map(|inside| *inside)),
            other => Err(wrong(&other).into()),
        }
    }

    fn table(&mut self, i: usize, e: &'p Expr) -> Out<Rows<'p>> {
        let held = self.sub_held(Seg::Nth(i), e)?;
        let marked = match held.get()? {
            Value::List(_) => None,
            Value::Inferred(value) => match &**value {
                Value::List(rows) => Some(rows.iter().cloned().map(inferred).collect()),
                _ => return Err(Fault::NotAccepted.into()),
            },
            _ => return Err(Fault::TypeError.into()),
        };
        Ok(Rows { held, marked })
    }

    pub(super) fn call(
        &mut self,
        at: At,
        name: &'p str,
        args: &'p [Expr],
        by_name: Named<'p>,
    ) -> Out<Value> {
        let program = self.program;
        if let Some(DefinitionKind::Fn {
            params,
            returns,
            body,
        }) = program.defs.get(name).map(|d| &d.kind)
        {
            let names = self.arguments(params, args, by_name)?;
            let returns = self.shape(returns);
            let value = self.frame(names, |eval| eval.body(body))?;
            return Ok(self.typed(value, &returns)?);
        }
        Ok(match (name, args) {
            ("portion", [m, a, b, by]) => {
                let (m, a, b) = (
                    self.arg_money(0, m)?,
                    self.arg_dec(1, a)?,
                    self.arg_dec(2, b)?,
                );
                Value::Money(portion(m, a, b, mode(by)?)?)
            }
            ("ratio", [a, b, digits, by]) => {
                let (a, b) = (self.arg(0, a)?, self.arg(1, b)?);
                let digits = self.arg_int(2, digits)?;
                let (a, b) = ratio(&a, &b)?;
                Value::Dec(a.ratio(b, digits, mode(by)?)?)
            }
            ("round", [d, digits, by]) => {
                let (d, digits) = (self.arg_dec(0, d)?, self.arg_int(1, digits)?);
                Value::Dec(d.round(digits, mode(by)?)?)
            }
            ("convert", [m, rate, to, by]) => {
                let (m, rate) = (self.arg_money(0, m)?, self.arg_dec(1, rate)?);
                Value::Money(convert(m, rate, currency(to)?, mode(by)?)?)
            }
            ("currency", [m]) => Value::Currency(self.arg_money(0, m)?.currency()),
            ("abs", [x]) => ops::abs(&self.arg(0, x)?)?,
            ("div" | "mod", [a, b]) => {
                let (a, b) = (self.arg_int(0, a)?, self.arg_int(1, b)?);
                Value::Int(if name == "div" {
                    a.div_floor(b)?
                } else {
                    a.mod_floor(b)?
                })
            }
            ("add_days" | "add_months", [d, n]) => {
                let (d, n) = (self.arg_date(0, d)?, self.arg_int(1, n)?);
                Value::Date(if name == "add_days" {
                    d.add_days(n)?
                } else {
                    d.add_months(n)?
                })
            }
            ("days_between", [a, b]) => {
                Value::Int(days_between(self.arg_date(0, a)?, self.arg_date(1, b)?))
            }
            ("month_of", [d]) => Value::Month(self.arg_date(0, d)?.month()),
            ("first_day", [m]) => Value::Date(self.arg_month(0, m)?.first_day()),
            ("last_day", [m]) => Value::Date(self.arg_month(0, m)?.last_day()),
            ("workdays", [a, b, free]) => {
                let (a, b) = (self.arg_date(0, a)?, self.arg_date(1, b)?);
                let free = self.table(2, free)?;
                let free: Vec<Date> = free
                    .counted()?
                    .iter()
                    .map(|day| match day {
                        Value::Date(day) => Ok(*day),
                        other => Err(wrong(other)),
                    })
                    .collect::<Result<_, _>>()?;
                Value::Int(workdays(a, b, &free))
            }
            ("trim", [t]) => Value::Text(text::trim(&self.arg_text(0, t)?).to_owned()),
            ("upper", [t]) => Value::Text(text::upper(&self.arg_text(0, t)?)),
            ("lower", [t]) => Value::Text(text::lower(&self.arg_text(0, t)?)),
            ("lower_en", [t]) => Value::Text(text::lower_en(&self.arg_text(0, t)?)),
            ("normalize", [t]) => Value::Text(text::normalize(&self.arg_text(0, t)?)),
            ("digits", [t]) => Value::Text(text::digits(&self.arg_text(0, t)?)),
            ("valid_vkn", [t]) => Value::Bool(turkish::is_vkn(&self.arg_text(0, t)?)),
            ("valid_tckn", [t]) => Value::Bool(turkish::is_tckn(&self.arg_text(0, t)?)),
            ("valid_iban", [t]) => Value::Bool(turkish::is_iban(&self.arg_text(0, t)?)),
            ("slice", [t, a, b]) => {
                let t = self.arg_text(0, t)?;
                let (a, b) = (self.arg_int(1, a)?, self.arg_int(2, b)?);
                Value::Text(text::slice(&t, a, b)?)
            }
            ("contains" | "starts_with", [t, part]) => {
                let (t, part) = (self.arg_text(0, t)?, self.arg_text(1, part)?);
                Value::Bool(if name == "contains" {
                    text::contains(&t, &part)
                } else {
                    text::starts_with(&t, &part)
                })
            }
            ("replace", [t, from, to]) => {
                let (t, from) = (self.arg_text(0, t)?, self.arg_text(1, from)?);
                Value::Text(text::replace(&t, &from, &self.arg_text(2, to)?))
            }
            ("join", [list, between]) => {
                let list = self.table(0, list)?;
                let between = self.arg_text(1, between)?;
                Value::Text(text::join(list.counted()?, &between)?)
            }
            ("mentions", [t, value]) => {
                let t = self.arg_text(0, t)?;
                Value::Bool(text::mentions(&t, &self.arg(1, value)?)?)
            }
            ("len", [x]) => {
                let held = self.sub_held(Seg::Nth(0), x)?;
                Value::Int(match held.get()? {
                    Value::Text(text) => text::len(text)?,
                    Value::List(rows) => Int::count(rows.len())?,
                    other => return Err(wrong(other).into()),
                })
            }
            ("is_some", [o]) => Value::Bool(self.arg_option(0, o)?.is_some()),
            ("is_none", [o]) => Value::Bool(self.arg_option(0, o)?.is_none()),
            ("or_else", [o, other]) => {
                let inside = self.arg_option(0, o)?;
                let other = self.arg(1, other)?;
                inside.unwrap_or(other)
            }
            ("must", [o, reason]) => {
                let inside = self.arg_option(0, o)?;
                let text = self.arg_text(1, reason)?;
                inside.ok_or_else(|| self.stopped_with(text, reason.at))?
            }
            ("ask", []) => self.ask(at, by_name)?,
            _ => self.table_call(at, name, args, by_name)?,
        })
    }

    /// The arguments of a function of the program, positional ones first and
    /// then the named ones by name (IR-76).
    fn arguments(
        &mut self,
        params: &'p [Param],
        args: &'p [Expr],
        by_name: Named<'p>,
    ) -> Out<Vec<(&'p str, Rc<Value>)>> {
        let mut out: Vec<(&'p str, Rc<Value>)> = Vec::new();
        let positional = args
            .iter()
            .enumerate()
            .map(|(i, e)| (params.get(i), Seg::Nth(i), e));
        let by_name = by_name.iter().map(|(name, e)| {
            let param = params.iter().find(|p| p.name == *name);
            (param, Seg::Name(name.as_str()), e)
        });
        for (param, seg, e) in positional.chain(by_name) {
            let param = param.ok_or_else(|| {
                Halt::named(match seg {
                    Seg::Nth(_) => "argument_count",
                    Seg::Fixed(_) | Seg::Name(_) => "unknown_argument",
                })
            })?;
            let shape = self.shape(&param.ty);
            let value = self.sub(seg, e)?;
            if out.iter().any(|(name, _)| *name == param.name) {
                return Err(Halt::named("argument_count"));
            }
            out.push((&param.name, Rc::new(self.typed(value, &shape)?)));
        }
        if out.len() != params.len() {
            return Err(Halt::named("argument_count"));
        }
        Ok(out)
    }

    fn table_call(
        &mut self,
        at: At,
        name: &'p str,
        args: &'p [Expr],
        by_name: Named<'p>,
    ) -> Out<Value> {
        Ok(match (name, args) {
            ("filter", [t, f]) => {
                let rows = self.table(0, t)?;
                rows.like(table::filter(rows.get()?, |row| self.test(f, row))?)
            }
            ("select", [t, f]) => {
                let rows = self.table(0, t)?;
                rows.like(table::select(rows.get()?, |row| {
                    self.apply(f, vec![row.clone()])
                })?)
            }
            ("any", [t, f]) => {
                let rows = self.table(0, t)?;
                Value::Bool(table::any(rows.counted()?, |row| self.test(f, row))?)
            }
            ("all", [t, f]) => {
                let rows = self.table(0, t)?;
                Value::Bool(table::all(rows.counted()?, |row| self.test(f, row))?)
            }
            ("sort", [t, keys @ ..]) => self.sort(t, keys)?,
            ("group", [t]) => {
                let rows = self.table(0, t)?;
                let (by, make) = (named(by_name, "by")?, named(by_name, "as")?);
                let eval = RefCell::new(self);
                rows.like(table::group(
                    rows.get()?,
                    |row| eval.borrow_mut().apply(by, vec![row.clone()]),
                    |key, group| {
                        let args = vec![key.clone(), rows.like(group.to_vec())];
                        eval.borrow_mut().apply(make, args)
                    },
                )?)
            }
            ("unique", [t]) => {
                let rows = self.table(0, t)?;
                let by = named(by_name, "by")?;
                let sets = table::unique(rows.get()?, |row| self.apply(by, vec![row.clone()]))?;
                record([
                    ("kept", rows.like(sets.kept)),
                    ("repeated", rows.like(sets.repeated)),
                ])?
            }
            ("sum", [t, f]) => {
                let rows = self.table(0, t)?;
                let of = self.checked.and_then(|c| c.sums.get(&at.0)).copied();
                self.sum(rows.counted()?, of, f)?
            }
            ("min", [t, f]) => {
                let rows = self.table(0, t)?;
                option(table::min(rows.counted()?, |row| {
                    self.apply(f, vec![row.clone()])
                })?)
            }
            ("max", [t, f]) => {
                let rows = self.table(0, t)?;
                option(table::max(rows.counted()?, |row| {
                    self.apply(f, vec![row.clone()])
                })?)
            }
            ("first", [t]) => {
                let rows = self.table(0, t)?;
                let first = option(rows.get()?.first().cloned());
                if rows.marked.is_some() {
                    inferred(first)
                } else {
                    first
                }
            }
            ("match_exact", [l, r]) => self.match_exact(at, l, r, by_name)?,
            ("check", [t, contract]) => self.check(at, t, contract)?,
            ("ask_each", [t]) => self.ask_each(at, t, by_name)?,
            ("infer_each", [t]) => self.infer_each(at, t, by_name)?,
            (
                "read_sheet" | "read_csv" | "read_efatura" | "read_text_folder",
                [input, more @ ..],
            ) => self.read(name, input, more.first(), by_name)?,
            _ => return Err(Halt::named("unknown_function")),
        })
    }

    fn test(&mut self, f: &'p Expr, row: &Value) -> Out<bool> {
        Ok(truth(&self.apply(f, vec![row.clone()])?)?)
    }

    /// The checks say what a sum adds; a program without them is only used
    /// for the conditions of its records, whose sums tell it by their rows.
    fn sum(&mut self, rows: &[Value], of: Option<SumOf>, f: &'p Expr) -> Out<Value> {
        let of = match of {
            Some(of) => of,
            None => match rows.first() {
                None => return Err(Fault::EmptySum.into()),
                Some(row) => match self.apply(f, vec![row.clone()])? {
                    Value::Int(_) => SumOf::Int,
                    Value::Dec(_) => SumOf::Dec,
                    Value::Money(_) => SumOf::AnyMoney,
                    other => return Err(wrong(&other).into()),
                },
            },
        };
        table::sum(rows, of, |row| self.apply(f, vec![row.clone()]))
    }

    fn sort(&mut self, t: &'p Expr, keys: &'p [Expr]) -> Out<Value> {
        let rows = self.table(0, t)?;
        let keys: Vec<(&'p Expr, bool)> = keys
            .iter()
            .map(|key| match &key.kind {
                ExprKind::Call { args, .. } => (args.first().unwrap_or(key), true),
                _ => (key, false),
            })
            .collect();
        let down: Vec<bool> = keys.iter().map(|(_, down)| *down).collect();
        let program = self.program;
        let sorted = table::sort(rows.get()?, &down, |row| {
            keys.iter()
                .map(|(key, _)| {
                    Ok(match self.apply(key, vec![row.clone()])? {
                        Value::Enum(e) => Value::Text(super::show::label(program, &e)),
                        other => other,
                    })
                })
                .collect::<Out<Vec<Value>>>()
        })?;
        Ok(rows.like(sorted))
    }

    fn contract(&self, name: &str) -> Out<(&'p str, &'p [Param], &'p [Criterion])> {
        let program = self.program;
        match program.defs.get_key_value(name).map(|(n, d)| (n, &d.kind)) {
            Some((name, DefinitionKind::Contract { params, accept })) => Ok((name, params, accept)),
            _ => Err(Halt::named("wrong_argument")),
        }
    }

    /// Whether each static criterion holds for these values.
    fn criteria(
        &mut self,
        params: &'p [Param],
        accept: &'p [Criterion],
        values: Vec<Value>,
    ) -> Out<Vec<(&'p Criterion, bool)>> {
        if params.len() != values.len() {
            return Err(Halt::named("contract_parameters"));
        }
        let mut names = Vec::new();
        for (param, value) in params.iter().zip(values) {
            let shape = self.shape(&param.ty);
            names.push((param.name.as_str(), Rc::new(self.typed(value, &shape)?)));
        }
        self.frame(names, |eval| {
            let mut out = Vec::new();
            for criterion in accept {
                if let Method::Static { test } = &criterion.by {
                    out.push((criterion, eval.condition(test)?));
                }
            }
            Ok(out)
        })
    }

    /// The criteria of a contract that judges rows (IR-92).
    fn judge(&mut self, name: &str, values: Vec<Value>) -> Out<Vec<(&'p Criterion, bool)>> {
        let (_, params, accept) = self.contract(name)?;
        if accept.iter().any(|c| matches!(c.by, Method::Human { .. })) {
            return Err(Halt::named("human_criterion"));
        }
        self.criteria(params, accept, values)
    }

    fn match_exact(&mut self, at: At, l: &'p Expr, r: &'p Expr, by_name: Named<'p>) -> Out<Value> {
        let left = self.table(0, l)?;
        let right = self.table(1, r)?;
        let (left_key, right_key) = (named(by_name, "left_key")?, named(by_name, "right_key")?);
        let accept = match by_name.get("accept").map(|e| &e.kind) {
            None => None,
            Some(ExprKind::Contract(name)) => Some(name.as_str()),
            Some(_) => return Err(Halt::named("wrong_argument")),
        };
        let many = if by_name.contains_key("many") {
            Many::Left
        } else {
            Many::No
        };
        let mut told = Vec::new();
        let eval = RefCell::new(&mut *self);
        let sets = table::match_exact(
            left.counted()?,
            right.counted()?,
            |row| eval.borrow_mut().apply(left_key, vec![row.clone()]),
            |row| eval.borrow_mut().apply(right_key, vec![row.clone()]),
            |a, b| {
                let Some(name) = accept else {
                    return Ok(Vec::new());
                };
                let judged = eval.borrow_mut().judge(name, vec![a.clone(), b.clone()])?;
                let mut rows = origins_of(a);
                rows.extend(origins_of(b));
                told.push(Judged {
                    contract: name.to_owned(),
                    criteria: judged
                        .iter()
                        .map(|(one, passed)| (one.name.clone(), *passed))
                        .collect(),
                    origins: rows,
                });
                Ok(labels(&judged))
            },
            many,
        )?;
        if !told.is_empty()
            && let Ok(line) = self.line()
        {
            line.ask(Need::Judged(told))?;
        }
        if accept.is_some() {
            let place = self.place(at)?;
            for pair in &sets.matched {
                self.accept(pair.clone(), place.row.clone(), place.class);
            }
        }
        record([
            ("matched", Value::List(sets.matched)),
            ("only_left", Value::List(sets.only_left)),
            ("only_right", Value::List(sets.only_right)),
            ("ambiguous", Value::List(sets.ambiguous)),
        ])
    }

    fn place(&self, at: At) -> Out<&'p Place> {
        self.checked
            .and_then(|c| c.places.get(&at.0))
            .ok_or_else(|| Halt::named("not_checked"))
    }

    fn prove(&mut self, proofs: Vec<Proof>) -> Out<Vec<String>> {
        let line = self.line()?;
        if proofs.is_empty() {
            return Ok(Vec::new());
        }
        let count = proofs.len();
        match line.ask(Need::Prove(self.command(), proofs))? {
            Given::Proved(ids) if ids.len() == count => Ok(ids),
            _ => Err(Halt::named("internal")),
        }
    }

    /// Notes a row that a contract accepted.
    fn accept(&mut self, value: Value, shape: Shape, class: Class) {
        self.undecided.push(Accepted {
            text: value.to_canonical(),
            value,
            shape,
            class,
        });
    }

    /// Forgets the accepted rows that a person has now decided: those that
    /// they were shown in full.
    fn decided(&mut self, values: &[Value]) {
        if self.undecided.is_empty() {
            return;
        }
        let mut seen = BTreeSet::new();
        for value in values {
            records(&released(value.clone()), &mut seen);
        }
        self.undecided.retain(|row| !seen.contains(&row.text));
    }

    fn check(&mut self, at: At, t: &'p Expr, contract: &'p Expr) -> Out<Value> {
        let ExprKind::Contract(name) = &contract.kind else {
            return Err(Halt::named("wrong_argument"));
        };
        let rows = self.table(0, t)?;
        let rows = rows.counted()?;
        let place = self.place(at)?;
        let mut proofs = Vec::new();
        let mut accepted_ids = Vec::new();
        let mut sets = table::check(rows, |row| {
            let judged = self.judge(name, vec![released(row.clone())])?;
            let unmet = labels(&judged);
            for (criterion, passed) in &judged {
                if unmet.is_empty() {
                    accepted_ids.push((proofs.len(), origins_of(row)));
                }
                proofs.push(Proof {
                    contract: name.clone(),
                    criterion: criterion.name.clone(),
                    passed: *passed,
                    subject: row.clone(),
                    class: place.class,
                });
            }
            Ok::<_, Halt>(unmet)
        })?;
        let ids = self.prove(proofs)?;
        for (i, origins) in accepted_ids {
            if let Some(id) = ids.get(i) {
                let id = id.clone();
                self.evidence.push(Evidence { id, origins });
            }
        }
        sets.accepted = sets.accepted.into_iter().map(released).collect();
        for row in &sets.accepted {
            self.accept(row.clone(), place.row.clone(), place.class);
        }
        record([
            ("accepted", Value::List(sets.accepted)),
            ("open", Value::List(sets.open)),
        ])
    }

    /// IR-101 and IR-103: the static criteria first, then each person.
    pub(super) fn verify(
        &mut self,
        at: At,
        value: &'p Expr,
        against: &'p str,
        args: &'p [Expr],
    ) -> Out<Value> {
        let (contract, params, accept) = self.contract(against)?;
        let mut values = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            values.push(self.sub(Seg::Nth(i), arg)?);
        }
        let place = args.iter().position(|arg| arg == value);
        let result = place
            .and_then(|i| values.get(i))
            .cloned()
            .ok_or_else(|| Halt::named("verify_value"))?;
        let class = self.place(at)?.class;
        let judged = self.criteria(
            params,
            accept,
            values.iter().cloned().map(released).collect(),
        )?;
        let subject = match values.as_slice() {
            [only] => only.clone(),
            _ => Value::Record(Record::new(
                params
                    .iter()
                    .zip(&values)
                    .map(|(param, value)| (param.name.clone(), value.clone())),
            )?),
        };
        let proofs = judged
            .iter()
            .map(|(criterion, passed)| Proof {
                contract: contract.to_owned(),
                criterion: criterion.name.clone(),
                passed: *passed,
                subject: subject.clone(),
                class,
            })
            .collect();
        let mut ids = self.prove(proofs)?;
        if judged.iter().any(|(_, passed)| !passed) {
            return Err(self.contract_unmet());
        }
        let mut asked = false;
        for criterion in accept {
            let Method::Human { role } = &criterion.by else {
                continue;
            };
            asked = true;
            let mut shown = Vec::new();
            for (param, value) in params.iter().zip(&values) {
                let shape = self.shape(&param.ty);
                shown.push(Shown {
                    label: param.name.clone(),
                    value: self.sight(value, &shape)?,
                });
            }
            let approval = Approval {
                command: format!("{}:{}", self.command(), criterion.name),
                contract: contract.to_owned(),
                criterion: criterion.name.clone(),
                label: criterion.label.clone(),
                role: role.name.clone(),
                subject: subject.clone(),
                shown,
                class,
            };
            let Given::Verdict(verdict) = self.line()?.ask(Need::Approve(approval))? else {
                return Err(Halt::named("internal"));
            };
            if !verdict.passed {
                return Err(self.contract_unmet());
            }
            ids.push(verdict.evidence);
        }
        let origins = origins_of(&subject);
        for id in ids {
            let origins = origins.clone();
            self.evidence.push(Evidence { id, origins });
        }
        let result = released(result);
        if asked {
            self.decided(std::slice::from_ref(&subject));
        } else {
            let shape = place
                .and_then(|i| params.get(i))
                .map_or_else(|| Rc::new(Shape::Any), |param| self.shape(&param.ty));
            match &result {
                Value::List(rows) => {
                    for row in rows {
                        self.accept(row.clone(), shape.row().clone(), class);
                    }
                }
                Value::Record(_) | Value::Row(_) => {
                    self.accept(result.clone(), (*shape).clone(), class);
                }
                _ => {}
            }
        }
        Ok(result)
    }

    fn contract_unmet(&self) -> Halt {
        Halt::from(Stop::Fault(crate::seam::Fault {
            name: "contract_unmet".to_owned(),
            command: Some(self.command()),
            detail: None,
        }))
    }

    /// What an answer of this type may be (IR-93).
    fn answer(&mut self, e: &'p Expr) -> Out<(AnswerForm, Rc<Shape>)> {
        let shape = self.shape(type_of(e)?);
        let form = match &*shape {
            Shape::Bool => AnswerForm::Bool,
            Shape::Int => AnswerForm::Int,
            Shape::Text => AnswerForm::Text,
            Shape::Date => AnswerForm::Date,
            Shape::Money(Some(currency)) => AnswerForm::Money(currency.code().to_owned()),
            Shape::Enum(ty) => AnswerForm::Enum {
                ty: ty.clone(),
                choices: enum_values(self.program, ty)
                    .into_iter()
                    .map(|(name, label)| Choice {
                        name: name.to_owned(),
                        label: label.to_owned(),
                    })
                    .collect(),
            },
            _ => return Err(Halt::named("answer_type")),
        };
        Ok((form, shape))
    }

    fn put(&mut self, asks: Vec<Ask>, shape: &Shape) -> Out<Vec<Value>> {
        let count = asks.len();
        let Given::Values(answers) = self.line()?.ask(Need::Ask(asks))? else {
            return Err(Halt::named("internal"));
        };
        if answers.len() != count {
            return Err(Halt::named("internal"));
        }
        let mut out = Vec::new();
        for answer in answers {
            if is_marked(&answer) {
                return Err(Fault::NotAccepted.into());
            }
            out.push(self.typed(answer, shape)?);
        }
        Ok(out)
    }

    fn ask(&mut self, at: At, by_name: Named<'p>) -> Out<Value> {
        let (answer, shape) = self.answer(named(by_name, "answer")?)?;
        let question = named(by_name, "question")?;
        let question = self.inside(Seg::Fixed("question"), |eval| eval.text(question))?;
        let ask = Ask {
            command: self.command(),
            role: name_of(named(by_name, "role")?)?.to_owned(),
            question,
            shown: Vec::new(),
            answer,
            class: self.place(at)?.class,
        };
        let mut answers = self.put(vec![ask], &shape)?;
        answers.pop().ok_or_else(|| Halt::named("internal"))
    }

    fn ask_each(&mut self, at: At, t: &'p Expr, by_name: Named<'p>) -> Out<Value> {
        let rows = self.table(0, t)?;
        let rows = rows.counted()?;
        let max = match named(by_name, "max")?.kind {
            ExprKind::Int(max) => max,
            _ => return Err(Halt::named("wrong_argument")),
        };
        self.line()?;
        if u64::try_from(rows.len()).unwrap_or(u64::MAX) > max {
            return Err(Halt::named("too_many_questions"));
        }
        let (answer, shape) = self.answer(named(by_name, "answer")?)?;
        let role = name_of(named(by_name, "role")?)?;
        let question = named(by_name, "question")?;
        let place = self.place(at)?;
        let command = self.command();
        let mut asks = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let question = match self.apply(question, vec![row.clone()])? {
                Value::Text(question) => question,
                other => return Err(wrong(&other).into()),
            };
            let shown = vec![Shown {
                label: String::new(),
                value: self.sight(row, &place.row)?,
            }];
            asks.push(Ask {
                command: format!("{command}/{}", i.saturating_add(1)),
                role: role.to_owned(),
                question,
                shown,
                answer: answer.clone(),
                class: place.class,
            });
        }
        if asks.is_empty() {
            return Ok(Value::List(Vec::new()));
        }
        let answers = self.put(asks, &shape)?;
        self.decided(rows);
        let mut out = Vec::new();
        for (row, answer) in rows.iter().zip(answers) {
            let sources = row.sources();
            let row = released(row.clone());
            out.push(record([("answer", answer), ("row", row)])?.with_sources(sources));
        }
        Ok(Value::List(out))
    }

    fn infer_each(&mut self, at: At, t: &'p Expr, by_name: Named<'p>) -> Out<Value> {
        let rows = self.table(0, t)?;
        let rows = rows.counted()?;
        let shape = self.shape(type_of(named(by_name, "as")?)?);
        let give = named(by_name, "give")?;
        let prompt = constant(named(by_name, "prompt")?)?;
        let class = self.place(at)?.class;
        if class > self.max_class() || class == Class::Restricted {
            return Err(Halt::named("class_above_max"));
        }
        let mut given = Vec::new();
        for row in rows {
            match self.apply(give, vec![row.clone()])? {
                text @ Value::Text(_) => given.push(text),
                other => return Err(wrong(&other).into()),
            }
        }
        let schema = answers::schema(self, &shape)?;
        let line = self.line()?;
        let mut done = Vec::new();
        let mut failed = Vec::new();
        if !given.is_empty() {
            let need = Need::Infer {
                command: self.command(),
                step: self.step.to_owned(),
                prompt: prompt.to_owned(),
                schema,
                give: given,
                class,
                shape: (*shape).clone(),
            };
            let Given::Rows(answers) = line.ask(need)? else {
                return Err(Halt::named("internal"));
            };
            if answers.len() != rows.len() {
                return Err(Halt::named("internal"));
            }
            for (row, answer) in rows.iter().zip(answers) {
                let (set, name, value) = match answer {
                    Ok(value) => (&mut done, "value", inferred(value)),
                    Err(reason) => {
                        let reason = answers::reason(&reason).to_owned();
                        (&mut failed, "reason", Value::Text(reason))
                    }
                };
                let made = record([("row", row.clone()), (name, value)])?;
                set.push(made.with_sources(row.sources()));
            }
        }
        record([("done", Value::List(done)), ("failed", Value::List(failed))])
    }

    fn max_class(&self) -> Class {
        let caps = super::workflow(self.program).map(|(_, w)| w.caps.as_slice());
        caps.unwrap_or_default()
            .iter()
            .find_map(|cap| match cap.kind {
                CapabilityKind::Infer { max_class } => Some(max_class),
                _ => None,
            })
            .unwrap_or(Class::Public)
    }

    fn read(
        &mut self,
        name: &'p str,
        input: &'p Expr,
        sheet: Option<&'p Expr>,
        by_name: Named<'p>,
    ) -> Out<Value> {
        let input = name_of(input)?;
        let program = self.program;
        let Some(DefinitionKind::Input { class, .. }) = program.defs.get(input).map(|d| &d.kind)
        else {
            return Err(Halt::named("wrong_argument"));
        };
        let mut params = vec![("input", input.to_owned())];
        let sheet = sheet.map(constant).transpose()?;
        params.extend(sheet.map(|sheet| ("sheet", sheet.to_owned())));
        let content = match name {
            "read_efatura" => {
                let currency = currency(named(by_name, "currency")?)?;
                params.push(("currency", currency.code().to_owned()));
                files::Content::Invoices(currency)
            }
            "read_text_folder" => files::Content::Texts,
            _ => match &*self.shape(type_of(named(by_name, "as")?)?) {
                Shape::Record(name) => files::Content::Table(name.clone()),
                _ => return Err(Fault::TypeError.into()),
            },
        };
        let columns = match &content {
            files::Content::Table(name) => Some(files::columns(self, name)?),
            _ => None,
        };
        let need = Need::Read {
            command: self.command(),
            adapter: library::owner(name).ok_or_else(|| Halt::named("unknown_function"))?,
            operation: name.to_owned(),
            params: Json::Object(
                params
                    .into_iter()
                    .map(|(name, value)| (name.to_owned(), Json::Text(value)))
                    .collect(),
            ),
            columns,
            class: *class,
            fit: files::Reader {
                input: input.to_owned(),
                part: sheet.map(str::to_owned),
                told: name == "read_sheet" && sheet.is_none(),
                content,
            },
        };
        match self.line()?.ask(need)? {
            Given::Value(value @ Value::Record(_)) if is_marked(&value) => {
                Err(Halt::named("internal"))
            }
            Given::Value(Value::Record(read)) => {
                let (read, noted) = Noted::take(input, sheet, read);
                self.noted.extend(noted);
                Ok(Value::Record(read))
            }
            _ => Err(Halt::named("internal")),
        }
    }

    /// Walks inside the sheet with this place in the list of a workbook.
    fn of_sheet<T>(&mut self, i: usize, walk: impl FnOnce(&mut Self) -> Out<T>) -> Out<T> {
        self.inside(Seg::Nth(2), |eval| eval.inside(Seg::Nth(i), walk))
    }

    /// Puts a write down. It is sent when the body has ended (IR-65).
    pub(super) fn write(&mut self, e: &'p Expr) -> Out<()> {
        let ExprKind::Call { name, args, .. } = &e.kind else {
            return Err(Halt::named("wrong_shape"));
        };
        self.line()?;
        let [output, file, content] = args.as_slice() else {
            return Err(Halt::named("argument_count"));
        };
        let output = name_of(output)?;
        let label = match self.program.defs.get(output).map(|d| &d.kind) {
            Some(DefinitionKind::Output { label }) => label.clone(),
            _ => return Err(Halt::named("wrong_argument")),
        };
        let file = self.arg_text(1, file)?;
        let mut class = self.place(e.at)?.class;
        let mut params = BTreeMap::from([
            ("name".to_owned(), Json::Text(file.clone())),
            ("output".to_owned(), Json::Text(output.to_owned())),
        ]);
        let mut shown = Vec::new();
        let mut origins = Some(BTreeSet::new());
        let mut sheets = Vec::new();
        if name == "write_new_csv" {
            let place = self.place(e.at)?;
            let rows = self.table(2, content)?;
            let sheet = self.sheet(rows.counted()?, &place.row)?;
            params.extend(sheet.members);
            shown.push(Shown {
                label: file.clone(),
                value: sheet.shown,
            });
            join_origins(&mut origins, sheet.origins);
        } else {
            let ExprKind::List(parts) = &content.kind else {
                return Err(Halt::named("wrong_argument"));
            };
            let mut taken = BTreeSet::new();
            for (i, part) in parts.iter().enumerate() {
                let ExprKind::Call { args, .. } = &part.kind else {
                    return Err(Halt::named("wrong_argument"));
                };
                let [title, table] = args.as_slice() else {
                    return Err(Halt::named("argument_count"));
                };
                let title = self.of_sheet(i, |eval| eval.arg_text(0, title))?;
                if mandate_lang::check::sheet_problem(&title).is_some()
                    || !taken.insert(title.to_lowercase())
                {
                    return Err(Halt::named("sheet_name"));
                }
                let place = self.place(part.at)?;
                class = class.max(place.class);
                let rows = self.of_sheet(i, |eval| eval.table(1, table))?;
                let mut sheet = self.sheet(rows.counted()?, &place.row)?;
                let name = Json::Text(title.clone());
                sheet.members.insert("name".to_owned(), name);
                sheets.push(Json::Object(sheet.members));
                shown.push(Shown {
                    label: title,
                    value: sheet.shown,
                });
                join_origins(&mut origins, sheet.origins);
            }
            params.insert("sheets".to_owned(), Json::List(sheets));
        }
        let rests = |known: &&Evidence| {
            let Some(origins) = &origins else {
                return true;
            };
            known.origins.is_empty() || !known.origins.is_disjoint(origins)
        };
        let evidence = self.evidence.iter().filter(rests).map(|e| e.id.clone());
        let evidence = evidence.collect();
        self.writes.push(crate::seam::Write {
            command: self.command(),
            adapter: library::owner(name)
                .ok_or_else(|| Halt::named("unknown_function"))?
                .to_owned(),
            operation: name.clone(),
            output: output.to_owned(),
            label,
            file,
            params: Json::Object(params),
            shown,
            class,
            evidence,
        });
        Ok(())
    }
}

/// `None` is content that does not tell where all of it came from; then every
/// evidence counts for it.
fn join_origins(all: &mut Option<BTreeSet<Origin>>, more: Option<BTreeSet<Origin>>) {
    match (all.as_mut(), more) {
        (Some(all), Some(more)) => all.extend(more),
        _ => *all = None,
    }
}

fn labels(judged: &[(&Criterion, bool)]) -> Vec<String> {
    judged
        .iter()
        .filter(|(_, passed)| !passed)
        .map(|(criterion, _)| criterion.label.clone())
        .collect()
}

fn ratio(a: &Value, b: &Value) -> Result<(Dec, Dec), Fault> {
    let number = |value: &Value| match value {
        Value::Int(n) => Ok((*n).into()),
        Value::Dec(n) => Ok(*n),
        other => Err(wrong(other)),
    };
    match (a, b) {
        (Value::Money(a), Value::Money(b)) => a.amounts(*b),
        _ => Ok((number(a)?, number(b)?)),
    }
}
