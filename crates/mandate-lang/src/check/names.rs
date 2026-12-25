//! Names, places, purity, sets, authority and budget: IR-6, IR-10, IR-20 to
//! IR-24, IR-30, IR-32, IR-40 to IR-44, IR-50 to IR-54, IR-60 to IR-64,
//! IR-66, IR-67, IR-72, IR-90 to IR-93, IR-99 and IR-107.

use std::collections::{BTreeMap, BTreeSet};

use mandate_runtime::{Currency, text};

use super::files;
use super::functions::{Effect, Function, Want, function};
use crate::ir::{
    At, Body, CapabilityKind, Criterion, Definition, DefinitionKind, Expr, ExprKind, Feature,
    Field, Method, Param, Part, Program, RecordItem, Step, StepKind, Type, Workflow,
};
use crate::refusal::{MAX_REFUSALS, add, listed, shown};
use crate::{Refusal, library, names};

const PLAIN_TYPES: [&str; 12] = [
    "Bool",
    "Int",
    "Dec",
    "Text",
    "Currency",
    "Date",
    "Month",
    "SourceRef",
    "Receipt",
    "Rejected",
    "Document",
    "InvoiceKind",
];

/// How many types a built-in type takes, or `None` for no such type.
fn arity(name: &str) -> Option<usize> {
    match name {
        "Option" | "List" | "Table" | "Open" => Some(1),
        "Pair" | "Ambiguous" | "Reading" | "Answered" => Some(2),
        "Money" | "EInvoice" => Some(0),
        _ => PLAIN_TYPES.contains(&name).then_some(0),
    }
}

/// What a name in sight stands for.
enum Local {
    Value,
    /// A `let` whose value was made from a set, and whether it was read.
    Made {
        at: At,
        read: bool,
    },
    /// The result of a call that gives sets, and those that were used.
    Sets {
        at: At,
        sets: &'static [&'static str],
        used: BTreeSet<&'static str>,
    },
}

/// What may stand at a place.
#[derive(Clone, Copy)]
struct Place {
    pure: bool,
    /// The workflow's own steps and result, where a write may stand.
    write: bool,
    /// The result of a body or an arm, where `stop` may stand.
    tail: bool,
}

const PURE: Place = Place {
    pure: true,
    write: false,
    tail: false,
};

impl Place {
    fn inner(self) -> Place {
        Place {
            write: false,
            tail: false,
            ..self
        }
    }

    fn tail(self, tail: bool) -> Place {
        Place { tail, ..self }
    }
}

pub struct Names<'a> {
    program: &'a Program,
    pub refusals: Vec<Refusal>,
    scope: BTreeMap<&'a str, Local>,
    here: &'a str,
    refers: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// The library functions that are called.
    called: BTreeSet<&'static str>,
    features: BTreeSet<Feature>,
    asks: u64,
    person: bool,
    reads: BTreeSet<&'a str>,
    writes: BTreeSet<&'a str>,
    /// The functions of the `use` lists.
    imported: BTreeSet<&'a str>,
    /// How often a set, or a value made from one, was read.
    reads_of_sets: usize,
    /// The parameters that the static criteria of each contract read.
    tested: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// The parameters through which a contract releases a value.
    released: Vec<(At, &'a str, Vec<&'a str>)>,
}

impl<'a> Names<'a> {
    /// Looks at every definition.
    pub fn of(program: &'a Program) -> Names<'a> {
        let mut names = Names {
            program,
            refusals: Vec::new(),
            scope: BTreeMap::new(),
            here: "",
            refers: BTreeMap::new(),
            called: BTreeSet::new(),
            features: BTreeSet::new(),
            asks: 0,
            person: false,
            reads: BTreeSet::new(),
            writes: BTreeSet::new(),
            imported: program
                .uses
                .iter()
                .flat_map(|u| u.names.iter().map(|n| n.name.as_str()))
                .collect(),
            reads_of_sets: 0,
            tested: BTreeMap::new(),
            released: Vec::new(),
        };
        names.unknown_imports();
        for (name, definition) in super::in_order(program) {
            if names.refusals.len() == MAX_REFUSALS {
                break;
            }
            names.here = name;
            names.definition(name, definition);
        }
        names
    }

    /// The rules that hold between definitions, for a program whose names
    /// all resolve.
    pub fn whole(&mut self) {
        self.workflows();
        self.cycles();
        self.unused_imports();
        self.untested();
        for (_, definition) in super::in_order(self.program) {
            if let DefinitionKind::Workflow(workflow) = &definition.kind {
                self.caps(definition.at, workflow);
                self.budget(workflow);
            }
        }
        self.features();
    }

    fn refuse(&mut self, reason: &'static str, at: At, name: &str, message: String) {
        let refusal = Refusal::new(reason, at, message).naming(name);
        add(&mut self.refusals, refusal);
    }

    fn def(&self, name: &str) -> Option<&'a DefinitionKind> {
        self.program.defs.get(name).map(|d| &d.kind)
    }

    fn refer(&mut self, name: &str) {
        if let Some((name, _)) = self.program.defs.get_key_value(name) {
            self.refers.entry(self.here).or_default().insert(name);
        }
    }

    fn definition(&mut self, name: &'a str, definition: &'a Definition) {
        let at = definition.at;
        let is_fn = matches!(definition.kind, DefinitionKind::Fn { .. });
        if arity(name).is_some()
            || ["File", "Folder", "None", "Some"].contains(&name)
            || Currency::parse(name).is_ok()
            || names::KEYWORDS.contains(&name)
            || names::ROUNDING.contains(&name)
            || (is_fn && (function(name).is_some() || ["date", "month"].contains(&name)))
        {
            self.taken(at, name, "the language");
        }
        match &definition.kind {
            DefinitionKind::Role { .. }
            | DefinitionKind::Input { .. }
            | DefinitionKind::Output { .. } => {}
            DefinitionKind::Enum { values } => {
                self.items(values.iter().map(|v| {
                    let labels = [v.label.as_deref().unwrap_or(&v.name)];
                    (v.at, v.name.as_str(), v.label.as_deref(), labels.to_vec())
                }));
            }
            DefinitionKind::Record { fields } => self.record(fields),
            DefinitionKind::Const { ty, value } => {
                self.ty(ty);
                self.expr(value, PURE);
            }
            DefinitionKind::Contract { params, accept } => {
                if params.is_empty() {
                    let message =
                        format!("Give `{name}` a parameter; it is what the contract tests.");
                    self.refuse("wrong_shape", at, name, message);
                }
                self.contract(params, accept);
            }
            DefinitionKind::Fn {
                params,
                returns,
                body,
            } => {
                self.params(params);
                self.ty(returns);
                self.body(body, PURE);
            }
            DefinitionKind::Workflow(workflow) => {
                self.params(&workflow.params);
                self.ty(&workflow.returns);
                self.role(workflow.owner.at, &workflow.owner.name);
                let place = Place {
                    pure: false,
                    write: true,
                    tail: false,
                };
                self.body(&workflow.body, place);
            }
        }
        self.scope.clear();
    }

    fn taken(&mut self, at: At, name: &str, by: &str) {
        let message = format!("The name `{name}` belongs to {by}; choose another one.");
        self.refuse("name_taken", at, name, message);
    }

    fn items(&mut self, items: impl Iterator<Item = (At, &'a str, Option<&'a str>, Vec<&'a str>)>) {
        let mut seen = BTreeSet::new();
        let mut labels = BTreeSet::new();
        for (at, name, own, all) in items {
            if !seen.insert(name) {
                let message = format!("`{name}` stands here twice; keep one.");
                self.refuse("duplicate_item", at, name, message);
                continue;
            }
            if own == Some(name) {
                let message = format!("Leave out the label of `{name}`: it equals the name.");
                self.refuse("redundant_label", at, name, message);
            }
            for label in all {
                if !labels.insert(text::level(label)) {
                    let message = format!(
                        "Two items are labelled \"{}\", white space aside; change one.",
                        shown(label)
                    );
                    self.refuse("duplicate_label", at, label, message);
                }
            }
        }
    }

    fn record(&mut self, fields: &'a [Field]) {
        self.items(fields.iter().map(|f| {
            let labels = f.headers().chain(f.currency_headers()).collect();
            (f.at, f.name.as_str(), f.label.as_deref(), labels)
        }));
        for field in fields {
            self.ty(&field.ty);
            if field.name == "source" && field.ty.name != "SourceRef" {
                let message = "A field named `source` holds the origin of the row; give it the type SourceRef or another name.";
                self.refuse("reserved_field", field.at, "source", message.to_owned());
            }
            if field.currency_label.is_some()
                && (field.ty.name != "Money" || field.ty.currency.is_some())
            {
                let message = format!(
                    "Only a plain `Money` has a currency column; take `currency` away from `{}` or give it the type Money.",
                    field.name
                );
                self.refuse("currency_label", field.at, &field.name, message);
            }
            if field.currency_label.is_none() && !field.other_currency_labels.is_empty() {
                let message = format!(
                    "Give the currency column of `{}` its first name before the others.",
                    field.name
                );
                self.refuse("currency_label", field.at, &field.name, message);
            }
            self.scope.insert(&field.name, Local::Value);
        }
        for test in fields.iter().filter_map(|f| f.condition.as_ref()) {
            self.expr(test, PURE);
        }
    }

    fn contract(&mut self, params: &'a [Param], accept: &'a [Criterion]) {
        self.params(params);
        self.items(
            accept
                .iter()
                .map(|c| (c.at, c.name.as_str(), None, vec![c.label.as_str()])),
        );
        for criterion in accept {
            if criterion.label == criterion.name {
                let message = format!(
                    "The label of `{}` equals its name; say what the criterion asks for.",
                    criterion.name
                );
                self.refuse("redundant_label", criterion.at, &criterion.name, message);
            }
            match &criterion.by {
                Method::Static { test } => self.expr(test, PURE),
                Method::Human { role } => {
                    self.role(role.at, &role.name);
                    self.features.insert(Feature::Approve);
                }
            }
        }
    }

    fn role(&mut self, at: At, name: &str) {
        if !matches!(self.def(name), Some(DefinitionKind::Role { .. })) {
            let message = format!("No role is named `{name}`; define it with `role {name} \"…\"`.");
            self.refuse("unresolved_name", at, name, message);
        }
    }

    fn params(&mut self, params: &'a [Param]) {
        for param in params {
            self.ty(&param.ty);
            self.bind(param.at, &param.name, Local::Value);
        }
    }

    /// Brings a name into sight, unless it is taken (IR-21).
    fn bind(&mut self, at: At, name: &'a str, local: Local) -> bool {
        let by = if names::KEYWORDS.contains(&name) || names::ROUNDING.contains(&name) {
            "the language"
        } else if self.program.defs.contains_key(name) {
            "a definition of the program"
        } else if self.scope.contains_key(name) {
            "another value in sight"
        } else {
            self.scope.insert(name, local);
            return true;
        };
        self.taken(at, name, by);
        false
    }

    /// Takes names out of sight, and with them the sets nobody used (IR-62).
    fn leave(&mut self, bound: Vec<&'a str>) {
        for name in bound {
            let (at, sets, used) = match self.scope.remove(name) {
                Some(Local::Sets { at, sets, used }) => (at, sets, used),
                Some(Local::Made { at, read: false }) => {
                    let message = format!(
                        "Use `{name}`, which holds rows of a set, or leave it out with `ignore({name}, \"why\")`."
                    );
                    self.refuse("set_unused", at, name, message);
                    continue;
                }
                _ => continue,
            };
            for set in sets.iter().filter(|set| !used.contains(*set)) {
                let message = format!(
                    "Use `{name}.{set}`, or leave its rows out with `ignore({name}.{set}, \"why\")`."
                );
                self.refuse("set_unused", at, &format!("{name}.{set}"), message);
            }
        }
    }

    fn ty(&mut self, ty: &'a Type) {
        let name = ty.name.as_str();
        let bare = ty.currency.is_none() && ty.args.is_empty();
        if let Some(def) = self.def(name) {
            if !matches!(
                def,
                DefinitionKind::Record { .. } | DefinitionKind::Enum { .. }
            ) {
                let message = format!("`{name}` is no type; use a record or an enum.");
                self.refuse("unknown_type", ty.at, name, message);
            } else if !bare {
                let message = format!("`{name}` takes no arguments; write `{name}` alone.");
                self.refuse("type_arguments", ty.at, name, message);
            }
            self.refer(name);
            return;
        }
        let Some(count) = arity(name) else {
            let message = format!("No type is named `{name}`; define it or use a built-in type.");
            self.refuse("unknown_type", ty.at, name, message);
            return;
        };
        let currency = match name {
            "Money" => true,
            "EInvoice" => ty.currency.is_some(),
            _ => ty.currency.is_none(),
        };
        if !currency || ty.args.len() != count {
            let example = match (name, count) {
                ("EInvoice", _) => "a currency, as in `EInvoice<TRY>`".to_owned(),
                ("Money", _) => "one currency or nothing, as in `Money<TRY>`".to_owned(),
                (_, 0) => "no arguments".to_owned(),
                (_, 1) => format!("one type, as in `{name}<Text>`"),
                _ => format!("two types, as in `{name}<A, B>`"),
            };
            let message = format!("`{name}` takes {example}.");
            self.refuse("type_arguments", ty.at, name, message);
        }
        if let Some(code) = &ty.currency
            && Currency::parse(code).is_err()
        {
            let message = format!("`{code}` is no currency code.");
            self.refuse("currency", ty.at, code, message);
        }
        for arg in &ty.args {
            self.ty(arg);
        }
    }

    fn body(&mut self, body: &'a Body, place: Place) {
        let mut bound = Vec::new();
        for step in &body.steps {
            self.step(step, place, &mut bound);
        }
        self.expr(&body.result, place.tail(true));
        self.leave(bound);
    }

    fn step(&mut self, step: &'a Step, place: Place, bound: &mut Vec<&'a str>) {
        match &step.kind {
            StepKind::Let { name, value } => {
                let sets = match &value.kind {
                    ExprKind::Call { name, .. } => function(name).map_or(&[][..], |f| f.sets),
                    _ => &[],
                };
                let local = if sets.is_empty() {
                    let before = self.reads_of_sets;
                    self.expr(value, place.inner());
                    if self.reads_of_sets == before {
                        Local::Value
                    } else {
                        Local::Made {
                            at: step.at,
                            read: false,
                        }
                    }
                } else {
                    self.call(value, place.inner(), Stands::Named);
                    Local::Sets {
                        at: step.at,
                        sets,
                        used: BTreeSet::new(),
                    }
                };
                if self.bind(step.at, name, local) {
                    bound.push(name);
                }
            }
            StepKind::Verify { value } => {
                if matches!(value.kind, ExprKind::Verify { .. }) {
                    self.expr(value, place.inner());
                } else {
                    self.wrong_step(step.at, "verify");
                }
            }
            StepKind::Write { value } => {
                if matches!(&value.kind, ExprKind::Call { name, .. } if library::writes(name)) {
                    self.expr(value, place.tail(false));
                } else {
                    self.wrong_step(step.at, "write");
                }
            }
            StepKind::Ignore { value, .. } => self.expr(value, place.inner()),
            StepKind::StopIf { cond, reason } => {
                self.expr(cond, place.inner());
                self.expr(reason, place.inner());
            }
        }
    }

    fn wrong_step(&mut self, at: At, step: &str) {
        let message = format!("A `{step}` step holds a {step} and nothing else.");
        self.refuse("wrong_shape", at, step, message);
    }

    fn value_place(&mut self, at: At, what: &str) {
        let message = format!("A value belongs here, and {what} is none.");
        self.refuse("wrong_place", at, what, message);
    }

    fn expr(&mut self, e: &'a Expr, place: Place) {
        let sub = place.inner();
        match &e.kind {
            ExprKind::Bool(_)
            | ExprKind::Int(_)
            | ExprKind::Dec(_)
            | ExprKind::Text(_)
            | ExprKind::Money { .. }
            | ExprKind::Date(_)
            | ExprKind::Month(_)
            | ExprKind::Currency(_)
            | ExprKind::None => {}
            ExprKind::Lambda { .. } => self.value_place(e.at, "a function value"),
            ExprKind::Type(_) => self.value_place(e.at, "a type"),
            ExprKind::Contract(_) => self.value_place(e.at, "a contract"),
            ExprKind::Rounding(_) => self.value_place(e.at, "a rounding mode"),
            ExprKind::Side(_) => self.value_place(e.at, "`left`"),
            ExprKind::Some(value) | ExprKind::Unary { value, .. } => self.expr(value, sub),
            ExprKind::Enum { ty, value } => self.enum_value(e.at, ty, value),
            ExprKind::Name(name) => self.name(e.at, name),
            ExprKind::Template(parts) => {
                for part in parts {
                    if let Part::Expr(part) = part {
                        self.expr(part, sub);
                    }
                }
            }
            ExprKind::List(items) => items.iter().for_each(|item| self.expr(item, sub)),
            ExprKind::Record { ty, fields } => self.record_value(e.at, ty.as_deref(), fields, sub),
            ExprKind::Field { of, name } => self.field(e.at, of, name, sub),
            ExprKind::Binary { left, right, .. } => {
                self.expr(left, sub);
                self.expr(right, sub);
            }
            ExprKind::If {
                cond,
                then,
                otherwise,
            } => {
                self.expr(cond, sub);
                self.body(then, place);
                self.body(otherwise, place);
            }
            ExprKind::Switch { on, arms } => {
                self.expr(on, sub);
                let mut cases = BTreeSet::new();
                let mut option = 0_usize;
                for arm in arms {
                    let is_option = matches!(arm.case.as_str(), "Some" | "None");
                    option = option.saturating_add(usize::from(is_option));
                    if !cases.insert(arm.case.as_str()) {
                        self.cases(arm.at, &format!("Write the case `{}` once.", arm.case));
                    }
                    if arm.bind.is_some() != (arm.case == "Some") {
                        self.cases(
                            arm.at,
                            "Only `Some(name)` names the value inside, and it always does.",
                        );
                    }
                    let bound = arm
                        .bind
                        .iter()
                        .filter(|b| self.bind(b.at, &b.name, Local::Value))
                        .map(|b| b.name.as_str())
                        .collect();
                    self.expr(&arm.value, place.tail(true));
                    self.leave(bound);
                }
                if option != 0 && (option != 2 || arms.len() != 2) {
                    self.cases(
                        e.at,
                        "Write `Some(name)` and `None` together and no other case beside them.",
                    );
                }
            }
            ExprKind::Stop { reason } => {
                if !place.tail {
                    let message = "Write `stop` only as the result of a branch, an arm or a body.";
                    self.refuse("wrong_place", e.at, "stop", message.to_owned());
                }
                self.expr(reason, sub);
            }
            ExprKind::Verify {
                value,
                against,
                args,
            } => self.verify(e.at, value, against, args, sub),
            ExprKind::Call { .. } => self.call(e, place, Stands::Free),
        }
    }

    fn cases(&mut self, at: At, message: &str) {
        let refusal = Refusal::new("switch_cases", at, message);
        add(&mut self.refusals, refusal);
    }

    fn enum_value(&mut self, at: At, ty: &str, value: &str) {
        let values: Vec<&str> = match self.def(ty) {
            Some(DefinitionKind::Enum { values }) => {
                self.refer(ty);
                values.iter().map(|v| v.name.as_str()).collect()
            }
            None if ty == "InvoiceKind" => super::types::INVOICE_KINDS.to_vec(),
            _ => {
                let message = format!("No enum is named `{ty}`.");
                self.refuse("unknown_type", at, ty, message);
                return;
            }
        };
        if !values.contains(&value) {
            let message = format!("`{ty}` has no value `{value}`; it has {}.", listed(&values));
            self.refuse("unknown_enum_value", at, &format!("{ty}.{value}"), message);
        }
    }

    fn name(&mut self, at: At, name: &str) {
        match self.scope.get_mut(name) {
            Some(Local::Value) => {
                if let Some((name, _)) = self.scope.get_key_value(name) {
                    self.tested.entry(self.here).or_default().insert(*name);
                }
                return;
            }
            Some(Local::Made { read, .. }) => {
                *read = true;
                self.reads_of_sets = self.reads_of_sets.saturating_add(1);
                return;
            }
            Some(Local::Sets { sets, .. }) => {
                let message = format!(
                    "`{name}` holds the sets {}; name one, as in `{name}.{}`.",
                    listed(sets),
                    sets.first().unwrap_or(&"rows")
                );
                self.refuse("set_expected", at, name, message);
                return;
            }
            None => {}
        }
        let what = match self.def(name) {
            Some(DefinitionKind::Const { .. }) => {
                self.refer(name);
                return;
            }
            None => {
                let message = format!(
                    "Nothing in sight is named `{name}`; use a parameter, an earlier `let` or a constant."
                );
                self.refuse("unresolved_name", at, name, message);
                return;
            }
            Some(kind) => kind_name(kind),
        };
        let message = format!("A value belongs here, and `{name}` is {what}.");
        self.refuse("wrong_place", at, name, message);
    }

    fn field(&mut self, at: At, of: &'a Expr, field: &str, place: Place) {
        if let ExprKind::Name(name) = &of.kind
            && let Some(Local::Sets { sets, used, .. }) = self.scope.get_mut(name.as_str())
        {
            if let Some(set) = sets.iter().find(|set| **set == field) {
                used.insert(set);
                self.reads_of_sets = self.reads_of_sets.saturating_add(1);
                return;
            }
            let message = format!("`{name}` has no set `{field}`; it has {}.", listed(sets));
            self.refuse("unknown_set", at, field, message);
            return;
        }
        if field == "row" && self.is_reading(of) {
            return;
        }
        self.expr(of, place);
    }

    fn record_value(&mut self, at: At, ty: Option<&str>, items: &'a [RecordItem], place: Place) {
        let fields = match ty.map(|ty| (ty, self.def(ty))) {
            None => None,
            Some((ty, Some(DefinitionKind::Record { fields }))) => {
                self.refer(ty);
                Some((ty, fields))
            }
            Some((ty, _)) => {
                let message = format!("No record type is named `{ty}`.");
                self.refuse("unknown_type", at, ty, message);
                None
            }
        };
        let mut seen = BTreeSet::new();
        for item in items {
            match item {
                RecordItem::Spread(value) => self.expr(value, place),
                RecordItem::Field { at, name, value } => {
                    if !seen.insert(name.as_str()) {
                        let message = format!("Give the field `{name}` once.");
                        self.refuse("duplicate_item", *at, name, message);
                    }
                    if let Some((ty, fields)) = fields
                        && !fields.iter().any(|f| f.name == *name)
                    {
                        let all: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                        let message =
                            format!("`{ty}` has no field `{name}`; it has {}.", listed(&all));
                        self.refuse("unknown_record_field", *at, name, message);
                    }
                    self.expr(value, place);
                }
            }
        }
    }

    fn verify(
        &mut self,
        at: At,
        value: &'a Expr,
        against: &'a str,
        args: &'a [Expr],
        place: Place,
    ) {
        for arg in args {
            self.expr(arg, place);
        }
        let Some(DefinitionKind::Contract { params, accept }) = self.def(against) else {
            let message = format!("No contract is named `{against}`.");
            self.refuse("unresolved_name", at, against, message);
            return;
        };
        self.refer(against);
        if args.len() != params.len() {
            let message = format!(
                "`{against}` has {} parameters and gets {} values; give one for each.",
                params.len(),
                args.len()
            );
            self.refuse("contract_parameters", at, against, message);
        } else if !args.contains(value) {
            let message = format!(
                "Give the verified value itself, written the same way, as an argument of `{against}`."
            );
            self.refuse("verify_value", at, against, message);
        }
        let through = args.iter().zip(params).filter(|(arg, _)| *arg == value);
        let through = through.map(|(_, param)| param.name.as_str()).collect();
        self.released.push((at, against, through));
        let human = accept
            .iter()
            .filter(|c| matches!(c.by, Method::Human { .. }))
            .count();
        if human > 0 {
            self.person = true;
            self.asks = self.asks.saturating_add(human as u64);
            if place.pure {
                let message = format!(
                    "`{against}` asks a person, which only a step of the workflow itself may do."
                );
                self.refuse("not_pure", at, against, message);
            }
        }
    }

    fn call(&mut self, e: &'a Expr, place: Place, stands: Stands) {
        let ExprKind::Call { name, args, named } = &e.kind else {
            return;
        };
        let at = e.at;
        if let Some(def) = self.def(name) {
            if let DefinitionKind::Fn { params, .. } = def {
                self.refer(name);
                self.own_call(at, name, params, args.len(), named.keys());
            } else {
                let message = format!("`{name}` is {}, not a function.", kind_name(def));
                self.refuse("unknown_function", at, name, message);
            }
            for arg in args.iter().chain(named.values()) {
                self.expr(arg, place.inner());
            }
            return;
        }
        let Some(f) = function(name) else {
            let message = format!(
                "No function is named `{name}`; define it with `fn` or use one of the language."
            );
            self.refuse("unknown_function", at, name, message);
            return;
        };
        if let Some(library) = library::owner(name) {
            self.called.insert(f.name);
            if !self.imported.contains(name.as_str()) {
                let message = format!("Add `use {library}.{{{name}}}` at the top.");
                self.refuse("not_imported", at, name, message);
            }
        }
        self.standing(at, f, place, stands);
        self.arguments(at, f, args, named.keys());
        for (i, arg) in args.iter().enumerate() {
            if let Some(want) = f.args.get(i).copied().or(f.rest) {
                self.argument(f, want, arg, place);
            }
        }
        for (name, arg) in named {
            if let Some(want) = f.wants(name) {
                self.argument(f, want, arg, place);
            }
        }
        self.written_names(name, args);
        match f.effect {
            Effect::Infer => {
                self.features.insert(Feature::Infer);
            }
            Effect::Ask => {
                self.features.insert(Feature::Ask);
                self.person = true;
                let count = match named.get("max").map(|max| &max.kind) {
                    Some(ExprKind::Int(max)) => *max,
                    _ => 1,
                };
                self.asks = self.asks.saturating_add(count);
            }
            Effect::None | Effect::Read | Effect::Write => {}
        }
    }

    /// Where a call may stand: IR-44, IR-61, IR-62 and IR-91.
    fn standing(&mut self, at: At, f: &Function, place: Place, stands: Stands) {
        let name = f.name;
        if place.pure && f.effect != Effect::None {
            let message = format!(
                "`{name}` stands only in the body of the workflow itself, outside a function value."
            );
            self.refuse("not_pure", at, name, message);
        } else if f.effect == Effect::Write && !place.write {
            let message = format!("Write `{name}` as a step or as the result of the workflow.");
            self.refuse("wrong_place", at, name, message);
        }
        if name == "desc" && stands != Stands::Key {
            let message = "`desc` stands only as a key of `sort`.";
            self.refuse("wrong_place", at, name, message.to_owned());
        }
        if name == "sheet" && stands != Stands::Sheet {
            let message = "`sheet` stands only in the list of `write_new_workbook`.";
            self.refuse("wrong_place", at, name, message.to_owned());
        }
        if !f.sets.is_empty() && stands != Stands::Named {
            let message = format!(
                "Name the result first, `let r = {name}(…)`, and use its sets {}.",
                listed(f.sets)
            );
            self.refuse("set_expected", at, name, message);
        }
    }

    fn own_call(
        &mut self,
        at: At,
        name: &str,
        params: &[Param],
        positional: usize,
        named: impl Iterator<Item = &'a String>,
    ) {
        let mut given = positional;
        for key in named {
            match params.iter().position(|p| p.name == *key) {
                None => {
                    let message = format!("`{name}` has no parameter `{key}`.");
                    self.refuse("unknown_argument", at, key, message);
                    return;
                }
                Some(place) if place < positional => {
                    let message = format!("`{name}` gets `{key}` twice; give it once.");
                    self.refuse("argument_count", at, name, message);
                    return;
                }
                Some(_) => given = given.saturating_add(1),
            }
        }
        if given != params.len() {
            let all: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
            let message = format!(
                "Give `{name}` each of its parameters once: {}.",
                listed(&all)
            );
            self.refuse("argument_count", at, name, message);
        }
    }

    fn arguments(
        &mut self,
        at: At,
        f: &Function,
        args: &[Expr],
        named: impl Iterator<Item = &'a String> + Clone,
    ) {
        let name = f.name;
        for key in named.clone().filter(|key| f.wants(key).is_none()) {
            let message = format!("`{name}` has no argument `{key}`.");
            self.refuse("unknown_argument", at, key, message);
        }
        let few = args.len() < f.least();
        if few || (f.rest.is_none() && args.len() > f.args.len()) {
            let takes = if f.open_ended {
                format!("{} or {}", f.least(), f.args.len())
            } else {
                f.args.len().to_string()
            };
            let message = format!(
                "`{name}` takes {takes} positional arguments and gets {}.",
                args.len()
            );
            self.refuse("argument_count", at, name, message);
        }
        for (key, _) in f.named {
            if !named.clone().any(|n| n == key) {
                let message = format!("Give `{name}` the argument `{key}:`.");
                self.refuse("argument_count", at, name, message);
            }
        }
    }

    fn wrong_argument(&mut self, at: At, f: &Function, expected: &str) {
        let message = format!("`{}` takes {expected} here.", f.name);
        self.refuse("wrong_argument", at, f.name, message);
    }

    fn argument(&mut self, f: &'static Function, want: Want, e: &'a Expr, place: Place) {
        let sub = place.inner();
        match (want, &e.kind) {
            (Want::Value, _) => self.expr(e, sub),
            (Want::Lambda(count), ExprKind::Lambda { params, body }) if params.len() == count => {
                self.lambda(params, body);
            }
            (Want::Lambda(1), _) => self.wrong_argument(e.at, f, "a function value, `r => …`,"),
            (Want::Lambda(_), _) => {
                self.wrong_argument(e.at, f, "a function value of two, `(k, g) => …`,");
            }
            (Want::Key, ExprKind::Call { name, .. }) if name == "desc" => {
                self.call(e, sub, Stands::Key);
            }
            (Want::Key, ExprKind::Lambda { params, body }) if params.len() == 1 => {
                self.lambda(params, body);
            }
            (Want::Key, _) => {
                self.wrong_argument(e.at, f, "keys, `r => …` or `desc(r => …)`,");
            }
            (Want::Rounding, ExprKind::Rounding(_))
            | (Want::Side, ExprKind::Side(_))
            | (Want::Currency, ExprKind::Currency(_))
            | (Want::Text, ExprKind::Text(_)) => {}
            (Want::Rounding, _) => {
                self.wrong_argument(e.at, f, "a rounding mode, half_up, half_even or down,");
            }
            (Want::Side, _) => self.wrong_argument(e.at, f, "only `left`"),
            (Want::Currency, _) => self.wrong_argument(e.at, f, "a currency code such as TRY"),
            (Want::Text, _) => self.wrong_argument(e.at, f, "a constant text without `{…}`"),
            (Want::Type, ExprKind::Type(ty)) => self.ty(ty),
            (Want::Answer, ExprKind::Type(ty)) => {
                self.ty(ty);
                let fits = match ty.name.as_str() {
                    "Bool" | "Date" | "Int" | "Text" => true,
                    "Money" => ty.currency.is_some(),
                    name => matches!(self.def(name), Some(DefinitionKind::Enum { .. })),
                };
                if !fits {
                    let message =
                        "An answer is an enum of the program, Bool, Money<C>, Date, Int or Text.";
                    self.refuse("answer_type", e.at, &ty.name, message.to_owned());
                }
            }
            (Want::Type | Want::Answer, _) => self.wrong_argument(e.at, f, "a type"),
            (Want::Count, ExprKind::Int(1..)) => {}
            (Want::Count, _) => self.wrong_argument(e.at, f, "a written number of at least 1"),
            (Want::Contract(count), ExprKind::Contract(name)) => {
                self.contract_argument(e.at, f, name, count);
            }
            (Want::Contract(_), _) => self.wrong_argument(e.at, f, "the name of a contract"),
            (Want::Role, _) => {
                self.place_argument(e, f, "role", |k| matches!(k, DefinitionKind::Role { .. }));
            }
            (Want::Input, _) => {
                let input = |k: &DefinitionKind| matches!(k, DefinitionKind::Input { .. });
                if let Some(name) = self.place_argument(e, f, "input", input) {
                    self.reads.insert(name);
                }
            }
            (Want::Output, _) => {
                let output = |k: &DefinitionKind| matches!(k, DefinitionKind::Output { .. });
                if let Some(name) = self.place_argument(e, f, "output", output) {
                    self.writes.insert(name);
                }
            }
            (Want::Sheets, ExprKind::List(items)) if !items.is_empty() => {
                for item in items {
                    if matches!(&item.kind, ExprKind::Call { name, .. } if name == "sheet") {
                        self.call(item, sub, Stands::Sheet);
                    } else {
                        self.wrong_argument(item.at, f, "sheets, `sheet(\"…\", rows)`,");
                    }
                }
            }
            (Want::Sheets, _) => {
                self.wrong_argument(e.at, f, "a written list of sheets, `[sheet(\"…\", rows)]`,");
            }
        }
    }

    fn lambda(&mut self, params: &'a [crate::ir::Named], body: &'a Expr) {
        let bound = params
            .iter()
            .filter(|p| self.bind(p.at, &p.name, Local::Value))
            .map(|p| p.name.as_str())
            .collect();
        self.expr(body, PURE);
        self.leave(bound);
    }

    fn contract_argument(&mut self, at: At, f: &Function, name: &'a str, count: usize) {
        let Some(DefinitionKind::Contract { params, accept }) = self.def(name) else {
            let message = format!("No contract is named `{name}`.");
            self.refuse("unresolved_name", at, name, message);
            return;
        };
        self.refer(name);
        if let ("check", Some(param)) = (f.name, params.first()) {
            self.released.push((at, name, vec![&param.name]));
        }
        if params.len() != count {
            let message = format!(
                "`{}` takes a contract with {count} parameters, and `{name}` has {}.",
                f.name,
                params.len()
            );
            self.refuse("contract_parameters", at, name, message);
        }
        if accept.iter().any(|c| matches!(c.by, Method::Human { .. })) {
            let message = format!(
                "`{}` asks nobody; leave `human.approve` to a contract that `verify` names.",
                f.name
            );
            self.refuse("human_criterion", at, name, message);
        }
    }

    fn place_argument(
        &mut self,
        e: &'a Expr,
        f: &Function,
        kind: &str,
        fits: impl Fn(&DefinitionKind) -> bool,
    ) -> Option<&'a str> {
        if let ExprKind::Name(name) = &e.kind
            && self.def(name).is_some_and(fits)
        {
            self.refer(name);
            return Some(name);
        }
        self.wrong_argument(e.at, f, &format!("the name of an {kind} of the program"));
        None
    }

    fn workflows(&mut self) {
        let mut flows = super::in_order(self.program)
            .into_iter()
            .filter(|(_, d)| matches!(d.kind, DefinitionKind::Workflow(_)));
        let first = flows.next();
        let wrong = match (first, flows.next()) {
            (Some(_), None) => return,
            (None, _) => (At::default(), "Write one workflow; the program has none."),
            (_, Some((_, second))) => (second.at, "Keep one workflow; the program has several."),
        };
        let refusal = Refusal::new("workflow_count", wrong.0, wrong.1);
        add(&mut self.refusals, refusal);
    }

    /// Whether `e` names a parameter of this contract that holds a `Reading`.
    fn is_reading(&self, e: &Expr) -> bool {
        let Some(DefinitionKind::Contract { params, .. }) = self.def(self.here) else {
            return false;
        };
        let reading = |p: &Param| p.ty.name == "Reading";
        matches!(&e.kind, ExprKind::Name(name)
            if params.iter().any(|p| p.name == *name && reading(p)))
    }

    /// IR-107.
    fn untested(&mut self) {
        for (at, name, through) in std::mem::take(&mut self.released) {
            let Some(DefinitionKind::Contract { accept, .. }) = self.def(name) else {
                continue;
            };
            let human = |c: &Criterion| matches!(c.by, Method::Human { .. });
            let tested = self.tested.get(name);
            let read = |param: &&str| tested.is_some_and(|all| all.contains(param));
            if accept.iter().any(human) || through.iter().any(read) {
                continue;
            }
            let message = format!(
                "No criterion of `{name}` looks at the value that it releases; add one that tests it."
            );
            self.refuse("untested_value", at, name, message);
        }
    }

    /// IR-66 and IR-67.
    fn written_names(&mut self, function: &str, args: &'a [Expr]) {
        let ending = match function {
            "write_new_csv" => ".csv",
            "write_new_workbook" => ".xlsx",
            _ => return,
        };
        if let Some(name) = args.get(1)
            && let Some(message) = files::file(name, ending)
        {
            add(
                &mut self.refusals,
                Refusal::new("file_name", name.at, message),
            );
        }
        let sheets = match args.get(2).map(|e| &e.kind) {
            Some(ExprKind::List(sheets)) if function == "write_new_workbook" => sheets,
            _ => return,
        };
        let mut seen = BTreeSet::new();
        for sheet in sheets {
            let ExprKind::Call { args, .. } = &sheet.kind else {
                continue;
            };
            let Some(name) = args.first() else {
                continue;
            };
            let twice = files::sheet_key(name).is_some_and(|key| !seen.insert(key));
            let message = files::sheet(name)
                .or(twice.then_some("Two sheets of this file have one name; change one."));
            if let Some(message) = message {
                add(
                    &mut self.refusals,
                    Refusal::new("sheet_name", name.at, message),
                );
            }
        }
    }

    /// IR-23. A definition that only leads to a cycle is not named.
    fn cycles(&mut self) {
        let mut left: BTreeMap<&str, BTreeSet<&str>> = self.refers.clone();
        loop {
            let done: Vec<&str> = left
                .iter()
                .filter(|(_, to)| !to.iter().any(|n| left.contains_key(n)))
                .map(|(n, _)| *n)
                .collect();
            if done.is_empty() {
                break;
            }
            for name in done {
                left.remove(name);
            }
        }
        for (name, definition) in super::in_order(self.program) {
            if left.contains_key(name) && reaches(&left, name) {
                let message =
                    format!("`{name}` needs itself, directly or through others; break the circle.");
                self.refuse("cycle", definition.at, name, message);
            }
        }
    }

    fn unknown_imports(&mut self) {
        for u in &self.program.uses {
            for named in &u.names {
                let name = named.name.as_str();
                let message = match library::owner(name) {
                    Some(library) if library == u.from => continue,
                    Some(library) => format!("`{name}` belongs to `{library}`."),
                    None => format!("No library has a function `{name}`."),
                };
                self.refuse("unknown_import", named.at, name, message);
            }
        }
    }

    fn unused_imports(&mut self) {
        for named in self.program.uses.iter().flat_map(|u| &u.names) {
            let name = named.name.as_str();
            if !self.called.contains(name) {
                let message = format!("Nothing calls `{name}`; take it out of `use`.");
                self.refuse("unused_import", named.at, name, message);
            }
        }
    }

    fn caps(&mut self, at: At, workflow: &'a Workflow) {
        let mut infer = self.features.contains(&Feature::Infer);
        let mut reads = std::mem::take(&mut self.reads);
        let mut writes = std::mem::take(&mut self.writes);
        let mut inferred = false;
        for cap in &workflow.caps {
            let (used, text, name) = match &cap.kind {
                CapabilityKind::Read { place } => (
                    reads.remove(place.as_str()),
                    format!("fs.read({place})"),
                    place.as_str(),
                ),
                CapabilityKind::WriteNew { place } => (
                    writes.remove(place.as_str()),
                    format!("fs.write_new({place})"),
                    place.as_str(),
                ),
                CapabilityKind::Infer { .. } => {
                    if std::mem::replace(&mut inferred, true) {
                        let message = "Write `model.infer` once.".to_owned();
                        self.refuse("duplicate_item", cap.at, "model.infer", message);
                        continue;
                    }
                    let used = std::mem::replace(&mut infer, false);
                    (used, "model.infer(…)".to_owned(), "model.infer")
                }
            };
            if used {
                continue;
            }
            let exists = matches!(
                (&cap.kind, self.def(name)),
                (CapabilityKind::Infer { .. }, _)
                    | (
                        CapabilityKind::Read { .. },
                        Some(DefinitionKind::Input { .. })
                    )
                    | (
                        CapabilityKind::WriteNew { .. },
                        Some(DefinitionKind::Output { .. })
                    )
            );
            if exists {
                let message = format!("The body never uses `{text}`; take it out of `caps`.");
                self.refuse("capability_unused", cap.at, name, message);
            } else {
                let message = format!("`{text}` names no place of the program that fits it.");
                self.refuse("unresolved_name", cap.at, name, message);
            }
        }
        let missing = reads
            .into_iter()
            .map(|n| (n, format!("fs.read({n})")))
            .chain(
                writes
                    .into_iter()
                    .map(|n| (n, format!("fs.write_new({n})"))),
            )
            .chain(infer.then(|| {
                let cap = "model.infer(max_class: confidential)";
                ("model.infer", cap.to_owned())
            }));
        for (name, cap) in missing {
            let message = format!("The body needs `{cap}`; add it to `caps`.");
            self.refuse("capability_missing", at, name, message);
        }
    }

    fn budget(&mut self, workflow: &Workflow) {
        let budget = &workflow.budget;
        let infer = self.features.contains(&Feature::Infer);
        let limits = [
            (
                "tokens",
                budget.tokens.is_some(),
                infer,
                "a model is called",
            ),
            ("spend", budget.spend.is_some(), infer, "a model is called"),
            (
                "asks",
                budget.asks.is_some(),
                self.person,
                "a person is asked",
            ),
        ];
        for (name, written, needed, why) in limits {
            if needed && !written {
                let message = format!("Add `{name}` to `budget`, because {why}.");
                self.refuse("budget_missing", budget.at, name, message);
            } else if written && !needed {
                let message = format!("Take `{name}` out of `budget`; it is only for when {why}.");
                self.refuse("budget_unused", budget.at, name, message);
            }
        }
        if let Some(asks) = budget.asks
            && self.person
            && asks < self.asks
        {
            let message = format!(
                "The program can ask {} questions; raise `asks` to at least that.",
                self.asks
            );
            self.refuse("asks_too_low", budget.at, "asks", message);
        }
    }

    fn features(&mut self) {
        let written: BTreeSet<Feature> = self.program.features.iter().copied().collect();
        let used = self.features.clone();
        for feature in used.difference(&written) {
            let name = feature_name(*feature);
            let message = format!("Add \"{name}\" to `features`: the program uses it.");
            self.refuse("feature_missing", At::default(), name, message);
        }
        for feature in written.difference(&used) {
            let name = feature_name(*feature);
            let message = format!("Take \"{name}\" out of `features`: nothing uses it.");
            self.refuse("feature_unused", At::default(), name, message);
        }
    }
}

/// How a call stands where it is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    Free,
    /// The whole value of a `let`.
    Named,
    Key,
    Sheet,
}

fn feature_name(feature: Feature) -> &'static str {
    match feature {
        Feature::Approve => "approve",
        Feature::Ask => "ask",
        Feature::Infer => "infer",
    }
}

fn kind_name(kind: &DefinitionKind) -> &'static str {
    match kind {
        DefinitionKind::Role { .. } => "a role",
        DefinitionKind::Input { .. } => "an input",
        DefinitionKind::Output { .. } => "an output",
        DefinitionKind::Record { .. } => "a record type",
        DefinitionKind::Enum { .. } => "an enum",
        DefinitionKind::Const { .. } => "a constant",
        DefinitionKind::Contract { .. } => "a contract",
        DefinitionKind::Fn { .. } => "a function",
        DefinitionKind::Workflow(_) => "the workflow",
    }
}

fn reaches(edges: &BTreeMap<&str, BTreeSet<&str>>, start: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut open = vec![start];
    while let Some(name) = open.pop() {
        for next in edges.get(name).into_iter().flatten() {
            if *next == start {
                return true;
            }
            if seen.insert(*next) {
                open.push(next);
            }
        }
    }
    false
}
