//! The front door of the compiler: `check` and `loadModules`, as in
//! the TypeScript reference compiler (retired at the tag `ts-reference-final`).
//!
//! ```text
//! load → (stop if no program or an error) → link → (Rust: the import checks
//!      of `crate::imports`) → resolveNames → roleChecks → (Rust, 0.6: the
//!      shapes of an envelope, `crate::shapes`) → (Rust, 0.7: the stages,
//!      `crate::stages`, and the reports, `crate::reports`) →
//!      importedMethods → (Rust,
//!      0.6: the patterns and applications of `crate::expand`, and the
//!      expanded program, which every stage after this one reads)
//!      → staticCheck (only if no error so far)
//!      → the lock checks (only with a lock and no error so far) → ok, hashes
//! ```
//!
//! Every stage runs, in this order, and `ok` means there is no error from any
//! of them (the static checks are [`crate::statics`]). The doors that stand
//! on `check` (`checkPatch`, `checkSubprogram`, `checkAmendment`) are in
//! [`crate::doors`].

use mandate_ir::{
    Diagnostic, JsObject, JsValue, Language, Location, Program, ProgramHashes, Spans, Value,
    has_errors, hash_program,
};
use mandate_syntax::{SourceKind, load};

use crate::caps::imported_methods;
use crate::expand::{ExpandOptions, expand};
use crate::imports::{KnownModules, import_checks_known, parent_of_subprogram};
use crate::lock::{
    Lock, connector_lock_checks, lock_checks, module_lock_checks, role_lock_checks, validate_lock,
};
use crate::modules::{Modules, Reach, link_reaching};
use crate::resolve::resolve_names;
use crate::roles::role_checks;

/// What [`check`] is given besides the text: `CheckOptions`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CheckOptions<'a> {
    /// The lock file (spec/lock.md), as read. With it, tiers are checked
    /// against it and W0504 is computed.
    pub lock: Option<&'a Value>,
    /// Imported modules the caller has loaded, by name, such as a system
    /// model (design doc 9 §2.1). Their definitions are linked in; a module
    /// left out stays opaque. Each module should pass `check` on its own.
    pub modules: Option<&'a Modules>,
    /// For a lead's sub-program: the envelope its workflow stands under and
    /// its lead's data class, as `checkSubprogram` passes it, `{ envelope,
    /// lead }`.
    pub claim: Option<&'a Value>,
    /// 0.6: the libraries handed to the check (`crate::library`): the
    /// manifest and the module files of each library the lock pins, read
    /// from the operator's directory by the caller. With a lock, each must
    /// match its pin (E1605); without one, their modules are known as given
    /// modules are, and checked as a library's. The built-in `std.patterns`
    /// is never handed in.
    pub libraries: Option<&'a [crate::library::LibrarySource]>,
    /// 0.6: the digests the runtime's configuration revokes
    /// (`libraries.revoked`): a pinned library with one is E1608.
    pub revoked: Option<&'a std::collections::BTreeSet<mandate_lib::Digest>>,
    /// 0.6: the check is of a module of a library, whose given modules are
    /// what its library reaches, with what each of them reaches: no library
    /// is read besides, and linking follows the modules' imports into
    /// those they reach ([`crate::link_reaching`]).
    pub reach: Option<&'a crate::modules::Reach>,
    /// 0.6: asks for the running program ([`CheckResult::linked`]) of a
    /// program of 0.6 that checks. A program of 0.1 to 0.5 is given none,
    /// asked or not.
    pub linked: bool,
    /// 0.7: the version of `std.patterns` the program reads when the lock
    /// pins none: what a caller that holds no lock names (a sub-program's
    /// parent's pin, a package's), an embedded version. The lock's pin wins
    /// over it, and a door given both that differ refuses them. `None`: the
    /// version of the program's language, as before.
    pub std_patterns: Option<mandate_lib::Version>,
}

/// What [`check`] gives: `CheckResult`, `LoadResult` with `ok` and
/// `hashes`.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckResult {
    /// The program, as `load` gave it (from Mandate text also when it does
    /// not check).
    pub program: Option<Value>,
    /// JSON Pointer into the IR → span in the input.
    pub spans: Spans,
    /// Every diagnostic, in the order the stages gave them.
    pub diagnostics: Vec<Diagnostic>,
    /// No diagnostic is an error.
    pub ok: bool,
    /// The program's hashes, when `ok`.
    pub hashes: Option<ProgramHashes>,
    /// 0.6: when the program applies a pattern and checks (`ok`), the
    /// expanded program: the program with every application replaced by its
    /// expansion, a program of 0.6 with no `apply` in it (spec/library.md
    /// "Expansion"). The checks after the expansion read it; the hashes are
    /// the program's. `None` for every other program, and for one that does
    /// not check.
    pub expanded: Option<Value>,
    /// 0.6: when it was asked for ([`CheckOptions::linked`]) and the
    /// program is of 0.6 and checks (`ok`), the running program: the
    /// program a run of it runs, which is the expanded program when it
    /// applies a pattern and the program itself when not, with the linked
    /// definitions as its `defs`: its own, then every definition it sees of
    /// the given modules and of its libraries' modules, each linked through
    /// what its library reaches, the built-in `std.patterns` among them.
    /// They are the very definitions the static checks and the lock checks
    /// read, and no other. Never the program's hash: a run stores it, and
    /// names it by the hash of this value. `None` otherwise.
    pub linked: Option<Value>,
}

impl CheckResult {
    /// `{ ok, hashes?, diagnostics }`: the object `mandate check` prints
    /// and the conformance vectors store.
    #[must_use]
    pub fn to_js(&self) -> JsValue {
        JsObject::new()
            .with("ok", self.ok)
            .with_some("hashes", self.hashes.as_ref().map(ProgramHashes::to_js))
            .with(
                "diagnostics",
                self.diagnostics
                    .iter()
                    .map(Diagnostic::to_js)
                    .collect::<Vec<_>>(),
            )
            .into()
    }
}

/// One module source for [`load_modules`]: `ModuleSource`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleSource<'a> {
    /// The text.
    pub text: &'a str,
    /// Its form.
    pub kind: SourceKind,
    /// Where it was read from, for messages.
    pub file: &'a str,
}

/// The diagnostics of one module that did not load or check.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleProblem {
    /// The module's `file`.
    pub file: String,
    /// What `load`, or `check` against the other modules, said.
    pub diagnostics: Vec<Diagnostic>,
}

/// What [`load_modules`] gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadedModules {
    /// The modules that loaded, by the name each declares, in the order
    /// given.
    pub modules: Modules,
    /// The modules that did not load or did not check, in the order found.
    pub problems: Vec<ModuleProblem>,
}

/// Loads modules a program imports, such as a system model, and checks each
/// against the others: `loadModules(sources)`. Keyed by the name each
/// declares (`module …`); a name given twice is refused (E0121).
#[must_use]
pub fn load_modules(sources: &[ModuleSource<'_>]) -> LoadedModules {
    let mut modules = Modules::new();
    let mut problems = Vec::new();
    let mut loaded: Vec<(ModuleSource<'_>, String)> = Vec::new();
    for src in sources {
        let r = load(src.text, src.kind);
        let program = match r.program {
            Some(p) if !has_errors(&r.diagnostics) => p,
            _ => {
                problems.push(ModuleProblem {
                    file: src.file.to_owned(),
                    diagnostics: r.diagnostics,
                });
                continue;
            }
        };
        // `r.program.module`, written into a template literal and used as a
        // key: a program that loaded has a string there.
        let module = program
            .get("module")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if modules.contains_key(&module) {
            problems.push(ModuleProblem {
                file: src.file.to_owned(),
                diagnostics: vec![Diagnostic::new(
                    "E0121",
                    format!("Module {module} is given twice."),
                    Location::path("/module"),
                    Some(JsObject::new().with("module", module.as_str())),
                )],
            });
            continue;
        }
        // `modules[name] = program` on a plain object: for `__proto__` it
        // sets the prototype and adds no member, so the module is checked
        // below but is not among the modules.
        if module != "__proto__" {
            modules.insert(module.clone(), program);
        }
        loaded.push((*src, module));
    }
    for (src, module) in &loaded {
        // `Object.fromEntries(Object.entries(modules).filter(([m]) => m !== program.module))`.
        let others: Modules = modules
            .iter()
            .filter(|(m, _)| m != module)
            .map(|(m, p)| (m, p.clone()))
            .collect();
        let r = check(
            src.text,
            src.kind,
            &CheckOptions {
                modules: Some(&others),
                ..CheckOptions::default()
            },
        );
        if !r.ok {
            problems.push(ModuleProblem {
                file: src.file.to_owned(),
                diagnostics: r.diagnostics,
            });
        }
    }
    LoadedModules { modules, problems }
}

/// `d.at.path !== undefined && spans.get(d.at.path) ? { ...d, at: { ...d.at, span } } : d`:
/// the span of exactly the diagnostic's path, not the nearest one.
fn with_exact_span(d: Diagnostic, spans: &Spans) -> Diagnostic {
    match d.at.path.as_deref().and_then(|p| spans.get(p)).copied() {
        Some(span) => {
            let mut d = d;
            d.at = std::mem::take(&mut d.at).with_span(span);
            d
        }
        None => d,
    }
}

/// Reads, validates and checks a program, and hashes it when it checks:
/// `check(text, kind, opts)`.
///
/// The stages run as: `load`, `link`, `resolveNames`,
/// `roleChecks`, `importedMethods`, then the static checks only if there is
/// no error so far, then, given a lock and still no error, the lock checks
/// (`validateLock` and, when it finds nothing, `lockChecks`,
/// `roleLockChecks` and `moduleLockChecks`).
#[must_use]
pub fn check(text: &str, kind: SourceKind, opts: &CheckOptions<'_>) -> CheckResult {
    check_shown(text, kind, opts, None)
}

/// [`check`], and, given `shown`, what the static checks' typing gave each
/// field of a report of 0.7 and the attention bound of each workflow
/// ([`crate::statics::Typing`]), written into it: the one pass of the
/// static checks, which the attention facts and a sub-program's reservation
/// read (`crate::attention`, `crate::asks`). The result is [`check`]'s,
/// whether `shown` is given or not.
#[must_use]
pub(crate) fn check_shown(
    text: &str,
    kind: SourceKind,
    opts: &CheckOptions<'_>,
    shown: Option<&mut crate::statics::Typing>,
) -> CheckResult {
    check_capped(text, kind, opts, shown, None)
}

/// [`check_shown`], and, given `caps` and no lock, E1909 held to the
/// classes `caps` gives each role ([`crate::lock::Lock::role_class`]): a
/// lead's sub-program, whose check is given no lock, held to the
/// `role_classes` of its parent's lock (`crate::doors::check_subprogram`).
/// With a lock, the lock's classes are the ones, and `caps` is not read.
#[must_use]
pub(crate) fn check_capped(
    text: &str,
    kind: SourceKind,
    opts: &CheckOptions<'_>,
    shown: Option<&mut crate::statics::Typing>,
    caps: Option<Lock<'_>>,
) -> CheckResult {
    // What the typing gives the facts, which E1909 reads too: the caller's,
    // or one of the check's own (boxed, so that the frame stays small).
    let mut own_typing: Option<Box<crate::statics::Typing>> = None;
    let typing: &mut crate::statics::Typing = match shown {
        Some(t) => t,
        None => own_typing.insert(Box::default()),
    };
    let loaded = load(text, kind);
    let mut diagnostics = loaded.diagnostics.clone();
    let program_value = match &loaded.program {
        Some(p) if !has_errors(&diagnostics) => p,
        _ => {
            return CheckResult {
                program: loaded.program,
                spans: loaded.spans,
                diagnostics,
                ok: false,
                hashes: None,
                expanded: None,
                linked: None,
            };
        }
    };
    let Some(program) = Program::of(program_value) else {
        // A program that loaded without an error is an object.
        return CheckResult {
            program: loaded.program,
            spans: loaded.spans,
            diagnostics,
            ok: false,
            hashes: None,
            expanded: None,
            linked: None,
        };
    };
    // 0.6: the libraries the program reads (`crate::library`), whose
    // modules it links as given ones, each linked through what it reaches.
    // A check of a module of a library reads none: it is given them.
    let (libraries, merged) = libraries_of(program, opts);
    let modules: Option<&Modules> = merged.as_deref().or(opts.modules);
    let reach: Option<&Reach> = opts.reach.or(libraries.as_ref().map(|l| &l.reach));
    let linked = link_reaching(program, modules, reach);
    diagnostics.extend(
        linked
            .diagnostics
            .iter()
            .cloned()
            .map(|d| with_exact_span(d, &loaded.spans)),
    );
    if let Some(l) = &libraries {
        diagnostics.extend(l.diagnostics.iter().cloned());
    }
    let known = KnownModules {
        given: opts.modules,
        libraries: libraries
            .as_ref()
            .map(|l| &l.modules)
            .filter(|m| !m.is_empty()),
    };
    // 0.6: what a `use` may name (E1602, E1604); before 0.6, a module of
    // 0.6 given to an earlier program (E1603). Rust only.
    let own = parent_of_subprogram(program, opts.claim.is_some());
    diagnostics.extend(import_checks_known(
        program,
        known,
        Some(&loaded.spans),
        own,
    ));
    diagnostics.extend(resolve_names(
        program,
        Some(&loaded.spans),
        Some(&linked.defs),
    ));
    diagnostics.extend(crate::resolve::reached_duplicate_params(
        program,
        &linked,
        Some(&loaded.spans),
    ));
    // A role is a name too, from 0.4: where one is named, it is a role
    // definition (E1501, E1503).
    diagnostics.extend(role_checks(
        program,
        Some(&loaded.spans),
        Some(&linked.defs),
    ));
    // 0.6: every shape an envelope lists is a pattern (E1711). Rust only.
    diagnostics.extend(crate::shapes::shape_checks(
        program,
        &linked.defs,
        Some(&loaded.spans),
    ));
    // 0.7: where each stage stands and the stages of each body (E1901,
    // E1902). Rust only; nothing for an older program.
    diagnostics.extend(crate::stages::stage_checks(program, Some(&loaded.spans)));
    // 0.7: each report's title and role, what its fields may hold, and
    // where it stands (E1903 to E1905); its role is a role site, held to
    // E1501 above. Rust only; nothing for an older program.
    diagnostics.extend(crate::reports::report_checks(
        program,
        &linked.defs,
        Some(&loaded.spans),
    ));
    // 0.7: `asks` only in a workflow's budget or an envelope's (E1908).
    // Rust only; nothing for an older program.
    diagnostics.extend(crate::asks::asks_checks(program, Some(&loaded.spans)));
    // 0.7: no `owner` beside an envelope (E1910); what it names is a role
    // site, held to E1501 above. Rust only; nothing for an older program.
    diagnostics.extend(crate::owner::owner_checks(program, Some(&loaded.spans)));
    // Before 0.5, a method limit an imported 0.5 capability writes would be
    // read as none (E1804).
    let no_modules = Modules::new();
    let origin = linked.origin.iter().map(|(n, m)| (n.as_str(), m.as_str()));
    diagnostics.extend(
        imported_methods(
            program,
            &linked.defs,
            origin,
            modules.unwrap_or(&no_modules),
        )
        .into_iter()
        .map(|d| with_exact_span(d, &loaded.spans)),
    );
    // 0.6: the patterns and the applications (E1301 to E1307), and the
    // expanded program, which every check after this one reads in the
    // program's place (spec/library.md "Expansion"). A program that applies
    // no pattern is read as it is.
    let expansion = Some(expand(
        program,
        &linked,
        &ExpandOptions {
            modules,
            reach,
            spans: Some(&loaded.spans),
            own,
            applications: !has_errors(&diagnostics),
        },
    ));
    if let Some(e) = &expansion {
        diagnostics.extend(e.diagnostics.iter().cloned());
    }
    let expanded = expansion.as_ref().and_then(|e| e.program.clone());
    let expanded_linked = expanded
        .as_ref()
        .and_then(Program::of)
        .map(|p| link_reaching(p, modules, reach));
    let (target, target_linked) = match (expanded.as_ref().and_then(Program::of), &expanded_linked)
    {
        (Some(p), Some(l)) => (p, l),
        _ => (program, &linked),
    };
    // A diagnostic of the expansion, reported in the program that was
    // checked; any other as it is.
    let back = |d: Diagnostic| match &expansion {
        Some(e) if expanded.is_some() => e.map(d, Some(&loaded.spans)),
        _ => d,
    };
    // What the expansion wrote is held to the stages before the static
    // checks too: its names resolve, its roles are roles, and the names it
    // adds to the `use`s may be named. The rest of the program was checked
    // above, unchanged.
    if let Some(e) = expansion.as_ref().filter(|_| expanded.is_some())
        && !has_errors(&diagnostics)
    {
        let again = again_stage(target, target_linked, known, &loaded.spans, own);
        diagnostics.extend(
            again
                .into_iter()
                .filter(|d| d.at.path.as_deref().is_some_and(|p| e.expanded(p)))
                .map(back),
        );
    }
    // Static checks assume every name resolves.
    if !has_errors(&diagnostics) {
        diagnostics.extend(
            static_check(
                target,
                &loaded.spans,
                target_linked,
                modules,
                opts.claim,
                Some(&mut *typing),
            )
            .into_iter()
            .map(back),
        );
    }
    // `opts.lock && !hasErrors(diagnostics)`: a lock that is falsy is none.
    let lock = opts.lock.filter(|l| l.is_truthy());
    if let Some(lock) = lock
        && !has_errors(&diagnostics)
    {
        let pinned = libraries.as_ref().map(|l| &l.pinned);
        match lock_stage(lock, target, target_linked, &loaded.spans, modules, pinned) {
            Ok(found) => {
                diagnostics.extend(found.into_iter().map(back));
                // 0.7: with the ladder, every workflow has someone who can
                // promote it (E1910), read on the program as written, so
                // that one that applies a pattern is named at itself.
                diagnostics.extend(crate::owner::promotion_checks(
                    program,
                    Lock::of(lock),
                    Some(&loaded.spans),
                ));
                // 0.7: no role is shown data above its class in the lock
                // (E1909), from what the typing gave the facts.
                diagnostics.extend(
                    crate::role_shown::role_class_checks(
                        target,
                        typing,
                        Lock::of(lock),
                        Some(&loaded.spans),
                    )
                    .into_iter()
                    .map(back),
                );
            }
            Err(lock_diags) => diagnostics.extend(lock_diags),
        }
    }
    // 0.7: a lead's sub-program, given no lock, held to the classes of its
    // parent's (E1909).
    if lock.is_none()
        && let Some(caps) = caps
        && !has_errors(&diagnostics)
    {
        diagnostics.extend(
            crate::role_shown::role_class_checks(target, typing, caps, Some(&loaded.spans))
                .into_iter()
                .map(back),
        );
    }
    // 0.8: G2, once every check before it passes (spec/assurance.md).
    if !has_errors(&diagnostics) {
        diagnostics.extend(
            gate_stage(target, &loaded.spans, target_linked, typing)
                .into_iter()
                .map(back),
        );
    }
    let ok = !has_errors(&diagnostics);
    // The program hash covers the application, not the expansion; and the
    // expansion is given only for a program that checks, as the hash is: a
    // caller never holds an expanded program that was refused.
    let hashes = ok.then(|| hash_program(program_value));
    // 0.6: the running program, when it is asked for: what was checked,
    // with the definitions the checks read.
    let running =
        (ok && opts.linked && reads_0_6(program)).then(|| running_program(target, target_linked));
    CheckResult {
        program: loaded.program.clone(),
        spans: loaded.spans,
        diagnostics,
        ok,
        hashes,
        expanded: expanded.filter(|_| ok),
        linked: running,
    }
}

/// Whether `program` is of language 0.6 or later.
pub(crate) fn reads_0_6(program: Program<'_>) -> bool {
    program
        .language()
        .is_some_and(|l| l.at_least(mandate_ir::Language::V0_6))
}

/// The running program of a check ([`CheckResult::linked`]): `target`, the
/// program that was checked (its expansion, when it applies a pattern),
/// with the definitions it was checked with as its `defs`, `{ ...target,
/// defs: linked.defs }`. Apart from [`check`], so that its frame stays
/// small.
#[inline(never)]
fn running_program(target: Program<'_>, linked: &crate::modules::Linked) -> Value {
    let mut out = target.members().clone();
    out.insert("defs", linked.defs.clone());
    Value::Object(out)
}

/// The stages before the static checks, run again on what the expansion
/// wrote: its names resolve, its roles are roles, and the names it adds to
/// the `use`s may be named. Apart from [`check`], so that its frame, which
/// the static checks run under, stays small.
#[inline(never)]
fn again_stage(
    target: Program<'_>,
    target_linked: &crate::modules::Linked,
    known: KnownModules<'_>,
    spans: &Spans,
    own: Option<&str>,
) -> Vec<Diagnostic> {
    let mut again = import_checks_known(target, known, Some(spans), own);
    again.extend(resolve_names(
        target,
        Some(spans),
        Some(&target_linked.defs),
    ));
    again.extend(role_checks(target, Some(spans), Some(&target_linked.defs)));
    // 0.7: a workflow that applies a pattern has the pattern's stages and
    // reports, held to the rules of a body written out.
    again.extend(crate::stages::stage_checks(target, Some(spans)));
    again.extend(crate::reports::report_checks(
        target,
        &target_linked.defs,
        Some(spans),
    ));
    again
}

/// The lock checks of a program with no error so far: `Err` with what
/// `validateLock` finds when it finds something, else `Ok` with the
/// diagnostics of `lockChecks`, `roleLockChecks`, `moduleLockChecks` (but
/// for a module a library pins, 0.6) and, 0.6, the connectors' binding.
/// Apart from [`check`], so that its frame stays small.
#[inline(never)]
fn lock_stage(
    lock: &Value,
    target: Program<'_>,
    target_linked: &crate::modules::Linked,
    spans: &Spans,
    modules: Option<&Modules>,
    pinned: Option<&std::collections::BTreeSet<String>>,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let lock_diags = validate_lock(lock);
    if !lock_diags.is_empty() {
        return Err(lock_diags);
    }
    let view = Lock::of(lock);
    let mut found: Vec<Diagnostic> = Vec::new();
    // `{ ...loaded.program, defs: linked.defs }`.
    let mut with_linked = target.members().clone();
    with_linked.insert("defs", target_linked.defs.clone());
    let with_linked = Value::Object(with_linked);
    if let Some(with_linked) = Program::of(&with_linked) {
        found.extend(lock_checks(with_linked, view, Some(spans)));
    }
    found.extend(role_lock_checks(target, target_linked, view, Some(spans)));
    found.extend(
        module_lock_checks(target, view, modules)
            .into_iter()
            .filter(|d| !pinned.is_some_and(|p| pinned_by_library(d, p))),
    );
    // 0.6: the connectors the package can call, bound (E1407, E1408).
    found.extend(connector_lock_checks(target, target_linked, view, modules));
    // 0.7: a lock's `role_classes` and `promotion` with a program older
    // than 0.7, whose runs would not apply them (E1911).
    found.extend(crate::lock::attention_lock_checks(target, view));
    Ok(found)
}

/// `staticCheck(program, spans, linked.defs, opts.claim)` (Gate 1): the
/// static checks and what it calls, with the claim of a
/// sub-program ([`crate::statics`]): the core (types, expressions,
/// constants, functions, contracts, recursion, budgets, the node count), the
/// authority (capabilities, agents, workflows, par, delegation, map,
/// effects, envelopes) and the system model (providers, reads, change
/// sets). Given `shown`, what its typing gave each field of a report, and
/// the attention bound of each workflow, are written into it (0.7). Each
/// definition of another module is read with the language of its module
/// (`modules`), where a rule of 0.8 follows that language.
fn static_check(
    program: Program<'_>,
    spans: &Spans,
    linked: &crate::modules::Linked,
    modules: Option<&Modules>,
    claim: Option<&Value>,
    shown: Option<&mut crate::statics::Typing>,
) -> Vec<Diagnostic> {
    let languages: Vec<(String, Language)> = linked
        .origin
        .iter()
        .filter_map(|(def, module)| {
            let m = modules?.get(module)?;
            let l = m.get("language").and_then(Language::from_value)?;
            Some((def.clone(), l))
        })
        .collect();
    let (found, typed) = crate::statics::static_check_from(
        program,
        Some(spans),
        Some(&linked.defs),
        claim,
        &linked.origin,
        &languages,
    );
    if let Some(into) = shown {
        *into = typed;
    }
    found
}

/// G2 of a program of 0.8 (`crate::statics::gate_checks`), on the program
/// the checks read. Apart from [`check`], so that its frame stays small.
#[inline(never)]
fn gate_stage(
    target: Program<'_>,
    spans: &Spans,
    linked: &crate::modules::Linked,
    typing: &crate::statics::Typing,
) -> Vec<Diagnostic> {
    crate::statics::gate_checks(
        target,
        Some(spans),
        &linked.defs,
        &linked.origin,
        &typing.hidden,
    )
}

/// What a check reads of the libraries (`crate::library::for_check`), and
/// the modules it links: the given ones with those of the libraries. Both
/// boxed and made here, so that the frame of [`check`] stays as small as it
/// was: the deepest programs are checked within a fixed stack.
#[inline(never)]
fn libraries_of(
    program: Program<'_>,
    opts: &CheckOptions<'_>,
) -> (Option<Box<crate::library::ForCheck>>, Option<Box<Modules>>) {
    if opts.reach.is_some()
        || !program
            .language()
            .is_some_and(|l| l.at_least(mandate_ir::Language::V0_6))
    {
        return (None, None);
    }
    let Some(libraries) = crate::library::for_check(program, opts) else {
        return (None, None);
    };
    let merged = (!libraries.modules.is_empty()).then(|| {
        let mut all = opts.modules.cloned().unwrap_or_default();
        for (m, p) in libraries.modules.iter() {
            all.insert(m, p.clone());
        }
        Box::new(all)
    });
    (Some(Box::new(libraries)), merged)
}

/// Whether `d` is the E0142 of a module a library of the lock pins, which
/// the lock's top-level `modules` does not pin (0.6: its library's pin is
/// its pin, E1605).
fn pinned_by_library(d: &Diagnostic, pinned: &std::collections::BTreeSet<String>) -> bool {
    d.code == "MDT-E0142"
        && d.facts
            .as_ref()
            .and_then(|f| f.get("module"))
            .and_then(JsValue::as_str)
            .is_some_and(|m| pinned.contains(m))
}
