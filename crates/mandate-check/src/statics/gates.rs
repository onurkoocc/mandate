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
//! Each place where the walk enters a part of an expression is of one of
//! three classes, by what the run does there (`runtime/src/interp.ts`):
//!
//! - (a) the run always evaluates it when it comes there: walked as
//!   evaluated. Each such place has a case of its own, which names the
//!   line of the run that evaluates it.
//! - (b) no run ever evaluates it: walked for its events only
//!   ([`Gates::unevaluated`]).
//! - (c) the run evaluates it in some runs only, or the walk cannot tell:
//!   walked as evaluated, and the ways go on past it too ([`Gates::maybe`]).
//!   A question there is a gate only on the ways through it, never on the
//!   way past it, and only where it would be a gate anywhere else; a branch,
//!   a `return` and an event there count as they do anywhere else.
//!
//! A place with no case of its own is of class (c): what the walk does not
//! know is never read as a gate on the way past it, nor as a way that ends.
//!
//! What it carries for each value is its trace ([`Trace`]): whether a
//! model's output can be in it, and whether it was read with `peek`. From
//! that it gives `waivable_criterion` (a traced `verify` against a contract
//! with a criterion a person may waive that is not independent) and
//! `peeked_argument` (a value read with `peek` handed to a critical
//! effect). The same walk builds each workflow's unfolded control-flow
//! graph (`super::flow`), from which come `ungrounded_verify` and the gate
//! rule's `branch`, `loop` and `early_return`.
//!
//! A diagnostic is reported once per place and kind, in the order of its
//! place (UTF-16), then of its reason, then of its criterion's name; a place
//! in a definition of another module is reported where the program reaches
//! it, as E1501 is.
//!
//! The check of a workflow takes at most [`mandate_ir::limits::GATE_STEPS`]
//! steps (spec/assurance.md "The bound"), counted by [`Gates::charge`] and,
//! as the graph is read, by `super::flow::Steps`, so that its work is at
//! most a fixed amount for each step: a workflow that passes it is E0105,
//! with no E0240 of it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use mandate_ir::{
    DefKind, Definition, Diagnostic, Envelope, Expr, ExprOp, JsObject, Language, Location, Map,
    Pattern, PatternKind, Program, Spans, Stmt, StmtOp, TypeExpr, TypeForm, Value, compare_utf16,
    limits, nearest_span, ptr,
};

use super::flow::{Graph, Steps, smaller};
use super::{Checker, canonical_parts, sub, sub_i};
use crate::asks::effect_ask;
use crate::caps::{TOOL_WRITE_EFFECT, callee_path, caps_of};
use crate::stdlib::{STD_EFFECTS, is_decision_policy, std_fn};
use crate::ty::{Level, weaker_level};

/// How many nodes that reserve budget get a copy of their workflow's budget
/// handler each (spec/assurance.md "The graph"); past it one copy serves
/// them all.
const BUDGET_COPIES: usize = 64;

/// How many bytes of a place or a name the walk builds, copies or looks up
/// count as one more step (spec/assurance.md "The bound"), so that a long
/// name costs in proportion to its length.
const TEXT_STEP: usize = 64;

/// The steps of the text `s` beyond the first ([`TEXT_STEP`]).
fn text_steps(s: &str) -> usize {
    s.len() / TEXT_STEP
}

#[cfg(test)]
thread_local! {
    /// The most steps the walk of one workflow took on this thread since the
    /// test last reset it.
    static MOST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a value carries for G2: whether a model's output can be in it, and
/// whether it was read with `peek`; and, for a contract's own expressions,
/// whether it reads a parameter of the contract (a part that reads none is
/// constant); and whether a value in it holds a model's output or an outside
/// value its type does not name (spec/assurance.md "Where a key and a
/// template come from").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Trace {
    /// A model's output can be in it, directly or by what decided it.
    pub(crate) traced: bool,
    /// It was read with `peek`, or made from such a value.
    pub(crate) peeked: bool,
    /// It reads a parameter of the contract being unfolded.
    pub(crate) param: bool,
    /// The weakest level of what a value in it holds, which no type says:
    /// [`Level::Plain`] for none. It goes where the value itself goes, and
    /// not to a value it only decides ([`Trace::decides`]).
    pub(crate) holds: Level,
    /// The record literal it is, in [`Gates::records`], when that is what
    /// `holds` comes from: a field of it holds what that field was given.
    pub(crate) record: Option<usize>,
}

impl Default for Trace {
    fn default() -> Trace {
        Trace::NONE
    }
}

impl Trace {
    /// A value no model's output is in.
    const NONE: Trace = Trace {
        traced: false,
        peeked: false,
        param: false,
        holds: Level::Plain,
        record: None,
    };

    /// A model's output.
    const MODEL: Trace = Trace {
        traced: true,
        ..Trace::NONE
    };

    /// What a value made of `self` and `other` carries.
    fn join(self, other: Trace) -> Trace {
        Trace {
            traced: self.traced || other.traced,
            peeked: self.peeked || other.peeked,
            param: self.param || other.param,
            holds: weaker_level(self.holds, other.holds),
            record: if self.holds == Level::Plain {
                other.record
            } else if other.holds == Level::Plain || self.record == other.record {
                self.record
            } else {
                None
            },
        }
    }

    /// What it carries to a value it decides and is not in: a branch's
    /// value for its condition, a receipt for its arguments.
    fn decides(self) -> Trace {
        Trace {
            holds: Level::Plain,
            record: None,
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
    /// What the conditions of the branches the walk is inside carry, in
    /// this body, the innermost last.
    conds: Vec<Trace>,
    /// What the conditions around its `return`s carry: the body's value
    /// depends on them (G2 "Model izi", implicit flow), `peek` included.
    region_return: Trace,
    /// How many `return`s of it the walk has met.
    return_stmts: usize,
    /// A `return` of it gives a value that does not read a parameter for
    /// sure: the body's value then reads one on no more than the other ways.
    return_unread: bool,
    /// The graph's edges its `return`s leave by: to the call's continuation,
    /// or to the workflow's exit.
    returns: Vec<(usize, bool)>,
    /// How many contracts were being judged when the walk entered it.
    contracts: usize,
}

/// What [`Gates::frame_state`] keeps of a frame, to put back.
struct FrameMark {
    returned: Trace,
    region_return: Trace,
    return_stmts: usize,
    return_unread: bool,
    returns: usize,
    conds: usize,
}

/// An `on error` statement or a map being walked: the nodes that can fail
/// into its handlers (a map: back to the map), whether a handler catches
/// every error (a pattern that is a name or `_`), so that none reaches the
/// handlers around it, and whether it is an `on error` statement.
struct Handlers {
    nodes: Vec<usize>,
    catch_all: bool,
    on_error: bool,
}

/// A `verify` of the graph, for `ungrounded_verify`.
struct VerifyAt {
    path: String,
    contract: String,
    /// The node of "not met".
    unmet: usize,
    /// The nodes its `on unmet` added, when it has one.
    on_unmet: Option<(usize, usize)>,
}

/// The kinds of diagnostic, in the order of the rule's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// `waivable_criterion`.
    Waivable,
    /// E0210 or E0211: a text that holds a model's output or an outside
    /// value.
    Text,
    /// `peeked_argument`.
    Peeked,
    /// `ungrounded_verify`.
    Ungrounded,
    /// `branch`, `loop` or `early_return`.
    Gate,
}

impl Kind {
    fn reason(self) -> &'static str {
        match self {
            Kind::Waivable => "waivable_criterion",
            Kind::Text => "text",
            Kind::Peeked => "peeked_argument",
            Kind::Ungrounded => "ungrounded_verify",
            Kind::Gate => "branch",
        }
    }
}

/// What a call that is no function of the program is, as the run resolves
/// it (`interp.ts` `call`).
#[derive(Clone, Copy)]
enum Resolved<'s> {
    /// A connector's tool, `<connector>.<tool>(…)`.
    Tool,
    /// `<expr>.narrow(…)`, a capability.
    Narrow,
    /// A call by its callee's name.
    Named(&'s str),
}

/// One diagnostic, before it is reported: its place (in the program the
/// checks read), its kind and what it names.
#[derive(Clone)]
struct Finding {
    code: &'static str,
    message: String,
    facts: JsObject,
}

/// The key a finding is kept and ordered by: its place, its kind and its
/// criterion (empty for a kind without one).
#[derive(Clone, PartialEq, Eq)]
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
/// each definition of another module; and E0210 and E0211 for the texts a
/// critical effect takes that hold what `hidden` ([`super::Typing::hidden`])
/// says. Nothing for a program before 0.8.
pub(crate) fn gate_checks(
    program: Program<'_>,
    spans: Option<&Spans>,
    defs: &Map,
    origin: &[(String, String)],
    hidden: &HashMap<String, Level>,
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
        hidden,
        records: Vec::new(),
        walking: Vec::new(),
        consts: HashMap::new(),
        frames: Vec::new(),
        contracts: Vec::new(),
        dirty: Trace::NONE,
        g: Graph::default(),
        front: Vec::new(),
        handlers: Vec::new(),
        no_gate: 0,
        muted: 0,
        building: false,
        verifies: Vec::new(),
        spans: HashMap::new(),
        envelope: None,
        gated: BTreeMap::new(),
        steps: 0,
        stopped: false,
        over: Vec::new(),
        added: Vec::new(),
        consts_added: Vec::new(),
    };
    for (name, d) in p.definitions() {
        if d.kind() == Some(DefKind::Workflow) {
            gates.workflow(name, d);
        }
    }
    gates.report_gates();
    let found = std::mem::take(&mut gates.found);
    let over = std::mem::take(&mut gates.over);
    over.iter()
        .map(|name| checker.over_limit(name))
        .chain(
            found
                .into_iter()
                .map(|(key, f)| checker.placed(&key.path, f)),
        )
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
        let facts = (!facts.is_empty()).then_some(facts);
        Diagnostic::new(f.code, message, Location::path_span(&at, span), facts)
    }

    /// The workflow `name`, whose check passed [`limits::GATE_STEPS`]:
    /// E0105 at `/defs/<name>` with the fact `limit` (spec/assurance.md
    /// "The bound").
    fn over_limit(&self, name: &str) -> Diagnostic {
        let at = ptr(&[&"defs", &name]);
        let limit = limits::GATE_STEPS;
        Diagnostic::new(
            "E0105",
            format!(
                "{name} takes more than {limit} steps in the gate check; the 0.8 limit is {limit}. Split {name} into smaller workflows."
            ),
            Location::path_span(&at, nearest_span(self.spans, &at)),
            Some(JsObject::new().with("limit", limit)),
        )
    }
}

/// The walk of G2.
struct Gates<'c, 'a> {
    c: &'c Checker<'a>,
    /// What the texts whose type does not say so hold, by path.
    hidden: &'c HashMap<String, Level>,
    /// The fields of each record literal with a text in it that holds a
    /// model's output or an outside value ([`Trace::record`]).
    records: Vec<Vec<(&'a str, Trace)>>,
    /// The findings, by place, kind and criterion.
    found: BTreeMap<Key, Finding>,
    /// The function and skill bodies being unfolded, by name: a body is
    /// unfolded at each call, with what its arguments carry, as the run
    /// executes it there.
    walking: Vec<String>,
    /// Each constant's value.
    consts: HashMap<String, Trace>,
    /// The bodies being walked, the innermost last.
    frames: Vec<Frame>,
    /// The contracts being judged, the innermost last: for each, whether
    /// every parameter of it is bound to a value that reads a parameter of
    /// the contract around it for sure.
    contracts: Vec<bool>,
    /// What the walk read since it was last cleared: a traced value (or a
    /// model's call), a value read with `peek`. What a statement read
    /// decides whether it fails into its handlers.
    dirty: Trace,
    /// The graph of the workflow being walked.
    g: Graph,
    /// The edges the next node is reached by.
    front: Vec<(usize, bool)>,
    /// The `on error` statements the walk is in, the innermost last.
    handlers: Vec<Handlers>,
    /// Inside an argument of a built-in call or the budget handler: a place
    /// that asks a person there is no gate (G2 "Kapı kuralı").
    no_gate: usize,
    /// Inside an argument the run does not evaluate: walked for its events
    /// and for what is reported of a place, so a branch there decides
    /// nothing and a `return` there does not return.
    muted: usize,
    /// The walk adds to the graph (not while it reads what a constant or an
    /// `until` carries first, nor a skill body, which the run hands to the
    /// agent).
    building: bool,
    /// The `verify`s of the graph.
    verifies: Vec<VerifyAt>,
    /// Each handler's first node, with the nodes the handler added.
    spans: HashMap<usize, (usize, usize)>,
    /// The envelope of the workflow being walked.
    envelope: Option<Envelope<'a>>,
    /// Each checked effect a decision reaches with no gate, by its place:
    /// the smallest decision, its reason and the effect.
    gated: BTreeMap<String, (String, &'static str, String)>,
    /// The steps the check of the workflow being walked took
    /// ([`limits::GATE_STEPS`], [`Gates::charge`]).
    steps: usize,
    /// The walk of the workflow being walked passed the limit: it walks
    /// nothing more.
    stopped: bool,
    /// The workflows whose walk passed the limit, in the order walked.
    over: Vec<&'a str>,
    /// The findings and the constants the walk of the workflow being walked
    /// added, to take away when it passes the limit.
    added: Vec<Key>,
    consts_added: Vec<String>,
}

/// Whether the type `t`, as written, is or holds `Inferred`, `Decision` or
/// `DecisionOutcome`: in a reference's arguments, a record's fields, a
/// union's variants' fields or a refinement, and through the type
/// definitions it names (each once). The IR a program is checked from may
/// be written by a person (`mandate check x.json`), so any form the schema
/// allows can be anywhere, a union written inline in a parameter's type or
/// a record's field among them (finding A6 of the step's reading); a form,
/// or a part of one, the checker cannot read is traced.
///
/// `work` grows by one for each type form it reads and each name it looks
/// for among those it has read.
fn type_starts_trace(
    c: &Checker<'_>,
    t: TypeExpr<'_>,
    seen: &mut Vec<String>,
    work: &mut usize,
) -> bool {
    *work = work.saturating_add(1);
    let mut part = |v: &Value, seen: &mut Vec<String>| {
        TypeExpr::of(v).is_none_or(|t| type_starts_trace(c, t, seen, work))
    };
    match t.form() {
        Some(TypeForm::Ref) => {
            // `?` is a type the compiler did not know.
            let name = t.ref_name().unwrap_or("?");
            let own = c.is_own_decision(name, t.args().unwrap_or_default().is_empty());
            if !own && matches!(name, "Inferred" | "Decision" | "DecisionOutcome" | "?") {
                return true;
            }
            if t.args().unwrap_or_default().iter().any(|a| part(a, seen)) {
                return true;
            }
            *work = work.saturating_add(seen.len());
            if seen.iter().any(|s| s == name) {
                return false;
            }
            seen.push(name.to_owned());
            c.def_of(name, DefKind::Type)
                .and_then(Definition::type_expr)
                .is_some_and(|d| type_starts_trace(c, d, seen, work))
        }
        Some(TypeForm::Record) => t.record().any(|(_, v)| part(v, seen)),
        Some(TypeForm::Union) => t.union().iter().any(|v| {
            *work = work.saturating_add(1);
            mandate_ir::Variant::of(v).is_none_or(|v| {
                v.fields().iter().any(|f| {
                    mandate_ir::Param::of(f)
                        .and_then(mandate_ir::Param::type_expr)
                        .is_none_or(|t| type_starts_trace(c, t, seen, work))
                })
            })
        }),
        Some(TypeForm::Refine) => t
            .refine()
            .is_none_or(|r| type_starts_trace(c, r, seen, work)),
        Some(TypeForm::Enum) => false,
        None => true,
    }
}

impl<'a> Gates<'_, 'a> {
    /// What a parameter of type `t` starts with: a model's output when its
    /// type holds one, or when it has no type the checker can read.
    fn param_trace(&mut self, t: Option<TypeExpr<'_>>) -> Trace {
        let mut work = 0;
        let model = t.is_none_or(|t| type_starts_trace(self.c, t, &mut Vec::new(), &mut work));
        self.charge(work);
        if model { Trace::MODEL } else { Trace::NONE }
    }

    /// The scope of a body with `params` given `args` (what its positional
    /// arguments carry, in order; a parameter with none is `null`), each
    /// joined with what its type starts.
    fn params_env(&mut self, params: &'a [Value], args: &[Trace], contract: bool) -> Env<'a> {
        let mut env = Env::new();
        for (i, p) in params.iter().filter_map(mandate_ir::Param::of).enumerate() {
            self.step();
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
        let key = Key {
            path,
            kind,
            criterion: criterion.to_owned(),
        };
        if !self.found.contains_key(&key) {
            self.added.push(key.clone());
            self.found.insert(key, f);
        }
    }

    // ── the graph ──────────────────────────────────────────────────────

    /// A node at `path`, reached by the edges of [`Gates::front`], which
    /// then leaves by edges that are gates when `gate` is (and the walk is
    /// not where a question is no gate). It can fail into the handlers of
    /// the `on error` statements and maps it is in: the innermost, and
    /// further out while none of them catches every error. `None` when the
    /// walk does not build the graph.
    fn node(&mut self, path: &str, gate: bool) -> Option<usize> {
        let n = self.point(path)?;
        let mut passed = 0usize;
        for h in self.handlers.iter_mut().rev() {
            passed = passed.saturating_add(1);
            if !h.on_error {
                h.nodes.push(n);
            }
            if h.catch_all {
                break;
            }
        }
        self.charge(passed);
        self.front = vec![(n, gate && self.no_gate == 0)];
        Some(n)
    }

    /// A node at `path`, reached by the edges of [`Gates::front`], that fails
    /// into the handlers of the `on error` statements it is in (every node
    /// of a protected statement does, G2 "Hesap") and not back to a map: a
    /// branch point, where the run only takes one way, ends no item.
    fn point(&mut self, path: &str) -> Option<usize> {
        if !self.charge(text_steps(path).saturating_add(1)) || !self.building {
            return None;
        }
        let n = self.g.add(path.to_owned());
        for (p, g) in std::mem::take(&mut self.front) {
            self.edge(p, n, g);
        }
        let mut passed = 0usize;
        for h in self.handlers.iter_mut().rev() {
            passed = passed.saturating_add(1);
            if h.on_error {
                h.nodes.push(n);
            }
            if h.catch_all {
                break;
            }
        }
        self.charge(passed);
        self.front = vec![(n, false)];
        Some(n)
    }

    /// The node where the ways of the construct at `path` meet again: the
    /// end of the regions of the branches in it, which nothing fails from.
    fn join(&mut self, path: &str) {
        if !self.charge(text_steps(path).saturating_add(1)) || !self.building {
            return;
        }
        let n = self.g.add(sub(path, "join"));
        for (p, g) in std::mem::take(&mut self.front) {
            self.edge(p, n, g);
        }
        self.front = vec![(n, false)];
    }

    /// `n` steps of the check, counted against [`limits::GATE_STEPS`]
    /// (spec/assurance.md "The bound"): whether the walk goes on. Past the
    /// limit it stops, and the workflow is E0105. Each piece of work the
    /// check does takes steps in proportion to it, so that its work is at
    /// most a fixed amount for each step.
    fn charge(&mut self, n: usize) -> bool {
        if self.stopped {
            return false;
        }
        self.steps = self.steps.saturating_add(n);
        self.stopped = self.steps > limits::GATE_STEPS;
        !self.stopped
    }

    /// One step of the check ([`Gates::charge`]).
    fn step(&mut self) -> bool {
        self.charge(1)
    }

    /// An edge of the graph, one step.
    fn edge(&mut self, from: usize, to: usize, gate: bool) {
        if self.step() {
            self.g.edge(from, to, gate);
        }
    }

    /// A copy of the front, a step for each of its edges.
    fn copy_front(&mut self) -> Vec<(usize, bool)> {
        if !self.charge(self.front.len()) {
            return Vec::new();
        }
        self.front.clone()
    }

    /// A copy of the scope `env`, a step for each of its names.
    fn scope(&mut self, env: &Env<'a>) -> Env<'a> {
        if !self.charge(env.len()) {
            return Env::new();
        }
        env.clone()
    }

    /// The edges of `more` added to the front ([`add_front`]).
    fn merge_front(&mut self, more: impl IntoIterator<Item = (usize, bool)>) {
        let mut front = std::mem::take(&mut self.front);
        let work = add_front(&mut front, more);
        self.front = front;
        self.charge(work);
    }

    /// Marks the node `n`, when there is one.
    fn mark(&mut self, n: Option<usize>, f: impl FnOnce(&mut super::flow::Node)) {
        if let Some(x) = n.and_then(|n| self.g.at(n)) {
            f(x);
        }
    }

    /// A model branch when `traced`: its branch point, the node after its
    /// condition, at `at`; the branch is the construct at `path`.
    fn branch(&mut self, at: &str, path: &str, traced: bool, until: bool) {
        if !traced || self.muted > 0 {
            return;
        }
        if let Some(n) = self.point(at) {
            self.g.branches.push(super::flow::Branch {
                path: path.to_owned(),
                points: vec![n],
                until,
            });
        }
    }

    /// The edges from every node in `from` to `to`, none a gate.
    fn edges_to(&mut self, from: &[usize], to: Option<usize>) {
        if let Some(t) = to {
            for &f in from {
                if self.stopped {
                    return;
                }
                self.edge(f, t, false);
            }
        }
    }

    // ── bodies ─────────────────────────────────────────────────────────

    /// A workflow: its body, its `ensures` and its handlers, and its graph
    /// read for `ungrounded_verify` and the gate rule.
    fn workflow(&mut self, name: &'a str, d: Definition<'a>) {
        let base = ptr(&[&"defs", &name]);
        // What a walk that passes the limit adds is taken away.
        self.added.clear();
        self.consts_added.clear();
        self.steps = 0;
        self.stopped = false;
        let env = self.params_env(d.params(), &[], false);
        self.g = Graph::default();
        self.front = Vec::new();
        self.handlers = Vec::new();
        self.verifies = Vec::new();
        self.spans = HashMap::new();
        self.envelope = d.envelope();
        self.building = true;
        self.node(&base, false);
        self.frames.push(Frame::default());
        let last = self.block(d.body(), &env, &sub(&base, "body"));
        let frame = self.frames.pop().unwrap_or_default();
        self.merge_front(frame.returns);
        // `ensures` runs after the body and after each `return`, with
        // `result` bound to the workflow's result in a scope of its own, which
        // hides a parameter of that name (`interp.ts` `runWorkflow`, 436):
        // what the body's last expression and each `return` carry.
        let mut ensures_env = self.scope(&env);
        ensures_env.insert(
            "result",
            Trace {
                param: false,
                ..last.join(frame.returned).join(frame.region_return)
            },
        );
        self.frames.push(Frame::default());
        if let Some(e) = d.ensures() {
            self.expr(e, &ensures_env, &sub(&base, "ensures"));
        }
        let budget: Vec<usize> = self
            .g
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.budget)
            .map(|(i, _)| i)
            .collect();
        let exit = self.node(&sub(&base, "exit"), false);
        // A workflow with no budget handler pauses when its budget runs out
        // and asks a person whether to go on: it is read as one whose handler
        // holds a single `pause`, a question that is no gate.
        let handled = d
            .on()
            .iter()
            .any(|h| h.get("event").and_then(Value::as_str) == Some("budget_exceeded"));
        if !handled {
            self.budget_handler(&budget, exit, &base, &|me: &mut Self| {
                let n = me.node(&base, false);
                me.mark(n, |x| {
                    x.event = true;
                    x.ask = true;
                });
            });
        }
        for (i, h) in d.on().iter().enumerate() {
            self.step();
            let Some(e) = h.get("then").and_then(Expr::of) else {
                continue;
            };
            let at = sub_i(&base, "on", i, "/then");
            if h.get("event").and_then(Value::as_str) != Some("budget_exceeded") {
                let was = std::mem::replace(&mut self.building, false);
                self.expr(e, &env, &at);
                self.building = was;
                continue;
            }
            self.budget_handler(&budget, exit, &at, &|me: &mut Self| {
                me.expr(e, &env, &at);
            });
        }
        self.frames.pop();
        self.building = false;
        let read = !self.stopped && exit.is_some_and(|x| self.read_graph(x));
        #[cfg(test)]
        MOST.with(|m| m.set(m.get().max(self.steps)));
        if !read {
            // Past the limit the workflow is E0105 alone: what its walk
            // found before it stopped, and what it read of a constant, is
            // dropped, and its graph is not read.
            for key in std::mem::take(&mut self.added) {
                self.found.remove(&key);
            }
            for name in std::mem::take(&mut self.consts_added) {
                self.consts.remove(&name);
            }
            self.verifies.clear();
            self.stopped = false;
            self.over.push(name);
        }
    }

    /// A budget handler at `at`, which `walk` adds to the graph: from each
    /// node of `budget` (those that reserve budget) to the handler, and from
    /// its end back to that node (the command is tried again) and to the
    /// run's end `exit`. Its questions are no gate. Each node gets a copy of
    /// its own, so no way leads through the handler from one node to
    /// another; past [`BUDGET_COPIES`] nodes one copy serves them all, which
    /// has every way the copies have and more, so it refuses more and never
    /// less.
    fn budget_handler(
        &mut self,
        budget: &[usize],
        exit: Option<usize>,
        at: &str,
        walk: &dyn Fn(&mut Self),
    ) {
        // With no such node the handler is still read, for what it holds.
        let copies: Vec<&[usize]> = if budget.is_empty() || budget.len() > BUDGET_COPIES {
            vec![budget]
        } else {
            budget.chunks(1).collect()
        };
        for from in copies {
            self.front = Vec::new();
            let start = self.node(at, false);
            self.edges_to(from, start);
            self.no_gate = self.no_gate.saturating_add(1);
            walk(self);
            self.no_gate = self.no_gate.saturating_sub(1);
            for (p, g) in std::mem::take(&mut self.front) {
                for &b in from {
                    if self.stopped {
                        return;
                    }
                    self.edge(p, b, g);
                }
                if let Some(x) = exit {
                    self.edge(p, x, g);
                }
            }
        }
    }

    /// `ungrounded_verify` and the gate rule on the graph of a workflow,
    /// with its exit `exit`, in the steps the walk left of the limit:
    /// false, with nothing read, when they run out.
    fn read_graph(&mut self, exit: usize) -> bool {
        let limit = limits::GATE_STEPS;
        let mut steps = Steps {
            left: limit.saturating_sub(self.steps),
        };
        let ungated = self.g.ungated(exit, &mut steps);
        self.steps = limit.saturating_sub(steps.left);
        let Some(ungated) = ungated else {
            return false;
        };
        // Whether a person is asked when each `verify` is not met: a step
        // for each node of a handler looked at and each edge out of "not
        // met", before anything is recorded.
        let mut asked = Vec::new();
        let mut work = 0usize;
        for v in std::mem::take(&mut self.verifies) {
            let nodes = &self.g.nodes;
            let mut span = |s: (usize, usize)| {
                (s.0..s.1).any(|i| {
                    work = work.saturating_add(1);
                    nodes.get(i).is_some_and(|n| n.ask)
                })
            };
            let asks = match v.on_unmet {
                Some(s) => span(s),
                None => nodes.get(v.unmet).is_some_and(|n| {
                    n.succ
                        .iter()
                        .any(|(h, _)| self.spans.get(h).copied().is_some_and(&mut span))
                }),
            };
            work = work
                .saturating_add(1)
                .saturating_add(nodes.get(v.unmet).map_or(0, |n| n.succ.len()));
            asked.push((v, asks));
        }
        if !self.charge(work) {
            return false;
        }
        for (v, asks) in asked {
            if asks {
                let contract = v.contract;
                self.record(
                    v.path,
                    Kind::Ungrounded,
                    "",
                    Finding {
                        code: "E0240",
                        message: format!(
                            "At this verify every criterion of {contract} reads a model's output, and when it is not met a person is asked: the model decides whether a person is asked. Add to {contract} an accept criterion that no model's output decides, such as a test or human.approve."
                        ),
                        facts: JsObject::new()
                            .with("reason", Kind::Ungrounded.reason())
                            .with("contract", contract.as_str()),
                    },
                );
            }
        }
        for u in ungated {
            let Some(node) = self.g.nodes.get(u.effect) else {
                continue;
            };
            let effect = node.checked.clone().unwrap_or_default();
            let rank = |r: &str| match r {
                "early_return" => 0,
                "loop" => 1,
                _ => 2,
            };
            match self.gated.get_mut(&node.path) {
                Some(have)
                    if smaller(&u.decision, &have.0)
                        || (u.decision == have.0 && rank(u.reason) < rank(have.1)) =>
                {
                    *have = (u.decision, u.reason, effect);
                }
                Some(_) => {}
                None => {
                    self.gated
                        .insert(node.path.clone(), (u.decision, u.reason, effect));
                }
            }
        }
        true
    }

    /// The gate rule's diagnostics: one for each checked effect, for the
    /// smallest decision that reaches it with no gate.
    fn report_gates(&mut self) {
        for (path, (decision, reason, effect)) in std::mem::take(&mut self.gated) {
            self.record(
                path,
                Kind::Gate,
                "",
                Finding {
                    code: "E0240",
                    message: format!(
                        "{effect} can run without a person being asked after the decision at {decision}, which reads a model's output: ask a person after that decision and before the effect, or decide on data that is not a model's."
                    ),
                    facts: JsObject::new()
                        .with("reason", reason)
                        .with("effect", effect.as_str())
                        .with("decision", decision.as_str()),
                },
            );
        }
    }

    /// A body (`key` names it) unfolded with what its arguments carry, at
    /// this call: its value; its nodes join the graph here, and its
    /// `return`s go on after the call.
    fn unfold(
        &mut self,
        key: String,
        params: &'a [Value],
        body: &'a [Value],
        base: &str,
        args: Vec<Trace>,
    ) -> Trace {
        // On a cycle, which no program that reaches G2 has (E0502). A step
        // for each body it is inside, which it is compared with.
        let compare = self
            .walking
            .len()
            .saturating_add(1)
            .saturating_mul(text_steps(&key).saturating_add(1));
        if !self.charge(compare) || self.walking.contains(&key) {
            return Trace::MODEL;
        }
        self.walking.push(key);
        let env = self.params_env(params, &args, false);
        let outer = std::mem::take(&mut self.dirty);
        self.frames.push(Frame {
            contracts: self.contracts.len(),
            ..Frame::default()
        });
        let last = self.block(body, &env, &sub(base, "body"));
        let frame = self.frames.pop().unwrap_or_default();
        self.merge_front(frame.returns);
        // Its value reads a parameter for sure when its last expression does
        // and so does each `return` the walk met (`interp.ts` `call`: a
        // `return` ends the body before its last expression).
        let value = Trace {
            param: last.param && !frame.return_unread,
            ..last.join(frame.returned).join(frame.region_return)
        };
        self.dirty = outer.join(self.dirty);
        self.walking.pop();
        value
    }

    /// The walk is inside one more branch of the body it walks, whose
    /// condition carries `cond`.
    fn enter(&mut self, cond: Trace) {
        if let Some(f) = self.frames.last_mut() {
            f.conds.push(Trace {
                param: false,
                ..cond.decides()
            });
        }
    }

    /// The walk left the branch it entered last with [`Gates::enter`].
    fn leave(&mut self) {
        if let Some(f) = self.frames.last_mut() {
            f.conds.pop();
        }
    }

    /// What a frame holds of the `return`s the walk met, to put back.
    fn frame_state(&self) -> Option<FrameMark> {
        self.frames.last().map(|f| FrameMark {
            returned: f.returned,
            region_return: f.region_return,
            return_stmts: f.return_stmts,
            return_unread: f.return_unread,
            returns: f.returns.len(),
            conds: f.conds.len(),
        })
    }

    /// Puts back what [`Gates::frame_state`] took, and gives the edges the
    /// `return`s met since then leave by.
    fn restore_frame(&mut self, state: Option<FrameMark>) -> Vec<(usize, bool)> {
        match (self.frames.last_mut(), state) {
            (Some(f), Some(m)) => {
                f.returned = m.returned;
                f.region_return = m.region_return;
                f.return_stmts = m.return_stmts;
                f.return_unread = m.return_unread;
                f.conds.truncate(m.conds);
                f.returns.split_off(m.returns.min(f.returns.len()))
            }
            _ => Vec::new(),
        }
    }

    /// `f` read ahead, off the graph: it adds no node, and the edges the
    /// next node is reached by, the `return`s of the body being walked and
    /// whether it read a traced value are what they were. For a constant's
    /// value and a skill's body, which the run hands to the agent.
    fn read_ahead<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let front = self.copy_front();
        let frame = self.frame_state();
        let building = std::mem::replace(&mut self.building, false);
        let dirty = self.dirty;
        let t = f(self);
        self.dirty = dirty;
        self.building = building;
        self.restore_frame(frame);
        self.front = front;
        t
    }

    /// `f` walked where the run evaluates it in some runs only, or where the
    /// walk cannot tell whether it does (class (c) of the module's doc): as
    /// evaluated, and the ways go on both through it and past it. So what
    /// asks a person there is a gate on the ways through it and never on the
    /// way past it, and only where it would be a gate anywhere else, while a
    /// branch, a `return` and an event there count as they do anywhere else.
    /// It only adds ways to the graph: no way the graph had is lost.
    fn maybe<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let front = self.copy_front();
        let t = f(self);
        self.merge_front(front);
        t
    }

    /// `f` walked where the run does not evaluate it (class (b) of the
    /// module's doc: an argument it does not read at that place, a
    /// `supervise` strategy's arguments, a capability it reads as written): what
    /// asks a person there is an event and no gate (G2 "Kapı kuralı"), a
    /// branch there decides nothing, and a `return` in it does not return.
    /// The ways go on both through it and past it. What is reported of a
    /// place, not of a way, still is: a checked effect there is one, a
    /// `verify` there is read for `waivable_criterion` and
    /// `ungrounded_verify`, and an argument read with `peek` there for
    /// `peeked_argument`, which refuses more than the run needs.
    fn unevaluated<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let front = self.copy_front();
        let frame = self.frame_state();
        let dirty = self.dirty;
        self.muted = self.muted.saturating_add(1);
        self.no_gate = self.no_gate.saturating_add(1);
        let t = f(self);
        self.no_gate = self.no_gate.saturating_sub(1);
        self.muted = self.muted.saturating_sub(1);
        self.dirty = dirty;
        let returned = self.restore_frame(frame);
        self.merge_front(returned);
        self.merge_front(front);
        t
    }

    /// A block's statements in the order the run executes them, in a scope
    /// of their own; its value is its last statement's (G2 "Model izi",
    /// `runtime/src/interp.ts` `block`).
    fn block(&mut self, stmts: &'a [Value], outer: &Env<'a>, base: &str) -> Trace {
        let mut env = self.scope(outer);
        let mut last = Trace::NONE;
        for (i, v) in stmts.iter().enumerate() {
            if !self.charge(text_steps(base).saturating_add(1)) {
                break;
            }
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
            self.charge(handlers.len());
            // The scope before the statement, for its handlers.
            let before = if handlers.is_empty() {
                Env::new()
            } else {
                self.scope(&env)
            };
            let outer_dirty = std::mem::take(&mut self.dirty);
            if !handlers.is_empty() {
                // A handler whose pattern is a name or `_` catches every
                // error: none goes on to the handlers around it.
                let catch_all = handlers.iter().any(|(_, h)| {
                    h.pattern().is_none_or(|p| {
                        matches!(p.kind(), Some(PatternKind::Bind | PatternKind::Wild) | None)
                    })
                });
                self.handlers.push(Handlers {
                    nodes: Vec::new(),
                    catch_all,
                    on_error: true,
                });
                // The statement itself can fail into its handlers before any
                // node of it (`?` on an `Err`, a fault of a function it
                // calls): whatever it holds, its handlers are reached.
                self.node(&path, false);
            }
            let (value, binds) = self.stmt(s, &env, &path);
            let value = self.kept(value, &path);
            let read = self.dirty;
            self.dirty = outer_dirty.join(read);
            last = value;
            for &(n, t) in &binds {
                env.insert(n, t);
            }
            if handlers.is_empty() {
                continue;
            }
            let failing = self.handlers.pop().map(|h| h.nodes).unwrap_or_default();
            let after = std::mem::take(&mut self.front);
            let mut ends = Vec::new();
            // A handler runs in the scope before the statement, with what
            // its pattern binds; its value, and those names, are traced when
            // the statement read a traced value or called a model. In the
            // graph, every node of the statement can fail into each handler,
            // and each handler goes on after the statement.
            let mut handled = Trace::NONE;
            // A parameter is read for sure after the statement when the
            // statement's value and every handler's read one.
            let mut every = true;
            for (j, h) in handlers {
                let mut scope = self.scope(&before);
                let mut names = Vec::new();
                let read_pattern = pattern_names(h.pattern(), &mut names);
                self.charge(read_pattern);
                for n in names {
                    scope.insert(n, read);
                }
                let at = format!("{base}/{j}/then");
                let entry = self.node(&format!("{base}/{j}"), false);
                self.edges_to(&failing, entry);
                self.enter(read);
                let t = h.then_expr().map(|e| self.expr(e, &scope, &at));
                every &= t.is_some_and(|t| t.param);
                handled = handled.join(self.kept(t.unwrap_or_default(), &format!("{base}/{j}")));
                self.leave();
                if let Some(x) = entry {
                    self.spans.insert(x, (x, self.g.nodes.len()));
                }
                let work = add_front(&mut ends, std::mem::take(&mut self.front));
                self.charge(work);
            }
            self.front = after;
            self.merge_front(ends);
            handled = Trace {
                param: every,
                ..handled.join(read)
            };
            last = either(last, handled);
            match s.op() {
                Some(StmtOp::Let) => {
                    if let Some(n) = s.name() {
                        let t = binds.iter().find(|(b, _)| *b == n).map(|(_, t)| *t);
                        env.insert(n, either(t.unwrap_or_default(), handled));
                    }
                }
                // After a handled `par`, each branch name is its branch's
                // value or what the name read before the `par`: which of them,
                // the run decides by whether the `par` failed, which depends
                // on what it read.
                Some(StmtOp::Par) => {
                    let entered = Trace {
                        param: false,
                        ..read
                    };
                    let first = format!("{base}/{}", i.saturating_add(1));
                    for &(n, t) in &binds {
                        let earlier = before.get(n).copied().unwrap_or_default();
                        let t = either(t, earlier).join(entered);
                        env.insert(n, self.kept(t, &super::handled_name(&first, n)));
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
                let mut t = self.expr_opt(s.value(), env, &sub(path, "value"));
                // A `return` in a contract's `require` or criterion ends the
                // function the `verify` is in (`interp.ts` `verify` catches
                // none): its value reads a parameter of the contract judged
                // around that function only through the arguments of each
                // contract it leaves.
                let left = self.frames.last().map_or(0, |f| f.contracts);
                let conds = self.frames.last().map_or(0, |f| f.conds.len());
                self.charge(
                    self.contracts
                        .len()
                        .saturating_sub(left)
                        .saturating_add(conds),
                );
                t.param &= self
                    .contracts
                    .get(left..)
                    .unwrap_or_default()
                    .iter()
                    .all(|&b| b);
                if let Some(f) = self.frames.last_mut() {
                    f.returned = f.returned.join(t);
                    f.return_unread |= !t.param;
                    let around = f.conds.iter().fold(Trace::NONE, |a, b| a.join(*b));
                    f.region_return = f.region_return.join(around);
                    f.return_stmts = f.return_stmts.saturating_add(1);
                }
                // It goes on after the call, or to the workflow's exit.
                // One the run does not evaluate does not return (see
                // [`Gates::unevaluated`]).
                let n = self.node(path, false);
                let returns = self.muted == 0;
                self.mark(n, |x| x.ret = returns);
                let out = std::mem::take(&mut self.front);
                let work = self
                    .frames
                    .last_mut()
                    .map_or(0, |f| add_front(&mut f.returns, out));
                self.charge(work);
                (Trace::NONE, Vec::new())
            }
            Some(StmtOp::If) => {
                let c = self.expr_opt(s.cond(), env, &sub(path, "cond"));
                self.branch(path, path, c.traced, false);
                let start = self.copy_front();
                self.enter(c);
                let mut v = self.block(s.then_block(), env, &sub(path, "then"));
                let mut ends = std::mem::replace(&mut self.front, start);
                // A parameter is read for sure when both ways read one.
                let mut both = false;
                if let Some(e) = s.else_block() {
                    let other = self.block(e, env, &sub(path, "else"));
                    both = v.param && other.param;
                    v = v.join(other);
                }
                v.param = both;
                let work = add_front(&mut ends, std::mem::take(&mut self.front));
                self.charge(work);
                self.front = ends;
                self.join(path);
                self.leave();
                (v.join(c.decides()), Vec::new())
            }
            Some(StmtOp::Loop) => {
                // `until` is read in the scope around the loop and comes
                // after the body: in the graph from it back to the body's
                // start and on after the loop, as after each round
                // (`max_iter`). The body is in its region: a `return` there
                // depends on it, which is added once it is walked, so that
                // it is walked once (each nested `until` read ahead doubled
                // the work).
                let at = sub(path, "until");
                let head = self.node(path, false);
                let before = self.frames.last().map(|f| f.return_stmts);
                let v = self.block(s.body(), env, &sub(path, "body"));
                let u = self.expr_opt(s.until(), env, &at);
                if s.until().is_some() {
                    self.branch(&at, path, u.traced, true);
                }
                if let Some(f) = self.frames.last_mut()
                    && before.is_some_and(|b| f.return_stmts > b)
                {
                    f.region_return = f.region_return.join(Trace {
                        param: false,
                        ..u.decides()
                    });
                }
                if let Some(h) = head {
                    for (p, g) in self.copy_front() {
                        self.edge(p, h, g);
                    }
                }
                self.join(path);
                // Which round gives the value is what `until` decides. The
                // body runs at least once: `max_iter` is at least 1 (the
                // schema), and absent is 10 000 (`interp.ts` `loop`); below
                // one, in IR the schema refuses, it would run no round.
                let rounds = s.max_iter().is_none_or(|m| m >= 1);
                let v = v.join(u.decides());
                (
                    Trace {
                        param: v.param && rounds,
                        ..v
                    },
                    Vec::new(),
                )
            }
            Some(StmtOp::Par) => {
                let mut binds = Vec::new();
                let mut v = Trace::NONE;
                let entry = self.node(path, false);
                let first = self.g.nodes.len();
                let start = self.copy_front();
                let mut ends = Vec::new();
                let mut any = false;
                for (name, b) in s.branches() {
                    let at = format!("{path}/branches/{}", mandate_ir::ptr_token(name));
                    self.charge(start.len());
                    self.front = start.clone();
                    let t = self.expr_opt(Expr::of(b), env, &at);
                    let work = add_front(&mut ends, std::mem::take(&mut self.front));
                    self.charge(work);
                    v = v.join(t);
                    binds.push((name, t));
                    any = true;
                }
                // With no branch the run runs none and goes on (`interp.ts`
                // `par`, 621–640): the way goes on from the entry.
                self.front = if any { ends } else { start };
                self.join(path);
                // The run reads the strategy's name alone, never its
                // arguments (`interp.ts` `par`).
                self.supervise(s.supervise().map(|c| c.args()), env, path);
                // `supervise restart_all` runs every branch again.
                if self.building && s.supervise().and_then(|c| c.name()) == Some("restart_all") {
                    let nodes: Vec<usize> = (first..self.g.nodes.len()).collect();
                    self.edges_to(&nodes, entry);
                }
                (v, binds)
            }
            Some(_) => (Trace::NONE, Vec::new()),
            // A kind of statement the checker does not know: traced.
            None => (Trace::MODEL, Vec::new()),
        }
    }

    // ── expressions ────────────────────────────────────────────────────

    fn expr_opt(&mut self, e: Option<Expr<'a>>, env: &Env<'a>, path: &str) -> Trace {
        match e {
            Some(e) => self.expr(e, env, path),
            None => {
                self.step();
                Trace::NONE
            }
        }
    }

    /// What `e` (at `path`) carries; a traced value marks the walk as having
    /// read one.
    fn expr(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        // Past the limit the walk reads nothing more.
        if !self.charge(text_steps(path).saturating_add(1)) {
            return Trace::MODEL;
        }
        let t = self.expr_inner(e, env, path);
        let t = self.kept(t, path);
        if t.traced || t.peeked {
            self.dirty = self.dirty.join(Trace {
                param: false,
                ..t.decides()
            });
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

    /// The arguments of the `supervise` of the construct at `path`, which
    /// the run never evaluates (`interp.ts` `par`, `map`, `delegate` read
    /// the strategy's name, and `max`, `backoff`, `to` and `role` as
    /// written): walked as such ([`Gates::unevaluated`]).
    fn supervise(&mut self, args: Option<&'a [Value]>, env: &Env<'a>, path: &str) {
        if let Some(a) = args {
            self.unevaluated(|me| me.args(a, env, &sub(path, "supervise")));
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
            } else {
                self.step();
            }
        }
        t
    }

    /// The capabilities of a `map` or a `delegate`, `with caps`, as the run
    /// reads them (`interp.ts` `capsAt`).
    fn caps(&mut self, items: Option<&'a [Value]>, env: &Env<'a>, path: &str) {
        for (i, x) in items.unwrap_or_default().iter().enumerate() {
            match Expr::of(x) {
                Some(e) => self.cap_at(e, env, &sub_i(path, "caps", i, "")),
                None => {
                    self.step();
                }
            }
        }
    }

    /// One capability of a `with caps` (`interp.ts` `capsAt`, 915–940).
    /// `c.narrow(…)` with an argument that is not a text literal: `c` as the
    /// run reads it there (this function again, 917), then its arguments in
    /// turn, each of class (c) ([`Gates::maybe`]): the run evaluates them
    /// only when `c` comes out as exactly one capability (920), which the
    /// walk does not decide, and stops at an argument whose value it refuses
    /// (935). As the arguments of a built-in, no question in them is a gate.
    /// Any other capability the run reads as written (`capsOf`, 916) and
    /// never evaluates: class (b) ([`Gates::unevaluated`]).
    fn cap_at(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) {
        let callee = e
            .callee()
            .filter(|c| c.is(ExprOp::Field) && c.name() == Some("narrow"));
        let values = e.arg_values();
        if !self.charge(values.len().saturating_add(1)) {
            return;
        }
        let read = e.is(ExprOp::Call)
            && callee.is_some()
            && !values.iter().all(|a| {
                a.get("value")
                    .and_then(Expr::of)
                    .is_some_and(|x| x.is(ExprOp::Text))
            });
        if !read {
            self.unevaluated(|me| me.expr(e, env, path));
            return;
        }
        if let Some(of) = callee.and_then(Expr::operand) {
            self.cap_at(of, env, &sub(path, "callee/of"));
        }
        self.no_gate = self.no_gate.saturating_add(1);
        for (i, a) in values.iter().enumerate() {
            let at = sub_i(path, "args", i, "/value");
            self.maybe(|me| me.expr_opt(a.get("value").and_then(Expr::of), env, &at));
        }
        self.no_gate = self.no_gate.saturating_sub(1);
    }

    #[inline(never)]
    fn expr_inner(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        // A kind of expression the checker does not know (IR a person wrote):
        // its value is traced, as nothing shows it is not.
        let Some(op) = e.op() else {
            return Trace::MODEL;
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
                let prompt = op == ExprOp::Prompt;
                let mut t = Trace::NONE;
                for (i, p) in e.parts().iter().enumerate() {
                    let Some(x) = p.get("expr").and_then(Expr::of) else {
                        self.step();
                        continue;
                    };
                    let at = sub_i(path, "parts", i, "/expr");
                    // In a prompt, `quote(x, …)` is the data `x`, whatever
                    // the program names `quote`: the run evaluates `x` alone
                    // and calls nothing (`interp.ts` `prompt`). An argument
                    // of `quote` holds no gate.
                    let quoted = prompt
                        && x.is(ExprOp::Call)
                        && x.callee().and_then(callee_path).as_deref() == Some("quote");
                    if quoted {
                        let values = x.arg_values();
                        let first = values
                            .first()
                            .and_then(|a| a.get("value"))
                            .and_then(Expr::of);
                        self.no_gate = self.no_gate.saturating_add(1);
                        let data = self.expr_opt(first, env, &sub_i(&at, "args", 0, "/value"));
                        t = t.join(self.kept(data, &at));
                        self.no_gate = self.no_gate.saturating_sub(1);
                        self.unevaluated(|me| {
                            for (j, a) in values.iter().enumerate().skip(1) {
                                let v = a.get("value").and_then(Expr::of);
                                me.expr_opt(v, env, &sub_i(&at, "args", j, "/value"));
                            }
                        });
                    } else {
                        t = t.join(self.expr(x, env, &at));
                    }
                }
                Trace { record: None, ..t }
            }
            ExprOp::Var => self.var(e.name().unwrap_or_default(), env),
            ExprOp::Field => {
                let t = self.expr_opt(e.operand(), env, &sub(path, "of"));
                self.field_of(t, e.name().unwrap_or_default())
            }
            ExprOp::Unary | ExprOp::Try | ExprOp::Await => {
                let t = self.expr_opt(e.operand(), env, &sub(path, "of"));
                if e.get("uop").and_then(Value::as_str) == Some("not") {
                    t.decides()
                } else {
                    t
                }
            }
            ExprOp::Binary => {
                let l = self.expr_opt(e.left(), env, &sub(path, "left"));
                // The right operand of `and`/`or` is in the region of a
                // traced left one (`interp.ts` `binary`); an edge skips it.
                let logical = matches!(e.get("bop").and_then(Value::as_str), Some("and" | "or"));
                let start = if logical {
                    self.branch(path, path, l.traced, false);
                    self.copy_front()
                } else {
                    Vec::new()
                };
                self.enter(if logical { l } else { Trace::NONE });
                let r = self.expr_opt(e.right(), env, &sub(path, "right"));
                self.leave();
                self.merge_front(start);
                if logical {
                    self.join(path);
                }
                // The right operand of `and`/`or` may be skipped: a parameter
                // it reads is not read for sure.
                let t = l.join(if logical {
                    Trace { param: false, ..r }
                } else {
                    r
                });
                // A comparison, `in`, `and` and `or` give a Bool about their
                // operands, which is none of them.
                if super::expr::arithmetic(e) {
                    Trace { record: None, ..t }
                } else {
                    t.decides()
                }
            }
            ExprOp::Range => {
                let f = self.expr_opt(e.from(), env, &sub(path, "from"));
                f.join(self.expr_opt(e.to(), env, &sub(path, "to")))
            }
            ExprOp::Record => {
                // The run evaluates the fields in the order of their names
                // (`interp.ts` `record`).
                let mut fields: Vec<(&'a str, &'a Value)> = e.fields().collect();
                fields.sort_by(|a, b| compare_utf16(a.0, b.0));
                let mut t = Trace::NONE;
                let mut given: Vec<(&'a str, Trace)> = Vec::new();
                for (name, v) in fields {
                    if let Some(x) = Expr::of(v) {
                        let at = format!("{path}/fields/{}", mandate_ir::ptr_token(name));
                        let f = self.expr(x, env, &at);
                        given.push((name, f));
                        t = t.join(f);
                    } else {
                        self.step();
                    }
                }
                self.record_of(t, given)
            }
            ExprOp::Infer => {
                self.expr_opt(e.from(), env, &sub(path, "from"));
                self.expr_opt(e.using(), env, &sub(path, "using"));
                let n = self.node(path, false);
                self.mark(n, |x| x.budget = true);
                Trace::MODEL
            }
            ExprOp::Plan => {
                self.args(e.arg_values(), env, path);
                let mut caps = self.agent_criticals(e.agent(), e.skill());
                if let Some(env) = self.envelope {
                    caps.extend(self.critical_caps(env.caps().unwrap_or_default()));
                }
                let checked = first_name(caps);
                let n = self.node(path, false);
                self.mark(n, |x| {
                    x.budget = true;
                    x.event = true;
                    x.ask = true;
                    x.checked = checked;
                });
                Trace::MODEL
            }
            ExprOp::Delegate | ExprOp::Spawn => self.delegate(e, env, path),
            ExprOp::Verify => self.verify(e, env, path),
            ExprOp::Effect => self.effect(e, env, path),
            ExprOp::Changeset => self.changeset(e, env, path),
            ExprOp::Escalate => {
                let to = e.to();
                // `escalate human(…)`: its answer is a person's, and its
                // ordinary end is a gate; its target's arguments are a
                // built-in's, where a question is no gate.
                let human = to.is_some_and(|x| x.is(ExprOp::Call) && super::callee_is(x, "human"));
                self.no_gate = self.no_gate.saturating_add(1);
                // Of `human(m, role: r)` the run evaluates `m` alone; any
                // other target whole (`interp.ts` `escalate`).
                let person = to.filter(|_| human).map(Expr::arg_values);
                let t = match person {
                    Some(values) if !values.is_empty() => {
                        let at = sub(path, "to");
                        let first = values
                            .first()
                            .and_then(|a| a.get("value"))
                            .and_then(Expr::of);
                        let t = self.expr_opt(first, env, &sub_i(&at, "args", 0, "/value"));
                        self.unevaluated(|me| {
                            for (i, a) in values.iter().enumerate().skip(1) {
                                let v = a.get("value").and_then(Expr::of);
                                me.expr_opt(v, env, &sub_i(&at, "args", i, "/value"));
                            }
                        });
                        t
                    }
                    _ => self.expr_opt(to, env, &sub(path, "to")),
                };
                self.no_gate = self.no_gate.saturating_sub(1);
                let n = self.node(path, human);
                self.mark(n, |x| {
                    x.event = true;
                    x.ask = true;
                });
                if human { Trace::NONE } else { t }
            }
            ExprOp::Pause => {
                let then = e.then();
                let t = self.expr_opt(then, env, &sub(path, "then"));
                // `pause` without `then` asks a person; its ordinary end is
                // a gate.
                let n = self.node(path, then.is_none());
                if then.is_none() {
                    self.mark(n, |x| {
                        x.event = true;
                        x.ask = true;
                    });
                }
                t
            }
            ExprOp::Switch => {
                let on = self.expr_opt(e.on(), env, &sub(path, "on"));
                self.branch(path, path, on.traced, false);
                let start = self.copy_front();
                let mut ends = Vec::new();
                self.enter(on);
                let mut v = Trace::NONE;
                // A parameter is read for sure when every arm reads one.
                let mut every = true;
                for (i, c) in e.cases().enumerate() {
                    let mut scope = self.scope(env);
                    let mut names = Vec::new();
                    let read_pattern = pattern_names(c.pattern(), &mut names);
                    self.charge(read_pattern.saturating_add(start.len()));
                    let bound = self.kept(on, &sub_i(path, "cases", i, "/pattern"));
                    for n in names {
                        scope.insert(n, bound);
                    }
                    self.front = start.clone();
                    let arm = self.expr_opt(c.then(), &scope, &sub_i(path, "cases", i, "/then"));
                    every &= arm.param;
                    v = v.join(arm);
                    let work = add_front(&mut ends, std::mem::take(&mut self.front));
                    self.charge(work);
                }
                self.front = ends;
                self.join(path);
                self.leave();
                Trace {
                    param: v.param && every,
                    ..v
                }
                .join(on.decides())
            }
            ExprOp::Block => self.block(e.body(), env, &sub(path, "body")),
            ExprOp::Map => {
                let over = self.expr_opt(e.over(), env, &sub(path, "over"));
                // Its `with caps` are evaluated once for each item, before
                // any item runs, and not at all for no item (`interp.ts`
                // `map`): from their start back to it, and past them.
                if e.caps().is_some_and(|c| !c.is_empty()) {
                    let head = self.point(&sub(path, "caps"));
                    let mut scope = self.scope(env);
                    if let Some(b) = e.bind() {
                        scope.insert(b, over);
                    }
                    self.caps(e.caps(), &scope, path);
                    if let Some(h) = head {
                        for (p, g) in self.copy_front() {
                            self.edge(p, h, g);
                        }
                        self.merge_front([(h, false)]);
                    }
                }
                self.supervise(e.supervise().map(|c| c.args()), env, path);
                let mut scope = self.scope(env);
                if let Some(b) = e.bind() {
                    scope.insert(b, over);
                }
                // From the map to its body and past it (no item); from the
                // body's end to its start and past it; an item's error ends
                // the item and comes back to the map, and is the map's error
                // too (`interp.ts` `map`).
                self.node(path, false);
                let start = self.copy_front();
                self.handlers.push(Handlers {
                    nodes: Vec::new(),
                    catch_all: false,
                    on_error: false,
                });
                let head = self.node(&sub(path, "body"), false);
                let outer_dirty = std::mem::take(&mut self.dirty);
                let body = self.block(e.body(), &scope, &sub(path, "body"));
                let read = self.dirty;
                self.dirty = outer_dirty.join(read);
                let failing = self.handlers.pop().map(|h| h.nodes).unwrap_or_default();
                if let Some(h) = head {
                    for (p, g) in self.copy_front() {
                        self.edge(p, h, g);
                    }
                }
                self.merge_front(start);
                let after = self.node(&sub(path, "after"), false);
                // The run goes on with the next item (`interp.ts` `map`).
                self.edges_to(&failing, head);
                self.edges_to(&failing, after);
                // The list a map gives is as long as the list it maps over.
                // Each item is `Ok` with the body's value or `Failed` with
                // what failed it (`interp.ts` `map`, 839–848, 875): which
                // of them depends on what the body read, so the list carries
                // that too, `peek` included. Its body may run for no item: a
                // parameter it reads is not read for sure.
                Trace {
                    param: false,
                    ..body.join(read)
                }
                .join(over.decides())
            }
            ExprOp::Call => self.call(e, env, path),
        }
    }

    /// The value at `path`, which carries `t`: it holds what the typing found
    /// there that its type does not say ([`super::Typing::hidden`]), and then
    /// it may be another value than the record literal `t` names; a count
    /// holds nothing.
    #[inline(never)]
    fn kept(&self, t: Trace, path: &str) -> Trace {
        match self.hidden.get(path) {
            Some(Level::Plain) => t.decides(),
            Some(level) => Trace {
                holds: weaker_level(t.holds, *level),
                record: None,
                ..t
            },
            None => t,
        }
    }

    /// A record literal that carries `t`, its fields `given`.
    fn record_of(&mut self, t: Trace, given: Vec<(&'a str, Trace)>) -> Trace {
        if t.holds == Level::Plain {
            return t;
        }
        self.charge(given.len());
        self.records.push(given);
        Trace {
            record: self.records.len().checked_sub(1),
            ..t
        }
    }

    /// The field `name` of a value that carries `t`: of a record literal, it
    /// holds what that field was given.
    fn field_of(&mut self, t: Trace, name: &str) -> Trace {
        let Some(fields) = t.record.and_then(|r| self.records.get(r)) else {
            return t;
        };
        let work = fields.len();
        let given = fields.iter().find(|(n, _)| *n == name).map(|(_, f)| *f);
        self.charge(work);
        given.map_or(t, |f| Trace {
            holds: f.holds,
            record: f.record,
            ..t
        })
    }

    /// A name: a variable in scope, a constant, a definition or a variant
    /// (no model's output), a module's root; a name nothing binds, which a
    /// handler of an older module's function may read and the run stops at,
    /// is traced, since nothing shows it is not.
    fn var(&mut self, name: &'a str, env: &Env<'a>) -> Trace {
        self.charge(text_steps(name));
        if let Some(t) = env.get(name) {
            return *t;
        }
        match self.c.def(name).and_then(|d| d.kind()) {
            Some(DefKind::Const) => self.constant(name),
            Some(_) => Trace::NONE,
            None if name.starts_with(|c: char| c.is_ascii_uppercase()) => Trace::NONE,
            None => {
                // A step for each module the program uses, looked at.
                self.charge(self.c.program.imports().count());
                if self.is_module_root(name) {
                    Trace::NONE
                } else {
                    Trace::MODEL
                }
            }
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
        self.consts_added.push(name.to_owned());
        let at = sub(&ptr(&[&"defs", &name]), "value");
        let t = match self.c.def(name).and_then(Definition::value_expr) {
            Some(e) => self.read_ahead(|me| me.expr(e, &Env::new(), &at)),
            None => Trace::NONE,
        };
        self.consts.insert(name.to_owned(), t);
        t
    }

    /// A call (`interp.ts` `call`, 1044–1088), in the order the run resolves
    /// it: a function of the program, unfolded with its positional
    /// arguments; a connector's tool; the built-ins, each with what the run
    /// evaluates of it; `<expr>.narrow(…)`, a capability, of which the run
    /// evaluates nothing. `peek`, `quote` and `len` give what their first
    /// argument carries, any other call what its arguments carry. A question
    /// or a `verify` in an argument of a built-in call is an event and no
    /// gate; one in an argument the run does not evaluate is walked for its
    /// events alone; a call no case names is of class (c).
    #[inline(never)]
    fn call(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let callee_expr = e.callee();
        let callee = callee_expr.and_then(callee_path).unwrap_or_default();
        self.charge(text_steps(&callee));
        let values = e.arg_values();
        let arg = |me: &mut Self, i: usize| {
            let a = values.get(i);
            me.expr_opt(
                a.and_then(|a| a.get("value")).and_then(Expr::of),
                env,
                &sub_i(path, "args", i, "/value"),
            )
        };
        // The arguments from `from` on, which the run does not evaluate.
        let unread = |me: &mut Self, from: usize| {
            me.unevaluated(|me| {
                for i in from..values.len() {
                    arg(me, i);
                }
            });
        };
        // A function of the program is called before a built-in of its
        // name (`interp.ts` `call`): its arguments, then its body.
        if let Some(d) = self.local_fn(&callee) {
            let args = self.args(values, env, path);
            let base = ptr(&[&"defs", &callee.as_str()]);
            let args = positional(values, &args);
            return self.unfold(format!("fn {callee}"), d.params(), d.body(), &base, args);
        }
        let builtin = self.is_builtin(&callee);
        if builtin {
            self.no_gate = self.no_gate.saturating_add(1);
        }
        // `<connector>.<tool>(…)`, when no variable has the connector's
        // name, is resolved before any built-in (`interp.ts` `call`, 1060).
        let tool = callee_expr
            .filter(|c| c.is(ExprOp::Field))
            .and_then(Expr::operand)
            .filter(|o| o.is(ExprOp::Var))
            .and_then(Expr::name)
            .is_some_and(|c| !env.contains_key(c) && self.c.connector_def(c).is_some());
        // `<expr>.narrow(…)`, whatever `<expr>` is (`interp.ts` `call`, 1086).
        let narrow = callee_expr.is_some_and(|c| c.is(ExprOp::Field) && c.name() == Some("narrow"));
        let resolved = if tool {
            Resolved::Tool
        } else if narrow {
            Resolved::Narrow
        } else {
            Resolved::Named(callee.as_str())
        };
        let t = match resolved {
            // The run evaluates a tool's arguments in turn (`toolRead`,
            // 1135). One with the name of a built-in or of `narrow` the run
            // reads as the tool only when it holds the connector, which the
            // walk does not know: class (c).
            Resolved::Tool if narrow || builtin || self.built_in_name(&callee) => {
                self.maybe_each(values, env, path)
            }
            Resolved::Tool => {
                let args = self.args(values, env, path);
                args.iter().fold(Trace::NONE, |a, b| a.join(b.decides()))
            }
            // `narrow` as an expression is a capability: the run evaluates
            // neither `<expr>` nor an argument (1086). `with caps` reads its
            // arguments ([`Gates::cap_at`]).
            Resolved::Narrow => {
                self.unevaluated(|me| {
                    if let Some(of) = callee_expr.and_then(Expr::operand) {
                        me.expr(of, env, &sub(path, "callee/of"));
                    }
                });
                unread(self, 0);
                Trace::NONE
            }
            Resolved::Named(name) => self.named_call(name, e, env, path),
        };
        if builtin {
            self.no_gate = self.no_gate.saturating_sub(1);
        }
        match resolved {
            Resolved::Named("human.ask") => {
                let n = self.node(path, true);
                self.mark(n, |x| {
                    x.event = true;
                    x.ask = true;
                });
            }
            Resolved::Named("human.review") => {
                let n = self.node(path, false);
                self.mark(n, |x| {
                    x.event = true;
                    x.ask = true;
                });
            }
            // A bare approval is read from the host, not asked: an event,
            // never a gate (G2 "Olay").
            Resolved::Named("human.approve") => {
                let n = self.node(path, false);
                self.mark(n, |x| x.event = true);
            }
            _ => {
                self.node(path, false);
            }
        }
        t
    }

    /// Each argument of a call at `path`, of class (c): what they carry,
    /// as a value that reads no parameter for sure.
    fn maybe_each(&mut self, values: &'a [Value], env: &Env<'a>, path: &str) -> Trace {
        let mut t = Trace::NONE;
        for (i, a) in values.iter().enumerate() {
            let at = sub_i(path, "args", i, "/value");
            t = t.join(self.maybe(|me| me.expr_opt(a.get("value").and_then(Expr::of), env, &at)));
        }
        Trace { param: false, ..t }
    }

    /// Whether `callee` names a built-in the run resolves by its name
    /// (`interp.ts` `call`, 1065–1085).
    fn built_in_name(&self, callee: &str) -> bool {
        matches!(
            callee,
            "human.review" | "quote" | "peek" | "len" | "human.ask" | "time.now" | "data.read"
        ) || is_decision_policy(callee)
            || std_fn(callee).is_some()
    }

    /// A call resolved by its callee's name (`interp.ts` `call`, 1065–1087),
    /// with what the run evaluates of it.
    fn named_call(&mut self, callee: &str, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let values = e.arg_values();
        let arg = |me: &mut Self, i: usize| {
            let a = values.get(i);
            me.expr_opt(
                a.and_then(|a| a.get("value")).and_then(Expr::of),
                env,
                &sub_i(path, "args", i, "/value"),
            )
        };
        // The arguments from `from` on, which the run does not evaluate.
        let unread = |me: &mut Self, from: usize| {
            me.unevaluated(|me| {
                for i in from..values.len() {
                    arg(me, i);
                }
            });
        };
        match callee {
            // 1066: the first argument alone.
            "peek" => {
                let t = arg(self, 0);
                unread(self, 1);
                Trace { peeked: true, ..t }
            }
            // A call spreads what its argument carries (G2 "Model izi"):
            // the length of a traced or peeked value is one too.
            "quote" => {
                let t = arg(self, 0);
                unread(self, 1);
                Trace { record: None, ..t }
            }
            // A count is the run's own.
            "len" => {
                let t = arg(self, 0);
                unread(self, 1);
                t.decides()
            }
            // 1080: no argument.
            "time.now" => {
                unread(self, 0);
                Trace::NONE
            }
            // 1076: every argument, in turn.
            "human.ask" => {
                self.args(values, env, path);
                Trace::NONE
            }
            // What a review gives are its items, sorted by what a person
            // and the criteria said: as many as the list it is given holds,
            // so they carry its trace (G2 "Model izi"). The run evaluates
            // the first argument and `deadline`, and reads `role` and
            // `escalate_to` as written (`review`, 2068, 2080, 2086).
            "human.review" => {
                let args: Vec<Trace> = values
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let name = a.get("name").and_then(Value::as_str);
                        if i == 0 || name == Some("deadline") {
                            arg(self, i)
                        } else {
                            self.unevaluated(|me| arg(me, i));
                            Trace::NONE
                        }
                    })
                    .collect();
                positional(values, &args)
                    .first()
                    .copied()
                    .unwrap_or_default()
                    .decides()
            }
            // The run reads the first argument and `max_class` as written,
            // and evaluates each other named argument in turn and no other
            // (`dataRead`, 1096–1106).
            "data.read" => {
                let mut t = Trace::NONE;
                for (i, a) in values.iter().enumerate() {
                    let name = a.get("name").and_then(Value::as_str);
                    if i == 0 || name.is_none() || name == Some("max_class") {
                        self.unevaluated(|me| arg(me, i));
                        continue;
                    }
                    t = t.join(arg(self, i).decides());
                }
                t
            }
            // A plain `narrow(…)` that is no function of the program: the
            // run calls nothing (1087).
            "narrow" => {
                unread(self, 0);
                Trace::NONE
            }
            // 1071–1073, 1082–1084: every argument, in turn.
            p if is_decision_policy(p) || std_fn(p).is_some() => {
                let args = self.args(values, env, path);
                args.iter().fold(Trace::NONE, |a, b| a.join(b.decides()))
            }
            // Any other call the run cannot make (1087), or the walk does
            // not know: class (c), the callee too when it is no name.
            _ => {
                if callee.is_empty()
                    && let Some(c) = e.callee()
                {
                    self.maybe(|me| me.expr(c, env, &sub(path, "callee")));
                }
                self.maybe_each(values, env, path)
            }
        }
    }

    /// The function of the program a call of `callee` runs, as the run
    /// resolves it (`interp.ts` `call`, 1046–1047): a callee with a `.` is
    /// never one, whatever the IR defines under that name.
    fn local_fn(&self, callee: &str) -> Option<Definition<'a>> {
        if callee.is_empty() || callee.contains('.') {
            return None;
        }
        self.c.def_of(callee, DefKind::Fn)
    }

    /// Whether `callee` is a built-in call whose arguments hold no gate (G2
    /// "Kapı kuralı"): `len`, `quote`, `peek`, `narrow`, `human.*`,
    /// `data.read` and the decision policies.
    fn is_builtin(&self, callee: &str) -> bool {
        self.local_fn(callee).is_none() && gateless(callee)
    }

    /// `delegate` (and `spawn`): a skill without a body is the model's
    /// (G2 "Model izi"); one with a body is unfolded as a function is, and
    /// is the model's too when it returns `Inferred<…>`. The run hands
    /// either to the agent, so the site is one node of the graph: it spends
    /// budget, and a bodiless one is a checked place when what it may use
    /// allows a critical effect; under `supervise escalate` a question
    /// comes after it, back to it and on. Every agent the run may hand the
    /// skill to counts ([`delegated_agents`]): the value carries what
    /// each of them gives, and the place is checked when any of them is a
    /// bodiless skill whose capabilities allow a critical effect.
    fn delegate(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        // The arguments, the timeout, then the capabilities (`interp.ts`
        // `delegate`).
        let args = self.args(e.arg_values(), env, path);
        self.expr_opt(e.timeout(), env, &sub(path, "timeout"));
        self.caps(e.caps(), env, path);
        self.supervise(e.supervise().map(|c| c.args()), env, path);
        let agents = delegated_agents(e);
        let skill = e.skill();
        let skill_of = |me: &Self, a: &str| {
            skill.and_then(|s| me.c.def_of(a, DefKind::Agent).and_then(|d| d.skill(s)))
        };
        let has_body = |s: &Value| s.get("body").and_then(Value::as_array).is_some();
        // With no agent named the run sends nothing; read as a bodiless one.
        let mut bodiless = agents.is_empty();
        let mut caps = Vec::new();
        let names = agents.iter().map(|a| a.len() / TEXT_STEP).sum::<usize>();
        self.charge(
            agents
                .len()
                .saturating_add(names)
                .saturating_add(skill.map_or(0, text_steps)),
        );
        for &a in &agents {
            if skill_of(self, a).is_none_or(|s| !has_body(s)) {
                bodiless = true;
                caps.extend(self.agent_criticals(Some(a), skill));
            }
        }
        let checked = if bodiless {
            caps.extend(self.critical_caps(e.caps().unwrap_or_default()));
            first_name(caps)
        } else {
            None
        };
        let n = self.node(path, false);
        let is_checked = checked.is_some();
        self.mark(n, |x| {
            x.budget = true;
            x.event = is_checked;
            x.checked = checked;
        });
        if e.supervise().and_then(|s| s.name()) == Some("escalate") {
            let q = self.node(&sub(path, "escalate"), false);
            self.mark(q, |x| {
                x.event = true;
                x.ask = true;
            });
            if let (Some(a), Some(q)) = (n, q) {
                self.edge(q, a, false);
            }
        }
        let Some(skill) = skill else {
            return Trace::MODEL;
        };
        if agents.is_empty() {
            return Trace::MODEL;
        }
        let args = positional(e.arg_values(), &args);
        let mut value = Trace::NONE;
        for &agent in &agents {
            let Some(s) = skill_of(self, agent) else {
                return Trace::MODEL;
            };
            let def = Definition::of(s);
            let Some(body) = s.get("body").and_then(Value::as_array) else {
                return Trace::MODEL;
            };
            // A skill that declares no result gives what its body gives.
            let returns = def
                .returns()
                .map_or(Trace::NONE, |t| self.param_trace(Some(t)));
            let base = format!(
                "{}/skills/{}",
                ptr(&[&"defs", &agent]),
                mandate_ir::ptr_token(skill)
            );
            let given = args.clone();
            // What the body reads decides whether the skill fails, and so
            // whether an `on error` of the statement is entered: the
            // statement reads it too.
            let (v, read) = self.read_ahead(|me| {
                let v = me.unfold(
                    format!("skill {agent}.{skill}"),
                    def.params(),
                    body,
                    &base,
                    given,
                );
                (v, me.dirty)
            });
            self.dirty = self.dirty.join(Trace {
                param: false,
                ..read
            });
            value = value.join(v).join(returns);
            // Under `degrade` whether the value is this agent's or the
            // fallback's is whether this one failed: what its body read.
            if agents.len() > 1 {
                value = value.join(Trace {
                    param: false,
                    ..read
                });
            }
        }
        value
    }

    /// The critical effects the agent `agent` of a `delegate` or `plan`
    /// holds a capability of, and its skill `skill` declares.
    fn agent_criticals(&mut self, agent: Option<&str>, skill: Option<&str>) -> Vec<String> {
        let Some(agent) = agent.and_then(|a| self.c.def_of(a, DefKind::Agent)) else {
            return Vec::new();
        };
        let mut out = self.critical_caps(agent.caps());
        if let Some(effects) = skill
            .and_then(|s| agent.skill(s))
            .and_then(|s| s.get("effects"))
            .and_then(Value::as_array)
        {
            self.charge(effects.len());
            for x in effects {
                let name = x
                    .get("effect")
                    .and_then(Value::as_str)
                    .or_else(|| x.as_str())
                    .unwrap_or_default();
                if self.c.is_critical_effect(name) {
                    out.push(name.to_owned());
                }
            }
        }
        out
    }

    /// The critical effects the capabilities `caps` allow: a write tool by
    /// its name, `<connector>.<tool>`; a critical effect of the program or
    /// of std that the capabilities authorize, as a body's call of it is
    /// authorized (`Checker::caps_for`). A step for each capability, each
    /// value it gives and each item of a value's scope, and, for each effect
    /// of the program and of std, one for each capability held.
    fn critical_caps(&mut self, caps: &'a [Value]) -> Vec<String> {
        let mut out = Vec::new();
        let mut held = Vec::new();
        self.charge(caps.len());
        for c in caps.iter().filter_map(Expr::of) {
            let values = caps_of(self.c.defs, c, self.c.cap_opts());
            self.charge(values.len());
            for v in values {
                if v.effect() == TOOL_WRITE_EFFECT {
                    for item in v.scope().unwrap_or_default() {
                        self.charge(text_steps(item).saturating_add(1));
                        let mut parts = item.rsplitn(3, '.');
                        let tool = parts.next().unwrap_or_default();
                        let connector = parts.next().unwrap_or_default();
                        out.push(format!("{connector}.{tool}"));
                    }
                } else {
                    held.push(v);
                }
            }
        }
        if held.is_empty() {
            return out;
        }
        let c = self.c;
        let declared = c
            .defs
            .iter()
            .filter(|(_, d)| Definition::of(d).kind() == Some(DefKind::Effect))
            .map(|(name, _)| name);
        let std = STD_EFFECTS.iter().map(|(name, _)| *name);
        for name in declared.chain(std) {
            if !self.charge(
                held.len()
                    .saturating_add(1)
                    .saturating_add(text_steps(name)),
            ) {
                break;
            }
            if c.is_critical_effect(name) && !c.caps_for(name, None, &held).is_empty() {
                out.push(name.to_owned());
            }
        }
        out
    }

    /// An effect: what its arguments and its key carry (its receipt: the key
    /// decides which call's receipt it is), and `peeked_argument` for each
    /// argument and the key of a critical effect read with `peek`. A critical effect is an event, and checked when it is not
    /// exempt; an effect is a question place, and an event, where the
    /// question count places a question at it (`crate::asks::effect_ask`,
    /// the one decision for both): a person authorizes it, or the owner is
    /// asked about a governance-class file it may carry. A connector's tool
    /// no person authorizes and a batch step in a map's body ask no one.
    fn effect(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let args = self.args(e.arg_values(), env, path);
        let key = self.expr_opt(e.idempotent_by(), env, &sub(path, "idempotent_by"));
        let name = e.name().unwrap_or_default();
        self.charge(text_steps(name));
        self.critical_args(name, &args, path);
        let critical = self.c.is_critical_effect(name);
        let ask = effect_ask(
            &|n, k| self.c.def_of(n, k),
            self.envelope,
            name,
            e.arg_values(),
            None,
            self.handlers.iter().any(|h| !h.on_error),
            true,
        );
        self.charge(self.handlers.len());
        if critical {
            self.key_of(name, key, path);
        }
        let checked = (critical && !ask.exempt).then(|| name.to_owned());
        let asks = ask.asks();
        let n = self.node(path, false);
        self.mark(n, |x| {
            x.event = critical || asks;
            x.ask = asks;
            x.checked = checked;
        });
        args.iter().fold(key, |a, b| a.join(*b)).decides()
    }

    /// The `idempotent_by` key of the critical write `name` at `path`, which
    /// carries `key`: E0210 when a value in it holds a model's output or an
    /// outside value, `peeked_argument` when it was read with `peek`.
    fn key_of(&mut self, name: &str, key: Trace, path: &str) {
        if let Some(what) = held(key.holds) {
            self.record(
                sub(path, "idempotent_by"),
                Kind::Text,
                "",
                Finding {
                    code: "E0210",
                    message: format!(
                        "The idempotent_by key of {name} holds {what}, in a value whose type does not say so: whoever chooses the key decides whether the write is sent again. Make the key from the workflow's inputs, or verify the value first."
                    ),
                    facts: JsObject::new(),
                },
            );
        }
        if key.peeked {
            self.record(
                sub(path, "idempotent_by"),
                Kind::Peeked,
                "",
                Finding {
                    code: "E0240",
                    message: format!(
                        "The idempotent_by key of {name} is read with peek: whoever chooses the key decides whether the write is sent again, so a critical effect takes only a verified key."
                    ),
                    facts: JsObject::new()
                        .with("reason", Kind::Peeked.reason())
                        .with("effect", name),
                },
            );
        }
    }

    /// Each argument (at `path`) of the critical effect `name`, which carry
    /// `args`: E0210 or E0211 for one a text in which holds a model's output
    /// or an outside value, as the value itself would be, and
    /// `peeked_argument` for one read with `peek`.
    fn critical_args(&mut self, name: &str, args: &[Trace], path: &str) {
        if !self.c.is_critical_effect(name) {
            return;
        }
        for (i, t) in args.iter().enumerate() {
            if let Some(what) = held(t.holds) {
                let code = if t.holds == Level::Inferred {
                    "E0210"
                } else {
                    "E0211"
                };
                self.record(
                    sub_i(path, "args", i, "/value"),
                    Kind::Text,
                    "",
                    Finding {
                        code,
                        message: format!(
                            "An argument of {name} holds {what}, in a value whose type does not say so: a critical effect takes only verified values. Verify the value, or what it was put into, first."
                        ),
                        facts: JsObject::new(),
                    },
                );
            }
            if t.peeked {
                self.record(
                    sub_i(path, "args", i, "/value"),
                    Kind::Peeked,
                    "",
                    Finding {
                        code: "E0240",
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

    /// A change set, as the run evaluates it (`interp.ts` `changeset`):
    /// its plan, its key, then its members' arguments in the order it
    /// commits them, each critical member's held as an effect's are; then
    /// each member is an event, and a checked effect when critical (at
    /// `…/members/<component>`), in that order; then the set is an event.
    fn changeset(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let mut t = self.expr_opt(e.plan(), env, &sub(path, "plan"));
        let key = self.expr_opt(e.idempotent_by(), env, &sub(path, "idempotent_by"));
        self.key_of("changeset", key, path);
        t = t.join(key);
        let members: Vec<(&'a str, mandate_ir::ChangesetMember<'a>)> =
            e.changeset_members().collect();
        let mut ordered: Vec<(&'a str, mandate_ir::ChangesetMember<'a>)> = Vec::new();
        let order = e.get("order").and_then(Value::as_array).unwrap_or_default();
        self.charge(order.len().saturating_add(members.len()));
        // Each member by its name: the first of that name, as a search in
        // order finds it.
        let mut by_name: HashMap<&'a str, mandate_ir::ChangesetMember<'a>> = HashMap::new();
        for &(n, m) in members.iter().rev() {
            by_name.insert(n, m);
        }
        let mut placed: HashSet<&'a str> = HashSet::new();
        let order = order.iter().filter_map(Value::as_str);
        for name in order.chain(members.iter().map(|(n, _)| *n)) {
            if placed.contains(name) {
                continue;
            }
            if let Some(&m) = by_name.get(name) {
                placed.insert(name);
                ordered.push((name, m));
            }
        }
        for (name, m) in &ordered {
            let at = format!("{path}/members/{}", mandate_ir::ptr_token(name));
            self.charge(text_steps(&at));
            let args = self.args(m.arg_values(), env, &at);
            self.critical_args(m.effect().unwrap_or_default(), &args, &at);
            t = args.iter().fold(t, |a, b| a.join(*b));
        }
        for (name, m) in &ordered {
            let at = format!("{path}/members/{}", mandate_ir::ptr_token(name));
            let effect = m.effect().unwrap_or_default();
            let checked = self.c.is_critical_effect(effect).then(|| effect.to_owned());
            let n = self.node(&at, false);
            self.mark(n, |x| {
                x.event = true;
                x.ask = true;
                x.checked = checked;
            });
        }
        let n = self.node(path, false);
        self.mark(n, |x| {
            x.event = true;
            x.ask = true;
        });
        t.decides()
    }

    /// `verify s against C(…)`: the contract unfolded with what the `verify`
    /// hands it, `waivable_criterion` for each criterion a person may waive
    /// that is not independent at a traced `verify`, and the value (G2
    /// "Model izi", "Terimler").
    ///
    /// In the graph ("Hesap"): the `verify` (an event), its `require`s and
    /// the criteria no person answers, in order, then a person's step when a
    /// criterion of `accept` holds `human.approve`, whose "met" is a gate
    /// for a person contract; from each of them to "not met", and from
    /// there to `on unmet`, or, with none, to the handlers `Rejected` fails
    /// into. A model-checked `verify` with `on unmet`, or whose `Rejected`
    /// reaches a handler, is a model branch at each of those nodes.
    #[inline(never)]
    fn verify(&mut self, e: Expr<'a>, env: &Env<'a>, path: &str) -> Trace {
        let subject = e.value_expr();
        let s = self.expr_opt(subject, env, &sub(path, "value"));
        let args = self.args(e.arg_values(), env, path);
        let name = e.contract().unwrap_or_default();
        self.charge(text_steps(name));
        let contract = self.c.def_of(name, DefKind::Contract);
        let mut traced = s.traced || args.iter().any(|a| a.traced);
        // What the `verify` reads, which decides whether it is met: its
        // subject, its arguments, its `require`s and its criteria's parts.
        let mut read = args.iter().fold(s, |a, b| a.join(*b));
        let mut model_checked = false;
        let mut person = false;
        let mut grounded = false;
        let mut open: Vec<(usize, &'a str)> = Vec::new();
        let v = self.node(path, false);
        self.mark(v, |x| x.event = true);
        let mut checks: Vec<usize> = Vec::new();
        if let Some(c) = contract {
            let base = ptr(&[&"defs", &name]);
            // The run binds a contract's parameters to its positional
            // arguments alone, in order (`interp.ts` `verify`); a named
            // argument binds none, and a parameter with no positional
            // argument is `null`.
            let given = positional(e.arg_values(), &args);
            let cenv = self.params_env(c.params(), &given, true);
            let n = c.params().len();
            let every = given.get(..n).is_some_and(|g| g.iter().all(|t| t.param));
            self.contracts.push(every);
            for (i, r) in c.require().iter().enumerate() {
                let at = sub_i(&base, "require", i, "");
                if let Some(x) = Expr::of(r) {
                    let t = self.expr(x, &cenv, &at);
                    read = read.join(t);
                    if t.traced {
                        traced = true;
                        model_checked = true;
                    }
                }
                checks.extend(self.node(&at, false));
            }
            // The criteria run in the order of their method, then of their
            // name (`interp.ts` `verify`, `methodRank`); one a person answers
            // runs only when every one before it was met, which the edge
            // from each of those to "not met" stands for.
            let mut criteria: Vec<Ranked<'a>> = Vec::new();
            for member in ["accept", "invariant"] {
                if let Some(all) = c.value().get(member).and_then(Value::as_object) {
                    for (cname, crit) in all.iter() {
                        // A step for the criterion and each part of its
                        // verifier [`method_rank`] reads.
                        self.charge(
                            crit.get("by")
                                .map_or(1, parts_of)
                                .saturating_add(1)
                                .saturating_add(text_steps(cname)),
                        );
                        criteria.push(Ranked {
                            written: criteria.len(),
                            member,
                            name: cname,
                            by: crit.get("by"),
                            waivable: crit
                                .get("waive")
                                .and_then(Value::as_array)
                                .is_some_and(|w| !w.is_empty()),
                            rank: crit.get("by").map_or(0, method_rank),
                        });
                    }
                }
            }
            // A person contract: a criterion of `accept` holds a person's
            // part, and none may be waived.
            person = criteria
                .iter()
                .any(|k| k.member == "accept" && k.rank == HUMAN_RANK)
                && !criteria.iter().any(|k| k.waivable);
            criteria.sort_by(|a, b| {
                a.rank
                    .cmp(&b.rank)
                    .then_with(|| compare_utf16(a.name, b.name))
            });
            let last_person = criteria.iter().rposition(|k| k.rank == HUMAN_RANK);
            // Whether this `verify` is a model branch when a criterion reads
            // a model's output or has a `review(…)` part (G2 "Kapı kuralı").
            let may_branch = e.on_unmet().is_some() || self.handlers.iter().any(|h| h.on_error);
            self.charge(self.handlers.len());
            for (i, k) in criteria.iter().enumerate() {
                let at = format!("{base}/{}/{}/by", k.member, mandate_ir::ptr_token(k.name));
                let mut parts = Parts::default();
                if let Some(by) = k.by {
                    self.verifier(by, &cenv, &at, path, &mut parts);
                }
                traced |= parts.traced;
                read = read.join(parts.read);
                model_checked |= parts.traced || parts.review;
                grounded |= parts.independent();
                // The criterion's end, once each of its parts ran (`interp.ts`
                // `criterion` runs them all, in their order, 1877): from there
                // to "not met". The gate is where a person's answer is taken:
                // the "met" of the last criterion a person answers is a gate
                // for a person contract when nothing the run evaluates after
                // its last person's part (the parts after it; no criterion
                // runs after it, nor anything else of the `verify` that
                // decides) is a model branch: no branch on a model's output
                // there, and no part that reads one or is `review(…)` when
                // that makes the `verify` itself one.
                let decided_after = parts
                    .after_person
                    .is_some_and(|b| self.g.branches.len() > b)
                    || (parts.model_after_person && may_branch);
                let met =
                    person && k.rank == HUMAN_RANK && Some(i) == last_person && !decided_after;
                let end = if k.rank == HUMAN_RANK {
                    sub(path, "approve")
                } else {
                    at
                };
                checks.extend(self.node(&end, met));
                if k.waivable && !parts.independent() {
                    open.push((k.written, k.name));
                }
            }
            self.contracts.pop();
            open.sort_unstable();
            if traced {
                for &(_, cname) in &open {
                    self.record(
                        path.to_owned(),
                        Kind::Waivable,
                        cname,
                        Finding {
                            code: "E0240",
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
        let met = std::mem::take(&mut self.front);
        let unmet = self.node(&sub(path, "on_unmet"), false);
        self.edges_to(&checks, unmet);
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
        // What was verified holds nothing unverified.
        let mut value = if person && whole {
            Trace::NONE
        } else {
            s.decides()
        };
        let mut span = None;
        if let Some(u) = e.on_unmet() {
            let unmet_traced = traced || model_checked;
            // Whether the run enters the handler depends on what the `verify`
            // reads, as a branch on it does: the name it binds, and a
            // `return` in it, carry that, `peek` included.
            let entered = Trace {
                traced: unmet_traced,
                peeked: read.peeked,
                ..Trace::NONE
            };
            let mut scope = self.scope(env);
            if let Some(b) = u.bind() {
                scope.insert(b, entered);
            }
            let first = self.g.nodes.len();
            self.enter(entered);
            let t = self.expr_opt(u.then(), &scope, &sub(path, "on_unmet/then"));
            self.leave();
            span = Some((first, self.g.nodes.len()));
            // The value is the subject's when it is met, and the handler's
            // when not: a parameter is read for sure when both read one.
            // Which of them it is depends on what the `verify` reads, so it
            // carries that, `peek` included, as a branch's value does.
            value = either(value, t).join(entered);
        } else {
            // `Rejected` fails into the handlers around, when there are (an
            // item of a map ends, and the map fails).
            self.front = Vec::new();
        }
        self.merge_front(met);
        self.join(path);
        // A model branch when `Rejected` reaches an `on error` handler: a map
        // that an item ends in is none.
        let branch =
            model_checked && (e.on_unmet().is_some() || self.handlers.iter().any(|h| h.on_error));
        self.charge(self.handlers.len());
        if self.building && self.muted == 0 && branch && !checks.is_empty() {
            self.g.branches.push(super::flow::Branch {
                path: path.to_owned(),
                points: checks,
                until: false,
            });
        }
        if let Some(u) = unmet
            && traced
            && !grounded
            && contract.is_some()
        {
            self.verifies.push(VerifyAt {
                path: path.to_owned(),
                contract: name.to_owned(),
                unmet: u,
                on_unmet: span,
            });
        }
        value
    }

    /// The parts of a criterion's verifier (`by`, at `path`) of the `verify`
    /// at `site`, unfolded in the order the run runs them (`interp.ts`
    /// `criterion`, 1877), each at its own point of the graph: a `static`
    /// part as its expression; a person's part as a question (G2 "Olay");
    /// any other part as its arguments, then a node that reserves budget
    /// before the verifier is called (`command`, 1238–1240: the journal's
    /// `dispatch` raises `BudgetExceeded` when the reservation does not fit,
    /// `journal.ts` `reserve`), so the budget handler is reached from there,
    /// before the parts after it.
    fn verifier(
        &mut self,
        by: &'a Value,
        env: &Env<'a>,
        path: &str,
        site: &str,
        parts: &mut Parts,
    ) {
        if !self.step() {
            return;
        }
        if let Some(x) = by.get("static").and_then(Expr::of) {
            let t = self.expr(x, env, &sub(path, "static"));
            let is_false = x.is(ExprOp::Bool) && matches!(x.value(), Some(Value::Bool(false)));
            parts.traced |= t.traced;
            parts.model_after_person |= parts.after_person.is_some() && t.traced;
            parts.read = parts.read.join(t);
            // A part is independent when it reads no model's output and is
            // not constant; `false` is independent although it is constant.
            parts.dependent |= !is_false && (t.traced || !t.param);
            parts.other = true;
        } else if let Some(x) = by.get("call").and_then(Expr::of) {
            // The run evaluates the arguments of a verifier that is a call,
            // and of any other verifier nothing: it hands the verifier no
            // argument (`interp.ts` `criterion`, 1903–1904), so that is a
            // place it never evaluates.
            // The run calls no function of the program here: an argument of
            // a verifier named as a built-in whose arguments hold no gate
            // (`human.approve`) holds none.
            let at = sub(path, "call");
            let callee = if x.is(ExprOp::Call) {
                let callee = x.callee().and_then(callee_path).unwrap_or_default();
                let quiet = usize::from(gateless(&callee));
                self.no_gate = self.no_gate.saturating_add(quiet);
                let args = self.args(x.arg_values(), env, &at);
                self.no_gate = self.no_gate.saturating_sub(quiet);
                parts.read = args.iter().fold(parts.read, |a, b| a.join(*b));
                callee
            } else {
                self.unevaluated(|me| me.expr(x, env, &at));
                String::new()
            };
            if callee == "human.approve" {
                parts.approve = true;
                parts.other = true;
                let q = self.node(&sub(site, "approve"), false);
                self.mark(q, |x| {
                    x.event = true;
                    x.ask = true;
                });
                // What the run evaluates of the criterion from here on comes
                // after this person's answer.
                parts.after_person = Some(self.g.branches.len());
                parts.model_after_person = false;
                return;
            }
            if callee == "review" {
                // A model's call: whether the `verify` is met, and so
                // whether its statement fails into its handlers, is the
                // model's word.
                self.dirty = self.dirty.join(Trace::MODEL);
                parts.review = true;
                parts.model_after_person |= parts.after_person.is_some();
            } else {
                parts.other = true;
            }
            let n = self.node(&at, false);
            self.mark(n, |x| x.budget = true);
        } else if let Some(all) = by.get("all").and_then(Value::as_array) {
            for (i, v) in all.iter().enumerate() {
                self.verifier(v, env, &sub_i(path, "all", i, ""), site, parts);
            }
        }
    }
}

/// Whether `callee` is, by its name, a built-in whose arguments hold no
/// gate (G2 "Kapı kuralı"): `len`, `quote`, `peek`, `narrow`, `human.*`,
/// `data.read` and the decision policies.
fn gateless(callee: &str) -> bool {
    matches!(
        callee,
        "len" | "quote" | "peek" | "narrow" | "data.read" | "human"
    ) || callee.starts_with("human.")
        || callee.ends_with(".narrow")
        || matches!(
            callee.rsplit('.').next(),
            Some("threshold" | "top_margin" | "abstain_if")
        )
}

/// Where a criterion a person answers runs in a `verify` (`interp.ts`
/// `HUMAN_RANK`): after every other.
const HUMAN_RANK: u8 = 3;

/// Where a criterion runs in a `verify` (`interp.ts` `methodRank`, §10.4):
/// a static part 0, a `test.*` call 1, another call 2, `human.approve` 3;
/// `all` with its last part to run.
fn method_rank(by: &Value) -> u8 {
    if let Some(all) = by.get("all").and_then(Value::as_array) {
        return all.iter().map(method_rank).max().unwrap_or(0);
    }
    if by.get("static").is_some() {
        return 0;
    }
    let Some(call) = by.get("call").and_then(Expr::of) else {
        return 2;
    };
    let callee = if call.is(ExprOp::Call) {
        call.callee().and_then(callee_path)
    } else {
        None
    };
    match callee.as_deref() {
        Some("human.approve") => HUMAN_RANK,
        Some(c) if c.starts_with("test.") => 1,
        _ => 2,
    }
}

/// One criterion of a contract at a `verify`.
struct Ranked<'a> {
    /// Its place in the contract as written, `accept` before `invariant`.
    written: usize,
    /// `accept` or `invariant`.
    member: &'static str,
    name: &'a str,
    by: Option<&'a Value>,
    /// A person may waive it.
    waivable: bool,
    /// Its [`method_rank`].
    rank: u8,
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
    /// What its `static` parts and its verifier calls' arguments read.
    read: Trace,
    /// How many model branches the graph had when its last person's part
    /// (`human.approve`) so far was asked.
    after_person: Option<usize>,
    /// A part after its last person's part so far reads a model's output
    /// (a `static` part) or is `review(…)`.
    model_after_person: bool,
}

impl Parts {
    /// G2 "Terimler", independent criterion: every `static` part is
    /// independent and a part is not `review(…)`.
    fn independent(&self) -> bool {
        !self.dependent && self.other
    }
}

/// What a text of `holds` holds, as a message says it; nothing for a text of
/// values known as what they are.
fn held(holds: Level) -> Option<&'static str> {
    match holds {
        Level::Verified | Level::Plain => None,
        Level::Inferred => Some("a model's output"),
        Level::Untrusted => Some("a value from outside"),
    }
}

/// What a value that is `a` on some ways and `b` on the others carries: what
/// either carries, and a parameter read for sure only when both read one.
fn either(a: Trace, b: Trace) -> Trace {
    Trace {
        param: a.param && b.param,
        ..a.join(b)
    }
}

/// Adds the edges of `more` to the front `to`, each once: a front is a set
/// of edges, and two ways that add no node between where they part and where
/// they meet would otherwise hand on the same edges twice, which doubles
/// with each such construct after it.
/// Its work, in steps: one for each edge of `to` and of `more`.
fn add_front(to: &mut Vec<(usize, bool)>, more: impl IntoIterator<Item = (usize, bool)>) -> usize {
    let mut have: HashSet<(usize, bool)> = to.iter().copied().collect();
    let mut work = to.len();
    for e in more {
        work = work.saturating_add(1);
        if have.insert(e) {
            to.push(e);
        }
    }
    work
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

/// The agents a `delegate` (or `spawn`) may hand its skill to
/// (`interp.ts` `delegate`, 1378, 1398–1400): the one it names, and
/// under `supervise degrade(to: F)`, with `F` a name, `F` too, which the
/// run sends the same skill with the same arguments once, after an
/// attempt fails with `Timeout` or `SkillFailed`. `F`'s own failure is
/// the delegation's (1400): it falls back no further. `restart` and
/// `escalate` run the agent named again (1391, 1414).
pub(super) fn delegated_agents<'a>(e: Expr<'a>) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = e.agent().into_iter().collect();
    let fallback = e
        .supervise()
        .filter(|s| s.name() == Some("degrade"))
        .and_then(|s| {
            s.args()
                .iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some("to"))
        })
        .and_then(|a| a.get("value"))
        .and_then(Expr::of)
        .filter(|x| x.is(ExprOp::Var))
        .and_then(Expr::name);
    if let Some(f) = fallback
        && !out.contains(&f)
    {
        out.push(f);
    }
    out
}

/// The names `p` binds; how many patterns it read.
fn pattern_names<'a>(p: Option<Pattern<'a>>, out: &mut Vec<&'a str>) -> usize {
    let Some(p) = p else { return 1 };
    match p.kind() {
        Some(PatternKind::Bind) => {
            out.extend(p.name());
            1
        }
        Some(PatternKind::Tag) => p.args().iter().fold(1, |n, a| {
            n.saturating_add(pattern_names(Pattern::of(a), out))
        }),
        _ => 1,
    }
}

/// How many parts the verifier `by` has, `all` counted as one too.
fn parts_of(by: &Value) -> usize {
    by.get("all").and_then(Value::as_array).map_or(1, |all| {
        all.iter().fold(1, |n, v| n.saturating_add(parts_of(v)))
    })
}

/// The first of `names` in UTF-16 order: the effect a `plan` or `delegate`
/// place names (G2 "Neden").
fn first_name(names: Vec<String>) -> Option<String> {
    names.into_iter().min_by(|a, b| compare_utf16(a, b))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

    use mandate_ir::limits::GATE_STEPS;
    use mandate_syntax::SourceKind;

    use super::MOST;
    use crate::check::{CheckOptions, check};

    /// The most steps the check of one workflow of `text` takes.
    fn steps(text: &str) -> usize {
        MOST.with(|m| m.set(0));
        let _ = check(text, SourceKind::Mdt, &CheckOptions::default());
        MOST.with(std::cell::Cell::get)
    }

    /// The programs of 0.8 that took the most steps when the limit was
    /// chosen (2026-12-15: the row `chain_under` 10502, written for the
    /// bound; `until_nested` 3992, `E0240a` 1732, `E0240c` 1712, `E0240z`
    /// 1649, `E0240` 1439 and `E0240b` 1432; each other row and case of
    /// 0.8, each 0.7 fixture and case relabelled and `hello` relabelled
    /// took fewer) stay under a twentieth of the limit.
    #[test]
    fn the_largest_programs_stay_far_under_the_limit() {
        let dir = "crates/mandate-check/tests/gates";
        let prelude = mandate_testkit::read_text(&format!("{dir}/prelude.mdt")).unwrap();
        let mut programs = Vec::new();
        for f in mandate_testkit::files(dir).unwrap() {
            if f != "prelude.mdt" && f != "chain_over.mdt" {
                let body = mandate_testkit::read_text(&format!("{dir}/{f}")).unwrap();
                programs.push((f, format!("{prelude}\n{body}")));
            }
        }
        for case in ["E0240", "E0240a", "E0240b", "E0240c"] {
            let text =
                mandate_testkit::read_text(&format!("conformance/{case}/program.mdt")).unwrap();
            programs.push((case.to_owned(), text));
        }
        let (most, name) = programs
            .iter()
            .map(|(name, text)| (steps(text), name))
            .max()
            .unwrap();
        assert!(most > 0, "{name}");
        assert!(most * 20 <= GATE_STEPS, "{name}: {most} steps");
    }
}
