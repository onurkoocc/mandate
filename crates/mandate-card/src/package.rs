use std::collections::BTreeMap;

use mandate_lang::adapter::{Adapter, Effect, Operation};
use mandate_lang::binding::{Binding, Needs, model_steps};
use mandate_lang::canonical::digest;
use mandate_lang::ir::{
    CapabilityKind, Class, DefinitionKind, Expr, ExprKind, Feature, Method, Place, Program,
    StepKind, Workflow,
};
use mandate_lang::lock::Portable;
use mandate_lang::{library, print, print_expr, print_type, program_digest, read_ir};
use mandate_runtime::Json;

use crate::question::limit;
use crate::text::Lines;
use crate::walk;
use crate::words::Words;

pub(crate) struct Given<'a> {
    pub(crate) package: &'a Json,
    pub(crate) program: &'a Json,
    pub(crate) binding: &'a Json,
    pub(crate) manifests: &'a [Json],
    pub(crate) mode: &'a str,
}

fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    match json {
        Json::Object(members) => members.get(name).unwrap_or(&Json::Null),
        _ => &Json::Null,
    }
}

fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    match get(json, name) {
        Json::Text(text) => text,
        _ => "",
    }
}

fn number(json: &Json, name: &str) -> u64 {
    match get(json, name) {
        Json::Number(n) => n.parse().unwrap_or_default(),
        _ => 0,
    }
}

fn members<'j>(json: &'j Json, name: &str) -> impl Iterator<Item = (&'j str, &'j Json)> {
    let members = match get(json, name) {
        Json::Object(members) => Some(members),
        _ => None,
    };
    let members = members.into_iter().flatten();
    members.map(|(name, value)| (name.as_str(), value))
}

struct Question<'p> {
    role: &'p str,
    times: u64,
    text: String,
}

struct File<'p> {
    adapter: &'static str,
    operation: &'p str,
    output: &'p str,
    name: String,
}

/// What a model is told and given.
struct Told<'p> {
    /// The name of its step, when the step is nothing else.
    step: Option<&'p str>,
    prompt: String,
    give: String,
}

/// What stands in the workflow.
#[derive(Default)]
struct Found<'p> {
    questions: Vec<Question<'p>>,
    files: Vec<File<'p>>,
    told: Vec<Told<'p>>,
    stops: Vec<String>,
}

struct Reader<'p> {
    program: &'p Program,
    workflow: &'p Workflow,
}

impl<'p> Reader<'p> {
    fn label(&self, name: &'p str) -> &'p str {
        match self.program.defs.get(name).map(|d| &d.kind) {
            Some(
                DefinitionKind::Role { label }
                | DefinitionKind::Input { label, .. }
                | DefinitionKind::Output { label },
            ) => label,
            _ => name,
        }
    }

    fn found(&self) -> Found<'p> {
        let mut found = Found::default();
        let mut steps: Vec<(&Expr, &str)> = Vec::new();
        walk::steps(&self.workflow.body, &mut |step| {
            if let StepKind::Let { name, value } = &step.kind {
                steps.push((value, name));
            }
        });
        walk::body(&self.workflow.body, &mut |e| match &e.kind {
            ExprKind::Verify { against, .. } => self.verify(against, &mut found),
            ExprKind::Stop { reason } => found.stops.push(print_expr(reason)),
            ExprKind::Call { name, args, named } => match name.as_str() {
                "ask" | "ask_each" => {
                    let times = match named.get("max").map(|e| &e.kind) {
                        Some(ExprKind::Int(n)) => *n,
                        _ => 1,
                    };
                    found.questions.push(Question {
                        role: self.label(name_of(named.get("role"))),
                        times,
                        text: said(named.get("question")),
                    });
                }
                "infer_each" => {
                    let mut steps = steps.iter();
                    found.told.push(Told {
                        step: steps
                            .find(|(value, _)| std::ptr::eq(*value, e))
                            .map(|(_, name)| *name),
                        prompt: said(named.get("prompt")),
                        give: said(named.get("give")),
                    });
                }
                name if library::writes(name) => found.files.push(File {
                    adapter: library::owner(name).unwrap_or_default(),
                    operation: name,
                    output: self.label(name_of(args.first().or(named.get("output")))),
                    name: said(args.get(1).or(named.get("name"))),
                }),
                _ => {}
            },
            _ => {}
        });
        walk::steps(&self.workflow.body, &mut |step| {
            if let StepKind::StopIf { reason, .. } = &step.kind {
                found.stops.push(print_expr(reason));
            }
        });
        found
    }

    fn verify(&self, contract: &str, found: &mut Found<'p>) {
        let contract = self.program.defs.get(contract).map(|d| &d.kind);
        let Some(DefinitionKind::Contract { accept, .. }) = contract else {
            return;
        };
        for criterion in accept {
            if let Method::Human { role } = &criterion.by {
                found.questions.push(Question {
                    role: self.label(&role.name),
                    times: 1,
                    text: criterion.label.clone(),
                });
            }
        }
    }
}

fn name_of(e: Option<&Expr>) -> &str {
    match e.map(|e| &e.kind) {
        Some(ExprKind::Name(name)) => name,
        _ => "",
    }
}

/// A text as it is, and anything else as the program writes it.
fn said(e: Option<&Expr>) -> String {
    match e.map(|e| &e.kind) {
        Some(ExprKind::Text(text)) => text.clone(),
        Some(ExprKind::Lambda { body, .. }) => said(Some(body)),
        Some(_) => e.map(print_expr).unwrap_or_default(),
        None => String::new(),
    }
}

/// The manifest of each adapter that the package pins.
fn adapters(given: &Given<'_>) -> Option<Vec<Adapter>> {
    let known: Vec<Adapter> = given
        .manifests
        .iter()
        .map(|manifest| Adapter::read(manifest).ok())
        .collect::<Option<_>>()?;
    let mut all = Vec::new();
    for (name, pin) in members(given.package, "adapters") {
        let mut known = known.iter();
        let pinned = text(pin, "manifest");
        let version = text(pin, "version");
        let adapter = known.find(|one| {
            one.name == name && one.version == version && one.digest.as_str() == pinned
        })?;
        all.push(adapter.clone());
    }
    Some(all)
}

const PACKAGE: &str = "mandate/package/1.0";

/// Whether the documents are those of this program and keep every rule of
/// `spec/v1/lock.md`. With a member that breaks one, or that this release does
/// not know, nobody could see all of what is signed (DEC-67).
fn is_whole(given: &Given<'_>, program: &Program, adapters: &[Adapter]) -> bool {
    let Json::Object(pins) = given.package else {
        return false;
    };
    let mut pins = pins.clone();
    pins.remove("program");
    for (name, value) in [
        ("format", Json::Text("mandate/portable/1.0".to_owned())),
        ("lineage", Json::Null),
        ("signatures", Json::List(Vec::new())),
    ] {
        pins.insert(name.to_owned(), value);
    }
    let Ok(pins) = Portable::read(&Json::Object(pins)) else {
        return false;
    };
    let package = pins.package_digest(&program_digest(program));
    let is_role = |kind: &DefinitionKind| matches!(kind, DefinitionKind::Role { .. });
    let roles = program.defs.iter().filter(|(_, one)| is_role(&one.kind));
    let secrets = adapters.iter().filter(|one| !one.secrets.is_empty());
    let needs = Needs {
        model: program.features.contains(&Feature::Infer),
        steps: model_steps(program),
        roles: roles.map(|(name, _)| name.clone()).collect(),
        secrets: secrets
            .map(|one| (one.name.clone(), one.secrets.clone()))
            .collect(),
        package,
    };
    needs.package == digest(PACKAGE, given.package) && Binding::read(given.binding, &needs).is_ok()
}

pub(crate) fn card(given: &Given<'_>, words: &Words) -> Option<String> {
    let program = read_ir(given.program.to_canonical().as_bytes()).ok()?;
    let mut workflows = program.defs.iter();
    let (name, workflow) = workflows.find_map(|(name, d)| match &d.kind {
        DefinitionKind::Workflow(workflow) => Some((name, workflow)),
        _ => None,
    })?;
    let reader = Reader {
        program: &program,
        workflow,
    };
    let adapters = adapters(given)?;
    if !is_whole(given, &program, &adapters) {
        return None;
    }
    let found = reader.found();
    let owner = reader.label(&workflow.owner.name);
    let mode = match given.mode {
        "supervised" => words.package_supervised,
        "live" => words.package_live,
        _ => return None,
    };
    let mut out = Lines::new(words);
    out.put(0, words.package_title, &[owner, name]);
    out.put(
        0,
        words.package_module,
        &[&program.module, &program.version],
    );
    out.put(0, mode, &[]);
    let asked = found
        .files
        .iter()
        .filter(|file| is_asked(file, given, &adapters));
    let asked = asked.count();
    places(&mut out, &reader, &found, asked);
    programs(&mut out, given, &adapters);
    models(&mut out, given, &reader, &found);
    limits(&mut out, &reader);
    questions(&mut out, given, &reader, &found, &adapters, asked);
    rules(&mut out, &reader, &found);
    protection(&mut out, given);
    people(&mut out, given, &reader, owner);
    out.part(words.program, &[]);
    for line in print(&program).trim_end().split('\n') {
        out.line(1, line);
    }
    out.part(words.identity, &[]);
    for (name, pin) in members(given.package, "libraries") {
        let with = [name, text(pin, "version"), text(pin, "digest")];
        out.put(1, words.package_library, &with);
    }
    out.put(1, words.package_isolation, &[]);
    out.put(1, words.package_id, &[text(given.binding, "package")]);
    let binding = digest("mandate/binding/1.0", given.binding);
    out.put(1, words.binding_id, &[binding.as_str()]);
    out.put(0, words.approve_note, &[]);
    Some(out.finish())
}

fn class(class: Class, words: &Words) -> &'static str {
    match class {
        Class::Public => words.public,
        Class::Internal => words.internal,
        Class::Confidential => words.confidential,
        Class::Restricted => words.restricted,
    }
}

fn places(out: &mut Lines<'_>, reader: &Reader<'_>, found: &Found<'_>, asked: usize) {
    let words = out.words;
    if !reader.workflow.params.is_empty() {
        out.part(words.given, &[]);
        for param in &reader.workflow.params {
            out.put(1, words.labelled, &[&param.name, &print_type(&param.ty)]);
        }
    }
    out.part(words.reads, &[]);
    let mut reads = false;
    for cap in &reader.workflow.caps {
        let CapabilityKind::Read { place } = &cap.kind else {
            continue;
        };
        let definition = reader.program.defs.get(place).map(|d| &d.kind);
        if let Some(DefinitionKind::Input {
            place,
            label,
            class: of,
        }) = definition
        {
            let word = match place {
                Place::File => words.reads_file,
                Place::Folder => words.reads_folder,
            };
            out.put(1, word, &[label, class(*of, words)]);
            reads = true;
        }
    }
    if !reads {
        out.put(1, words.reads_nothing, &[]);
    }
    out.part(words.writes, &[]);
    for file in &found.files {
        out.put(1, words.writes_one, &[file.output, &file.name]);
    }
    if found.files.is_empty() {
        out.put(1, words.writes_nothing, &[]);
    } else {
        out.put(1, words.writes_new, &[]);
        if asked < found.files.len() {
            out.put(1, words.writes_silent, &[]);
        }
    }
}

fn operation<'a>(file: &File<'_>, adapters: &'a [Adapter]) -> Option<&'a Operation> {
    let adapter = adapters.iter().find(|one| one.name == file.adapter)?;
    adapter.operations.get(file.operation)
}

/// Whether a person approves a file before it is written.
fn is_asked(file: &File<'_>, given: &Given<'_>, adapters: &[Adapter]) -> bool {
    given.mode == "supervised"
        || operation(file, adapters).is_none_or(|one| one.effect == Effect::Irreversible)
}

fn programs(out: &mut Lines<'_>, given: &Given<'_>, adapters: &[Adapter]) {
    let words = out.words;
    if adapters.is_empty() {
        return;
    }
    out.part(words.adapters, &[]);
    for adapter in adapters {
        let with = [&*adapter.name, &*adapter.version, adapter.digest.as_str()];
        out.put(1, words.adapter, &with);
        for to in &adapter.destinations {
            out.put(
                2,
                words.adapter_sends,
                &[&to.company, &to.country, &to.host],
            );
        }
        if adapter.destinations.is_empty() {
            out.put(2, words.adapter_local, &[]);
        }
        for (name, operation) in &adapter.operations {
            if operation.effect == Effect::Irreversible {
                out.put(2, words.adapter_final, &[name]);
            }
        }
        for (name, entry) in members(get(given.binding, "secrets"), &adapter.name) {
            if let Json::Text(entry) = entry {
                out.put(2, words.adapter_secret, &[entry, name]);
            }
        }
    }
}

/// One model: who it is, how it is asked and where the data goes.
fn model(out: &mut Lines<'_>, indent: usize, model: &Json) {
    let words = out.words;
    let provider = text(model, "provider");
    let is_recorded = provider == "recorded";
    if is_recorded {
        out.put(indent, words.model_recorded, &[text(model, "revision")]);
    }
    let with = ["model", "provider", "endpoint"].map(|name| text(model, name));
    out.put(indent, words.model_name, &with);
    match text(model, "revision") {
        _ if is_recorded => {}
        "" => out.put(indent, words.model_no_revision, &[]),
        revision => out.put(indent, words.model_revision, &[revision]),
    }
    match text(model, "effort") {
        "" => out.put(indent, words.model_usual_effort, &[]),
        effort => out.put(indent, words.model_effort, &[effort]),
    }
    let most = number(model, "max_output_tokens").to_string();
    out.put(indent, words.model_length, &[&most]);
    if let Json::Text(secret) = get(model, "secret") {
        out.put(indent, words.model_secret, &[secret]);
    }
    let to = get(model, "destination");
    let company = text(to, "company");
    if to != &Json::Null {
        out.put(indent, words.model_sends, &[company, text(to, "country")]);
        let places = if provider == "anthropic" {
            words.model_global
        } else {
            words.model_places
        };
        out.put(indent, places, &[company]);
    }
    if is_recorded {
        return;
    }
    if to == &Json::Null && provider == "ollama" {
        return out.put(indent, words.model_ollama, &[]);
    }
    if to == &Json::Null {
        out.put(indent, words.model_unproven, &[]);
    }
    out.put(indent, words.model_before, &[]);
}

fn models(out: &mut Lines<'_>, given: &Given<'_>, reader: &Reader<'_>, found: &Found<'_>) {
    let words = out.words;
    let usual = get(given.binding, "model");
    if usual == &Json::Null {
        return;
    }
    out.part(words.model, &[]);
    for cap in &reader.workflow.caps {
        if let CapabilityKind::Infer { max_class } = &cap.kind {
            out.put(1, words.model_class, &[class(*max_class, words)]);
        }
    }
    let own: Vec<_> = members(given.binding, "models_by_step").collect();
    let is_own = |told: &Told<'_>| own.iter().any(|(step, _)| told.step == Some(*step));
    let told = |out: &mut Lines<'_>, indent: usize, told: &Told<'_>| {
        out.put(indent, words.model_told, &[&told.prompt]);
        out.put(indent, words.model_given, &[&told.give]);
    };
    model(out, 1, usual);
    for one in found.told.iter().filter(|one| !is_own(one)) {
        told(out, 1, one);
    }
    for (step, its) in &own {
        out.put(1, words.model_step, &[step]);
        model(out, 2, its);
        for one in found.told.iter().filter(|one| one.step == Some(*step)) {
            told(out, 2, one);
        }
    }
}

fn limits(out: &mut Lines<'_>, reader: &Reader<'_>) {
    let words = out.words;
    let budget = &reader.workflow.budget;
    out.part(words.limits, &[]);
    let minutes = budget.time_minutes.to_string();
    out.put(1, words.limit, &[words.minutes, &minutes]);
    for (name, count) in [("tokens", budget.tokens), ("asks", budget.asks)] {
        if let Some(count) = count {
            let count = count.to_string();
            out.put(1, words.limit, &[limit(name, words), &count]);
        }
    }
    if let Some(spend) = &budget.spend {
        let amount = format!("{} {}", spend.amount, spend.currency);
        out.put(1, words.limit, &[words.spend, &amount]);
        if spend.currency == "TRY" {
            out.put(1, words.spend_estimate, &[]);
        }
    }
}

fn questions(
    out: &mut Lines<'_>,
    given: &Given<'_>,
    reader: &Reader<'_>,
    found: &Found<'_>,
    adapters: &[Adapter],
    approved: usize,
) {
    let words = out.words;
    let owner = reader.label(&reader.workflow.owner.name);
    let times = found.questions.iter().map(|q| q.times);
    let planned = times.fold(0_u64, u64::saturating_add);
    out.part(words.questions, &[]);
    match reader.workflow.budget.asks {
        None => out.put(1, words.questions_none, &[]),
        Some(1) => out.put(1, words.questions_one, &[&planned.to_string()]),
        Some(n) => {
            let with = [&*n.to_string(), &*planned.to_string()];
            out.put(1, words.questions_many, &with);
        }
    }
    for q in &found.questions {
        out.put(2, words.question, &[q.role, &q.times.to_string(), &q.text]);
    }
    match reader.workflow.budget.asks {
        None => out.put(1, words.questions_no_limit, &[]),
        Some(_) => out.put(1, words.questions_rest, &[]),
    }
    let is_silent =
        |file: &File<'_>| operation(file, adapters).is_none_or(|one| one.reconcile.is_none());
    let assurance = get(given.package, "assurance");
    let rows = number(assurance, "sample_rows").to_string();
    let count = approved.to_string();
    let beside: [(bool, &str, &[&str]); 4] = [
        (approved > 0, words.beside_files, &[owner, &count]),
        (
            found.files.iter().any(is_silent),
            words.beside_unknown,
            &[owner],
        ),
        (rows != "0", words.beside_sample, &[owner, &rows]),
        (approved > 0, words.beside_again, &[]),
    ];
    if beside.iter().any(|(is, _, _)| *is) {
        out.put(1, words.beside, &[]);
    }
    for (_, word, with) in beside.iter().filter(|(is, _, _)| *is) {
        out.put(2, word, with);
    }
}

fn rules(out: &mut Lines<'_>, reader: &Reader<'_>, found: &Found<'_>) {
    let words = out.words;
    let mut lines = Vec::new();
    for definition in reader.program.defs.values() {
        let DefinitionKind::Contract { accept, .. } = &definition.kind else {
            continue;
        };
        for one in accept {
            lines.push(match &one.by {
                Method::Static { test } => (words.by_rule, &one.label, print_expr(test)),
                Method::Human { role } => (
                    words.by_person,
                    &one.label,
                    reader.label(&role.name).to_owned(),
                ),
            });
        }
    }
    if !lines.is_empty() {
        out.part(words.criteria, &[]);
        for (word, label, how) in lines {
            out.put(1, word, &[label, &how]);
        }
    }
    let mut ignored = Vec::new();
    walk::steps(&reader.workflow.body, &mut |step| {
        if let StepKind::Ignore { value, reason } = &step.kind {
            ignored.push((print_expr(value), reason));
        }
    });
    if !ignored.is_empty() {
        out.part(words.ignored, &[]);
        for (value, reason) in ignored {
            out.put(1, words.labelled, &[&value, reason]);
        }
    }
    if !found.stops.is_empty() {
        out.part(words.stops, &[]);
        for reason in &found.stops {
            out.line(1, reason);
        }
    }
}

fn protection(out: &mut Lines<'_>, given: &Given<'_>) {
    let words = out.words;
    let assurance = get(given.package, "assurance");
    out.part(words.protection, &[]);
    let count = |name: &str| number(assurance, name).to_string();
    out.put(1, words.protect_runs, &[&count("supervised_runs")]);
    out.put(1, words.protect_rows, &[&count("sample_rows")]);
    let word = match text(assurance, "retest") {
        "auto" => words.protect_auto,
        _ => words.protect_stop,
    };
    out.put(1, word, &[]);
}

fn people(out: &mut Lines<'_>, given: &Given<'_>, reader: &Reader<'_>, owner: &str) {
    let words = out.words;
    out.part(words.people, &[]);
    let roles: BTreeMap<&str, &Json> = members(given.binding, "roles").collect();
    for (name, definition) in &reader.program.defs {
        let DefinitionKind::Role { label } = &definition.kind else {
            continue;
        };
        if let Some(Json::List(keys)) = roles.get(name.as_str()) {
            for key in keys {
                if let Json::Text(key) = key {
                    out.put(1, words.person, &[label, name, key]);
                }
            }
        }
    }
    let of = &reader.workflow.owner.name;
    out.put(1, words.owner, &[owner, of]);
}
