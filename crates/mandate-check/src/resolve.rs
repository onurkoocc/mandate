//! Name resolution over canonical IR (Doc 4 §11.1, stage 2; E01xx): a port
//! of the TypeScript reference compiler (retired at the tag `ts-reference-final`).
//!
//! Every reference must name something that exists (S03): type references,
//! capabilities in `caps` lists, agents and skills in `delegate`, contracts
//! in `verify`, effects in `effect` calls and compensations, and variables.
//!
//! Members of standard-library and imported modules are not described, so
//! calls into them are not checked beyond their module name, and a bare
//! identifier passed as an argument to such a call (`tier: standard`,
//! `methods: [GET, POST]`) is read as a symbol rather than a variable.
//!
//! In a program of 0.6 (Rust only) a module that is not the standard
//! library's is named through the list of a `use` alone: the last segment
//! of such a module is no name, and neither is a name written with its path
//! (`types.Order`, `acme.types.Order`), which is reported as the unknown
//! name of its place (`Resolver::names_listed_only`). And a name such a list
//! brings is the definition it names (`Resolver::listed`), held to its kind
//! in every place as a definition of the program's own is, and never a
//! module path; before 0.6 an imported name is anything a place asks for.
//! A program of 0.1 to 0.5 resolves as the TypeScript does.
//!
//! The TypeScript walks the IR with a class; here a `Resolver` does, one
//! method for each of its methods. Scopes are a chain (`{ names, parent }`),
//! shared with `Rc` where the TypeScript shares the object. The candidate
//! lists given to [`closest`] are not always built in the TypeScript's
//! order: [`closest`] gives the same answer for any order of the same
//! candidates (see its documentation).
//!
//! Paths are built as the TypeScript builds them: most keys of a map are
//! written into a path without `ptrToken` (a skill, a record field, a
//! branch, a handler, a criterion, all of which are names that need no
//! escape), and a read, an authorization, a change set's member and a
//! change with it. The port keeps each as it is.

use std::rc::Rc;

use mandate_ir::{
    Arg, CallSpec, ConnectorDef, Criterion, DefKind, Definition, Diagnostic, Expr, ExprOp, Import,
    JsObject, JsValue, Language, Location, Map, OnHandler, Param, Pattern, PatternDef, PatternKind,
    Program, Read, Repair, RepairOp, RepairOpKind, Risk, Skill, Spans, Stmt, StmtOp, TemplatePart,
    TestDef, TypeExpr, TypeForm, Value, Variant, Verifier, VerifierForm, nearest_span, ptr,
    ptr_token,
};

use crate::caps::TOOL_WRITE_EFFECT;
use crate::imports::KnownModules;
use crate::stdlib::{STD_EFFECTS, STD_MODULE_ROOTS, is_builtin_effect, std_effect};

/// The built-in types, in order: `BUILTIN_TYPES`.
pub const BUILTIN_TYPES: [&str; 36] = [
    "Bool",
    "Int",
    "Dec",
    "Text",
    "Bytes",
    "Path",
    "Url",
    "Time",
    "Duration",
    "Money",
    "Id",
    "List",
    "Set",
    "Map",
    "Option",
    "Result",
    "Ratio",
    "Prob",
    "Inferred",
    "Verified",
    "Untrusted",
    "Evidence",
    "Decision",
    "PreparedAction",
    "Authorization",
    "Receipt",
    "Task",
    "Prompt",
    "Budget",
    "EvidenceRef",
    "ArtifactRef",
    "CapRef",
    "OperationKey",
    "Approval",
    "Question",
    "Masked",
];

/// The built-in types a 0.4 program has as well, what one item of a `map`
/// came to (spec/envelope.md): `BUILTIN_TYPES_0_4`.
pub const BUILTIN_TYPES_0_4: [&str; 1] = ["Outcome"];

/// The built-in types a 0.6 program has as well (Rust only): what
/// `human.review` gives, `Review<T, C>`, and an item it declined,
/// `Declined<T>` (spec/library.md "human.review"). An earlier program that
/// names one names nothing (E0120), as before.
pub const BUILTIN_TYPES_0_6: [&str; 2] = ["Review", "Declined"];

/// Functions available without an import: `BUILTIN_FUNCTIONS`.
pub const BUILTIN_FUNCTIONS: [&str; 7] = [
    "quote",
    "peek",
    "len",
    "caps_diff",
    "review",
    "eval",
    "evidence",
];

/// Supervision strategies (§8.7), usable on their own after
/// `on error(…) =>`: `SUPERVISION_STRATEGIES`.
pub const SUPERVISION_STRATEGIES: [&str; 5] = [
    "restart",
    "restart_all",
    "fail_fast",
    "degrade",
    "reconcile",
];

/// The E0120 of every name of `program` that names nothing:
/// `resolveNames(program, spans, linked)`. `linked` is the table of
/// definitions the program sees with its imported modules loaded
/// ([`crate::link`]); without it, imports are opaque names.
#[must_use]
pub fn resolve_names(
    program: Program<'_>,
    spans: Option<&Spans>,
    linked: Option<&Map>,
) -> Vec<Diagnostic> {
    let empty = Map::new();
    let defs = program.defs().unwrap_or(&empty);
    let mut r = Resolver {
        program,
        spans,
        defs,
        all: linked.unwrap_or(defs),
        imported: Vec::new(),
        imported_modules: Vec::new(),
        listed: Vec::new(),
        builtin_types: BUILTIN_TYPES.to_vec(),
        pattern: None,
        out: Vec::new(),
    };
    if program
        .language()
        .is_some_and(|l| l.at_least(Language::V0_4))
    {
        r.builtin_types.extend(BUILTIN_TYPES_0_4);
    }
    if program
        .language()
        .is_some_and(|l| l.at_least(Language::V0_6))
    {
        r.builtin_types.extend(BUILTIN_TYPES_0_6);
    }
    for u in program.use_values().iter().filter_map(Import::of) {
        if let Some(names) = u.names_given() {
            let as_definitions = u.module().is_some_and(|m| r.names_listed_only(m));
            for n in names.iter().filter_map(Value::as_str) {
                // 0.6: a name listed from a module that is not the standard
                // library's is the definition it names, which `link` linked
                // (a module that is not given is E1604, a name it does not
                // define E0120, and their names stay as before).
                if as_definitions && r.all.contains_key(n) {
                    insert(&mut r.listed, n);
                    continue;
                }
                insert(&mut r.imported, n);
                // `use std.{fs, net}` imports modules; their members are
                // called as fs.read(…). `/^[a-z]/.test(n)`.
                if u.module() == Some("std") || n.starts_with(|c: char| c.is_ascii_lowercase()) {
                    insert(&mut r.imported_modules, n);
                }
            }
        } else if let Some(module) = u.module()
            && !r.names_listed_only(module)
        {
            // `u.module.split(".").pop()!`.
            let last = module.rsplit('.').next().unwrap_or(module);
            insert(&mut r.imported, last);
            insert(&mut r.imported_modules, last);
        }
    }
    r.builtin_effect_names();
    r.run();
    r.out
}

/// `set.add(x)` on a set kept in insertion order.
fn insert<'a>(set: &mut Vec<&'a str>, x: &'a str) {
    if !set.contains(&x) {
        set.push(x);
    }
}

/// A scope: the names it binds, and the scope around it.
struct Scope {
    names: Vec<String>,
    parent: Option<Rc<Scope>>,
}

impl Scope {
    fn root() -> Rc<Scope> {
        Rc::new(Scope {
            names: Vec::new(),
            parent: None,
        })
    }

    fn child(names: Vec<String>, parent: &Rc<Scope>) -> Rc<Scope> {
        Rc::new(Scope {
            names,
            parent: Some(Rc::clone(parent)),
        })
    }
}

/// Where a walk is: `Ctx`. The TypeScript's `test` member is set and never
/// read, so it is left out.
#[derive(Clone)]
struct Ctx {
    scope: Rc<Scope>,
    /// Inside the arguments of a call into a module this compiler does not
    /// describe.
    symbolic: bool,
}

impl Ctx {
    fn top() -> Ctx {
        Ctx {
            scope: Scope::root(),
            symbolic: false,
        }
    }

    fn symbolic(&self) -> Ctx {
        Ctx {
            scope: Rc::clone(&self.scope),
            symbolic: true,
        }
    }

    fn with_scope(&self, scope: Rc<Scope>) -> Ctx {
        Ctx {
            scope,
            symbolic: self.symbolic,
        }
    }

    /// `{ ...ctx, scope: { names, parent: ctx.scope } }`.
    fn inner(&self, names: Vec<String>) -> Ctx {
        self.with_scope(Scope::child(names, &self.scope))
    }
}

/// The value a repair puts in place of a name: `replace(near)`.
#[derive(Clone, Copy)]
enum Replace {
    /// `(n) => n`: the name itself.
    Name,
    /// `(n) => ({ op: "var", name: n })`.
    Var,
}

impl Replace {
    fn value(self, name: &str) -> JsValue {
        match self {
            Replace::Name => JsValue::from(name),
            Replace::Var => JsObject::new().with("op", "var").with("name", name).into(),
        }
    }
}

struct Resolver<'a> {
    program: Program<'a>,
    spans: Option<&'a Spans>,
    /// The program's own definitions: what it names directly.
    defs: &'a Map,
    /// Its own and every linked imported definition: what the names mean.
    all: &'a Map,
    /// Names brought in by `use`: module aliases and imported members.
    imported: Vec<&'a str>,
    /// 0.6: the names a `use` lists from a module that is not the standard
    /// library's, each the linked definition it names, read as a definition
    /// of the program's own is, by its kind; never a module path.
    listed: Vec<&'a str>,
    imported_modules: Vec<&'a str>,
    /// The built-in type names of the program's language version.
    builtin_types: Vec<&'static str>,
    /// 0.6: the pattern whose definition is being read, if one is.
    pattern: Option<PatternScope>,
    out: Vec<Diagnostic>,
}

/// 0.6: the names a pattern's definition has besides the program's: its
/// slots (with their kinds) and the names that are types in it (its type
/// parameters and its `type` slots).
struct PatternScope {
    slots: Vec<(String, String)>,
    types: Vec<String>,
}

fn kind_of(d: &Value) -> Option<DefKind> {
    Definition::of(d).kind()
}

impl<'a> Resolver<'a> {
    /// 0.6: no definition of a program takes the name of a built-in effect
    /// (`Tool`, `Model`, `Fs.Read` …, and `Tool.Write`, the effect of a
    /// `tool.call`'s write tools): a definition so named would decide what
    /// covers that effect. Nor of a built-in type of 0.6, `Review` or
    /// `Declined`, whose fields say what a review accepted and what it
    /// declined: neither a definition nor a name a `use` lists from another
    /// module, so that what types a review is the language's alone. Nor the
    /// root of a standard module (`human`, `tool` …, `STD_MODULE_ROOTS`),
    /// imported or not, so that `human.review(…)` is never a connector's
    /// tool or anything else a program wrote. E0121,
    /// the collision of a name with one the language has, at the definition
    /// or at the name in the list. Before 0.6 such a name is read as it
    /// always was.
    fn builtin_effect_names(&mut self) {
        if !self
            .program
            .language()
            .is_some_and(|l| l.at_least(Language::V0_6))
        {
            return;
        }
        for name in self.defs.keys() {
            let builtin = if is_builtin_effect(name) || name == TOOL_WRITE_EFFECT {
                "effect"
            } else if BUILTIN_TYPES_0_6.contains(&name) {
                "type"
            } else if STD_MODULE_ROOTS.contains(&name) {
                "module"
            } else {
                continue;
            };
            let path = ptr(&[&"defs", &name]);
            self.language_name(&path, name, builtin);
        }
        let program = self.program;
        for (i, u) in program.use_values().iter().enumerate() {
            let Some(u) = Import::of(u) else { continue };
            if u.module().is_none_or(KnownModules::is_builtin) {
                continue;
            }
            for (j, n) in u.names_given().unwrap_or_default().iter().enumerate() {
                let Some(name) = n.as_str() else { continue };
                let builtin = if BUILTIN_TYPES_0_6.contains(&name) {
                    "type"
                } else if STD_MODULE_ROOTS.contains(&name) {
                    "module"
                } else {
                    continue;
                };
                let path = format!("/uses/{i}/names/{j}");
                self.language_name(&path, name, builtin);
            }
        }
    }

    /// E0121 at `path` for `name`, a name the language has as a `builtin`
    /// (`effect`, `type`, `module`).
    fn language_name(&mut self, path: &str, name: &str, builtin: &str) {
        let span = nearest_span(self.spans, path);
        let why = if builtin == "type" {
            "a built-in type of 0.6, what a review gives; in a program of 0.6 no definition takes it, and no use list brings one of that name, so that a review's accepted and declined items are typed as the language types them (spec/library.md \"human.review\")"
        } else if builtin == "module" {
            "the root of a standard module; in a program of 0.6 no definition takes it, and no use list brings one of that name, so that a call written with it (human.review, human.approve …) is the standard library's, as the runtime reads it (spec/library.md \"Closed imports\")"
        } else {
            "the name of a built-in effect; in a program of 0.6 no definition takes it, so that what covers the effect is the language's (spec/library.md \"tool.call\")"
        };
        self.out.push(Diagnostic::new(
            "E0121",
            format!("'{name}' is {why}."),
            Location::path_span(path, span),
            Some(JsObject::new().with("name", name).with("builtin", builtin)),
        ));
    }

    fn run(&mut self) {
        for (name, def) in self.defs.iter() {
            self.def(def, &ptr(&[&"defs", &name]));
        }
        for (name, t) in self.program.tests() {
            let base = ptr(&[&"tests", &name]);
            let ctx = Ctx::top();
            let Some(t) = TestDef::of(t) else { continue };
            for (h, e) in t.handlers() {
                if let Some(e) = Expr::of(e) {
                    self.expr(e, &format!("{base}/handlers/{h}"), &ctx.symbolic());
                }
            }
            self.block(t.body(), &format!("{base}/body"), &ctx);
        }
    }

    fn report(
        &mut self,
        path: &str,
        message: String,
        name: &str,
        expected: &str,
        candidates: Vec<&str>,
        replace: Option<Replace>,
    ) {
        let span = nearest_span(self.spans, path);
        let near = closest(name, candidates);
        let mut d = Diagnostic::new(
            "E0120",
            message,
            Location::path_span(path, span),
            Some(
                JsObject::new()
                    .with("name", name)
                    .with("expected", expected)
                    .with_some("did_you_mean", near.as_deref()),
            ),
        );
        if let (Some(near), Some(replace)) = (near.as_deref(), replace) {
            d = d.with_repair(vec![Repair {
                id: "r1".to_owned(),
                summary: format!("Use '{near}'"),
                patch: vec![RepairOp {
                    op: RepairOpKind::Replace,
                    path: path.to_owned(),
                    value: Some(replace.value(near)),
                }],
                risk: Risk::Low,
                requires_approval: None,
            }]);
        }
        self.out.push(d);
    }

    /// Own-property lookup, so names like `constructor` never resolve by
    /// accident. A name is the program's own or one it imports; an imported
    /// name means the linked definition when its module is loaded: `def_`.
    fn def_(&self, name: &str) -> Option<&'a Value> {
        if let Some(d) = self.defs.get(name) {
            return Some(d);
        }
        if self.imported.contains(&name) || self.listed.contains(&name) {
            self.all.get(name)
        } else {
            None
        }
    }

    fn def_kind(&self, name: &str) -> Option<DefKind> {
        self.def_(name).and_then(kind_of)
    }

    /// The names of the definitions of `kind` the program sees:
    /// `defsOfKind(kind)`.
    fn defs_of_kind(&self, kind: DefKind) -> Vec<&'a str> {
        let mut names: Vec<&'a str> = self.defs.keys().collect();
        for n in self.imported.iter().chain(&self.listed) {
            if self.all.contains_key(n) {
                insert(&mut names, n);
            }
        }
        names.retain(|n| self.def_kind(n) == Some(kind));
        names
    }

    // ── definitions ────────────────────────────────────────────────────────

    /// `def(name, d, base)`; the TypeScript's `name` is not read.
    fn def(&mut self, value: &'a Value, base: &str) {
        let d = Definition::of(value);
        let top = Ctx::top();
        match d.kind() {
            Some(DefKind::Type) => {
                let generics: Vec<&str> = d.generics().collect();
                if let Some(t) = d.type_expr() {
                    self.type_(t, &format!("{base}/type"), &generics, &top, None);
                }
            }
            Some(DefKind::Capability) => {
                if let Some(v) = d.value_expr() {
                    self.expr(v, &format!("{base}/value"), &top);
                }
            }
            Some(DefKind::Const) => {
                if let Some(t) = d.type_expr() {
                    self.type_(t, &format!("{base}/type"), &[], &top, None);
                }
                if let Some(v) = d.value_expr() {
                    self.expr(v, &format!("{base}/value"), &top);
                }
            }
            Some(DefKind::Fn) => {
                let ctx = self.with_params(d.params(), &format!("{base}/params"), &top);
                self.returns(d.returns(), base, &top);
                self.block(d.body(), &format!("{base}/body"), &ctx);
            }
            Some(DefKind::Extern) => {
                let ctx = self.with_params(d.params(), &format!("{base}/params"), &top);
                self.returns(d.returns(), base, &top);
                if let Some(e) = d.idempotent_by() {
                    self.expr(e, &format!("{base}/idempotent_by"), &ctx);
                }
            }
            Some(DefKind::Effect) => {
                let ctx = self.with_params(d.params(), &format!("{base}/params"), &top);
                self.returns(d.returns(), base, &top);
                for (i, c) in d.requires_caps().iter().enumerate() {
                    if let Some(c) = Expr::of(c) {
                        self.expr(c, &format!("{base}/requires_caps/{i}"), &ctx);
                    }
                }
                // `if (d.compensation)`: an empty name is falsy.
                if let Some(c) = d.compensation().filter(|c| !c.is_empty()) {
                    self.effect_name(c, &format!("{base}/compensation"));
                }
            }
            Some(DefKind::Agent) => {
                if let Some(remote) = d.remote() {
                    if let Some(bind) = remote.bind() {
                        self.expr(bind, &format!("{base}/remote/bind"), &top.symbolic());
                    }
                    for (i, r) in remote.require().iter().enumerate() {
                        if let Some(r) = Expr::of(r) {
                            self.expr(r, &format!("{base}/remote/require/{i}"), &top.symbolic());
                        }
                    }
                }
                self.cap_list(d.caps(), &format!("{base}/caps"), &top);
                for (sn, s) in d.skills() {
                    let Some(s) = Skill::of(s) else { continue };
                    let sb = format!("{base}/skills/{sn}");
                    let ctx = self.with_params(s.params(), &format!("{sb}/params"), &top);
                    self.returns(s.returns(), &sb, &top);
                    if let Some(body) = s.body() {
                        self.block(body, &format!("{sb}/body"), &ctx);
                    }
                }
            }
            // 0.6: an application's caps are the workflow's; its arguments
            // are read by its pattern's slots (`crate::expand`), and its
            // body is the expansion's.
            Some(DefKind::Workflow) if value.get("apply").is_some() => {
                self.cap_list(d.caps(), &format!("{base}/caps"), &top);
            }
            Some(DefKind::Pattern) => self.pattern_def(value, base, &top),
            Some(DefKind::Workflow) => {
                let ctx = self.with_params(d.params(), &format!("{base}/params"), &top);
                self.returns(d.returns(), base, &top);
                self.cap_list(d.caps(), &format!("{base}/caps"), &top);
                if let Some(caps) = d.envelope().and_then(|e| e.caps()) {
                    self.cap_list(caps, &format!("{base}/envelope/caps"), &top);
                }
                if let Some(e) = d.ensures() {
                    self.expr(
                        e,
                        &format!("{base}/ensures"),
                        &ctx.inner(vec!["result".to_owned()]),
                    );
                }
                self.block(d.body(), &format!("{base}/body"), &ctx);
                for (i, h) in d.on().iter().enumerate() {
                    if let Some(then) = OnHandler::of(h).and_then(OnHandler::then) {
                        self.expr(then, &format!("{base}/on/{i}/then"), &ctx);
                    }
                }
            }
            Some(DefKind::Contract) => {
                let ctx = self.with_params(d.params(), &format!("{base}/params"), &top);
                for (i, r) in d.require().iter().enumerate() {
                    if let Some(r) = Expr::of(r) {
                        self.expr(r, &format!("{base}/require/{i}"), &ctx);
                    }
                }
                for (group, criteria) in [
                    ("accept", d.accept().collect::<Vec<_>>()),
                    ("invariant", d.invariant().collect::<Vec<_>>()),
                ] {
                    for (cn, c) in criteria {
                        if let Some(by) = Criterion::of(c).and_then(Criterion::by) {
                            self.verifier(by, &format!("{base}/{group}/{cn}/by"), &ctx);
                        }
                    }
                }
            }
            Some(DefKind::Component) => {
                for (field, names) in [("provides", d.provides()), ("consumes", d.consumes())] {
                    for (i, n) in names.unwrap_or_default().iter().enumerate() {
                        let Some(n) = n.as_str() else { continue };
                        if self.def_kind(n) != Some(DefKind::Interface) {
                            let candidates = self.defs_of_kind(DefKind::Interface);
                            self.report(
                                &format!("{base}/{field}/{i}"),
                                format!("Unknown interface '{n}'."),
                                n,
                                "interface",
                                candidates,
                                Some(Replace::Name),
                            );
                        }
                    }
                }
            }
            Some(DefKind::Interface | DefKind::Role) | None => {}
            // 0.6: a tool's parameters and result, in the program's names.
            Some(DefKind::Connector) => {
                let tools = value.get("tools").and_then(Value::as_object);
                for (tn, t) in tools.into_iter().flat_map(Map::iter) {
                    let tb = format!("{base}/tools/{tn}");
                    let params = t
                        .get("params")
                        .and_then(Value::as_array)
                        .unwrap_or_default();
                    self.with_params(params, &format!("{tb}/params"), &top);
                    self.returns(t.get("returns").and_then(TypeExpr::of), &tb, &top);
                }
            }
            Some(DefKind::Environment) => {
                for (rn, r) in d.reads() {
                    let Some(r) = Read::of(r) else { continue };
                    let rb = format!("{base}/reads/{}", ptr_token(rn));
                    let from = r.from().unwrap_or_default();
                    if self.def_kind(from) != Some(DefKind::Component) {
                        let candidates = self.defs_of_kind(DefKind::Component);
                        self.report(
                            &format!("{rb}/from"),
                            format!("Unknown component '{from}'."),
                            from,
                            "component",
                            candidates,
                            Some(Replace::Name),
                        );
                    }
                    let ctx = self.with_params(r.params(), &format!("{rb}/params"), &top);
                    self.returns(r.returns(), &rb, &top);
                    // A log filter names the row's fields and the read's
                    // parameters, nothing else: `{ names: fields, parent: {
                    // names: ctx.scope.names } }`, a parent with no parent.
                    if let Some(logs) = r.logs() {
                        let fields = r
                            .returns()
                            .map(|t| self.record_fields(t, &[]))
                            .unwrap_or_default();
                        let params = Rc::new(Scope {
                            names: ctx.scope.names.clone(),
                            parent: None,
                        });
                        let scope = Scope::child(fields, &params);
                        self.expr(logs, &format!("{rb}/query/logs"), &ctx.with_scope(scope));
                    }
                }
                for (effect, _) in d.authorize() {
                    let path = format!("{base}/authorize/{}", ptr_token(effect));
                    // 0.6: a connector's write tool is an effect.
                    if self.connector_effect(effect, &path) {
                        continue;
                    }
                    if std_effect(effect).is_none()
                        && self.def_kind(effect) != Some(DefKind::Effect)
                    {
                        let mut candidates: Vec<&str> =
                            STD_EFFECTS.iter().map(|(n, _)| *n).collect();
                        candidates.extend(self.defs_of_kind(DefKind::Effect));
                        self.report(
                            &path,
                            format!("Unknown effect '{effect}'."),
                            effect,
                            "effect",
                            candidates,
                            Some(Replace::Name),
                        );
                    }
                }
            }
        }
    }

    /// 0.6: a pattern (spec/library.md "Patterns"): its signature's types,
    /// its run parameters, its result and its body, with its type
    /// parameters and `type` slots as types and every slot and run
    /// parameter as a name of the body. What a slot may be used as is
    /// `crate::expand`'s to hold (E1301).
    fn pattern_def(&mut self, value: &'a Value, base: &str, top: &Ctx) {
        let Some(p) = PatternDef::of(value) else {
            return;
        };
        let slots: Vec<(String, String)> = p
            .slots()
            .map(|s| {
                (
                    s.name().unwrap_or_default().to_owned(),
                    s.kind().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let mut types: Vec<String> = p
            .generics()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        types.extend(
            slots
                .iter()
                .filter(|(_, k)| k == "type")
                .map(|(n, _)| n.clone()),
        );
        self.pattern = Some(PatternScope { slots, types });
        for (i, s) in p.slot_values().iter().enumerate() {
            let sb = format!("{base}/slots/{i}");
            for (j, t) in s
                .get("params")
                .and_then(Value::as_array)
                .unwrap_or_default()
                .iter()
                .enumerate()
            {
                if let Some(t) = TypeExpr::of(t) {
                    self.type_(t, &format!("{sb}/params/{j}"), &[], top, None);
                }
            }
            for k in ["returns", "type"] {
                if let Some(t) = s.get(k).and_then(TypeExpr::of) {
                    self.type_(t, &format!("{sb}/{k}"), &[], top, None);
                }
            }
        }
        let ctx = self.with_params(p.params(), &format!("{base}/params"), top);
        self.returns(p.returns(), base, top);
        let names: Vec<String> = self
            .pattern
            .as_ref()
            .map(|s| s.slots.iter().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default();
        let ctx = ctx.inner(names);
        if let Some(body) = p.body() {
            self.block(body, &format!("{base}/body"), &ctx);
        }
        self.pattern = None;
    }

    /// 0.6: whether `name` is a slot of the pattern being read.
    fn is_slot(&self, name: &str) -> bool {
        self.pattern
            .as_ref()
            .is_some_and(|p| p.slots.iter().any(|(n, _)| n == name))
    }

    /// 0.6: E1307 for an application anywhere but as the definition of a
    /// workflow: a pattern called, or read as a value, in a body. In a
    /// pattern's body it is the pattern's check that says so.
    fn pattern_named(&mut self, name: &str, path: &str, called: bool) -> bool {
        if self.def_kind(name) != Some(DefKind::Pattern) {
            return false;
        }
        if self.pattern.is_some() {
            return true;
        }
        let span = nearest_span(self.spans, path);
        let how = if called { "called" } else { "named as a value" };
        self.out.push(Diagnostic::new(
            "E1307",
            format!(
                "The pattern {name} is {how} here; a pattern is applied only as the definition of a workflow, `workflow W = {name}<…>(…)` (spec/library.md \"Application\")."
            ),
            Location::path_span(path, span),
            Some(
                JsObject::new()
                    .with("problem", if called { "call" } else { "value" })
                    .with("applies", name),
            ),
        ));
        true
    }

    /// `this.type(d.returns, `${base}/returns`, new Set(), top)`.
    fn returns(&mut self, t: Option<TypeExpr<'a>>, base: &str, top: &Ctx) {
        if let Some(t) = t {
            self.type_(t, &format!("{base}/returns"), &[], top, None);
        }
    }

    /// Field names of a record type, through named types and refinements;
    /// none for anything else: `recordFields(t, seen)`.
    fn record_fields(&self, t: TypeExpr<'a>, seen: &[&'a str]) -> Vec<String> {
        if t.has(TypeForm::Record) {
            return t.record().map(|(f, _)| f.to_owned()).collect();
        }
        if t.has(TypeForm::Refine) {
            return t
                .refine()
                .map(|r| self.record_fields(r, seen))
                .unwrap_or_default();
        }
        if t.has(TypeForm::Ref)
            && let Some(r) = t.ref_name()
            && !seen.contains(&r)
        {
            // `this.def_(t.ref) ?? (Object.hasOwn(this.all, t.ref) ? this.all[t.ref] : undefined)`.
            let d = self.def_(r).or_else(|| self.all.get(r));
            if let Some(d) = d
                && kind_of(d) == Some(DefKind::Type)
                && let Some(inner) = Definition::of(d).type_expr()
            {
                let mut seen = seen.to_vec();
                seen.push(r);
                return self.record_fields(inner, &seen);
            }
        }
        Vec::new()
    }

    /// The scope of a definition's parameters. In 0.8 a name two of them
    /// share is E0121, as in the text: the run binds the last of them, and
    /// a person shown a contract's arguments would see one twice
    /// (spec/assurance.md).
    fn with_params(&mut self, params: &'a [Value], base: &str, ctx: &Ctx) -> Ctx {
        let once = self
            .program
            .language()
            .is_some_and(|l| l.at_least(Language::V0_8));
        let mut names: Vec<String> = Vec::new();
        for (i, p) in params.iter().enumerate() {
            let Some(p) = Param::of(p) else { continue };
            let name = p.name();
            if let Some(n) = name {
                if !names.iter().any(|x| x == n) {
                    names.push(n.to_owned());
                } else if once {
                    let path = format!("{base}/{i}/name");
                    let span = nearest_span(self.spans, &path);
                    self.out.push(Diagnostic::new(
                        "E0121",
                        format!("Duplicate parameter '{n}'."),
                        Location::path_span(&path, span),
                        Some(JsObject::new().with("name", n)),
                    ));
                }
            }
            if let Some(t) = p.type_expr() {
                self.type_(t, &format!("{base}/{i}/type"), &[], ctx, name);
            }
        }
        ctx.inner(names)
    }

    fn cap_list(&mut self, caps: &'a [Value], base: &str, ctx: &Ctx) {
        for (i, c) in caps.iter().enumerate() {
            let Some(c) = Expr::of(c) else { continue };
            let path = format!("{base}/{i}");
            if c.is(ExprOp::Var) {
                let name = c.name().unwrap_or_default();
                if self.def_kind(name) != Some(DefKind::Capability) {
                    let candidates = self.defs_of_kind(DefKind::Capability);
                    self.report(
                        &path,
                        format!("Unknown capability '{name}'."),
                        name,
                        "capability",
                        candidates,
                        Some(Replace::Var),
                    );
                }
                continue;
            }
            self.expr(c, &path, ctx);
        }
    }

    fn verifier(&mut self, v: Verifier<'a>, path: &str, ctx: &Ctx) {
        if v.has(VerifierForm::All) {
            for (i, x) in v.all().iter().enumerate() {
                if let Some(x) = Verifier::of(x) {
                    self.verifier(x, &format!("{path}/all/{i}"), ctx);
                }
            }
        } else if v.has(VerifierForm::Static) {
            if let Some(e) = v.static_expr() {
                self.expr(e, &format!("{path}/static"), ctx);
            }
        } else if let Some(e) = v.call() {
            self.expr(e, &format!("{path}/call"), ctx);
        }
    }

    // ── types ──────────────────────────────────────────────────────────────

    fn type_(
        &mut self,
        t: TypeExpr<'a>,
        path: &str,
        generics: &[&str],
        ctx: &Ctx,
        binder: Option<&str>,
    ) {
        if t.has(TypeForm::Ref) {
            let r = t.ref_name().unwrap_or_default();
            if !self.is_type(r, generics) {
                let mut candidates: Vec<&str> = self.builtin_types.to_vec();
                candidates.extend(self.defs_of_kind(DefKind::Type));
                candidates.extend(self.imported.iter().copied());
                candidates.extend(generics.iter().copied());
                self.report(
                    &format!("{path}/ref"),
                    format!("Unknown type '{r}'."),
                    r,
                    "type",
                    candidates,
                    Some(Replace::Name),
                );
            }
            for (i, a) in t.args().unwrap_or_default().iter().enumerate() {
                let Some(a) = TypeExpr::of(a) else { continue };
                let ap = format!("{path}/args/{i}");
                // Verified<T, C>: C names a contract. Evidence<Profile,
                // Subject>: Profile is a check profile. `!a.args`: an empty
                // list is truthy.
                let bare = a.has(TypeForm::Ref) && a.args().is_none();
                // 0.6: so does the C of the built-in Review<T, C>.
                let review = r == "Review" && self.builtin_types.contains(&"Review");
                if (r == "Verified" || review) && i == 1 && bare {
                    let ar = a.ref_name().unwrap_or_default();
                    // 0.6: in a pattern, a contract slot names the contract.
                    if self.def_kind(ar) != Some(DefKind::Contract)
                        && !self.imported.contains(&ar)
                        && !self.is_slot(ar)
                    {
                        let candidates = self.defs_of_kind(DefKind::Contract);
                        self.report(
                            &format!("{ap}/ref"),
                            format!("Unknown contract '{ar}' in {r}<…>."),
                            ar,
                            "contract",
                            candidates,
                            Some(Replace::Name),
                        );
                    }
                    continue;
                }
                if r == "Evidence" && i == 0 && bare {
                    continue;
                }
                self.type_(a, &ap, generics, ctx, None);
            }
        } else if t.has(TypeForm::Record) {
            for (f, ft) in t.record() {
                if let Some(ft) = TypeExpr::of(ft) {
                    self.type_(ft, &format!("{path}/record/{f}"), generics, ctx, Some(f));
                }
            }
        } else if t.has(TypeForm::Union) {
            for (i, v) in t.union().iter().enumerate() {
                let Some(v) = Variant::of(v) else { continue };
                for (j, p) in v.fields().iter().enumerate() {
                    let Some(p) = Param::of(p) else { continue };
                    if let Some(pt) = p.type_expr() {
                        let at = format!("{path}/union/{i}/fields/{j}/type");
                        self.type_(pt, &at, generics, ctx, p.name());
                    }
                }
            }
        } else if t.has(TypeForm::Refine) {
            if let Some(inner) = t.refine() {
                self.type_(inner, &format!("{path}/refine"), generics, ctx, binder);
            }
            // `new Set(binder ? [binder] : ["value"])`: an empty binder is falsy.
            let name = binder.filter(|b| !b.is_empty()).unwrap_or("value");
            if let Some(w) = t.where_expr() {
                self.expr(
                    w,
                    &format!("{path}/where"),
                    &ctx.inner(vec![name.to_owned()]),
                );
            }
        }
    }

    fn is_type(&self, name: &str, generics: &[&str]) -> bool {
        if generics.contains(&name)
            || self.builtin_types.contains(&name)
            || self.imported.contains(&name)
            || self
                .pattern
                .as_ref()
                .is_some_and(|p| p.types.iter().any(|t| t == name))
        {
            return true;
        }
        if self.def_kind(name) == Some(DefKind::Type) {
            return true;
        }
        // Qualified references into an imported module: company.domain.Issue.
        // `dot > 0`: a `.` at index 0 is at byte 0 too.
        match name.rfind('.') {
            Some(dot) if dot > 0 => self.is_module_path(name.get(..dot).unwrap_or_default()),
            _ => false,
        }
    }

    fn is_module_path(&self, qname: &str) -> bool {
        let first = qname.split('.').next().unwrap_or_default();
        self.imported_modules.contains(&first)
            || self
                .program
                .use_values()
                .iter()
                .filter_map(Import::of)
                .any(|u| u.module() == Some(qname) && !self.names_listed_only(qname))
    }

    /// 0.6: whether a program names what `module` defines only through the
    /// list of a `use` (spec/library.md "Closed imports", as the Rust
    /// compiler reads it): `module` is not the standard library's, and the
    /// program is of 0.6. Its last segment (`types` of `acme.types`) is then
    /// no name, and a name written with its path (`types.Order`,
    /// `acme.types.Order`) is none either: each is reported as the unknown
    /// name of its place. Before 0.6 a module path is a name, and what it
    /// names is taken on trust.
    fn names_listed_only(&self, module: &str) -> bool {
        self.program
            .language()
            .is_some_and(|l| l.at_least(Language::V0_6))
            && !KnownModules::is_builtin(module)
    }

    // ── statements and expressions ─────────────────────────────────────────

    fn block(&mut self, body: &'a [Value], base: &str, ctx: &Ctx) {
        let mut scope = Scope::child(Vec::new(), &ctx.scope);
        // 0.8: an `on error` handles the first statement before it that is
        // no `on error`, and the run evaluates it in the scope that
        // statement was run in (spec/assurance.md "`on error` in 0.8"):
        // that scope, without the names the statement binds. That statement
        // may be a stage or a report, which bind nothing (an `on error`
        // after one is E1902 or E1905).
        let handled_scope = self
            .program
            .language()
            .is_some_and(|l| l.at_least(Language::V0_8));
        let mut before = Rc::clone(&scope);
        for (i, s) in body.iter().enumerate() {
            let Some(s) = Stmt::of(s) else { continue };
            let path = format!("{base}/{i}");
            let c = ctx.with_scope(Rc::clone(&scope));
            if s.op() != Some(StmtOp::OnError) {
                before = Rc::clone(&scope);
            }
            match s.op() {
                Some(StmtOp::Let) => {
                    if let Some(t) = s.type_expr() {
                        self.type_(t, &format!("{path}/type"), &[], &c, None);
                    }
                    if let Some(v) = s.value() {
                        self.expr(v, &format!("{path}/value"), &c);
                    }
                    let name = s.name().unwrap_or_default().to_owned();
                    scope = Scope::child(vec![name], &scope);
                }
                Some(StmtOp::Par) => {
                    let mut names: Vec<String> = Vec::new();
                    for (n, e) in s.branches() {
                        // Branches cannot see each other's results.
                        if let Some(e) = Expr::of(e) {
                            self.expr(e, &format!("{path}/branches/{n}"), &c);
                        }
                        if !names.iter().any(|x| x == n) {
                            names.push(n.to_owned());
                        }
                    }
                    if let Some(sup) = s.supervise() {
                        self.args(sup.args(), &format!("{path}/supervise/args"), &c.symbolic());
                    }
                    scope = Scope::child(names, &scope);
                }
                Some(StmtOp::If) => {
                    if let Some(cond) = s.cond() {
                        self.expr(cond, &format!("{path}/cond"), &c);
                    }
                    self.block(s.then_block(), &format!("{path}/then"), &c);
                    if let Some(e) = s.else_block() {
                        self.block(e, &format!("{path}/else"), &c);
                    }
                }
                Some(StmtOp::Loop) => {
                    if let Some(u) = s.until() {
                        self.expr(u, &format!("{path}/until"), &c);
                    }
                    self.block(s.body(), &format!("{path}/body"), &c);
                }
                Some(StmtOp::Return) => {
                    if let Some(v) = s.value() {
                        self.expr(v, &format!("{path}/value"), &c);
                    }
                }
                Some(StmtOp::OnError) => {
                    let binds = s.pattern().map(pattern_binds).unwrap_or_default();
                    let around = if handled_scope { &before } else { &scope };
                    let inner = ctx.with_scope(Scope::child(binds, around));
                    let Some(t) = s.then_expr() else { continue };
                    // A bare supervision strategy (`=> reconcile`, `=> restart(max: 2)`)
                    // is not a value reference.
                    let strategy = if t.is(ExprOp::Var) {
                        Some(t)
                    } else if t.is(ExprOp::Call) {
                        t.callee().filter(|c| c.is(ExprOp::Var))
                    } else {
                        None
                    };
                    let bare = strategy.and_then(Expr::name).is_some_and(|n| {
                        SUPERVISION_STRATEGIES.contains(&n) && !self.lookup(n, &inner.scope)
                    });
                    if bare {
                        if t.is(ExprOp::Call) {
                            self.args(
                                t.arg_values(),
                                &format!("{path}/then/args"),
                                &inner.symbolic(),
                            );
                        }
                    } else {
                        self.expr(t, &format!("{path}/then"), &inner);
                    }
                }
                Some(StmtOp::Run) => {
                    if let Some(t) = s.target() {
                        self.expr(t, &format!("{path}/target"), &c.symbolic());
                    }
                }
                Some(StmtOp::Expr) => {
                    if let Some(v) = s.value() {
                        self.expr(v, &format!("{path}/value"), &c);
                    }
                }
                // 0.7: a report's fields are expressions, each resolved; its
                // role is a role site (E1501, `crate::roles`), not a name of
                // this resolver, and a field's name binds nothing. It opens
                // no scope (spec/attention.md "`report`").
                Some(StmtOp::Report) => {
                    for (i, f) in s.fields().iter().enumerate() {
                        if let Some(v) = mandate_ir::ReportField::of(f).and_then(|f| f.value()) {
                            self.expr(v, &format!("{path}/fields/{i}/value"), &c);
                        }
                    }
                }
                // 0.7: a stage's name is no reference and binds nothing; it
                // opens no scope (spec/attention.md "`stage`").
                Some(StmtOp::Stage) | None => {}
            }
        }
    }

    /// Whether `name` is bound in `scope` or names something the program
    /// sees: `lookup(name, scope)`.
    fn lookup(&self, name: &str, scope: &Rc<Scope>) -> bool {
        let mut s = Some(scope);
        while let Some(at) = s {
            if at.names.iter().any(|n| n == name) {
                return true;
            }
            s = at.parent.as_ref();
        }
        self.defs.contains_key(name)
            || self.listed.contains(&name)
            || self.imported.contains(&name)
            || BUILTIN_FUNCTIONS.contains(&name)
    }

    /// Whether a scope of `scope`'s chain binds `name` (a local name, not a
    /// definition).
    fn lookup_local(&self, name: &str, scope: &Rc<Scope>) -> bool {
        let mut s = Some(scope);
        while let Some(at) = s {
            if at.names.iter().any(|n| n == name) {
                return true;
            }
            s = at.parent.as_ref();
        }
        false
    }

    /// Every name in sight: `visible(scope)`.
    fn visible<'s>(&self, scope: &'s Rc<Scope>) -> Vec<&'s str>
    where
        'a: 's,
    {
        let mut out: Vec<&'s str> = Vec::new();
        let mut s = Some(scope);
        while let Some(at) = s {
            out.extend(at.names.iter().map(String::as_str));
            s = at.parent.as_ref();
        }
        out.extend(self.defs.keys());
        out.extend(self.listed.iter().copied());
        out.extend(self.imported.iter().copied());
        out.extend(BUILTIN_FUNCTIONS);
        out
    }

    fn args(&mut self, args: &'a [Value], base: &str, ctx: &Ctx) {
        for (i, a) in args.iter().enumerate() {
            if let Some(v) = Arg::of(a).and_then(Arg::value) {
                self.expr(v, &format!("{base}/{i}/value"), ctx);
            }
        }
    }

    /// True when a callee resolves to something this compiler describes:
    /// `isLocalCallee(callee)`.
    fn is_local_callee(&self, callee: Expr<'a>) -> bool {
        if callee.is(ExprOp::Var) {
            let d = self.def_(callee.name().unwrap_or_default());
            // `!!d && d.kind !== "const"`.
            return d.is_some_and(|d| kind_of(d) != Some(DefKind::Const));
        }
        false
    }

    /// 0.6: the connector `name` is, when it names one (the program's own or
    /// one a `use` lists) and no variable of `scope` shadows it.
    fn connector(&self, name: &str, scope: Option<&Rc<Scope>>) -> Option<ConnectorDef<'a>> {
        let mut s = scope;
        while let Some(at) = s {
            if at.names.iter().any(|n| n == name) {
                return None;
            }
            s = at.parent.as_ref();
        }
        self.def_(name).and_then(ConnectorDef::of)
    }

    /// 0.6: `c.t`, the member `t` of the connector `c`: the connector and
    /// its name, and the tool's name. A connector's tool is a member of the
    /// connector's definition, never a module's path.
    fn connector_member(
        &self,
        e: Expr<'a>,
        scope: Option<&Rc<Scope>>,
    ) -> Option<(&'a str, ConnectorDef<'a>, &'a str)> {
        if !e.is(ExprOp::Field) {
            return None;
        }
        let of = e.operand().filter(|o| o.is(ExprOp::Var))?;
        let name = of.name()?;
        let c = self.connector(name, scope)?;
        Some((name, c, e.name().unwrap_or_default()))
    }

    /// 0.6: E0120 for a tool the connector does not declare, at `path`.
    fn no_tool(&mut self, connector: &str, c: ConnectorDef<'a>, tool: &str, path: &str) {
        let candidates: Vec<&str> = c.tools().map(|(n, _)| n).collect();
        self.report(
            path,
            format!("Connector '{connector}' has no tool '{tool}'."),
            tool,
            "tool",
            candidates,
            Some(Replace::Name),
        );
    }

    /// 0.6: `c.t` as the name of an effect, a write tool of a connector:
    /// whether `name` is one, reported when the connector declares no such
    /// tool.
    fn connector_effect(&mut self, name: &str, path: &str) -> bool {
        let Some((c, tool)) = name.split_once('.') else {
            return false;
        };
        if tool.contains('.') {
            return false;
        }
        let Some(def) = self.connector(c, None) else {
            return false;
        };
        if def.tool(tool).is_none() {
            self.no_tool(c, def, tool, path);
        }
        true
    }

    fn effect_name(&mut self, name: &str, path: &str) {
        // 0.6: a connector's tool, before any other reading of the name.
        if self.connector_effect(name, path) {
            return;
        }
        if let Some(d) = self.defs.get(name) {
            if kind_of(d) != Some(DefKind::Effect) {
                let candidates = self.defs_of_kind(DefKind::Effect);
                self.report(
                    path,
                    format!("'{name}' is not an effect."),
                    name,
                    "effect",
                    candidates,
                    None,
                );
            }
            return;
        }
        let dot = name.rfind('.');
        if let Some(dot) = dot
            && dot > 0
            && self.is_module_path(name.get(..dot).unwrap_or_default())
        {
            return;
        }
        // A std effect without a module (deploy, migrate) is a name of the
        // language; its capability is still required.
        if dot.is_none() && std_effect(name).is_some() {
            return;
        }
        let candidates = self.defs_of_kind(DefKind::Effect);
        self.report(
            path,
            format!("Unknown effect '{name}'."),
            name,
            "effect",
            candidates,
            Some(Replace::Name),
        );
    }

    fn sub(&mut self, e: Option<Expr<'a>>, path: &str, member: &str, ctx: &Ctx) {
        if let Some(e) = e {
            self.expr(e, &format!("{path}/{member}"), ctx);
        }
    }

    fn expr(&mut self, e: Expr<'a>, path: &str, ctx: &Ctx) {
        let Some(op) = e.op() else { return };
        match op {
            ExprOp::Int
            | ExprOp::Dec
            | ExprOp::Text
            | ExprOp::Bool
            | ExprOp::Money
            | ExprOp::Duration => {}
            ExprOp::List | ExprOp::Set => {
                for (i, x) in e.item_values().iter().enumerate() {
                    if let Some(x) = Expr::of(x) {
                        self.expr(x, &format!("{path}/items/{i}"), ctx);
                    }
                }
            }
            ExprOp::Template | ExprOp::Prompt => {
                for (i, p) in e.parts().iter().enumerate() {
                    // `"expr" in p`.
                    if p.get(TemplatePart::Expr.as_str()).is_some()
                        && let Some(x) = p.get("expr").and_then(Expr::of)
                    {
                        self.expr(x, &format!("{path}/parts/{i}/expr"), ctx);
                    }
                }
            }
            ExprOp::Var => {
                let name = e.name().unwrap_or_default();
                if !ctx.symbolic
                    && !self.lookup_local(name, &ctx.scope)
                    && self.pattern_named(name, path, false)
                {
                    return;
                }
                // 0.6: a connector is no value; its tools are called.
                if !ctx.symbolic && self.connector(name, Some(&ctx.scope)).is_some() {
                    self.report(
                        path,
                        format!(
                            "'{name}' is a connector, not a value; call one of its tools, {name}.tool(…), or name it in tool.call({name}, …)."
                        ),
                        name,
                        "value",
                        Vec::new(),
                        None,
                    );
                    return;
                }
                if !self.lookup(name, &ctx.scope) && !ctx.symbolic {
                    let candidates = self.visible(&ctx.scope);
                    self.report(
                        path,
                        format!("Unknown name '{name}'."),
                        name,
                        "value",
                        candidates,
                        Some(Replace::Var),
                    );
                }
            }
            ExprOp::Field if !ctx.symbolic => {
                // 0.6: a member of a connector is one of its tools, which is
                // called, never read as a value.
                if let Some((c, def, tool)) = self.connector_member(e, Some(&ctx.scope)) {
                    if def.tool(tool).is_none() {
                        self.no_tool(c, def, tool, path);
                    } else {
                        self.report(
                            path,
                            format!(
                                "The tool {c}.{tool} is called with its arguments, {c}.{tool}(…); it is not a value."
                            ),
                            tool,
                            "value",
                            Vec::new(),
                            None,
                        );
                    }
                    return;
                }
                self.sub(e.operand(), path, "of", ctx);
            }
            ExprOp::Field | ExprOp::Unary | ExprOp::Try | ExprOp::Await => {
                self.sub(e.operand(), path, "of", ctx);
            }
            ExprOp::Call
                if let Some((c, def, tool)) = e
                    .callee()
                    .and_then(|k| self.connector_member(k, Some(&ctx.scope))) =>
            {
                // 0.6: a call of a connector's tool: the tool is declared, and
                // its arguments are values of the program, never symbols.
                if def.tool(tool).is_none() {
                    self.no_tool(c, def, tool, &format!("{path}/callee/name"));
                }
                self.args(e.arg_values(), &format!("{path}/args"), ctx);
            }
            ExprOp::Call
                if let Some(n) = e
                    .callee()
                    .filter(|c| c.is(ExprOp::Var))
                    .and_then(Expr::name)
                    .filter(|n| !self.lookup_local(n, &ctx.scope))
                    && self.def_kind(n) == Some(DefKind::Pattern) =>
            {
                // 0.6: a pattern called is an application in a body (E1307);
                // its arguments are slots' and are not read here.
                self.pattern_named(n, path, true);
            }
            ExprOp::Call => {
                let callee = e.callee();
                self.sub(callee, path, "callee", ctx);
                let symbolic = ctx.symbolic || !callee.is_some_and(|c| self.is_local_callee(c));
                let inner = Ctx {
                    scope: Rc::clone(&ctx.scope),
                    symbolic,
                };
                self.args(e.arg_values(), &format!("{path}/args"), &inner);
            }
            ExprOp::Binary => {
                self.sub(e.left(), path, "left", ctx);
                self.sub(e.right(), path, "right", ctx);
            }
            ExprOp::Range => {
                self.sub(e.from(), path, "from", ctx);
                self.sub(e.to(), path, "to", ctx);
            }
            ExprOp::Record => {
                let t = e.record_type().unwrap_or_default();
                if !self.is_type(t, &[]) {
                    let mut candidates = self.defs_of_kind(DefKind::Type);
                    candidates.extend(self.imported.iter().copied());
                    self.report(
                        &format!("{path}/type"),
                        format!("Unknown type '{t}'."),
                        t,
                        "type",
                        candidates,
                        Some(Replace::Name),
                    );
                }
                for (f, v) in e.fields() {
                    if let Some(v) = Expr::of(v) {
                        self.expr(v, &format!("{path}/fields/{f}"), ctx);
                    }
                }
            }
            ExprOp::Infer => {
                if let Some(t) = e.type_expr() {
                    self.type_(t, &format!("{path}/type"), &[], ctx, None);
                }
                self.sub(e.from(), path, "from", ctx);
                self.sub(e.using(), path, "using", ctx);
            }
            // 0.6: `delegate slot(…)` in a pattern's body delegates to its
            // skill slot's argument; anywhere else it names nothing.
            ExprOp::Delegate if e.get("slot").is_some() => {
                let slot = e.get("slot").and_then(Value::as_str).unwrap_or_default();
                if !self.is_slot(slot) {
                    self.report(
                        &format!("{path}/slot"),
                        format!("'delegate {slot}(…)' names no skill slot: only in a pattern's body is a skill delegated to by a slot's name."),
                        slot,
                        "skill slot",
                        Vec::new(),
                        None,
                    );
                }
                self.args(e.arg_values(), &format!("{path}/args"), ctx);
                if let Some(caps) = e.caps() {
                    self.cap_list_exprs(caps, &format!("{path}/caps"), ctx);
                }
                self.sub(e.timeout(), path, "timeout", ctx);
                if let Some(sup) = e.supervise() {
                    self.supervise(sup, path, ctx);
                }
            }
            ExprOp::Delegate | ExprOp::Spawn | ExprOp::Plan => {
                let agent_name = e.agent().unwrap_or_default();
                let agent = self
                    .def_(agent_name)
                    .filter(|d| kind_of(d) == Some(DefKind::Agent));
                match agent {
                    None => {
                        let candidates = self.defs_of_kind(DefKind::Agent);
                        self.report(
                            &format!("{path}/agent"),
                            format!("Unknown agent '{agent_name}'."),
                            agent_name,
                            "agent",
                            candidates,
                            Some(Replace::Name),
                        );
                    }
                    Some(agent) => {
                        let skill = e.skill().unwrap_or_default();
                        let agent = Definition::of(agent);
                        if agent.skill(skill).is_none() {
                            let candidates: Vec<&str> = agent.skills().map(|(n, _)| n).collect();
                            self.report(
                                &format!("{path}/skill"),
                                format!("Agent '{agent_name}' has no skill '{skill}'."),
                                skill,
                                "skill",
                                candidates,
                                Some(Replace::Name),
                            );
                        }
                    }
                }
                self.args(e.arg_values(), &format!("{path}/args"), ctx);
                if op == ExprOp::Delegate {
                    if let Some(caps) = e.caps() {
                        self.cap_list_exprs(caps, &format!("{path}/caps"), ctx);
                    }
                    self.sub(e.timeout(), path, "timeout", ctx);
                    if let Some(sup) = e.supervise() {
                        self.supervise(sup, path, ctx);
                    }
                }
            }
            ExprOp::Verify => {
                self.sub(e.value_expr(), path, "value", ctx);
                let contract = e.contract().unwrap_or_default();
                if self.def_kind(contract) != Some(DefKind::Contract) && !self.is_slot(contract) {
                    let candidates = self.defs_of_kind(DefKind::Contract);
                    self.report(
                        &format!("{path}/contract"),
                        format!("Unknown contract '{contract}'."),
                        contract,
                        "contract",
                        candidates,
                        Some(Replace::Name),
                    );
                }
                self.args(e.arg_values(), &format!("{path}/args"), ctx);
                if let Some(on) = e.on_unmet() {
                    let bind = on.bind().unwrap_or_default().to_owned();
                    self.sub(
                        on.then(),
                        &format!("{path}/on_unmet"),
                        "then",
                        &ctx.inner(vec![bind]),
                    );
                }
            }
            ExprOp::Effect => {
                let name = e.name().unwrap_or_default();
                // 0.6: in a pattern, an effect slot names the effect.
                if !self.is_slot(name) {
                    self.effect_name(name, &format!("{path}/name"));
                }
                self.args(e.arg_values(), &format!("{path}/args"), ctx);
                self.sub(e.idempotent_by(), path, "idempotent_by", ctx);
                // `if (e.compensate)`: an empty name is falsy.
                if let Some(c) = e.compensate().filter(|c| !c.is_empty()) {
                    self.effect_name(c, &format!("{path}/compensate"));
                }
            }
            ExprOp::Changeset => {
                self.sub(e.plan(), path, "plan", ctx);
                for (m, mem) in e.changeset_members() {
                    let mp = format!("{path}/members/{}", ptr_token(m));
                    if self.def_kind(m) != Some(DefKind::Component) {
                        let candidates = self.defs_of_kind(DefKind::Component);
                        self.report(
                            &mp,
                            format!("Unknown component '{m}'."),
                            m,
                            "component",
                            candidates,
                            None,
                        );
                    }
                    let effect = mem.effect().unwrap_or_default();
                    if std_effect(effect).is_none() {
                        self.effect_name(effect, &format!("{mp}/effect"));
                    }
                    self.args(mem.arg_values(), &format!("{mp}/args"), ctx);
                }
                for (i, _) in e.changes() {
                    if self.def_kind(i) != Some(DefKind::Interface) {
                        let candidates = self.defs_of_kind(DefKind::Interface);
                        self.report(
                            &format!("{path}/changes/{}", ptr_token(i)),
                            format!("Unknown interface '{i}'."),
                            i,
                            "interface",
                            candidates,
                            None,
                        );
                    }
                }
                self.sub(e.idempotent_by(), path, "idempotent_by", ctx);
            }
            ExprOp::Map => {
                self.sub(e.over(), path, "over", ctx);
                // 0.6: `max n` and `par n` with a name stand only in a
                // pattern's body, for a slot (which E1301 holds to a const
                // slot).
                for k in ["max", "par"] {
                    if let Some(n) = e.get(k).and_then(Value::as_str)
                        && !self.is_slot(n)
                    {
                        self.report(
                            &format!("{path}/{k}"),
                            format!("'{k} {n}' names no const slot: a map's {k} is a whole number, or in a pattern's body the name of a const slot."),
                            n,
                            "const slot",
                            Vec::new(),
                            None,
                        );
                    }
                }
                // The element is in scope in the capabilities the map hands
                // its body and in the body.
                let inner = ctx.inner(vec![e.bind().unwrap_or_default().to_owned()]);
                if let Some(caps) = e.caps() {
                    self.cap_list_exprs(caps, &format!("{path}/caps"), &inner);
                }
                if let Some(sup) = e.supervise() {
                    self.supervise(sup, path, ctx);
                }
                self.block(e.body(), &format!("{path}/body"), &inner);
            }
            ExprOp::Escalate => self.sub(e.to(), path, "to", ctx),
            ExprOp::Pause => self.sub(e.then(), path, "then", ctx),
            ExprOp::Switch => {
                self.sub(e.on(), path, "on", ctx);
                for (i, c) in e.cases().enumerate() {
                    let binds = c.pattern().map(pattern_binds).unwrap_or_default();
                    self.sub(
                        c.then(),
                        &format!("{path}/cases/{i}"),
                        "then",
                        &ctx.inner(binds),
                    );
                }
            }
            ExprOp::Block => self.block(e.body(), &format!("{path}/body"), ctx),
        }
    }

    /// `this.args(e.supervise.args ?? [], `${path}/supervise/args`, { ...ctx, symbolic: true })`.
    fn supervise(&mut self, sup: CallSpec<'a>, path: &str, ctx: &Ctx) {
        self.args(
            sup.args(),
            &format!("{path}/supervise/args"),
            &ctx.symbolic(),
        );
    }

    /// `with caps K`: names must be capabilities; narrowing calls are
    /// checked as expressions: `capListExprs`.
    fn cap_list_exprs(&mut self, caps: &'a [Value], base: &str, ctx: &Ctx) {
        for (i, c) in caps.iter().enumerate() {
            let Some(c) = Expr::of(c) else { continue };
            let path = format!("{base}/{i}");
            if let Some((name, at)) = root_var(c)
                && !self.lookup(name, &ctx.scope)
            {
                let candidates = self.defs_of_kind(DefKind::Capability);
                self.report(
                    &format!("{path}{at}"),
                    format!("Unknown capability '{name}'."),
                    name,
                    "capability",
                    candidates,
                    Some(Replace::Var),
                );
                continue;
            }
            if !c.is(ExprOp::Var) {
                self.expr(c, &path, ctx);
            }
        }
    }
}

/// The variable at the root of a chain of fields and calls, and its path
/// below the expression: `rootVar(e)`.
fn root_var(e: Expr<'_>) -> Option<(&str, String)> {
    let mut path = String::new();
    let mut cur = e;
    loop {
        match cur.op() {
            Some(ExprOp::Var) => return cur.name().map(|n| (n, path)),
            Some(ExprOp::Field) => {
                path.push_str("/of");
                cur = cur.operand()?;
            }
            Some(ExprOp::Call) => {
                path.push_str("/callee");
                cur = cur.callee()?;
            }
            _ => return None,
        }
    }
}

/// The names a pattern binds, in the order found: `patternBinds(p)`.
fn pattern_binds(p: Pattern<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    walk_pattern(p, &mut out);
    out
}

fn walk_pattern(q: Pattern<'_>, out: &mut Vec<String>) {
    match q.kind() {
        Some(PatternKind::Bind) => {
            if let Some(n) = q.name()
                && !out.iter().any(|x| x == n)
            {
                out.push(n.to_owned());
            }
        }
        Some(PatternKind::Tag) => {
            for a in q.args().iter().filter_map(Pattern::of) {
                walk_pattern(a, out);
            }
        }
        _ => {}
    }
}

/// The single closest candidate within edit distance 2, if unambiguous:
/// `closest(name, candidates)`.
///
/// The TypeScript visits `new Set(candidates)` in order and keeps the first
/// that is nearer than every one before it, noting a tie when one is as near
/// as the best so far. So the answer is the one candidate at the least
/// distance below 3 when exactly one is there, and none otherwise: it does
/// not depend on the order of the candidates. A candidate equal to `name`
/// is passed over. Distances count UTF-16 code units, as `a.length` and
/// `a[i]` do.
#[must_use]
pub fn closest<S: AsRef<str>>(
    name: &str,
    candidates: impl IntoIterator<Item = S>,
) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut best: Option<String> = None;
    let mut best_d: usize = 3;
    let mut tie = false;
    let name16: Vec<u16> = name.encode_utf16().collect();
    for c in candidates {
        let c = c.as_ref();
        if seen.iter().any(|s| s == c) {
            continue;
        }
        seen.push(c.to_owned());
        if c == name {
            continue;
        }
        let d = edit_distance(&name16, &c.encode_utf16().collect::<Vec<u16>>());
        if d < best_d {
            best = Some(c.to_owned());
            best_d = d;
            tie = false;
        } else if d == best_d {
            tie = true;
        }
    }
    if tie { None } else { best }
}

/// The Levenshtein distance of two strings of UTF-16 code units:
/// `editDistance(a, b)`, row by row.
fn edit_distance(a: &[u16], b: &[u16]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur: Vec<usize> = Vec::with_capacity(prev.len());
        cur.push(i.saturating_add(1));
        for (j, cb) in b.iter().enumerate() {
            let above = prev.get(j.saturating_add(1)).copied().unwrap_or(usize::MAX);
            let left = cur.get(j).copied().unwrap_or(usize::MAX);
            let diagonal = prev.get(j).copied().unwrap_or(usize::MAX);
            let d = above
                .saturating_add(1)
                .min(left.saturating_add(1))
                .min(diagonal.saturating_add(usize::from(ca != cb)));
            cur.push(d);
        }
        prev = cur;
    }
    prev.last().copied().unwrap_or_default()
}

/// 0.8: E0121 for each definition of another module that `program`
/// reaches (`linked`) two of whose parameters share a name: a definition's
/// own, or those of a connector's tool, an agent's skill or an
/// environment's read. Its module may be of an earlier language, or an IR
/// no text was read for; the run binds the last of the two. At the `use`
/// of its module, or at `/uses` when no `use` names it.
#[must_use]
pub fn reached_duplicate_params(
    program: Program<'_>,
    linked: &crate::modules::Linked,
    spans: Option<&Spans>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    if !program
        .language()
        .is_some_and(|l| l.at_least(Language::V0_8))
    {
        return out;
    }
    for (name, module) in &linked.origin {
        let Some(def) = linked.defs.get(name) else {
            continue;
        };
        let mut lists: Vec<(String, &Value)> = Vec::new();
        if let Some(p) = def.get("params") {
            lists.push(("params".to_owned(), p));
        }
        for group in ["tools", "skills", "reads"] {
            for (n, m) in def
                .get(group)
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(Map::iter)
            {
                if let Some(p) = m.get("params") {
                    lists.push((format!("{group}/{n}/params"), p));
                }
            }
        }
        for (at, list) in lists {
            let mut names: Vec<&str> = Vec::new();
            for p in list.as_array().unwrap_or_default() {
                let Some(n) = p.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if !names.contains(&n) {
                    names.push(n);
                    continue;
                }
                let path = program
                    .use_values()
                    .iter()
                    .position(|u| Import::of(u).and_then(|u| u.module()) == Some(module.as_str()))
                    .map_or_else(|| "/uses".to_owned(), |i| format!("/uses/{i}"));
                let span = nearest_span(spans, &path);
                out.push(Diagnostic::new(
                    "E0121",
                    format!("Duplicate parameter '{n}' of {name} ({at}) in module {module}."),
                    Location::path_span(&path, span),
                    Some(
                        JsObject::new()
                            .with("name", n)
                            .with("definition", name.as_str())
                            .with("module", module.as_str()),
                    ),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{closest, edit_distance};

    fn d(a: &str, b: &str) -> usize {
        edit_distance(
            &a.encode_utf16().collect::<Vec<_>>(),
            &b.encode_utf16().collect::<Vec<_>>(),
        )
    }

    #[test]
    fn edit_distances() {
        assert_eq!(d("", ""), 0);
        assert_eq!(d("abc", ""), 3);
        assert_eq!(d("", "ab"), 2);
        assert_eq!(d("kitten", "sitting"), 3);
        assert_eq!(d("flaw", "lawn"), 2);
        // UTF-16 code units: an emoji is two.
        assert_eq!(d("\u{1F600}", "a"), 2);
    }

    /// Each with what `closest` of the TypeScript reference compiler gave on
    /// the same input (null as None).
    #[test]
    fn closest_is_the_typescript_closest() {
        let cases: [(&str, &[&str], Option<&str>); 16] = [
            ("Isue", &["Issue", "Tissue", "Int"], Some("Issue")),
            ("Isue", &["Issue", "Isle"], None),
            ("Isue", &["Isle", "Issue"], None),
            ("foo", &["foo", "fob"], Some("fob")),
            ("foo", &["fob", "fob"], Some("fob")),
            ("foo", &["fab", "fob", "f"], Some("fob")),
            ("abc", &["xyz", "abcdef"], None),
            ("a", &[], None),
            ("\u{1F600}x", &["\u{1F601}x", "zz"], Some("\u{1F601}x")),
            // Two code units from "a" and from "ab": a tie, where code
            // points would give "a".
            ("\u{1F600}", &["a", "ab"], None),
            ("h\u{e9}llo", &["hello", "hallo"], None),
            ("kitten", &["sitting", "kitchen"], Some("kitchen")),
            ("reviewer", &["reviewers", "review", "reviewed"], None),
            ("code_owner", &["code_owners", "owner"], Some("code_owners")),
            ("", &["a", "bb"], Some("a")),
            ("", &["a"], Some("a")),
        ];
        for (name, candidates, want) in cases {
            assert_eq!(
                closest(name, candidates),
                want.map(str::to_owned),
                "{name} {candidates:?}"
            );
        }
    }
}
