//! The functions of the language on types (`spec/v1/ir.md`, "Functions").

use std::collections::BTreeMap;
use std::rc::Rc;

use mandate_runtime::Currency;
use mandate_runtime::table::SumOf;

use super::flow::{Flow, INSIDE};
use super::types::Ty;
use super::values::{Val, Values, one_currency};
use crate::ir::{At, Class, DefinitionKind, Expr, ExprKind};

type Named<'a> = &'a BTreeMap<String, Expr>;

impl<'a> Values<'a> {
    /// The value of a call. Its shape was checked with the names.
    pub fn call(
        &mut self,
        at: At,
        name: &'a str,
        args: &'a [Expr],
        named: Named<'a>,
        want: Option<&Ty<'a>>,
    ) -> Val<'a> {
        if let Some(DefinitionKind::Fn {
            params, returns, ..
        }) = self.program.defs.get(name).map(|d| &d.kind)
        {
            let mut flows = Vec::new();
            for (i, param) in params.iter().enumerate() {
                let ty = Ty::of(self.program, &param.ty);
                let arg = args.get(i).or_else(|| named.get(&param.name));
                flows.push(arg.map_or(Flow::plain(), |arg| self.expect(arg, &ty).flow));
            }
            let flow = self.result(name, flows);
            return Val::new(Ty::of(self.program, returns), flow);
        }
        match (name, args) {
            ("ask", []) => self.ask(at, named),
            ("currency" | "abs", [m]) => self.amount(name, m),
            ("portion", [m, a, b, _]) => {
                let val = self.expr(m, None);
                let flow = self.accepted(m.at, &val);
                let flow = flow.join(&self.take(a, &Ty::Dec));
                let flow = flow.join(&self.take(b, &Ty::Dec));
                if !self.money(m.at, &val.ty) {
                    return Val::unknown();
                }
                Val::new(val.ty, flow)
            }
            ("convert", [m, rate, to, _]) => {
                let flow = self.take(m, &Ty::Money(None));
                let flow = flow.join(&self.take(rate, &Ty::Dec));
                Val::new(
                    currency_of(to).map_or(Ty::Unknown, |c| Ty::Money(Some(c))),
                    flow,
                )
            }
            ("ratio", [a, b, digits, _]) => self.ratio(at, a, b, digits),
            ("mentions", [text, value]) => {
                let flow = self.take(text, &Ty::Text);
                let val = self.expr(value, None);
                let flow = flow.join(&self.accepted(value.at, &val));
                if !matches!(
                    val.ty,
                    Ty::Unknown | Ty::Text | Ty::Int | Ty::Dec | Ty::Money(_) | Ty::Date
                ) {
                    let message = format!(
                        "`mentions` looks for a text, a number, an amount or a date, and this is {}.",
                        val.ty
                    );
                    self.refuse("type_error", value.at, message);
                }
                Val::new(Ty::Bool, flow)
            }
            ("len", [x]) => {
                let val = self.expr(x, None);
                let class = match val.ty {
                    Ty::List(_) => self.opened(x.at, &val),
                    _ => self.accepted(x.at, &val).class,
                };
                if !matches!(val.ty, Ty::Unknown | Ty::Text | Ty::List(_)) {
                    let message = format!("`len` counts a text or a list, and this is {}.", val.ty);
                    self.refuse("type_error", x.at, message);
                }
                Val::new(Ty::Int, Flow::new(false, class))
            }
            ("is_some" | "is_none", [o]) => {
                let (_, class) = self.option(name, o);
                Val::new(Ty::Bool, Flow::new(false, class))
            }
            ("must", [o, reason]) => {
                let (inside, _) = self.option(name, o);
                self.reason(reason);
                inside
            }
            ("or_else", [o, other]) => {
                let (inside, class) = self.option(name, o);
                let val = if inside.ty == Ty::Unknown {
                    self.expr(other, want)
                } else {
                    self.expect(other, &inside.ty)
                };
                let ty = if inside.ty == Ty::Unknown {
                    val.ty
                } else {
                    inside.ty
                };
                Val::new(ty, inside.flow.join(&val.flow).under(false, class))
            }
            _ => match simple(name) {
                Some((params, returns)) => {
                    let mut flow = Flow::plain();
                    for (arg, ty) in args.iter().zip(params) {
                        flow = flow.join(&self.take(arg, &ty));
                    }
                    Val::new(returns, flow)
                }
                None => self.table_call(at, name, args, named),
            },
        }
    }

    fn table_call(&mut self, at: At, name: &'a str, args: &'a [Expr], named: Named<'a>) -> Val<'a> {
        match (name, args) {
            ("filter", [t, f]) => {
                let (table, row) = self.table(t);
                let class = self.test(f, row).class;
                chosen(table, class)
            }
            ("any" | "all", [t, f]) => {
                let (table, row) = self.table(t);
                let class = self.opened(t.at, &table);
                let flow = self.test(f, row);
                Val::new(Ty::Bool, flow.under(false, class))
            }
            ("select", [t, f]) => {
                let (table, row) = self.table(t);
                let class = row.flow.all().class;
                let made = self.apply(f, vec![row]);
                made_rows(made, class, &table.flow)
            }
            ("sort", [t, keys @ ..]) => {
                let (table, row) = self.table(t);
                let mut class = Class::Public;
                for key in keys {
                    let key = match &key.kind {
                        ExprKind::Call { args, .. } => args.first().unwrap_or(key),
                        _ => key,
                    };
                    let val = self.apply(key, vec![row.clone()]);
                    class = class.max(self.accepted(key.at, &val).class);
                    if !(val.ty.has_order() || matches!(val.ty, Ty::Text | Ty::Bool | Ty::Enum(_)))
                    {
                        let message = format!(
                            "A sort key is a number, amount, date, month, text, enum or Bool, and this is {}.",
                            val.ty
                        );
                        self.refuse("type_error", key.at, message);
                    }
                }
                chosen(table, class)
            }
            ("group", [t]) => {
                let (table, row) = self.table(t);
                let class = row.flow.all().class;
                let key = self.key(named.get("by"), row);
                let table = chosen(table, key.flow.all().class);
                let flow = table.flow.clone();
                let made = match named.get("as") {
                    Some(make) => self.apply(make, vec![key, table]),
                    None => Val::unknown(),
                };
                made_rows(made, class, &flow)
            }
            ("unique", [t]) => {
                let (table, row) = self.table(t);
                let class = self.key(named.get("by"), row).flow.all().class;
                let table = chosen(table, class);
                sets([("kept", table.clone()), ("repeated", table)])
            }
            ("sum", [t, f]) => self.sum(at, t, f),
            ("min" | "max", [t, f]) => {
                let (table, row) = self.table(t);
                let class = self.opened(t.at, &table);
                let val = self.apply(f, vec![row]);
                let flow = self.accepted(f.at, &val);
                if !val.ty.has_order() {
                    let message = format!(
                        "`{name}` takes a number, amount, date or month of each row, and this is {}.",
                        val.ty
                    );
                    self.refuse("type_error", f.at, message);
                    return Val::unknown();
                }
                Val::new(val.ty.option(), flow.around().under(false, class))
            }
            ("first", [t]) => {
                let (table, row) = self.table(t);
                let flow = row.flow.around().under(table.flow.raw, table.flow.class);
                Val::new(row.ty.option(), flow)
            }
            ("match_exact", [l, r]) => self.match_exact(at, l, r, named),
            ("check", [t, contract]) => {
                let (table, row) = self.table(t);
                let whole = self.opened(t.at, &table).max(row.flow.all().class);
                self.leaves(at, whole, &row.ty);
                let mut class = Class::Public;
                if let ExprKind::Contract(name) = &contract.kind {
                    self.contract_takes(contract.at, name, &[&row]);
                    class = self.result(name, vec![row.flow.released()]).class;
                }
                let open = record([("row", row.clone()), ("unmet", Val::plain(Ty::Text.list()))]);
                let open = Val::new(Ty::Open(Rc::new(row.ty)), open.flow);
                let accepted = Val::new(table.ty, table.flow.released());
                sets([
                    ("accepted", chosen(accepted, class)),
                    ("open", chosen(rows(open), class)),
                ])
            }
            ("ask_each", [t]) => {
                let (table, row) = self.table(t);
                let mut class = self.opened(t.at, &table);
                if let Some(question) = named.get("question") {
                    let val = self.apply(question, vec![row.clone()]);
                    class = class.max(self.accepted(result_at(question), &val).class);
                    self.is_text(question.at, &val);
                }
                self.leaves(at, class.max(row.flow.all().class), &row.ty);
                let answer = self.written_type(named.get("answer"));
                let flow = Flow::record([
                    ("row", row.flow.released()),
                    ("answer", Flow::new(false, class)),
                ]);
                rows(Val::new(Ty::Answered(Rc::new((row.ty, answer))), flow))
            }
            ("infer_each", [t]) => self.infer_each(at, t, named),
            ("read_sheet" | "read_csv", [input, ..]) => {
                let ty = self.written_type(named.get("as"));
                self.readable(named.get("as").map_or(at, |e| e.at), &ty);
                self.read(input, ty)
            }
            ("read_efatura", [input]) => {
                let currency = named.get("currency").and_then(currency_of);
                self.read(input, currency.map_or(Ty::Unknown, Ty::EInvoice))
            }
            ("read_text_folder", [input]) => self.read(input, Ty::Document),
            ("write_new_csv", [_, file, table]) => {
                let class = self.take(file, &Ty::Text).class;
                self.sheet(at, table, class);
                Val::plain(Ty::Receipt)
            }
            ("write_new_workbook", [_, file, sheets]) => {
                let class = self.take(file, &Ty::Text).class;
                self.leaves(at, class, &Ty::Unknown);
                if let ExprKind::List(sheets) = &sheets.kind {
                    for sheet in sheets {
                        if let ExprKind::Call { args, .. } = &sheet.kind
                            && let [name, table] = args.as_slice()
                        {
                            let class = self.take(name, &Ty::Text).class;
                            self.sheet(sheet.at, table, class);
                        }
                    }
                }
                Val::plain(Ty::Receipt)
            }
            _ => Val::unknown(),
        }
    }

    fn money(&mut self, at: At, ty: &Ty<'a>) -> bool {
        let is_money = matches!(ty, Ty::Unknown | Ty::Money(_));
        if !is_money {
            self.mismatch(at, &Ty::Money(None), ty);
        }
        is_money
    }

    fn amount(&mut self, name: &str, e: &'a Expr) -> Val<'a> {
        let val = self.expr(e, None);
        let flow = self.accepted(e.at, &val);
        if name == "currency" {
            self.money(e.at, &val.ty);
            return Val::new(Ty::Currency, flow);
        }
        if !matches!(val.ty, Ty::Unknown | Ty::Int | Ty::Dec | Ty::Money(_)) {
            let message = format!(
                "`abs` takes an Int, a Dec or a Money, and this is {}.",
                val.ty
            );
            self.refuse("type_error", e.at, message);
            return Val::unknown();
        }
        Val::new(val.ty, flow)
    }

    fn ratio(&mut self, at: At, a: &'a Expr, b: &'a Expr, digits: &'a Expr) -> Val<'a> {
        let x = self.expr(a, None);
        let y = self.expr(b, None);
        let flow = self.accepted(a.at, &x);
        let flow = flow.join(&self.accepted(b.at, &y));
        let flow = flow.join(&self.take(digits, &Ty::Int));
        let fits = match (&x.ty, &y.ty) {
            (Ty::Money(m), Ty::Money(n)) => one_currency(*m, *n),
            (Ty::Unknown, ty) | (ty, Ty::Unknown) => {
                ty.is_number() || matches!(ty, Ty::Unknown | Ty::Money(_))
            }
            (x, y) => x.is_number() && y.is_number(),
        };
        if !fits {
            let message = format!(
                "`ratio` takes two numbers or two amounts of one currency, and these are {} and {}.",
                x.ty, y.ty
            );
            self.refuse("type_error", at, message);
        }
        Val::new(Ty::Dec, flow)
    }

    /// The value inside an Option, and the class of the whole.
    fn option(&mut self, name: &str, e: &'a Expr) -> (Val<'a>, Class) {
        let val = self.expr(e, None);
        let class = self.opened(e.at, &val);
        match &val.ty {
            Ty::Unknown => (Val::unknown(), class),
            Ty::Option(ty) => {
                let inside = Val::new((**ty).clone(), val.flow.part(INSIDE));
                (inside, class)
            }
            other => {
                let message =
                    format!("`{name}` takes an Option, and this is {other}, always there.");
                self.refuse("type_error", e.at, message);
                (Val::unknown(), class)
            }
        }
    }

    /// A table and one row of it.
    fn table(&mut self, e: &'a Expr) -> (Val<'a>, Val<'a>) {
        let val = self.expr(e, None);
        let row = match &val.ty {
            Ty::List(ty) => Val::new((**ty).clone(), val.flow.part(INSIDE)),
            Ty::Unknown => Val::unknown(),
            other => {
                let message = format!("A table belongs here, and this is {other}.");
                self.refuse("type_error", e.at, message);
                Val::unknown()
            }
        };
        if val.ty == Ty::Unknown || matches!(val.ty, Ty::List(_)) {
            (val, row)
        } else {
            (Val::unknown(), row)
        }
    }

    /// What a function value gives for these arguments.
    fn apply(&mut self, e: &'a Expr, args: Vec<Val<'a>>) -> Val<'a> {
        let ExprKind::Lambda { params, body } = &e.kind else {
            return Val::unknown();
        };
        for (param, arg) in params.iter().zip(args) {
            self.bind(param.at, &param.name, arg);
        }
        let val = self.expr(body, None);
        for param in params {
            self.scope.remove(param.name.as_str());
        }
        val
    }

    fn test(&mut self, f: &'a Expr, row: Val<'a>) -> Flow<'a> {
        let val = self.apply(f, vec![row]);
        self.is_condition(result_at(f), &val)
    }

    fn key(&mut self, f: Option<&'a Expr>, row: Val<'a>) -> Val<'a> {
        let Some(f) = f else {
            return Val::unknown();
        };
        let val = self.apply(f, vec![row]);
        self.accepted(result_at(f), &val);
        let open = |ty: &Ty<'_>| matches!(ty, Ty::Option(_) | Ty::Hidden);
        if val.ty.holds(self.program, open) {
            let message = format!(
                "A key holds no Option, and this is {}; open it with `or_else` or `must`.",
                val.ty
            );
            self.refuse("type_error", result_at(f), message);
            return Val::unknown();
        }
        val
    }

    fn sum(&mut self, at: At, t: &'a Expr, f: &'a Expr) -> Val<'a> {
        let (table, row) = self.table(t);
        let class = self.opened(t.at, &table);
        let val = self.apply(f, vec![row]);
        let flow = self.accepted(result_at(f), &val).under(false, class);
        let of = match &val.ty {
            Ty::Int => SumOf::Int,
            Ty::Dec => SumOf::Dec,
            Ty::Money(Some(c)) => SumOf::Money(*c),
            Ty::Money(None) => SumOf::AnyMoney,
            Ty::Unknown if !self.refusals.is_empty() => return Val::unknown(),
            other => {
                let message = format!(
                    "`sum` adds an Int, a Dec or a Money of each row, and this is {other}."
                );
                self.refuse("type_error", result_at(f), message);
                return Val::unknown();
            }
        };
        self.sums.insert(at.0, of);
        Val::new(val.ty, flow)
    }

    /// Whether the parameters of a contract take these rows.
    fn contract_takes(&mut self, at: At, name: &str, rows: &[&Val<'a>]) {
        let Some(DefinitionKind::Contract { params, .. }) =
            self.program.defs.get(name).map(|d| &d.kind)
        else {
            return;
        };
        for (param, row) in params.iter().zip(rows) {
            let ty = Ty::of(self.program, &param.ty);
            if !super::values::takes(&ty, &row.ty) {
                let message = format!(
                    "`{name}` tests a {ty} as `{}`, and the rows here are {}.",
                    param.name, row.ty
                );
                self.refuse("type_error", at, message);
            }
        }
    }

    fn match_exact(&mut self, at: At, l: &'a Expr, r: &'a Expr, named: Named<'a>) -> Val<'a> {
        let (left_table, left) = self.table(l);
        let (right_table, right) = self.table(r);
        let class = self.opened(l.at, &left_table);
        let class = class.max(self.opened(r.at, &right_table));
        let a = self.key(named.get("left_key"), left.clone());
        let b = self.key(named.get("right_key"), right.clone());
        let keys = a.flow.join(&b.flow).all().class;
        let mut class = class.max(keys);
        if !a.ty.compares(&b.ty) {
            let message = format!(
                "Both keys are of one type, and these are {} and {}.",
                a.ty, b.ty
            );
            self.refuse("type_error", at, message);
        }
        if let Some(accept) = named.get("accept")
            && let ExprKind::Contract(name) = &accept.kind
        {
            self.contract_takes(accept.at, name, &[&left, &right]);
            let accept = self.result(name, vec![left.flow.clone(), right.flow.clone()]);
            class = class.max(accept.class);
        }
        let pair = record([("left", left.clone()), ("right", right.clone())]);
        let pair = Val::new(
            Ty::Pair(Rc::new((left.ty.clone(), right.ty.clone()))),
            pair.flow,
        );
        self.leaves(at, class.max(pair.flow.all().class), &pair.ty);
        let open = record([
            ("key", a.clone()),
            ("left", rows(left.clone())),
            ("right", rows(right.clone())),
            ("unmet", Val::plain(Ty::Text.list())),
        ]);
        let open = Val::new(Ty::Ambiguous(Rc::new((left.ty, right.ty, a.ty))), open.flow);
        sets([
            ("matched", chosen(rows(pair), class)),
            ("only_left", chosen(left_table, class)),
            ("only_right", chosen(right_table, class)),
            ("ambiguous", chosen(rows(open), class)),
        ])
    }

    fn infer_each(&mut self, at: At, t: &'a Expr, named: Named<'a>) -> Val<'a> {
        let (table, row) = self.table(t);
        self.opened(t.at, &table);
        let mut class = Class::Public;
        if let Some(give) = named.get("give") {
            let val = self.apply(give, vec![row.clone()]);
            self.is_text(give.at, &val);
            class = self.accepted(result_at(give), &val).class;
            if class > self.max_class || class == Class::Restricted {
                let message = if class == Class::Restricted {
                    "This holds restricted data, which no model may see; give it something else."
                        .to_owned()
                } else {
                    format!(
                        "This is {} data, and `max_class` is {}; raise it, or give the model something else.",
                        class_name(class),
                        class_name(self.max_class)
                    )
                };
                self.refuse("class_above_max", result_at(give), message);
            }
        }
        self.leaves(at, class, &row.ty);
        let ty = self.written_type(named.get("as"));
        let no_answer = |ty: &Ty<'_>| {
            !(ty.is_plain()
                || matches!(
                    ty,
                    Ty::Option(_) | Ty::List(_) | Ty::Record(_) | Ty::Fields(_)
                ))
        };
        if ty.holds(self.program, no_answer)
            && let Some(e) = named.get("as")
        {
            let message = format!(
                "A model answers with records, enums, texts, numbers, amounts and dates, and {ty} holds something else."
            );
            self.refuse("type_error", e.at, message);
        }
        let done = record([
            ("row", row.clone()),
            ("value", Val::new(ty.clone(), Flow::new(true, class))),
        ]);
        let done = Val::new(Ty::Reading(Rc::new((row.ty.clone(), ty))), done.flow);
        let reason = Val::new(Ty::Text, Flow::new(false, class));
        let failed = record([("row", row), ("reason", reason)]);
        sets([("done", rows(done)), ("failed", rows(failed))])
    }

    fn ask(&mut self, at: At, named: Named<'a>) -> Val<'a> {
        let mut class = Class::Public;
        if let Some(question) = named.get("question") {
            class = self.take(question, &Ty::Text).class;
        }
        self.leaves(at, class, &Ty::Unknown);
        let ty = self.written_type(named.get("answer"));
        Val::new(ty, Flow::new(false, class))
    }

    fn is_text(&mut self, at: At, val: &Val<'a>) {
        if !val.ty.fits(&Ty::Text) {
            self.mismatch(at, &Ty::Text, &val.ty);
        }
    }

    fn written_type(&self, e: Option<&'a Expr>) -> Ty<'a> {
        match e.map(|e| &e.kind) {
            Some(ExprKind::Type(ty)) => Ty::of(self.program, ty),
            _ => Ty::Unknown,
        }
    }

    fn read(&mut self, input: &'a Expr, ty: Ty<'a>) -> Val<'a> {
        let class = match &input.kind {
            ExprKind::Name(name) => match self.program.defs.get(name).map(|d| &d.kind) {
                Some(DefinitionKind::Input { class, .. }) => *class,
                _ => Class::Restricted,
            },
            _ => Class::Restricted,
        };
        let flow = Flow::new(false, class);
        sets([
            ("rows", Val::new(ty.list(), flow.clone())),
            ("rejected", Val::new(Ty::Rejected.list(), flow)),
        ])
    }

    /// A row of a file is a record of single cells.
    fn readable(&mut self, at: At, ty: &Ty<'a>) {
        let fields = match ty {
            Ty::Record(_) => ty.fields(self.program).unwrap_or_default(),
            _ => {
                let message = format!("A row is read as a record type, and {ty} is none.");
                self.refuse("type_error", at, message);
                return;
            }
        };
        for (name, field) in fields {
            if !is_cell(&field) {
                let message =
                    format!("No column can be read as {field}, the type of `{name}` in {ty}.");
                self.refuse("type_error", at, message);
            }
        }
    }

    fn sheet(&mut self, at: At, e: &'a Expr, class: Class) {
        let val = self.expr(e, None);
        let class = class.max(self.accepted(e.at, &val).class);
        let row = match &val.ty {
            Ty::List(row) => row,
            _ => &Ty::Unknown,
        };
        self.leaves(at, class, row);
        let row = match &val.ty {
            Ty::Unknown => return,
            Ty::List(row) if **row == Ty::Unknown => return,
            Ty::List(row) => row.fields(self.program),
            _ => None,
        };
        let Some(fields) = row else {
            let message = format!(
                "A sheet is a table of records, and this is {}; use `select(t, r => {{ name: … }})`.",
                val.ty
            );
            self.refuse("type_error", e.at, message);
            return;
        };
        for (name, field) in fields {
            if !is_cell(&field) && field != Ty::Source {
                let message = format!(
                    "The column `{name}` is {field}, which does not fit in a cell; choose the fields with `select`."
                );
                self.refuse("type_error", e.at, message);
                return;
            }
        }
    }
}

fn is_cell(ty: &Ty<'_>) -> bool {
    match ty {
        Ty::Option(inside) => inside.is_plain(),
        ty => ty.is_plain(),
    }
}

fn result_at(f: &Expr) -> At {
    match &f.kind {
        ExprKind::Lambda { body, .. } => body.at,
        _ => f.at,
    }
}

fn currency_of(e: &Expr) -> Option<Currency> {
    match &e.kind {
        ExprKind::Currency(code) => Currency::parse(code).ok(),
        _ => None,
    }
}

fn class_name(class: Class) -> &'static str {
    match class {
        Class::Public => "public",
        Class::Internal => "internal",
        Class::Confidential => "confidential",
        Class::Restricted => "restricted",
    }
}

fn record<'a, const N: usize>(fields: [(&'static str, Val<'a>); N]) -> Val<'a> {
    let flow = Flow::record(fields.iter().map(|(name, val)| (*name, val.flow.clone())));
    let types = fields.into_iter().map(|(name, val)| (name, val.ty));
    Val::new(Ty::Fields(Rc::new(types.collect())), flow)
}

/// A named result with sets has them as fields; the names are checked
/// before.
fn sets<'a, const N: usize>(sets: [(&'static str, Val<'a>); N]) -> Val<'a> {
    record(sets)
}

fn rows(row: Val<'_>) -> Val<'_> {
    Val::new(row.ty.list(), row.flow.around())
}

/// Rows made from others keep the origin of those, which has their class, and
/// their number is what the other table's was.
fn made_rows<'a>(made: Val<'a>, class: Class, table: &Flow<'a>) -> Val<'a> {
    let flow = made.flow.with_source(class);
    let made = rows(Val::new(made.ty, flow));
    Val::new(made.ty, made.flow.under(table.raw, table.class))
}

/// Rows that were chosen, ordered or divided by data of this class: which
/// ones are there tells of that data.
fn chosen(table: Val<'_>, class: Class) -> Val<'_> {
    Val::new(table.ty, table.flow.under(false, class))
}

/// The functions whose arguments and result are of one type each.
fn simple<'a>(name: &str) -> Option<(Vec<Ty<'a>>, Ty<'a>)> {
    Some(match name {
        "round" => (vec![Ty::Dec, Ty::Int], Ty::Dec),
        "div" | "mod" => (vec![Ty::Int, Ty::Int], Ty::Int),
        "add_days" | "add_months" => (vec![Ty::Date, Ty::Int], Ty::Date),
        "days_between" => (vec![Ty::Date, Ty::Date], Ty::Int),
        "month_of" => (vec![Ty::Date], Ty::Month),
        "first_day" | "last_day" => (vec![Ty::Month], Ty::Date),
        "workdays" => (vec![Ty::Date, Ty::Date, Ty::Date.list()], Ty::Int),
        "trim" | "upper" | "lower" | "lower_en" | "normalize" | "digits" => {
            (vec![Ty::Text], Ty::Text)
        }
        "slice" => (vec![Ty::Text, Ty::Int, Ty::Int], Ty::Text),
        "contains" | "starts_with" => (vec![Ty::Text, Ty::Text], Ty::Bool),
        "replace" => (vec![Ty::Text, Ty::Text, Ty::Text], Ty::Text),
        "join" => (vec![Ty::Text.list(), Ty::Text], Ty::Text),
        "valid_vkn" | "valid_tckn" | "valid_iban" => (vec![Ty::Text], Ty::Bool),
        _ => return None,
    })
}
