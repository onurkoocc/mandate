//! G2 (language 0.8, spec/assurance.md "A model's output and critical
//! effects"): a model's own statement cannot open the way to a critical
//! effect, `MDT-E0240` with its `reason`.
//!
//! The pass reads the program the checks read (the expansion of one that
//! applies a pattern) once every check before it has passed, and walks each
//! workflow of the program as the run executes it: a function is unfolded at
//! each call with what its arguments carry, a contract at each `verify` with
//! what the `verify` hands it, a handler in the scope the run gives it
//! (spec/assurance.md "`on error` in 0.8").
//!
//! What it carries for each value is its trace ([`Trace`]): whether a
//! model's output can be in it, and whether it was read with `peek`. From
//! that it gives two of the rule's reasons: `waivable_criterion` (a traced
//! `verify` against a contract with a criterion a person may waive that is
//! not independent) and `peeked_argument` (a value read with `peek` handed
//! to a critical effect).
//!
//! A diagnostic is reported once per place and kind, in the order of its
//! place (UTF-16), then of its reason, then of its criterion's name; a place
//! in a definition of another module is reported where the program reaches
//! it, as E1501 is.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use mandate_ir::{
    DefKind, Definition, Diagnostic, Expr, ExprOp, JsObject, Language, Location, Map, Pattern,
    PatternKind, Program, Spans, Stmt, StmtOp, Value, compare_utf16, nearest_span, ptr,
};

use super::{Checker, canonical_parts, sub, sub_i};
use crate::caps::callee_path;
use crate::ty::{Ty, ty_of};

/// What a value carries for G2: whether a model's output can be in it, and
/// whether it was read with `peek`; and, for a contract's own expressions,
/// whether it reads a parameter of the contract (a part that reads none is
/// constant).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Trace {
    /// A model's output can be in it, directly or by what decided it.
    pub(crate) traced: bool,
    /// It was read with `peek`, or made from such a value.
    pub(crate) peeked: bool,
    /// It reads a parameter of the contract being unfolded.
    pub(crate) param: bool,
}

impl Trace {
    /// A value no model's output is in.
    const NONE: Trace = Trace {
        traced: false,
        peeked: false,
        param: false,
    };

    /// A model's output.
    const MODEL: Trace = Trace {
        traced: true,
        peeked: false,
        param: false,
    };

    /// What a value made of `self` and `other` carries.
    fn join(self, other: Trace) -> Trace {
        Trace {
            traced: self.traced || other.traced,
            peeked: self.peeked || other.peeked,
            param: self.param || other.param,
        }
    }

    /// `self`, traced when `on` is.
    fn traced_if(self, on: bool) -> Trace {
        Trace {
            traced: self.traced || on,
            ..self
        }
    }
}

/// The variables in scope, by name.
type Env<'a> = HashMap<&'a str, Trace>;

/// A function, workflow or skill body being walked.
#[derive(Default)]
struct Frame {
    /// What its `return`s gave.
    returned: Trace,
    /// How many model branches the walk is inside, in this body.
    within: usize,
    /// A `return` stands in a model branch's region: the body's value is
    /// traced (G2 "Model izi", implicit flow).
    region_return: bool,
}

/// What an unfolded function gives: its value, and whether its body read a
/// traced value or called a model.
#[derive(Clone, Copy)]
struct Unfolded {
    value: Trace,
    dirty: bool,
}

/// The kinds of diagnostic, in the order of the rule's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// `waivable_criterion`.
    Waivable,
    /// `peeked_argument`.
    Peeked,
}

impl Kind {
    fn reason(self) -> &'static str {
        match self {
            Kind::Waivable => "waivable_criterion",
            Kind::Peeked => "peeked_argument",
        }
    }
}

/// One diagnostic, before it is reported: its place (in the program the
/// checks read), its kind and what it names.
struct Finding {
    message: String,
    facts: JsObject,
}

/// The key a finding is kept and ordered by: its place, its kind and its
/// criterion (empty for a kind without one).
#[derive(PartialEq, Eq)]
struct Key {
    path: String,
    kind: Kind,
    criterion: String,
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_utf16(&self.path, &other.path)
            .then(self.kind.cmp(&other.kind))
            .then_with(|| compare_utf16(&self.criterion, &other.criterion))
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// G2's diagnostics of `program` (a 0.8 program every check before G2
/// passed), with `defs` the definitions it sees and `origin` the module of
/// each definition of another module. Nothing for a program before 0.8.
pub(crate) fn gate_checks(
    program: Program<'_>,
    spans: Option<&Spans>,
    defs: &Map,
    origin: &[(String, String)],
) -> Vec<Diagnostic> {
    if !program
        .language()
        .is_some_and(|l| l.at_least(Language::V0_8))
    {
        return Vec::new();
    }
    let (canonical_program, defs) = canonical_parts(program, Some(defs));
    let Some(p) = Program::of(&canonical_program) else {
        return Vec::new();
    };
    let mut checker = Checker::new(p, &defs, spans, None);
    checker.origin = origin.iter().cloned().collect();
    let mut gates = Gates {
        c: &checker,
        found: BTreeMap::new(),
        unfolded: HashMap::new(),
        consts: HashMap::new(),
        frames: Vec::new(),
        dirty: false,
    };
    for (name, d) in p.definitions() {
        if d.kind() == Some(DefKind::Workflow) {
            gates.workflow(name, d);
        }
    }
    let found = std::mem::take(&mut gates.found);
    found
        .into_iter()
        .map(|(key, f)| checker.placed(&key.path, f))
        .collect()
}

impl Checker<'_> {
    /// A finding at `path`, reported there, or, for a place in a definition
    /// of another module, where the program reaches it (as E1501 is).
    fn placed(&self, path: &str, f: Finding) -> Diagnostic {
        let (at, message, facts) = match self.elsewhere(path) {
            Some(e) => (
                e.site.clone(),
                format!("{}{}", f.message, e.said()),
                e.facts(f.facts),
            ),
            None => (path.to_owned(), f.message, f.facts),
        };
        let span = nearest_span(self.spans, &at);
        Diagnostic::new(
            "E0240",
            message,
            Location::path_span(&at, span),
            Some(facts),
        )
    }
}

/// The walk of G2.
struct Gates<'c, 'a> {
    c: &'c Checker<'a>,
    /// The findings, by place, kind and criterion.
    found: BTreeMap<Key, Finding>,
    /// Each function and skill body unfolded, by its name and what its
    /// arguments carried; `None` while it is walked.
    unfolded: HashMap<(String, Vec<Trace>), Option<Unfolded>>,
    /// Each constant's value.
    consts: HashMap<String, Trace>,
    /// The bodies being walked, the innermost last.
    frames: Vec<Frame>,
    /// Since it was last cleared, the walk read a traced value or called a
    /// model.
    dirty: bool,
}

/// Whether `ty` is, or holds, `Inferred`, `Decision` or `DecisionOutcome`,
/// through the type definitions it names (each once).
fn starts_trace(c: &Checker<'_>, ty: &Ty, seen: &mut Vec<String>) -> bool {
    match ty {
        Ty::Unknown => false,
        Ty::Record { fields } => fields.iter().any(|(_, t)| starts_trace(c, t, seen)),
        Ty::Named(n) => {
            if matches!(n.name.as_str(), "Inferred" | "Decision" | "DecisionOutcome") {
                return true;
            }
            if n.args.iter().any(|t| starts_trace(c, t, seen)) {
                return true;
            }
            if seen.contains(&n.name) {
                return false;
            }
            seen.push(n.name.clone());
            c.def_of(&n.name, DefKind::Type)
                .and_then(Definition::type_expr)
                .is_some_and(|t| starts_trace(c, &ty_of(Some(t)), seen))
        }
    }
}

impl<'a> Gates<'_, 'a> {
    /// What a parameter of type `t` starts with: a model's output when its
    /// type holds one.
    fn param_trace(&self, t: Option<mandate_ir::TypeExpr<'_>>) -> Trace {
        if starts_trace(self.c, &ty_of(t), &mut Vec::new()) {
            Trace::MODEL
        } else {
            Trace::NONE
        }
    }

    /// The scope of a body with `params` given `args` (what its positional
    /// arguments carry, in order; a parameter with none is `null`), each
    /// joined with what its type starts.
    fn params_env(&self, params: &'a [Value], args: &[Trace], contract: bool) -> Env<'a> {
        let mut env = Env::new();
        for (i, p) in params.iter().filter_map(mandate_ir::Param::of).enumerate() {
            let mut t = args
                .get(i)
                .copied()
                .unwrap_or_default()
                .join(self.param_trace(p.type_expr()));
            t.param |= contract;
            env.insert(p.name().unwrap_or_default(), t);
        }
        env
    }

    fn record(&mut self, path: String, kind: Kind, criterion: &str, f: Finding) {
        self.found
            .entry(Key {
                path,
                kind,
                criterion: criterion.to_owned(),
            })
            .or_insert(f);
    }

    // ── bodies ─────────────────────────────────────────────────────────

    /// A workflow: its body, its `ensures` and its handlers.
    fn workflow(&mut self, name: &'a str, d: Definition<'a>) {
        let base = ptr(&[&"defs", &name]);
        let env = self.params_env(d.params(), &[], false);
        self.frames.push(Frame::default());
        self.block(d.body(), &env, &sub(&base, "body"));
        if let Some(e) = d.ensures() {
            self.expr(e, &env, &sub(&base, "ensures"));
        }
        for (i, h) in d.on().iter().enumerate() {
            if let Some(e) = h.get("then").and_then(Expr::of) {
                self.expr(e, &env, &sub_i(&base, "on", i, "/then"));
            }
        }
        self.frames.pop();
    }

    /// A body (`kind` and `name` key it) unfolded with what its arguments
    /// carry: its value, and whether the walk read a traced value or called
    /// a model in it.
    fn unfold(
        &mut self,
        key: String,
        params: &'a [Value],
        body: &'a [Value],
        base: &str,
        args: Vec<Trace>,
    ) -> Trace {
        let k = (key, args);
        match self.unfolded.get(&k) {
            Some(Some(u)) => {
                self.dirty |= u.dirty;
                return u.value;
            }
            // On a cycle, which no program that reaches G2 has (E0502).
            Some(None) => return Trace::MODEL,
            None => {}
        }
        self.unfolded.insert(k.clone(), None);
        let env = self.params_env(params, &k.1, false);
        let outer = std::mem::take(&mut self.dirty);
        self.frames.push(Frame::default());
        let last = self.block(body, &env, &sub(base, "body"));
        let frame = self.frames.pop().unwrap_or_default();
        let value = last.join(frame.returned).traced_if(frame.region_return);
        let dirty = self.dirty;
        self.dirty = outer || dirty;
        self.unfolded.insert(k, Some(Unfolded { value, dirty }));
        value
    }

    /// The walk is inside one more model branch of the body it walks.
    fn enter(&mut self, on: bool) {
        if on && let Some(f) = self.frames.last_mut() {
            f.within = f.within.saturating_add(1);
        }
    }

    /// The walk left a model branch it entered with [`Gates::enter`].
    fn leave(&mut self, on: bool) {
        if on && let Some(f) = self.frames.last_mut() {
            f.within = f.within.saturating_sub(1);
        }
    }

    /// A block's statements in the order the run executes them, in a scope
    /// of their own; its value is its last statement's (G2 "Model izi",
    /// `runtime/src/interp.ts` `block`).
    fn block(&mut self, stmts: &'a [Value], outer: &Env<'a>, base: &str) -> Trace {
        let mut env = outer.clone();
        let mut last = Trace::NONE;
        for (i, v) in stmts.iter().enumerate() {
            let Some(s) = Stmt::of(v) else { continue };
            let path = format!("{base}/{i}");
            match s.op() {
                Some(StmtOp::OnError | StmtOp::Stage) => continue,
                Some(StmtOp::Report) => {
                    for (j, f) in s.fields().iter().enumerate() {
                        if let Some(e) = f.get("value").and_then(Expr::of) {
                            self.expr(e, &env, &sub_i(&path, "fields", j, "/value"));
                        }
                    }
                    continue;
                }
                _ => {}
            }
            let handlers: Vec<(usize, Stmt<'a>)> = stmts
                .iter()
                .enumerate()
                .skip(i.saturating_add(1))
                .map_while(|(j, h)| {
                    Stmt::of(h)
                        .filter(|h| h.op() == Some(StmtOp::OnError))
                        .map(|h| (j, h))
                })
                .collect();
            let before = env.clone();
            let outer_dirty = std::mem::take(&mut self.dirty);
            let (value, binds) = self.stmt(s, &env, &path);
            let read = self.dirty;
            self.dirty = outer_dirty || read;
            last = value;
            for &(n, t) in &binds {
                env.insert(n, t);
            }
            if handlers.is_empty() {
                continue;
            }
            // A handler runs in the scope before the statement, with what
            // its pattern binds; its value, and those names, are traced when
            // the statement read a traced value or called a model.
            let mut handled = Trace::NONE;
            for (j, h) in handlers {
                let mut scope = before.clone();
                let mut names = Vec::new();
                pattern_names(h.pattern(), &mut names);
                for n in names {
                    scope.insert(n, Trace::NONE.traced_if(read));
                }
                self.enter(read);
                if let Some(e) = h.then_expr() {
                    let t = self.expr(e, &scope, &format!("{base}/{j}/then"));
                    handled = handled.join(t);
                }
                self.leave(read);
            }
            handled = handled.traced_if(read);
            last = last.join(handled);
            match s.op() {
                Some(StmtOp::Let) => {
                    if let Some(n) = s.name() {
                        let t = binds.iter().find(|(b, _)| *b == n).map(|(_, t)| *t);
                        env.insert(n, t.unwrap_or_default().join(handled));
                    }
                }
                // After a handled `par`, each branch name is its branch's
                // value or what the name read before the `par`.
                Some(StmtOp::Par) => {
                    for &(n, t) in &binds {
                        let earlier = before.get(n).copied().unwrap_or_default();
                        env.insert(n, t.join(earlier));
                    }
                }
                _ => {}
            }
        }
        last
    }

    /// One statement: its value, and what it binds.
    fn stmt(&mut self, s: Stmt<'a>, env: &Env<'a>, path: &str) -> (Trace, Vec<(&'a str, Trace)>) {
        match s.op() {
            Some(StmtOp::Let) => {
                let t = self.expr_opt(s.value(), env, &sub(path, "value"));
                let binds = s.name().map(|n| vec![(n, t)]).unwrap_or_default();
                (t, binds)
            }
            Some(StmtOp::Expr) => (
                self.expr_opt(s.value(), env, &sub(path, "value")),
                Vec::new(),
            ),
            Some(StmtOp::Return) => {
                let t = self.expr_opt(s.value(), env, &sub(path, "value"));
                if let Some(f) = self.frames.last_mut() {
                    f.returned = f.returned.join(t);
                    if f.within > 0 {
                        f.region_return = true;
                    }
                }
                (Trace::NONE, Vec::new())
            }
            Some(StmtOp::If) => {
                let c = self.expr_opt(s.cond(), env, &sub(path, "cond"));
                self.enter(c.traced);
                let mut v = self.block(s.then_block(), env, &sub(path, "then"));
                if let Some(e) = s.else_block() {
                    v = v.join(self.block(e, env, &sub(path, "else")));
                }
                self.leave(c.traced);
                (v.join(c), Vec::new())
            }
            Some(StmtOp::Loop) => {
                // `until` is read in the scope around the loop, so its trace
                // is known before the body, which is in its region.
                let u = self.expr_opt(s.until(), env, &sub(path, "until"));
                self.enter(u.traced);
                let v = self.block(s.body(), env, &sub(path, "body"));
                self.leave(u.traced);
                (v, Vec::new())
            }
            Some(StmtOp::Par) => {
                let mut binds = Vec::new();
                let mut v = Trace::NONE;
                for (name, b) in s.branches() {
                    let at = format!("{path}/branches/{}", mandate_ir::ptr_token(name));
                    let t = Expr::of(b).map_or(Trace::NONE, |e| self.expr(e, env, &at));
                    v = v.join(t);
                    binds.push((name, t));
                }
                self.call_spec(
                    s.supervise().map(|c| c.args()),
                    env,
                    &sub(path, "supervise"),
                );
                (v, binds)
            }
            _ => (Trace::NONE, Vec::new()),
        }
    }

    // ── expressions ────────────────────────────────────────────────────

    fn expr_opt(&mut self, e: Option<Expr<'a>>, env: &Env<'a>, path: &str) -> Trace {
        e.map_or(Trace::NONE, |e| self.expr(e, env, path))
    }

    /// What `e` (at `path`) carries; a traced value marks the walk as having
    /// read one.
    fn expr(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let t = self.expr_inner(e, env, path);
        if t.traced {
            self.dirty = true;
        }
        t
    }

    /// The arguments of a call-like expression, each at `…/args/i/value`.
    fn args(&mut self, values: &'a [Value], env: &Env<'a>, path: &str) -> Vec<Trace> {
        values
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let at = sub_i(path, "args", i, "/value");
                self.expr_opt(a.get("value").and_then(Expr::of), env, &at)
            })
            .collect()
    }

    /// The arguments of a `supervise` (or another call spec) at `path`.
    fn call_spec(&mut self, args: Option<&'a [Value]>, env: &Env<'a>, path: &str) {
        if let Some(a) = args {
            self.args(a, env, path);
        }
    }

    /// Each expression of `items`, at `…/<member>/i`.
    fn each(
        &mut self,
        items: Option<&'a [Value]>,
        env: &Env<'a>,
        path: &str,
        member: &str,
    ) -> Trace {
        let mut t = Trace::NONE;
        for (i, x) in items.unwrap_or_default().iter().enumerate() {
            if let Some(e) = Expr::of(x) {
                t = t.join(self.expr(e, env, &sub_i(path, member, i, "")));
            }
        }
        t
    }

    #[inline(never)]
    fn expr_inner(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let Some(op) = e.op() else {
            return Trace::NONE;
        };
        match op {
            ExprOp::Int
            | ExprOp::Dec
            | ExprOp::Text
            | ExprOp::Bool
            | ExprOp::Money
            | ExprOp::Duration => Trace::NONE,
            ExprOp::List | ExprOp::Set => self.each(Some(e.item_values()), env, path, "items"),
            ExprOp::Template | ExprOp::Prompt => {
                let mut t = Trace::NONE;
                for (i, p) in e.parts().iter().enumerate() {
                    if let Some(x) = p.get("expr").and_then(Expr::of) {
                        t = t.join(self.expr(x, env, &sub_i(path, "parts", i, "/expr")));
                    }
                }
                t
            }
            ExprOp::Var => self.var(e.name().unwrap_or_default(), env),
            ExprOp::Field | ExprOp::Unary | ExprOp::Try | ExprOp::Await => {
                self.expr_opt(e.operand(), env, &sub(path, "of"))
            }
            ExprOp::Binary => {
                let l = self.expr_opt(e.left(), env, &sub(path, "left"));
                // The right operand of `and`/`or` is in the region of a
                // traced left one (`interp.ts` `binary`).
                let short =
                    matches!(e.get("bop").and_then(Value::as_str), Some("and" | "or")) && l.traced;
                self.enter(short);
                let r = self.expr_opt(e.right(), env, &sub(path, "right"));
                self.leave(short);
                l.join(r)
            }
            ExprOp::Range => {
                let f = self.expr_opt(e.from(), env, &sub(path, "from"));
                f.join(self.expr_opt(e.to(), env, &sub(path, "to")))
            }
            ExprOp::Record => {
                let mut t = Trace::NONE;
                for (name, v) in e.fields() {
                    if let Some(x) = Expr::of(v) {
                        let at = format!("{path}/fields/{}", mandate_ir::ptr_token(name));
                        t = t.join(self.expr(x, env, &at));
                    }
                }
                t
            }
            ExprOp::Infer => {
                self.expr_opt(e.from(), env, &sub(path, "from"));
                self.expr_opt(e.using(), env, &sub(path, "using"));
                Trace::MODEL
            }
            ExprOp::Plan => {
                self.args(e.arg_values(), env, path);
                Trace::MODEL
            }
            ExprOp::Delegate | ExprOp::Spawn => self.delegate(e, env, path),
            ExprOp::Verify => self.verify(e, env, path),
            ExprOp::Effect => self.effect(e, env, path),
            ExprOp::Changeset => self.changeset(e, env, path),
            ExprOp::Escalate => {
                let to = e.to();
                let t = self.expr_opt(to, env, &sub(path, "to"));
                // The answer of `escalate human(…)` is a person's.
                if to.is_some_and(|x| x.is(ExprOp::Call) && super::callee_is(x, "human")) {
                    Trace::NONE
                } else {
                    t
                }
            }
            ExprOp::Pause => self.expr_opt(e.then(), env, &sub(path, "then")),
            ExprOp::Switch => {
                let on = self.expr_opt(e.on(), env, &sub(path, "on"));
                self.enter(on.traced);
                let mut v = Trace::NONE;
                for (i, c) in e.cases().enumerate() {
                    let mut scope = env.clone();
                    let mut names = Vec::new();
                    pattern_names(c.pattern(), &mut names);
                    for n in names {
                        scope.insert(n, on);
                    }
                    v = v.join(self.expr_opt(c.then(), &scope, &sub_i(path, "cases", i, "/then")));
                }
                self.leave(on.traced);
                v.join(on)
            }
            ExprOp::Block => self.block(e.body(), env, &sub(path, "body")),
            ExprOp::Map => {
                let over = self.expr_opt(e.over(), env, &sub(path, "over"));
                self.each(e.caps(), env, path, "caps");
                self.call_spec(
                    e.supervise().map(|c| c.args()),
                    env,
                    &sub(path, "supervise"),
                );
                let mut scope = env.clone();
                if let Some(b) = e.bind() {
                    scope.insert(b, over);
                }
                self.block(e.body(), &scope, &sub(path, "body")).join(over)
            }
            ExprOp::Call => self.call(e, env, path),
        }
    }

    /// A name: a variable in scope, a constant, a definition or a variant
    /// (no model's output), a module's root; a name nothing binds, which a
    /// handler of an older module's function may read and the run stops at,
    /// is traced, since nothing shows it is not.
    fn var(&mut self, name: &'a str, env: &Env<'a>) -> Trace {
        if let Some(t) = env.get(name) {
            return *t;
        }
        match self.c.def(name).and_then(|d| d.kind()) {
            Some(DefKind::Const) => self.constant(name),
            Some(_) => Trace::NONE,
            None if name.starts_with(|c: char| c.is_ascii_uppercase()) => Trace::NONE,
            None if self.is_module_root(name) => Trace::NONE,
            None => Trace::MODEL,
        }
    }

    /// Whether `name` is the root of a module the program uses (`git` of
    /// `use std.{git}`).
    fn is_module_root(&self, name: &str) -> bool {
        self.c.program.imports().any(|u| {
            u.names_given()
                .is_some_and(|ns| ns.iter().any(|n| n.as_str() == Some(name)))
                || u.module().unwrap_or_default().split('.').next_back() == Some(name)
        }) || matches!(
            name,
            "human" | "model" | "git" | "fs" | "net" | "time" | "data" | "test"
        )
    }

    /// A constant's value, walked once.
    fn constant(&mut self, name: &str) -> Trace {
        if let Some(t) = self.consts.get(name) {
            return *t;
        }
        self.consts.insert(name.to_owned(), Trace::MODEL);
        let at = sub(&ptr(&[&"defs", &name]), "value");
        let t = match self.c.def(name).and_then(Definition::value_expr) {
            Some(e) => self.expr(e, &Env::new(), &at),
            None => Trace::NONE,
        };
        self.consts.insert(name.to_owned(), t);
        t
    }

    /// A call (`interp.ts` `call`): `peek`, `quote` and `len` read their
    /// first argument only, and give what it carries, `narrow` none; a
    /// function of the program or of a module is unfolded with its
    /// positional arguments; any other call gives what its arguments carry.
    #[inline(never)]
    fn call(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let callee = e.callee().and_then(callee_path).unwrap_or_default();
        let first = |me: &mut Self| {
            let a = e.arg_values().first();
            me.expr_opt(
                a.and_then(|a| a.get("value")).and_then(Expr::of),
                env,
                &sub_i(path, "args", 0, "/value"),
            )
        };
        match callee.as_str() {
            "peek" => {
                let t = first(self);
                Trace { peeked: true, ..t }
            }
            // A call spreads what its argument carries (G2 "Model izi"):
            // the length of a traced or peeked value is one too.
            "quote" | "len" => first(self),
            "time.now" => Trace::NONE,
            "human.ask" => {
                self.args(e.arg_values(), env, path);
                Trace::NONE
            }
            "data.read" => {
                let mut t = Trace::NONE;
                for (i, a) in e.arg_values().iter().enumerate() {
                    let name = a.get("name").and_then(Value::as_str);
                    if name.is_none() || name == Some("max_class") {
                        continue;
                    }
                    let at = sub_i(path, "args", i, "/value");
                    t = t.join(self.expr_opt(a.get("value").and_then(Expr::of), env, &at));
                }
                t
            }
            p if p.ends_with(".narrow") => Trace::NONE,
            p => {
                let args = self.args(e.arg_values(), env, path);
                let joined = args.iter().fold(Trace::NONE, |a, b| a.join(*b));
                match self.c.def_of(p, DefKind::Fn) {
                    Some(d) => {
                        let base = ptr(&[&"defs", &p]);
                        let args = positional(e.arg_values(), &args);
                        self.unfold(format!("fn {p}"), d.params(), d.body(), &base, args)
                    }
                    _ => joined,
                }
            }
        }
    }

    /// `delegate` (and `spawn`): a skill without a body is the model's
    /// (G2 "Model izi"); one with a body is unfolded as a function is, and
    /// is the model's too when it returns `Inferred<…>`.
    fn delegate(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let args = self.args(e.arg_values(), env, path);
        self.each(e.caps(), env, path, "caps");
        self.expr_opt(e.timeout(), env, &sub(path, "timeout"));
        self.call_spec(
            e.supervise().map(|c| c.args()),
            env,
            &sub(path, "supervise"),
        );
        let (Some(agent), Some(skill)) = (e.agent(), e.skill()) else {
            return Trace::MODEL;
        };
        let Some(s) = self
            .c
            .def_of(agent, DefKind::Agent)
            .and_then(|a| a.skill(skill))
        else {
            return Trace::MODEL;
        };
        let def = Definition::of(s);
        let body = s.get("body").and_then(Value::as_array);
        let Some(body) = body else {
            return Trace::MODEL;
        };
        let returns = self.param_trace(def.returns());
        let base = format!(
            "{}/skills/{}",
            ptr(&[&"defs", &agent]),
            mandate_ir::ptr_token(skill)
        );
        let args = positional(e.arg_values(), &args);
        let v = self.unfold(
            format!("skill {agent}.{skill}"),
            def.params(),
            body,
            &base,
            args,
        );
        v.join(returns)
    }

    /// An effect: what its arguments carry (its receipt), and
    /// `peeked_argument` for each argument of a critical effect read with
    /// `peek`.
    fn effect(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let args = self.args(e.arg_values(), env, path);
        self.expr_opt(e.idempotent_by(), env, &sub(path, "idempotent_by"));
        let name = e.name().unwrap_or_default();
        self.peeked_args(name, &args, path);
        args.iter().fold(Trace::NONE, |a, b| a.join(*b))
    }

    /// `peeked_argument` for each argument (at `path`) of the critical
    /// effect `name` that carries `args` and is read with `peek`.
    fn peeked_args(&mut self, name: &str, args: &[Trace], path: &str) {
        if !self.c.is_critical_effect(name) {
            return;
        }
        for (i, t) in args.iter().enumerate() {
            if t.peeked {
                self.record(
                    sub_i(path, "args", i, "/value"),
                    Kind::Peeked,
                    "",
                    Finding {
                        message: format!(
                            "An argument of {name} is read with peek: a critical effect takes only verified values."
                        ),
                        facts: JsObject::new()
                            .with("reason", Kind::Peeked.reason())
                            .with("effect", name),
                    },
                );
            }
        }
    }

    /// A change set: its plan and its members' arguments, each critical
    /// member's held as an effect's are.
    fn changeset(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let mut t = self.expr_opt(e.plan(), env, &sub(path, "plan"));
        for (name, m) in e.changeset_members() {
            let at = format!("{path}/members/{}", mandate_ir::ptr_token(name));
            let args = self.args(m.arg_values(), env, &at);
            self.peeked_args(m.effect().unwrap_or_default(), &args, &at);
            t = args.iter().fold(t, |a, b| a.join(*b));
        }
        self.expr_opt(e.idempotent_by(), env, &sub(path, "idempotent_by"));
        t
    }

    /// `verify s against C(…)`: the contract unfolded with what the `verify`
    /// hands it, `waivable_criterion` for each criterion a person may waive
    /// that is not independent at a traced `verify`, and the value (G2
    /// "Model izi", "Terimler").
    #[inline(never)]
    fn verify(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let subject = e.value_expr();
        let s = self.expr_opt(subject, env, &sub(path, "value"));
        let args = self.args(e.arg_values(), env, path);
        let name = e.contract().unwrap_or_default();
        let contract = self.c.def_of(name, DefKind::Contract);
        let mut traced = s.traced || args.iter().any(|a| a.traced);
        let mut model_checked = false;
        let mut person = false;
        let mut waived_anywhere = false;
        let mut open: Vec<&'a str> = Vec::new();
        if let Some(c) = contract {
            let base = ptr(&[&"defs", &name]);
            // The run binds a contract's parameters to its positional
            // arguments alone, in order (`interp.ts` `verify`); a named
            // argument binds none, and a parameter with no positional
            // argument is `null`.
            let cenv = self.params_env(c.params(), &positional(e.arg_values(), &args), true);
            for (i, r) in c.require().iter().enumerate() {
                if let Some(x) = Expr::of(r)
                    && self.expr(x, &cenv, &sub_i(&base, "require", i, "")).traced
                {
                    traced = true;
                    model_checked = true;
                }
            }
            for member in ["accept", "invariant"] {
                let Some(criteria) = c.value().get(member).and_then(Value::as_object) else {
                    continue;
                };
                for (cname, crit) in criteria.iter() {
                    let at = format!("{base}/{member}/{}/by", mandate_ir::ptr_token(cname));
                    let mut parts = Parts::default();
                    if let Some(by) = crit.get("by") {
                        self.verifier(by, &cenv, &at, &mut parts);
                    }
                    traced |= parts.traced;
                    model_checked |= parts.traced || parts.review;
                    if member == "accept" && parts.approve {
                        person = true;
                    }
                    let waivable = crit
                        .get("waive")
                        .and_then(Value::as_array)
                        .is_some_and(|w| !w.is_empty());
                    waived_anywhere |= waivable;
                    if waivable && !parts.independent() {
                        open.push(cname);
                    }
                }
            }
            if traced {
                for cname in open {
                    self.record(
                        path.to_owned(),
                        Kind::Waivable,
                        cname,
                        Finding {
                            message: format!(
                                "{name}.{cname} can be waived, and at this verify it reads a model's output: a model's own claim cannot pass a criterion a person may waive. Check it with an independent verifier, on data that is not a model's, or show every item to a person."
                            ),
                            facts: JsObject::new()
                                .with("reason", Kind::Waivable.reason())
                                .with("contract", name)
                                .with("criterion", cname),
                        },
                    );
                }
            }
        }
        // A person contract's successful value is a person's, when the
        // subject is a variable handed to it whole, by position: the run
        // binds no named argument, so the person is shown `null` for one.
        let person = person && !waived_anywhere;
        let whole = subject
            .filter(|x| x.is(ExprOp::Var))
            .and_then(Expr::name)
            .is_some_and(|n| {
                e.arg_values().iter().any(|a| {
                    is_positional(a)
                        && a.get("value")
                            .and_then(Expr::of)
                            .is_some_and(|x| x.is(ExprOp::Var) && x.name() == Some(n))
                })
            });
        let mut value = if person && whole { Trace::NONE } else { s };
        if let Some(u) = e.on_unmet() {
            let unmet = traced || model_checked;
            let mut scope = env.clone();
            if let Some(b) = u.bind() {
                scope.insert(b, Trace::NONE.traced_if(unmet));
            }
            self.enter(model_checked);
            let t = self.expr_opt(u.then(), &scope, &sub(path, "on_unmet/then"));
            self.leave(model_checked);
            value = value.join(t).traced_if(unmet);
        }
        value
    }

    /// The parts of a criterion's verifier (`by`, at `path`), unfolded.
    fn verifier(&mut self, by: &'a Value, env: &Env<'a>, path: &str, parts: &mut Parts) {
        if let Some(x) = by.get("static").and_then(Expr::of) {
            let t = self.expr(x, env, &sub(path, "static"));
            let is_false = x.is(ExprOp::Bool) && matches!(x.value(), Some(Value::Bool(false)));
            parts.traced |= t.traced;
            // A part is independent when it reads no model's output and is
            // not constant; `false` is independent although it is constant.
            parts.dependent |= !is_false && (t.traced || !t.param);
            parts.other = true;
        } else if let Some(x) = by.get("call").and_then(Expr::of) {
            let callee = x.callee().and_then(callee_path).unwrap_or_default();
            self.args(x.arg_values(), env, &sub(path, "call"));
            match callee.as_str() {
                "review" => parts.review = true,
                "human.approve" => {
                    parts.approve = true;
                    parts.other = true;
                }
                _ => parts.other = true,
            }
        } else if let Some(all) = by.get("all").and_then(Value::as_array) {
            for (i, v) in all.iter().enumerate() {
                self.verifier(v, env, &sub_i(path, "all", i, ""), parts);
            }
        }
    }
}

/// What the parts of one criterion are, at one `verify`.
#[derive(Default)]
struct Parts {
    /// A `static` part reads a model's output.
    traced: bool,
    /// A `static` part is not independent: it reads a model's output, or it
    /// is constant and not `false`.
    dependent: bool,
    /// A part is `review(…)`.
    review: bool,
    /// A part is `human.approve(…)`.
    approve: bool,
    /// A part is not `review(…)`.
    other: bool,
}

impl Parts {
    /// G2 "Terimler", independent criterion: every `static` part is
    /// independent and a part is not `review(…)`.
    fn independent(&self) -> bool {
        !self.dependent && self.other
    }
}

/// Whether the argument `a` is given by position (it has no `name`), as
/// the run reads it (`interp.ts` `args`: `a.name === undefined`).
fn is_positional(a: &Value) -> bool {
    a.get("name").is_none()
}

/// What the positional arguments among `values` (carrying `args`) carry, in
/// order: what the run binds a function's, a skill's or a contract's
/// parameters to, one by one (`interp.ts` `call`, `delegate`, `verify`). A
/// named argument binds no parameter there.
fn positional(values: &[Value], args: &[Trace]) -> Vec<Trace> {
    values
        .iter()
        .zip(args)
        .filter(|(a, _)| is_positional(a))
        .map(|(_, t)| *t)
        .collect()
}

/// The names `p` binds.
fn pattern_names<'a>(p: Option<Pattern<'a>>, out: &mut Vec<&'a str>) {
    let Some(p) = p else { return };
    match p.kind() {
        Some(PatternKind::Bind) => out.extend(p.name()),
        Some(PatternKind::Tag) => {
            for a in p.args() {
                pattern_names(Pattern::of(a), out);
            }
        }
        _ => {}
    }
}
