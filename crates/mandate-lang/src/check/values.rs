//! Types of values, what a condition and a file may take, and the way of
//! model output and of classes through the program: IR-31, IR-45, IR-52,
//! IR-73 to IR-75, IR-80 to IR-83, IR-100 and IR-101.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use mandate_runtime::Currency;
use mandate_runtime::table::SumOf;

use super::{Checked, Place, Shape};
use super::flow::{Flow, INSIDE};
use super::types::{INVOICE_KINDS, Ty};
use crate::Refusal;
use crate::ir::{
    Arm, At, BinaryOp, Body, CapabilityKind, Class, DefinitionKind, Expr, ExprKind, Method, Param,
    Part, Program, RecordItem, StepKind, UnaryOp,
};
use crate::refusal::{MAX_REFUSALS, add, listed};

/// After so many looked-at expressions the arguments of a call count as one,
/// so that a program cannot make the check take forever.
const PRECISE: u64 = 1_000_000;

#[derive(Clone, Debug)]
pub struct Val<'a> {
    pub ty: Ty<'a>,
    pub flow: Flow<'a>,
}

impl<'a> Val<'a> {
    pub fn new(ty: Ty<'a>, flow: Flow<'a>) -> Val<'a> {
        Val { ty, flow }
    }

    pub fn plain(ty: Ty<'a>) -> Val<'a> {
        Val::new(ty, Flow::plain())
    }

    /// The value of a refused expression.
    pub fn unknown() -> Val<'a> {
        Val::plain(Ty::Unknown)
    }
}

/// A definition with the flows of its parameters, or of the fields of a
/// record whose conditions are tested.
type Unit<'a> = (&'a str, Vec<Flow<'a>>);

pub struct Values<'a> {
    pub program: &'a Program,
    pub scope: BTreeMap<&'a str, Val<'a>>,
    pub refusals: Vec<Refusal>,
    pub sums: BTreeMap<u32, SumOf>,
    pub places: BTreeMap<u32, Place>,
    reasons: BTreeMap<u32, Class>,
    returned: Class,
    pub max_class: Class,
    results: BTreeMap<Unit<'a>, Flow<'a>>,
    needs: Vec<Unit<'a>>,
    looked: u64,
}

pub fn check(program: &Program) -> Result<Checked, Vec<Refusal>> {
    let mut values = Values {
        program,
        scope: BTreeMap::new(),
        refusals: Vec::new(),
        sums: BTreeMap::new(),
        places: BTreeMap::new(),
        reasons: BTreeMap::new(),
        returned: Class::Public,
        max_class: Class::Public,
        results: BTreeMap::new(),
        needs: Vec::new(),
        looked: 0,
    };
    let mut refusals = Vec::new();
    for (name, definition) in super::in_order(program) {
        if refusals.len() == MAX_REFUSALS {
            break;
        }
        let flows = match &definition.kind {
            DefinitionKind::Record { fields } => vec![Flow::plain(); fields.len()],
            DefinitionKind::Contract { params, .. } | DefinitionKind::Fn { params, .. } => {
                vec![Flow::plain(); params.len()]
            }
            DefinitionKind::Workflow(workflow) => workflow
                .params
                .iter()
                .map(|p| {
                    let reading = |ty: &Ty<'_>| matches!(ty, Ty::Reading(_));
                    let raw = Ty::of(program, &p.ty).holds(program, reading);
                    Flow::new(raw, Class::Public)
                })
                .collect(),
            _ => Vec::new(),
        };
        values.settle((name, flows), &mut refusals);
    }
    if refusals.is_empty() {
        Ok(Checked {
            sums: values.sums,
            places: values.places,
            reasons: values.reasons,
            result: values.returned,
        })
    } else {
        Err(refusals)
    }
}

impl<'a> Values<'a> {
    /// Looks at a definition, and first at every other one whose result it
    /// needs. A definition that calls others is looked at again until it needs
    /// no more; no call goes deeper than one definition.
    fn settle(&mut self, unit: Unit<'a>, refusals: &mut Vec<Refusal>) {
        let mut open = vec![unit];
        while let Some(unit) = open.last().cloned() {
            if self.results.contains_key(&unit) {
                open.pop();
                continue;
            }
            self.refusals.clear();
            self.needs.clear();
            self.scope.clear();
            let result = self.definition(&unit);
            if self.needs.is_empty() {
                for refusal in self.refusals.drain(..) {
                    let known = |r: &Refusal| r.reason == refusal.reason && r.at.0 == refusal.at.0;
                    if !refusals.iter().any(known) {
                        add(refusals, refusal);
                    }
                }
                self.results.insert(unit, result);
                open.pop();
            } else {
                open.append(&mut self.needs);
            }
        }
    }

    fn definition(&mut self, (name, flows): &Unit<'a>) -> Flow<'a> {
        let Some(definition) = self.program.defs.get(*name) else {
            return Flow::plain();
        };
        match &definition.kind {
            DefinitionKind::Role { .. }
            | DefinitionKind::Input { .. }
            | DefinitionKind::Output { .. }
            | DefinitionKind::Enum { .. } => {}
            DefinitionKind::Const { ty, value } => {
                self.expect(value, &Ty::of(self.program, ty));
            }
            DefinitionKind::Record { fields } => {
                for (field, flow) in fields.iter().zip(flows) {
                    let ty = Ty::of(self.program, &field.ty);
                    self.scope.insert(&field.name, Val::new(ty, flow.clone()));
                }
                for field in fields {
                    let Some(test) = &field.condition else {
                        continue;
                    };
                    let whole = self.scope.get(field.name.as_str()).cloned();
                    if let Some(Val { ty, flow }) = &whole
                        && let Ty::Option(inner) = ty
                    {
                        let inner = Val::new((**inner).clone(), flow.part(INSIDE));
                        self.scope.insert(&field.name, inner);
                    }
                    self.condition(test);
                    if let Some(whole) = whole {
                        self.scope.insert(&field.name, whole);
                    }
                }
            }
            DefinitionKind::Contract { params, accept } => {
                self.params(params, flows);
                let mut flow = Flow::plain();
                for criterion in accept {
                    if let Method::Static { test } = &criterion.by {
                        flow = flow.join(&self.condition(test));
                    }
                }
                return flow;
            }
            DefinitionKind::Fn {
                params,
                returns,
                body,
            } => {
                self.params(params, flows);
                let returns = Ty::of(self.program, returns);
                return self.body(body, Some(&returns)).flow;
            }
            DefinitionKind::Workflow(workflow) => {
                self.params(&workflow.params, flows);
                for cap in &workflow.caps {
                    if let CapabilityKind::Infer { max_class } = &cap.kind {
                        self.max_class = *max_class;
                    }
                }
                let returns = Ty::of(self.program, &workflow.returns);
                let result = self.body(&workflow.body, Some(&returns));
                self.returned = self.accepted(workflow.body.result.at, &result).class;
            }
        }
        Flow::plain()
    }

    fn params(&mut self, params: &'a [Param], flows: &[Flow<'a>]) {
        for (param, flow) in params.iter().zip(flows) {
            let ty = Ty::of(self.program, &param.ty);
            self.scope.insert(&param.name, Val::new(ty, flow.clone()));
        }
    }

    /// What a definition gives for these flows. One that was not looked at
    /// yet is noted, and the answer does not count.
    pub fn result(&mut self, name: &str, flows: Vec<Flow<'a>>) -> Flow<'a> {
        let Some((name, _)) = self.program.defs.get_key_value(name) else {
            return Flow::plain();
        };
        let flows: Vec<_> = if self.looked > PRECISE {
            let whole = flows.iter().map(Flow::all);
            let one = whole.fold(Flow::plain(), |a, b| a.join(&b));
            vec![one; flows.len()]
        } else {
            flows.into_iter().map(Flow::bounded).collect()
        };
        let unit = (name.as_str(), flows);
        if let Some(result) = self.results.get(&unit) {
            return result.clone();
        }
        self.needs.push(unit);
        Flow::plain()
    }

    pub fn refuse(&mut self, reason: &'static str, at: At, message: impl Into<String>) {
        add(&mut self.refusals, Refusal::new(reason, at, message));
    }

    fn refuse_name(&mut self, reason: &'static str, at: At, name: &str, message: String) {
        let refusal = Refusal::new(reason, at, message).naming(name);
        add(&mut self.refusals, refusal);
    }

    pub fn mismatch(&mut self, at: At, expected: &Ty<'a>, found: &Ty<'a>) {
        let hint = match (expected, found) {
            (Ty::Hidden, _) | (_, Ty::Hidden) => {
                " Pass the key as an argument of its own, whose type you write."
            }
            (Ty::Option(_), _) => " Write `Some(…)` around it.",
            (_, Ty::Option(_)) => " Open it first with `or_else`, `must` or `switch`.",
            (Ty::Record(_), Ty::Fields(_)) => " Write the name of the type before the `{`.",
            (Ty::Int, Ty::Dec) => " A Dec does not become an Int by itself.",
            _ => "",
        };
        self.refuse(
            "type_error",
            at,
            format!("A value of type {expected} belongs here, and this is {found}.{hint}"),
        );
    }

    /// The value of `e`, which must be a `ty`.
    pub fn expect(&mut self, e: &'a Expr, ty: &Ty<'a>) -> Val<'a> {
        let val = self.expr(e, Some(ty));
        if !takes(ty, &val.ty) {
            self.mismatch(e.at, ty, &val.ty);
            return Val::unknown();
        }
        val
    }

    /// Refuses model output that nobody accepted (IR-100). The answer is what
    /// a value computed from this one is made of.
    pub fn accepted(&mut self, at: At, val: &Val<'a>) -> Flow<'a> {
        let all = val.flow.all();
        if all.raw {
            self.refuse(
                "not_accepted",
                at,
                "This is what a model wrote and nobody accepted; use the rows that `check` accepts, the result of `verify` or the rows a person answered.",
            );
        }
        Flow::new(false, all.class)
    }

    /// The same for an Option, whose value may still be model output.
    pub fn opened(&mut self, at: At, val: &Val<'a>) -> Class {
        let own = Flow::new(val.flow.raw, val.flow.all().class);
        self.accepted(at, &Val::new(Ty::Unknown, own)).class
    }

    /// An accepted value of type `ty`.
    pub fn take(&mut self, e: &'a Expr, ty: &Ty<'a>) -> Flow<'a> {
        let val = self.expect(e, ty);
        self.accepted(e.at, &val)
    }

    /// The reason of a stop.
    pub fn reason(&mut self, e: &'a Expr) {
        let class = self.take(e, &Ty::Text).class;
        let known = self.reasons.entry(e.at.0).or_insert(class);
        *known = class.max(*known);
    }

    /// Notes what leaves the program at a place.
    pub fn leaves(&mut self, at: At, class: Class, row: &Ty<'a>) {
        let row = row.shape(self.program);
        self.places.insert(at.0, Place { class, row });
    }

    pub fn condition(&mut self, e: &'a Expr) -> Flow<'a> {
        let val = self.expr(e, Some(&Ty::Bool));
        self.is_condition(e.at, &val)
    }

    /// IR-74.
    pub fn is_condition(&mut self, at: At, val: &Val<'a>) -> Flow<'a> {
        if !takes(&Ty::Bool, &val.ty) {
            self.refuse(
                "type_error",
                at,
                match val.ty {
                    Ty::Option(_) => format!(
                        "A condition is a Bool, and this is {}; open it with `or_else`, `is_some` or `switch`.",
                        val.ty
                    ),
                    _ => format!(
                        "A condition is a Bool, and this is {}; compare it with something.",
                        val.ty
                    ),
                },
            );
            return Flow::plain();
        }
        self.accepted(at, val)
    }

    /// Gives a value a name.
    pub fn bind(&mut self, at: At, name: &'a str, val: Val<'a>) {
        let val = if val.ty.fits_limits() {
            Val::new(val.ty, val.flow.bounded())
        } else {
            self.refuse_name(
                "type_error",
                at,
                name,
                format!("The type of `{name}` is too large; give its records a named type."),
            );
            Val::unknown()
        };
        self.scope.insert(name, val);
    }

    fn body(&mut self, body: &'a Body, want: Option<&Ty<'a>>) -> Val<'a> {
        let mut bound = Vec::new();
        for step in &body.steps {
            match &step.kind {
                StepKind::Let { name, value } => {
                    let val = self.expr(value, None);
                    self.bind(step.at, name, val);
                    bound.push(name.as_str());
                }
                StepKind::Verify { value }
                | StepKind::Write { value }
                | StepKind::Ignore { value, .. } => {
                    self.expr(value, None);
                }
                StepKind::StopIf { cond, reason } => {
                    self.condition(cond);
                    self.reason(reason);
                }
            }
        }
        let result = match want {
            Some(want) => self.expect(&body.result, want),
            None => self.expr(&body.result, None),
        };
        for name in bound {
            self.scope.remove(name);
        }
        result
    }

    /// The value of an expression. `want` is the type that its place asks
    /// for; the caller still compares.
    pub fn expr(&mut self, e: &'a Expr, want: Option<&Ty<'a>>) -> Val<'a> {
        self.looked = self.looked.saturating_add(1);
        match &e.kind {
            ExprKind::Bool(_) => Val::plain(Ty::Bool),
            ExprKind::Int(_) => Val::plain(Ty::Int),
            ExprKind::Dec(_) => Val::plain(Ty::Dec),
            ExprKind::Text(_) => Val::plain(Ty::Text),
            ExprKind::Date(_) => Val::plain(Ty::Date),
            ExprKind::Month(_) => Val::plain(Ty::Month),
            ExprKind::Currency(_) => Val::plain(Ty::Currency),
            ExprKind::Money { currency, .. } => {
                Val::plain(Currency::parse(currency).map_or(Ty::Unknown, |c| Ty::Money(Some(c))))
            }
            ExprKind::None => Val::plain(Ty::Unknown.option()),
            ExprKind::Enum { ty, .. } => Val::plain(Ty::Enum(ty)),
            ExprKind::Name(name) => self.name(name),
            ExprKind::Template(parts) => self.template(parts),
            ExprKind::Some(value) => {
                let inner = match want {
                    Some(Ty::Option(inner)) => {
                        Val::new((**inner).clone(), self.expect(value, inner).flow)
                    }
                    _ => self.expr(value, None),
                };
                Val::new(inner.ty.option(), inner.flow.around())
            }
            ExprKind::List(items) => self.list(items, want),
            ExprKind::Record {
                ty: Some(ty),
                fields,
            } => self.typed_record(e.at, ty, fields),
            ExprKind::Record { ty: None, fields } => self.free_record(e.at, fields),
            ExprKind::Field { of, name } => {
                let val = self.expr(of, None);
                self.field(e.at, &val, name)
            }
            ExprKind::Unary { op, value } => self.unary(*op, value),
            ExprKind::Binary { op, left, right } => self.binary(e.at, *op, left, right),
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => {
                let class = self.condition(cond).class;
                let a = self.body(then, want);
                let b = self.body(otherwise, want);
                self.branches(e.at, vec![a, b], want, class)
            }
            ExprKind::Switch { on, arms } => self.switch(e.at, on, arms, want),
            ExprKind::Stop { reason } => {
                self.reason(reason);
                Val::unknown()
            }
            ExprKind::Verify {
                value,
                against,
                args,
            } => self.verify(e.at, value, against, args),
            ExprKind::Call { name, args, named } => self.call(e.at, name, args, named, want),
            ExprKind::Lambda { .. }
            | ExprKind::Type(_)
            | ExprKind::Contract(_)
            | ExprKind::Rounding(_)
            | ExprKind::Side(_) => Val::unknown(),
        }
    }

    fn name(&mut self, name: &str) -> Val<'a> {
        if let Some(val) = self.scope.get(name) {
            return val.clone();
        }
        match self.program.defs.get(name).map(|d| &d.kind) {
            Some(DefinitionKind::Const { ty, .. }) => Val::plain(Ty::of(self.program, ty)),
            _ => Val::unknown(),
        }
    }

    fn template(&mut self, parts: &'a [Part]) -> Val<'a> {
        let mut flow = Flow::plain();
        for part in parts {
            let Part::Expr(e) = part else {
                continue;
            };
            let val = self.expr(e, None);
            if !val.ty.is_plain() {
                let hint = match val.ty {
                    Ty::Option(_) => "open it first with `or_else`, `must` or `switch`",
                    Ty::List(_) => "write `len(…)`, or `join(…)` for a list of texts",
                    _ => "write one of its fields",
                };
                self.refuse(
                    "type_error",
                    e.at,
                    format!("`{}` is no part of a text; {hint}.", val.ty),
                );
            }
            flow = flow.join(&self.accepted(e.at, &val));
        }
        Val::new(Ty::Text, flow)
    }

    fn list(&mut self, items: &'a [Expr], want: Option<&Ty<'a>>) -> Val<'a> {
        if let Some(Ty::List(inner)) = want {
            let mut flow = None;
            for item in items {
                let val = self.expect(item, inner);
                flow = Some(join_flow(flow, val.flow));
            }
            return Val::new(
                (**inner).clone().list(),
                flow.unwrap_or(Flow::plain()).around(),
            );
        }
        let mut one: Option<Val<'a>> = None;
        for item in items {
            let val = self.expr(item, None);
            one = Some(match one {
                None => val,
                Some(before) => match before.ty.join(&val.ty) {
                    Some(ty) => Val::new(ty, before.flow.join(&val.flow)),
                    None => {
                        self.mismatch(item.at, &before.ty, &val.ty);
                        Val::unknown()
                    }
                },
            });
        }
        let one = one.unwrap_or(Val::unknown());
        Val::new(one.ty.list(), one.flow.around())
    }

    /// One value of several, of which the run takes one because of data of
    /// this class.
    fn branches(
        &mut self,
        at: At,
        vals: Vec<Val<'a>>,
        want: Option<&Ty<'a>>,
        class: Class,
    ) -> Val<'a> {
        let mut ty = want.cloned().unwrap_or(Ty::Unknown);
        let mut flow = None;
        for val in vals {
            if want.is_none() {
                ty = ty.join(&val.ty).unwrap_or_else(|| {
                    self.mismatch(at, &ty, &val.ty);
                    Ty::Unknown
                });
            }
            if val.ty != Ty::Unknown {
                flow = Some(join_flow(flow, val.flow));
            }
        }
        Val::new(ty, flow.unwrap_or(Flow::plain()).under(false, class))
    }

    fn switch(&mut self, at: At, on: &'a Expr, arms: &'a [Arm], want: Option<&Ty<'a>>) -> Val<'a> {
        let val = self.expr(on, None);
        let class = self.opened(on.at, &val);
        let mut inside = Val::unknown();
        match &val.ty {
            Ty::Unknown => {}
            Ty::Option(ty) => {
                inside = Val::new((**ty).clone(), val.flow.part(INSIDE));
                if arms
                    .iter()
                    .any(|a| !matches!(a.case.as_str(), "Some" | "None"))
                {
                    self.refuse(
                        "switch_cases",
                        at,
                        format!("This is {}; its cases are `Some(name)` and `None`.", val.ty),
                    );
                }
            }
            Ty::Enum(name) => {
                let values: Vec<&str> = match self.program.defs.get(*name).map(|d| &d.kind) {
                    Some(DefinitionKind::Enum { values }) => {
                        values.iter().map(|v| v.name.as_str()).collect()
                    }
                    _ => INVOICE_KINDS.to_vec(),
                };
                self.enum_cases(at, name, &values, arms);
            }
            other => {
                let message =
                    format!("`switch` takes an Option or an enum, and this is {other}; use `if`.");
                self.refuse("type_error", on.at, message);
            }
        }
        let mut vals = Vec::new();
        for arm in arms {
            if let Some(bind) = &arm.bind {
                self.bind(bind.at, &bind.name, inside.clone());
            }
            vals.push(match want {
                Some(want) => self.expect(&arm.value, want),
                None => self.expr(&arm.value, None),
            });
            if let Some(bind) = &arm.bind {
                self.scope.remove(bind.name.as_str());
            }
        }
        self.branches(at, vals, want, class)
    }

    fn enum_cases(&mut self, at: At, name: &str, values: &[&str], arms: &[Arm]) {
        let mut written = BTreeSet::new();
        for arm in arms {
            written.insert(arm.case.as_str());
            if matches!(arm.case.as_str(), "Some" | "None") {
                self.refuse(
                    "switch_cases",
                    arm.at,
                    format!("`{name}` is an enum; its cases are {}.", listed(values)),
                );
                return;
            }
            if !values.contains(&arm.case.as_str()) {
                let message = format!(
                    "`{name}` has no value `{}`; it has {}.",
                    arm.case,
                    listed(values)
                );
                let full = format!("{name}.{}", arm.case);
                self.refuse_name("unknown_enum_value", arm.at, &full, message);
            }
        }
        let missing: Vec<&str> = values
            .iter()
            .filter(|v| !written.contains(*v))
            .copied()
            .collect();
        if !missing.is_empty() {
            let missing = listed(&missing);
            let message = format!("Add a case for each value of `{name}`; missing: {missing}.");
            self.refuse_name("switch_cases", at, &missing, message);
        }
    }

    /// A field of a record. `source` is the row's own origin if the type has
    /// no field of that name (IR-32).
    fn field(&mut self, at: At, val: &Val<'a>, name: &'a str) -> Val<'a> {
        if val.ty == Ty::Unknown {
            return Val::unknown();
        }
        if let Ty::Record(ty) = &val.ty
            && let Some(DefinitionKind::Record { fields }) =
                self.program.defs.get(*ty).map(|d| &d.kind)
            && let Some(field) = fields.iter().find(|f| f.name == name)
        {
            return Val::new(Ty::of(self.program, &field.ty), val.flow.part(name));
        }
        let Some(fields) = val.ty.fields(self.program) else {
            let message = match &val.ty {
                Ty::Option(_) => format!(
                    "Open the {} with `must`, `switch` or `or_else` before `.{name}`.",
                    val.ty
                ),
                Ty::List(_) => format!(
                    "A {} has no fields; take one row with `first`, or each row with `select`.",
                    val.ty
                ),
                _ => format!("A {} has no fields.", val.ty),
            };
            self.refuse("type_error", at, message);
            return Val::unknown();
        };
        if let Some((_, ty)) = fields.iter().find(|(field, _)| *field == name) {
            return Val::new(ty.clone(), val.flow.part(name));
        }
        if name == "source" {
            return Val::new(Ty::Source, Flow::new(false, val.flow.all().class));
        }
        let all: Vec<&str> = fields.iter().map(|(field, _)| *field).collect();
        let message = format!("{} has no field `{name}`; it has {}.", val.ty, listed(&all));
        self.refuse_name("unknown_record_field", at, name, message);
        Val::unknown()
    }

    /// The fields that a spread gives, or `None` when they are not known.
    /// `seen` counts the spreads of each record type in one record: a third of
    /// one type gives nothing that the second did not.
    fn spread(
        &mut self,
        e: &'a Expr,
        seen: &mut BTreeSet<(&'a str, bool)>,
    ) -> Option<Vec<(&'a str, Val<'a>)>> {
        let val = self.expr(e, None);
        if val.ty == Ty::Unknown {
            return None;
        }
        if let Ty::Record(name) = val.ty
            && !seen.insert((name, false))
            && !seen.insert((name, true))
        {
            return Some(Vec::new());
        }
        let Some(fields) = val.ty.fields(self.program) else {
            let message = format!(
                "`...` copies the fields of a record, and this is {}.",
                val.ty
            );
            self.refuse("type_error", e.at, message);
            return None;
        };
        Some(
            fields
                .into_iter()
                .map(|(name, ty)| (name, Val::new(ty, val.flow.part(name))))
                .collect(),
        )
    }

    fn typed_record(&mut self, at: At, name: &'a str, items: &'a [RecordItem]) -> Val<'a> {
        let ty = Ty::Record(name);
        let fields = ty.fields(self.program).unwrap_or_default();
        let all_written: BTreeSet<&str> = items.iter().filter_map(written_name).collect();
        let mut written: BTreeMap<&str, Flow<'a>> = BTreeMap::new();
        let mut copied: BTreeMap<&str, (At, Val<'a>)> = BTreeMap::new();
        let mut twice = BTreeSet::new();
        let mut spread_types = BTreeSet::new();
        let mut known = true;
        for item in items {
            match item {
                RecordItem::Field { name, value, .. } => {
                    let val = match fields.iter().find(|(field, _)| field == name) {
                        Some((_, ty)) => self.expect(value, ty),
                        None => self.expr(value, None),
                    };
                    written.insert(name, val.flow);
                }
                RecordItem::Spread(e) => match self.spread(e, &mut spread_types) {
                    Some(given) => {
                        for (name, val) in given {
                            if all_written.contains(name) || twice.contains(name) {
                                continue;
                            }
                            if copied.insert(name, (e.at, val)).is_some() {
                                twice.insert(name);
                            }
                        }
                    }
                    None => known = false,
                },
            }
        }
        let mut flows = Vec::new();
        for (field, ty) in &fields {
            if let Some(flow) = written.remove(field) {
                flows.push(flow);
                continue;
            }
            if twice.contains(field) {
                let message =
                    format!("Two spreads give the field `{field}`; write it out yourself.");
                self.refuse_name("duplicate_record_field", at, field, message);
                flows.push(Flow::plain());
                continue;
            }
            flows.push(match copied.remove(field) {
                Some((spread, val)) => {
                    if !takes(ty, &val.ty) {
                        let message = format!(
                            "The field `{field}` of `{name}` is {ty}, and the copied one is {}; write it out.",
                            val.ty
                        );
                        self.refuse_name("type_error", spread, field, message);
                    }
                    val.flow
                }
                None => {
                    if known {
                        let message = format!("Give `{name}` its field `{field}` of type {ty}.");
                        self.refuse_name("missing_record_field", at, field, message);
                    }
                    Flow::plain()
                }
            });
        }
        let conditions = match self.program.defs.get(name).map(|d| &d.kind) {
            Some(DefinitionKind::Record { fields }) => fields.iter().any(|f| f.condition.is_some()),
            _ => false,
        };
        if conditions {
            self.result(name, flows.clone());
        }
        let names = fields.iter().map(|(field, _)| *field);
        Val::new(ty, Flow::record(names.zip(flows)))
    }

    fn free_record(&mut self, at: At, items: &'a [RecordItem]) -> Val<'a> {
        let mut fields: Vec<(&'a str, Val<'a>)> = Vec::new();
        let mut places: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
        let mut twice = BTreeSet::new();
        let mut spread_types = BTreeSet::new();
        for item in items {
            let (given, is_written) = match item {
                RecordItem::Field { at, name, value } => {
                    let val = self.expr(value, None);
                    if name == "source" && !val.ty.fits(&Ty::Source) {
                        let message = "A field named `source` holds the origin of a row; give this one another name.";
                        self.refuse_name("reserved_field", *at, name, message.to_owned());
                    }
                    (vec![(name.as_str(), val)], true)
                }
                RecordItem::Spread(e) => {
                    let Some(given) = self.spread(e, &mut spread_types) else {
                        return Val::unknown();
                    };
                    (given, false)
                }
            };
            for (name, val) in given {
                match places.get(name).copied() {
                    None => {
                        places.insert(name, (fields.len(), is_written));
                        fields.push((name, val));
                    }
                    Some((place, before)) => {
                        if !before && !is_written {
                            twice.insert(name);
                        }
                        if is_written {
                            twice.remove(name);
                            places.insert(name, (place, true));
                            if let Some(field) = fields.get_mut(place) {
                                field.1 = val;
                            }
                        }
                    }
                }
            }
        }
        for name in twice {
            let message = format!("Two spreads give the field `{name}`; write it out yourself.");
            self.refuse_name("duplicate_record_field", at, name, message);
        }
        let flow = Flow::record(fields.iter().map(|(name, val)| (*name, val.flow.clone())));
        let types = fields.into_iter().map(|(name, val)| (name, val.ty));
        Val::new(Ty::Fields(Rc::new(types.collect())), flow)
    }

    fn unary(&mut self, op: UnaryOp, value: &'a Expr) -> Val<'a> {
        if op == UnaryOp::Not {
            return Val::new(Ty::Bool, self.condition(value));
        }
        let val = self.expr(value, None);
        let flow = self.accepted(value.at, &val);
        if !matches!(val.ty, Ty::Unknown | Ty::Int | Ty::Dec | Ty::Money(_)) {
            let message = format!(
                "`-` takes an Int, a Dec or a Money, and this is {}.",
                val.ty
            );
            self.refuse("type_error", value.at, message);
            return Val::unknown();
        }
        Val::new(val.ty, flow)
    }

    fn binary(&mut self, at: At, op: BinaryOp, left: &'a Expr, right: &'a Expr) -> Val<'a> {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let flow = self.condition(left).join(&self.condition(right));
            return Val::new(Ty::Bool, flow);
        }
        let a = self.expr(left, None);
        let numbers = Ty::Dec.list();
        let want = (op == BinaryOp::In && a.ty == Ty::Dec).then_some(&numbers);
        let b = self.expr(right, want);
        if op == BinaryOp::Add
            && let (Ty::List(_) | Ty::Unknown, Ty::List(_)) | (Ty::List(_), Ty::Unknown) =
                (&a.ty, &b.ty)
        {
            let flow = a.flow.join(&b.flow);
            return match a.ty.join(&b.ty) {
                Some(ty) => Val::new(ty, flow),
                None => {
                    let message = format!(
                        "`+` joins two tables of one row type, and these are {} and {}.",
                        a.ty, b.ty
                    );
                    self.refuse("type_error", at, message);
                    Val::unknown()
                }
            };
        }
        let flow = self.accepted(left.at, &a);
        let flow = flow.join(&self.accepted(right.at, &b));
        match operator(op, &a.ty, &b.ty) {
            Ok(ty) => Val::new(ty, flow),
            Err(message) => {
                self.refuse("type_error", at, message);
                Val::unknown()
            }
        }
    }

    /// IR-101: the value is released and no other argument.
    fn verify(
        &mut self,
        at: At,
        value: &'a Expr,
        against: &str,
        args: &'a [Expr],
    ) -> Val<'a> {
        let params = match self.program.defs.get(against).map(|d| &d.kind) {
            Some(DefinitionKind::Contract { params, .. }) => params.as_slice(),
            _ => &[],
        };
        let mut result = None;
        let mut class = Class::Public;
        for (arg, param) in args.iter().zip(params) {
            let ty = Ty::of(self.program, &param.ty);
            let val = self.expect(arg, &ty);
            class = class.max(val.flow.all().class);
            if result.is_none() && arg == value {
                result = Some(Val::new(val.ty, val.flow.released()));
            }
        }
        self.leaves(at, class, &Ty::Unknown);
        result.unwrap_or(Val::unknown())
    }
}

fn written_name(item: &RecordItem) -> Option<&str> {
    match item {
        RecordItem::Field { name, .. } => Some(name),
        RecordItem::Spread(_) => None,
    }
}

fn join_flow<'a>(before: Option<Flow<'a>>, flow: Flow<'a>) -> Flow<'a> {
    match before {
        None => flow,
        Some(before) => before.join(&flow),
    }
}

/// Whether a value of type `found` may stand where `wanted` is asked for: an
/// `Int` also as a `Dec` (IR-31), and a `Money` as a `Money<C>`, whose currency
/// only the run can compare.
pub fn takes<'a>(wanted: &Ty<'a>, found: &Ty<'a>) -> bool {
    found.fits(wanted)
        || matches!(
            (wanted, found),
            (Ty::Unknown, _) | (Ty::Dec, Ty::Int) | (Ty::Money(_), Ty::Money(None))
        )
}

pub fn one_currency(a: Option<Currency>, b: Option<Currency>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// The table of IR-80, without tables and conditions.
fn operator<'a>(op: BinaryOp, a: &Ty<'a>, b: &Ty<'a>) -> Result<Ty<'a>, String> {
    let sign = match op {
        BinaryOp::Add => "+",
        BinaryOp::Subtract => "-",
        BinaryOp::Multiply => "*",
        BinaryOp::Equal => "==",
        BinaryOp::NotEqual => "!=",
        BinaryOp::Less => "<",
        BinaryOp::LessOrEqual => "<=",
        BinaryOp::Greater => ">",
        BinaryOp::GreaterOrEqual => ">=",
        BinaryOp::In => "in",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
    };
    let no = |hint: &str| Err(format!("`{sign}` does not take {a} and {b}{hint}"));
    if matches!(a, Ty::Option(_)) || (matches!(b, Ty::Option(_))) {
        return no("; open the Option first with `or_else`, `must`, `is_some` or `switch`.");
    }
    match op {
        BinaryOp::Add | BinaryOp::Subtract | BinaryOp::Multiply => match (a, b) {
            (Ty::Unknown, ty) | (ty, Ty::Unknown)
                if ty.is_number() || matches!(ty, Ty::Unknown | Ty::Money(_)) =>
            {
                Ok(if op == BinaryOp::Multiply && !matches!(ty, Ty::Money(_)) {
                    Ty::Unknown
                } else {
                    ty.clone()
                })
            }
            (Ty::Int, Ty::Int) => Ok(Ty::Int),
            (a, b) if a.is_number() && b.is_number() => Ok(Ty::Dec),
            (Ty::Money(m), Ty::Int) | (Ty::Int, Ty::Money(m)) if op == BinaryOp::Multiply => {
                Ok(Ty::Money(*m))
            }
            (Ty::Money(_), Ty::Dec) | (Ty::Dec, Ty::Money(_)) if op == BinaryOp::Multiply => {
                no("; write `portion(m, a, b, half_up)`, which says how to round.")
            }
            (Ty::Money(m), Ty::Money(n)) if op != BinaryOp::Multiply => {
                if one_currency(*m, *n) {
                    Ok(Ty::Money(if m == n { *m } else { None }))
                } else {
                    no("; change one with `convert` first.")
                }
            }
            (Ty::Text, _) | (_, Ty::Text) if op == BinaryOp::Add => {
                no("; join texts inside one, as in `\"{a} {b}\"`.")
            }
            _ => no("."),
        },
        BinaryOp::Equal | BinaryOp::NotEqual => {
            if a.compares(b) {
                Ok(Ty::Bool)
            } else {
                no("; both sides are of one type.")
            }
        }
        BinaryOp::In => match b {
            Ty::Unknown => Ok(Ty::Bool),
            Ty::List(item) if a.compares(item) => Ok(Ty::Bool),
            _ => no("; write a value and a list of its type."),
        },
        BinaryOp::Less | BinaryOp::LessOrEqual | BinaryOp::Greater | BinaryOp::GreaterOrEqual => {
            if a.has_order() && b.has_order() && ordered(a, b) {
                Ok(Ty::Bool)
            } else {
                no("; an order has two numbers, dates, months or amounts of one currency.")
            }
        }
        BinaryOp::And | BinaryOp::Or => Ok(Ty::Bool),
    }
}

fn ordered(a: &Ty<'_>, b: &Ty<'_>) -> bool {
    match (a, b) {
        (Ty::Money(m), Ty::Money(n)) => one_currency(*m, *n),
        (Ty::Unknown, _) | (_, Ty::Unknown) => true,
        (a, b) => a == b || (a.is_number() && b.is_number()),
    }
}
