//! The three front doors that stand on `check` (as in the TypeScript reference compiler, retired at the tag `ts-reference-final`): [`check_patch`], [`check_subprogram`] and
//! [`check_amendment`], and [`subprogram_linked`].
//!
//! Each does what its TypeScript function does in the same order, which is
//! observable: the diagnostics of the second part of a door are located in
//! the re-written JSON text (`JSON.stringify` of the patched, opened or
//! amended program, whose members are in the order the TypeScript builds
//! them: a spread keeps a member that is there in its place, a computed key
//! goes last when new), and the result's members are in the TypeScript's
//! order with the absent ones left out.
//!
//! The two throws of the TypeScript (a workflow that is not one with an
//! envelope) are the `Err` of [`check_subprogram`] and [`check_amendment`],
//! with the message of the `Error`.

use mandate_ir::{
    DefKind, Definition, Diagnostic, JsObject, JsValue, Location, Map, Program, Value, has_errors,
    hash_program, ptr, stringify,
};
use mandate_syntax::SourceKind;

use crate::amendment::narrowings;
use crate::caps::{CapOptions, caps_of};
use crate::check::{CheckOptions, check};
use crate::modules::{Modules, link, link_reaching, reach_of_modules};
use crate::patch::{GovernanceChange, PatchOp, apply_ops, apply_patch};
use crate::shapes::{Shape, shapes_of, subprogram_shape_of};
use crate::stdlib::DataClass;
use crate::subprogram::{
    Room, containment, language_of, opened, skeleton, subprogram_attention, subprogram_shape,
    subprogram_workflow,
};

/// `JSON.stringify(value)`: the text a door checks.
fn json_text(value: &Value) -> String {
    stringify(&JsValue::from(value)).unwrap_or_default()
}

/// What [`check_patch`] gives: `PatchCheck`, `{ ok, hash?, diagnostics,
/// governance, requires_approval, program? }`.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchCheck {
    /// The patch applied and the patched program checks.
    pub ok: bool,
    /// The patched program's hash, when the patch was applied.
    pub hash: Option<String>,
    /// The diagnostics of the patch, then those of the patched program.
    pub diagnostics: Vec<Diagnostic>,
    /// The governance changes the patch makes.
    pub governance: Vec<GovernanceChange>,
    /// Whether it makes any.
    pub requires_approval: bool,
    /// The patched program, when the patch was applied.
    pub program: Option<Value>,
}

impl PatchCheck {
    /// The result as the TypeScript writes it, members in its order:
    /// `{ ok, hash?, diagnostics, governance, requires_approval, program? }`.
    #[must_use]
    pub fn to_js(&self) -> JsValue {
        JsObject::new()
            .with("ok", self.ok)
            .with_some("hash", self.hash.as_deref())
            .with(
                "diagnostics",
                self.diagnostics
                    .iter()
                    .map(Diagnostic::to_js)
                    .collect::<Vec<_>>(),
            )
            .with("governance", self.governance_js())
            .with("requires_approval", self.requires_approval)
            .with_some("program", self.program.as_ref().map(JsValue::from))
            .into()
    }

    /// `GovernanceChange` as the result writes them, in an array.
    #[must_use]
    pub fn governance_js(&self) -> JsValue {
        JsValue::Array(
            self.governance
                .iter()
                .map(GovernanceChange::to_js)
                .collect(),
        )
    }
}

/// What [`check_patch`] checks the patched program with beside its modules
/// (0.7, the Rust's alone: the TypeScript's `checkPatch` has no fifth
/// parameter): the lock, the libraries the lock pins and the configuration's
/// revoked digests, as `check` is given them. The default is none of them,
/// and the door is then what it was.
#[derive(Clone, Copy, Debug, Default)]
pub struct PatchOptions<'a> {
    /// The lock, as read (any value: the check validates it).
    pub lock: Option<&'a Value>,
    /// The libraries handed to the check (`CheckOptions::libraries`).
    pub libraries: Option<&'a [crate::library::LibrarySource]>,
    /// The digests the configuration revokes (`CheckOptions::revoked`).
    pub revoked: Option<&'a std::collections::BTreeSet<mandate_lib::Digest>>,
}

/// The modules of the libraries the patched program reads, put among
/// `modules`, for the names of the patch to be resolved against: what
/// [`crate::check()`] links, so that a `use` of a library's module (a pattern
/// of a pinned library, the embedded `std.patterns`) resolves in the
/// patched program as it does in a check. `None` when the patch does not
/// apply, the program is of 0.1 to 0.5, it is of 0.6 and there is no lock and
/// no library, or no library module is read. A program of 0.7 or later reads
/// the embedded `std.patterns` also with no lock and no library.
fn with_library_modules(
    program: &Value,
    base: &str,
    ops: &[PatchOp],
    modules: &Modules,
    opts: &PatchOptions<'_>,
) -> Option<Modules> {
    let patched = apply_ops(program, base, ops).program?;
    let patched_program = Program::of(&patched)?;
    // With neither a lock nor a library only a program of 0.7 or later reads
    // what the compiler holds (the embedded std.patterns), as a check does;
    // a program of 0.6 is resolved against `modules` alone, as it always was.
    if opts.lock.is_none()
        && opts.libraries.is_none()
        && !patched_program
            .language()
            .is_some_and(|l| l.at_least(mandate_ir::Language::V0_7))
    {
        return None;
    }
    let read = crate::library::for_check(
        patched_program,
        &CheckOptions {
            modules: Some(modules),
            lock: opts.lock,
            libraries: opts.libraries,
            revoked: opts.revoked,
            ..CheckOptions::default()
        },
    )?;
    if read.modules.is_empty() {
        return None;
    }
    let mut all = modules.clone();
    for (name, library_module) in read.modules.iter() {
        all.insert(name, library_module.clone());
    }
    Some(all)
}

/// Applies `ops` to `program` against the hash they were written for
/// (`applyPatch`), then checks the patched program with `modules` and `opts`,
/// so the caller sees what it would be asked to fix next: `checkPatch(program,
/// base, ops, modules)`. Nothing is saved. With a lock or libraries, the
/// names of the patch are resolved against the modules of the libraries too.
#[must_use]
pub fn check_patch(
    program: &Value,
    base: &str,
    ops: &[PatchOp],
    modules: Option<&Modules>,
    opts: &PatchOptions<'_>,
) -> PatchCheck {
    // `modules = {}`.
    let none = Modules::new();
    let modules = modules.unwrap_or(&none);
    let named = with_library_modules(program, base, ops, modules, opts);
    let r = apply_patch(program, base, ops, Some(named.as_ref().unwrap_or(modules)));
    let checked = r.program.as_ref().map(|p| {
        check(
            &json_text(p),
            SourceKind::Json,
            &CheckOptions {
                modules: Some(modules),
                lock: opts.lock,
                libraries: opts.libraries,
                revoked: opts.revoked,
                ..CheckOptions::default()
            },
        )
    });
    let mut diagnostics = r.diagnostics;
    if let Some(c) = &checked {
        diagnostics.extend(c.diagnostics.iter().cloned());
    }
    let requires_approval = !r.governance.is_empty();
    PatchCheck {
        ok: r.ok && checked.as_ref().is_some_and(|c| c.ok),
        // `r.hash ? { hash } : {}`: a hash is never the empty string.
        hash: r.hash.filter(|h| !h.is_empty()),
        diagnostics,
        governance: r.governance,
        requires_approval,
        program: r.program,
    }
}

/// A lead's sub-program, as `check_program` and `submit_program` receive it:
/// `SubprogramInput`.
#[derive(Clone, Copy, Debug)]
pub struct SubprogramInput<'a> {
    /// The program whose `plan` runs the lead.
    pub parent: &'a Value,
    /// The modules it imports.
    pub modules: Option<&'a Modules>,
    /// The workflow of `parent` whose envelope bounds the run.
    pub workflow: &'a str,
    /// The sub-program's number under its `plan`, which names the skeleton
    /// it is a patch to.
    pub number: f64,
    /// The hash of that skeleton.
    pub base: &'a str,
    /// The lead's operations.
    pub ops: &'a [PatchOp],
    /// The data class of what the lead received (`leadClasses`).
    pub lead: DataClass,
    /// What is left of the envelope now.
    pub room: &'a Room,
    /// 0.7: the version of `std.patterns` the parent's lock pins, which
    /// the check of the sub-program reads (it is given no lock); `None`: the
    /// version of the parent's language, as before.
    pub std_patterns: Option<mandate_lib::Version>,
    /// 0.7: the classes of the roles the parent's lock binds (an object from
    /// a role to its class; a role it does not name may be shown
    /// `internal`), to which the check of the sub-program, given no lock,
    /// holds what each role is shown (E1909). A question that names no role
    /// is held to the lowest class of the roles it names, so a caller names
    /// every role the parent's lock binds (the runtime does, `internal` for
    /// one the lock gives no class). `None`: no E1909, as before. Read only
    /// for a sub-program of 0.7 or later.
    pub role_classes: Option<&'a Value>,
    /// 0.7: a member the parent's lock lists who holds no role in it (the
    /// first by name), who may answer a question that names no role and may
    /// be shown `internal`, to which the check holds such a question too
    /// (E1909). `None`: every member holds a role. Read only with
    /// `role_classes`.
    pub member_without_role: Option<&'a str>,
}

/// What [`check_subprogram`] gives: `SubprogramCheck`, `{ ok, diagnostics,
/// program?, hash?, workflow? }`, and, 0.6, `{ running?, running_hash? }`
/// for a sub-program that applies a pattern and `shape?` for one whose
/// parent has `shapes`.
#[derive(Clone, Debug, PartialEq)]
pub struct SubprogramCheck {
    /// The sub-program passed every check and fits what is left of the
    /// envelope.
    pub ok: bool,
    /// Every diagnostic, in order.
    pub diagnostics: Vec<Diagnostic>,
    /// When `ok`: the sub-program as the lead wrote it.
    pub program: Option<Value>,
    /// When `ok`: its hash.
    pub hash: Option<String>,
    /// When `ok`: the name of its one workflow.
    pub workflow: Option<String>,
    /// 0.6, when `ok` and the sub-program applies a pattern: the
    /// sub-program as a run runs it, `{ ...sub, defs }` with the linked
    /// definitions of its expansion as its `defs`: its own, expanded, and
    /// all its parent sees, linked through what the parent's libraries
    /// reach: the very definitions its check read. `program` stays the
    /// sub-program as the lead wrote it, with `apply`, and `hash` its hash.
    /// `None` for a sub-program that applies none, which runs as
    /// [`subprogram_linked`] links it.
    pub running: Option<Value>,
    /// The hash of `running` ([`hash_program`]), when there is one: what a
    /// run names the stored running program by.
    pub running_hash: Option<String>,
    /// 0.6, when `ok` and the envelope has `shapes`: the shape its workflow
    /// applies (spec/library.md "`shapes`"), which the runtime journals.
    /// Rust only; none for every other parent, so the result of a parent
    /// without `shapes` is what it was.
    pub shape: Option<Shape>,
}

impl SubprogramCheck {
    /// The result as the TypeScript writes it: `{ ok, diagnostics, program?,
    /// hash?, workflow? }`, then, 0.6, `shape` and `{ running?, running_hash? }`,
    /// each when there is one.
    #[must_use]
    pub fn to_js(&self) -> JsValue {
        JsObject::new()
            .with("ok", self.ok)
            .with(
                "diagnostics",
                self.diagnostics
                    .iter()
                    .map(Diagnostic::to_js)
                    .collect::<Vec<_>>(),
            )
            .with_some("program", self.program.as_ref().map(JsValue::from))
            .with_some("hash", self.hash.as_deref())
            .with_some("workflow", self.workflow.as_deref())
            .with_some("shape", self.shape.as_ref().map(Shape::to_js))
            .with_some("running", self.running.as_ref().map(JsValue::from))
            .with_some("running_hash", self.running_hash.as_deref())
            .into()
    }

    fn refused(diagnostics: Vec<Diagnostic>) -> SubprogramCheck {
        SubprogramCheck {
            ok: false,
            diagnostics,
            program: None,
            hash: None,
            workflow: None,
            running: None,
            running_hash: None,
            shape: None,
        }
    }
}

/// The workflow `name` of `parent` when it is one with an envelope (an
/// envelope that is truthy): `Object.hasOwn(parent.defs, name) ? … : undefined`,
/// then `wf?.kind !== "workflow" || !wf.envelope`.
fn workflow_with_envelope<'a>(parent: &'a Value, name: &str) -> Option<&'a Value> {
    parent
        .get("defs")
        .and_then(Value::as_object)
        .and_then(|d| d.get(name))
        .filter(|wf| Definition::of(wf).kind() == Some(DefKind::Workflow))
        .filter(|wf| wf.get("envelope").is_some_and(Value::is_truthy))
}

/// Whether a workflow of `program` applies a pattern (0.6: a definition
/// with `apply`).
fn applies_a_pattern(program: &Value) -> bool {
    program
        .get("defs")
        .and_then(Value::as_object)
        .is_some_and(|defs| defs.iter().any(|(_, d)| d.get("apply").is_some()))
}

/// Checks a lead's sub-program and whether it fits what is left of the
/// envelope (spec/envelope.md "The sub-program", INV-15):
/// `checkSubprogram(i)`. In order: the patch applies to the skeleton of its
/// number; it defines only what a sub-program may (E1705); in 0.6, when the
/// envelope has `shapes`, its workflow applies one of them (E1710,
/// `crate::shapes`); all of `check`
/// passes, with every definition of the parent in sight and its workflow
/// under the parent's envelope; its claim fits `room` (E1706). Nothing is
/// saved and nothing runs.
///
/// # Errors
///
/// The message of the `Error` the TypeScript throws when the workflow is not
/// a workflow with an envelope.
pub fn check_subprogram(i: &SubprogramInput<'_>) -> Result<SubprogramCheck, String> {
    let Some(wf) = workflow_with_envelope(i.parent, i.workflow) else {
        return Err(format!(
            "{} is not a workflow with an envelope, so it has no sub-programs",
            i.workflow
        ));
    };
    let envelope = wf.get("envelope").cloned().unwrap_or(Value::Null);
    let parent_module = i
        .parent
        .get("module")
        .and_then(Value::as_str)
        .unwrap_or("undefined");
    let parent_language = language_of(i.parent);
    let patched = apply_ops(
        &skeleton(parent_module, i.number, parent_language),
        i.base,
        i.ops,
    );
    let Some(sub) = patched.program else {
        return Ok(SubprogramCheck::refused(patched.diagnostics));
    };
    let mut diagnostics = patched.diagnostics;
    diagnostics.extend(subprogram_shape(
        &sub,
        parent_module,
        i.number,
        parent_language,
    ));
    // 0.7: no stage and no report in what the lead wrote (E1705); those of
    // a listed shape come through its expansion, which this does not read.
    diagnostics.extend(subprogram_attention(&sub));
    if has_errors(&diagnostics) {
        return Ok(SubprogramCheck::refused(diagnostics));
    }
    let view = opened(&sub, i.parent);
    // 0.6: with `shapes`, its one workflow applies one of them, the very
    // pattern the parent lists (E1710), before anything else of it is
    // checked.
    let mut shape: Option<Shape> = None;
    if reads_0_6(i.parent)
        && let Some(shapes) = shapes_of(&envelope)
        && let (Some(parent), Some(view)) = (Program::of(i.parent), Program::of(&view))
    {
        let workflow = subprogram_workflow(&sub).unwrap_or_default();
        match subprogram_shape_of(parent, &shapes, view, &workflow) {
            Ok(s) => shape = Some(s),
            Err(d) => {
                diagnostics.push(*d);
                return Ok(SubprogramCheck::refused(diagnostics));
            }
        }
    }
    // `{ ...(i.modules ?? {}), [i.parent.module]: i.parent }`.
    let mut modules = i.modules.cloned().unwrap_or_default();
    modules.insert(parent_module, i.parent.clone());
    // 0.6: the built-in std.patterns, when the parent imports it, so that a
    // sub-program may apply its patterns (`shapes`).
    if let Some(p) = Program::of(i.parent)
        && let Some(with_std) =
            crate::library::with_builtin(p, Some(&modules), i.std_patterns.as_ref())
    {
        modules = with_std;
    }
    // 0.6: the sub-program sees what its parent sees, the modules of its
    // parent's libraries linked through what they reach (a connector's
    // types among them), which the check is handed as modules.
    let reach = reads_0_6(i.parent).then(|| reach_of_modules(&modules));
    let claim = {
        let mut c = Map::new();
        c.insert("envelope", envelope.clone());
        c.insert("lead", i.lead.as_str());
        Value::Object(c)
    };
    // 0.7: the one pass gives the sub-program's attention bound too, which
    // its admission reserves of the run's `asks`.
    let mut typing = crate::statics::Typing::default();
    // 0.7: the classes of the parent's lock, as a lock that holds them
    // alone, and the member who holds no role as its one member (E1909).
    let caps = i.role_classes.map(|rc| {
        let mut m = Map::new();
        m.insert("role_classes", rc.clone());
        if let Some(member) = i.member_without_role {
            let mut members = Map::new();
            members.insert(member, Value::Object(Map::new()));
            m.insert("members", Value::Object(members));
        }
        Value::Object(m)
    });
    let checked = crate::check::check_capped(
        &json_text(&view),
        SourceKind::Json,
        &CheckOptions {
            lock: None,
            modules: Some(&modules),
            claim: Some(&claim),
            reach: reach.as_ref(),
            // 0.6: the running program, for a sub-program that applies a
            // pattern; for any other it would be built and dropped.
            linked: reach.is_some() && applies_a_pattern(&sub),
            ..CheckOptions::default()
        },
        Some(&mut typing),
        caps.as_ref().map(crate::lock::Lock::of),
    );
    // A name the sub-program defines and its parent already has is
    // reported once, at the definition the lead wrote.
    let mut collided: Vec<String> = Vec::new();
    for d in checked.diagnostics {
        let name = if d.code == "MDT-E0121" {
            d.facts
                .as_ref()
                .and_then(|f| f.get("name"))
                .and_then(JsValue::as_str)
                .map(str::to_owned)
        } else {
            None
        };
        match name {
            None => diagnostics.push(d),
            Some(name) if !collided.contains(&name) => {
                let mut d = d;
                // `{ ...d, at: { path: ptr("defs", name) } }`.
                d.at = Location::path(ptr(&[&"defs", &name]));
                collided.push(name);
                diagnostics.push(d);
            }
            Some(_) => {}
        }
    }
    // 0.6: a workflow that applies a pattern has the shape of its
    // expansion: the pattern's run parameters are its parameters (E1705).
    if let Some(expanded) = &checked.expanded {
        let mut shaped = sub.as_object().cloned().unwrap_or_default();
        if let Some(defs) = expanded.get("defs") {
            shaped.insert("defs", defs.clone());
        }
        let applied: Vec<&str> = sub
            .get("defs")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(Map::iter)
            .filter(|(_, d)| d.get("apply").is_some())
            .map(|(n, _)| n)
            .collect();
        for mut d in subprogram_shape(
            &Value::Object(shaped),
            parent_module,
            i.number,
            parent_language,
        ) {
            let at = d.at.path.clone().unwrap_or_default();
            if let Some(w) = applied
                .iter()
                .find(|w| at.starts_with(&format!("{}/", ptr(&[&"defs", w]))))
            {
                d.at = Location::path(format!("{}/apply", ptr(&[&"defs", w])));
                diagnostics.push(d);
            }
        }
    }
    // `subprogramWorkflow(sub)!`: the shape check passed, so there is one.
    let workflow = subprogram_workflow(&sub).unwrap_or_default();
    if !has_errors(&diagnostics) {
        // The envelope is read in its parent's language, the sub-program in its own.
        let parent_defs = Program::of(i.parent).map(|p| link(p, i.modules).defs);
        let held = parent_defs
            .as_ref()
            .map(|defs| {
                envelope
                    .get("caps")
                    .and_then(Value::as_array)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(mandate_ir::Expr::of)
                    .flat_map(|c| {
                        caps_of(
                            defs,
                            c,
                            CapOptions {
                                language: parent_language,
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(view_program) = Program::of(&view) {
            let defs = link_reaching(view_program, Some(&modules), reach.as_ref()).defs;
            // 0.7: what its admission reserves of the run's `asks`.
            let v0_7 = view_program
                .language()
                .is_some_and(|l| l.at_least(mandate_ir::Language::V0_7));
            let asks = typing
                .bounds
                .iter()
                .find(|b| v0_7 && b.workflow == workflow)
                .map(|b| crate::subprogram::AsksClaim {
                    declared: b.declared,
                    total: b.asks.total,
                });
            diagnostics.extend(containment(
                &defs,
                &workflow,
                &held,
                i.room,
                CapOptions {
                    language: view_program.language(),
                },
                asks,
            ));
        }
    }
    if has_errors(&diagnostics) {
        return Ok(SubprogramCheck::refused(diagnostics));
    }
    let hash = hash_program(&sub).program;
    // 0.6: a sub-program that applies a pattern runs as its expansion, with
    // the definitions its check read; any other as it is written.
    let running = checked
        .expanded
        .as_ref()
        .and(checked.linked.as_ref())
        .map(|linked| {
            let mut out = sub.as_object().cloned().unwrap_or_default();
            if let Some(defs) = linked.get("defs") {
                out.insert("defs", defs.clone());
            }
            Value::Object(out)
        });
    let running_hash = running.as_ref().map(|r| hash_program(r).program);
    Ok(SubprogramCheck {
        ok: true,
        diagnostics,
        program: Some(sub),
        hash: Some(hash),
        workflow: Some(workflow),
        running,
        running_hash,
        shape,
    })
}

/// An amendment of an envelope, as `request_amendment` receives it:
/// `AmendmentInput`.
#[derive(Clone, Copy, Debug)]
pub struct AmendmentInput<'a> {
    /// The run's program as it is now.
    pub parent: &'a Value,
    /// The modules it imports.
    pub modules: Option<&'a Modules>,
    /// The workflow of `parent` whose envelope the amendment replaces.
    pub workflow: &'a str,
    /// The new envelope, as IR: a lead's writing, any JSON value, or none.
    pub envelope: Option<&'a Value>,
    /// 0.7: the version of `std.patterns` the program's lock pins, which
    /// the check of the amended program reads (it is given no lock); `None`:
    /// the version of its language, as before.
    pub std_patterns: Option<mandate_lib::Version>,
}

/// What [`check_amendment`] gives: `AmendmentCheck`, `{ ok, diagnostics,
/// program?, hash? }`.
#[derive(Clone, Debug, PartialEq)]
pub struct AmendmentCheck {
    /// The program with the new envelope passes every check, and the new
    /// envelope takes nothing away.
    pub ok: bool,
    /// Every diagnostic, in order.
    pub diagnostics: Vec<Diagnostic>,
    /// When `ok`: the program with the new envelope, as loaded.
    pub program: Option<Value>,
    /// When `ok`: its hash.
    pub hash: Option<String>,
}

impl AmendmentCheck {
    /// The result as the TypeScript writes it: `{ ok, diagnostics, program?,
    /// hash? }`.
    #[must_use]
    pub fn to_js(&self) -> JsValue {
        JsObject::new()
            .with("ok", self.ok)
            .with(
                "diagnostics",
                self.diagnostics
                    .iter()
                    .map(Diagnostic::to_js)
                    .collect::<Vec<_>>(),
            )
            .with_some("program", self.program.as_ref().map(JsValue::from))
            .with_some("hash", self.hash.as_deref())
            .into()
    }

    fn refused(diagnostics: Vec<Diagnostic>) -> AmendmentCheck {
        AmendmentCheck {
            ok: false,
            diagnostics,
            program: None,
            hash: None,
        }
    }
}

/// Checks an amendment (spec/envelope.md "Amendments", N04): the run's
/// program with `envelope` in place of its workflow's own, and nothing else
/// changed: `checkAmendment(i)`. All of `check` passes on it, and the new
/// envelope only widens the old one (E1709). Nothing is saved and nothing
/// runs.
///
/// # Errors
///
/// The message of the `Error` the TypeScript throws when the workflow is not
/// a workflow with an envelope.
pub fn check_amendment(i: &AmendmentInput<'_>) -> Result<AmendmentCheck, String> {
    let Some(wf) = workflow_with_envelope(i.parent, i.workflow) else {
        return Err(format!(
            "{} is not a workflow with an envelope, so it has none to amend",
            i.workflow
        ));
    };
    let at = format!("{}/envelope", ptr(&[&"defs", &i.workflow]));
    // `!i.envelope || typeof i.envelope !== "object" || Array.isArray(i.envelope)`:
    // only an object is one.
    let Some(envelope) = i.envelope.filter(|e| matches!(e, Value::Object(_))) else {
        return Ok(AmendmentCheck::refused(vec![Diagnostic::new(
            "E1701",
            format!(
                "An amendment gives {}'s new envelope, with its owner, its caps and its budget.",
                i.workflow
            ),
            Location::path(at),
            Some(JsObject::new().with(
                "missing",
                vec![
                    JsValue::from("owner"),
                    JsValue::from("caps"),
                    JsValue::from("budget"),
                ],
            )),
        )]));
    };
    // `{ ...i.parent, defs: { ...i.parent.defs, [i.workflow]: { ...wf, envelope: i.envelope } } }`:
    // each member that is there keeps its place.
    let amended = {
        let mut workflow = wf.as_object().cloned().unwrap_or_default();
        workflow.insert("envelope", envelope.clone());
        let mut defs = i
            .parent
            .get("defs")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        defs.insert(i.workflow, Value::Object(workflow));
        let mut program = i.parent.as_object().cloned().unwrap_or_default();
        program.insert("defs", Value::Object(defs));
        Value::Object(program)
    };
    // 0.6: the program's library modules, handed as modules, linked through
    // what they reach, as its own check links them.
    // The built-in std.patterns too, when the program imports it.
    let with_std = Program::of(i.parent)
        .and_then(|p| crate::library::with_builtin(p, i.modules, i.std_patterns.as_ref()));
    let modules = with_std.as_ref().or(i.modules);
    let reach = modules
        .filter(|_| reads_0_6(i.parent))
        .map(reach_of_modules);
    let checked = check(
        &json_text(&amended),
        SourceKind::Json,
        &CheckOptions {
            modules,
            reach: reach.as_ref(),
            ..CheckOptions::default()
        },
    );
    let mut diagnostics = checked.diagnostics.clone();
    // `checked.program?.defs[i.workflow]`.
    let now = checked
        .program
        .as_ref()
        .and_then(|p| p.get("defs"))
        .and_then(|d| d.get(i.workflow))
        .filter(|d| Definition::of(d).kind() == Some(DefKind::Workflow))
        .and_then(|d| d.get("envelope"))
        .filter(|e| e.is_truthy());
    if checked.ok
        && let (Some(program), Some(now), Some(before)) =
            (checked.program.as_ref(), now, wf.get("envelope"))
        && let Some(view) = Program::of(program)
    {
        let defs = link(view, i.modules).defs;
        diagnostics.extend(narrowings(
            &defs,
            i.workflow,
            before,
            now,
            CapOptions {
                language: view.language(),
            },
        ));
    }
    match (checked.program, checked.hashes) {
        (Some(program), Some(hashes)) if !has_errors(&diagnostics) => Ok(AmendmentCheck {
            ok: true,
            diagnostics,
            program: Some(program),
            hash: Some(hashes.program),
        }),
        _ => Ok(AmendmentCheck::refused(diagnostics)),
    }
}

/// Whether `program` is of language 0.6 or later.
fn reads_0_6(program: &Value) -> bool {
    language_of(program).is_some_and(|l| l.at_least(mandate_ir::Language::V0_6))
}

/// An admitted sub-program as the interpreter runs it: its own definitions
/// and all its parent sees. Never hashed: `subprogramLinked(sub, parent,
/// modules)`, `{ ...sub, defs: link(view, { ...modules, [parent.module]:
/// parent }).defs }`.
#[must_use]
pub fn subprogram_linked(sub: &Value, parent: &Value, modules: Option<&Modules>) -> Value {
    subprogram_linked_pinned(sub, parent, modules, None)
}

/// [`subprogram_linked`] whose parent reads `std.patterns` at the version
/// `std_patterns` (0.7: the version the parent's lock pins); `None` is
/// [`subprogram_linked`]'s answer.
#[must_use]
pub fn subprogram_linked_pinned(
    sub: &Value,
    parent: &Value,
    modules: Option<&Modules>,
    std_patterns: Option<&mandate_lib::Version>,
) -> Value {
    let view = opened(sub, parent);
    let mut all = modules.cloned().unwrap_or_default();
    all.insert(
        parent
            .get("module")
            .and_then(Value::as_str)
            .unwrap_or("undefined"),
        parent.clone(),
    );
    if let Some(p) = Program::of(parent)
        && let Some(with_std) = crate::library::with_builtin(p, Some(&all), std_patterns)
    {
        all = with_std;
    }
    // 0.6: what the parent's library modules reach is linked too, as the
    // sub-program's check links it.
    let reach = reads_0_6(parent).then(|| reach_of_modules(&all));
    let defs = Program::of(&view)
        .map(|p| link_reaching(p, Some(&all), reach.as_ref()).defs)
        .unwrap_or_default();
    let mut out = sub.as_object().cloned().unwrap_or_default();
    out.insert("defs", Value::Object(defs));
    Value::Object(out)
}
