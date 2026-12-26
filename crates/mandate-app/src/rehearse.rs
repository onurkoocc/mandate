//! A finished month done again by a program, and how the result lies beside
//! the table that people made of it. The run is a process of its own, which is
//! told nothing of that table. This one reads the table first, only to see that
//! no input is a copy of it, and compares it after the run ended.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use mandate_host::files::{Frozen, Store};
use mandate_lang::canonical::Digest;
use mandate_lang::lock::Package;
use mandate_ledger::Tx;
use mandate_rehearse::{
    Aspect, Changes, Comparison, File, Kept, Map, RehearseFault, Sample, changes, compare,
};
use mandate_runtime::Json;

use crate::core;
use crate::json::{NULL, as_text, get, int, list, members, number, object, text, word};
use crate::months::{
    About, Month, Standing, asked_of, hex_of, id_of, is_real, kept_of, model_names, taken,
};
use crate::program::{load, places};
use crate::say::{Fail, code, harmless, harmless_name, quoted};
use crate::session::{Order, Session, absolute, read_answers};
use crate::terminal::{choose, listen, person, show, tell};

/// The argument that makes this program the run of a rehearsal.
pub const REHEARSAL: &str = "run-of-a-rehearsal";

/// What a person asks for.
#[derive(Clone)]
pub(crate) struct Wish<'w> {
    pub(crate) program: &'w str,
    pub(crate) key: Option<&'w str>,
    pub(crate) map: Option<&'w str>,
    pub(crate) input: Option<Json>,
    pub(crate) paths: BTreeMap<String, PathBuf>,
    pub(crate) answers: Option<&'w str>,
    pub(crate) output: Option<&'w str>,
    pub(crate) run: Option<&'w str>,
    /// Whether a person sits in front of it. Nobody else sees a difference.
    pub(crate) is_person: bool,
}

impl Wish<'_> {
    /// The command that rehearses the program, on a line of its own.
    fn alone(&self) -> String {
        format!("\n  mandate rehearse {}\n", quoted(self.program))
    }

    /// The command that lays a run beside the same month, on a line of its own.
    fn with_run(&self, run: &str) -> String {
        self.with_output(run, self.output)
    }

    fn with_output(&self, run: &str, output: Option<&str>) -> String {
        let mut told = format!("\n  mandate rehearse {} --run {run}", quoted(self.program));
        let named = [("key", self.key), ("map", self.map), ("output", output)];
        for (option, value) in named {
            if let Some(value) = value {
                let _ = write!(told, " --{option} {}", quoted(value));
            }
        }
        told.push('\n');
        told
    }

    fn again(&self, fresh: &Fresh) -> String {
        let month = fresh.month.as_ref();
        let month = month.map_or("The month".to_owned(), |month| {
            format!("Month {}", month.id)
        });
        match &fresh.run {
            Some(run) => format!(
                "{month} is not read yet. Its run {run} has succeeded and is kept. To see it again, do not run the month again, but lay the run beside your table. That asks no model and counts as another attempt:{}",
                self.with_run(run)
            ),
            None => format!(
                "{month} is not read yet. Its result is kept, and is shown again without asking a model for it:{}",
                self.alone()
            ),
        }
    }
}

/// What a rehearsal came to.
pub(crate) struct Came {
    pub(crate) code: u8,
    pub(crate) told: String,
    pub(crate) json: Json,
}

/// A run that ended well, as the ledger has it.
struct Ran {
    run: String,
    package: String,
    module: String,
    asked: Json,
    input: Json,
    taken: BTreeMap<String, Json>,
    /// The files that it wrote or would have written.
    files: Vec<Written>,
}

/// The three files of a comparison.
struct Files {
    map: Vec<u8>,
    key: (String, Vec<u8>),
    result: (String, Vec<u8>),
}

/// A comparison that waits to be shown.
struct Fresh {
    /// The run, when it is known: a sample does not name it.
    run: Option<String>,
    /// Where it is kept, unless the inputs are gone.
    month: Option<Month>,
    sample: Sample,
    files: Files,
    comparison: Comparison,
    changes: Option<Result<Changes, RehearseFault>>,
}

/// A file that a run wrote: the output, the name and the bytes.
type Written = (String, String, Vec<u8>);

/// What became of one month.
enum Turn {
    Fresh(Box<Fresh>),
    /// The run stands still until somebody does something.
    Waits {
        run: String,
        needs: String,
    },
}

fn plural(n: &str, one: &str) -> String {
    if n == "1" {
        format!("{n} {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The numbers of a comparison in words, which quote nothing of the tables.
pub(crate) fn numbers_told(numbers: &Json) -> String {
    let of = |name: &str| match get(numbers, name) {
        Json::Number(n) => n.clone(),
        _ => "0".to_owned(),
    };
    let mut told = format!(
        "  {}, {} in all, {} missing or there twice, {} could not be compared.\n  {} in your table. It leaves {} to a person, and the result leaves {} of these to a person too. It leaves {} to a person needlessly.\n",
        plural(&of("silent"), "silent error"),
        plural(&of("errors"), "error"),
        of("missing_or_twice"),
        of("uncompared"),
        plural(&of("units"), "unit"),
        of("to_ask"),
        of("asked_rightly"),
        of("asked_needlessly"),
    );
    if of("open") != "0" {
        let _ = writeln!(
            told,
            "  Not judged in your table: {}. Nothing is said of what the program did there.",
            plural(&of("open"), "unit")
        );
    }
    let (of_key, of_result) = (of("other_rows_of_key"), of("other_rows_of_result"));
    if (of_key.as_str(), of_result.as_str()) != ("0", "0") {
        let _ = writeln!(
            told,
            "  {} of your table and {} of the result name no unit. They were not compared, and no limit counts them.",
            plural(&of_key, "row"),
            plural(&of_result, "row")
        );
    }
    let kinds = members(get(numbers, "kinds"));
    let kinds: Vec<String> = kinds
        .map(|(kind, n)| format!("{} {}", n.to_canonical(), kind.replace('_', " ")))
        .collect();
    if !kinds.is_empty() {
        let _ = writeln!(told, "  By kind: {}.", kinds.join(", "));
    }
    let limit = get(numbers, "upper_limit");
    if let Some(hundredths) = int(limit, "hundredths_of_percent") {
        let _ = writeln!(
            told,
            "  At most {}.{:02} % of such documents come out wrong, with a confidence of 95%: the program settled {} itself and none was wrong.",
            hundredths.div_euclid(100),
            hundredths.rem_euclid(100),
            get(limit, "documents").to_canonical()
        );
    } else {
        let why = if of("errors") != "0" {
            "there are errors"
        } else if of("uncompared") != "0" {
            "not everything could be compared"
        } else {
            "the program settled no document itself"
        };
        let _ = writeln!(told, "  No upper limit can be given, because {why}.");
    }
    told
}

fn heading(sample: &Sample) -> String {
    let blind = if sample.blind {
        ""
    } else {
        ", not blind any more"
    };
    let wrong = sample.key_wrong().len();
    let wrong = if wrong == 0 {
        String::new()
    } else {
        format!(", {wrong} times your table was said to be wrong")
    };
    format!(
        "attempt {}{blind}{wrong}, with {}",
        sample.attempt,
        model_names(&sample.model)
    )
}

/// What the kept months of a program say, for beside its card.
pub(crate) fn evidence(months: &[Month], package: &str) -> String {
    let mut told = String::new();
    for month in months {
        let newest = month.next.as_ref().or(month.current.as_ref());
        let Some(sample) = newest else { continue };
        let version = if sample.package == package {
            ""
        } else {
            ", with another version of the program"
        };
        let unseen = if month.next.is_some() {
            ", and no person has seen what differs yet"
        } else {
            ""
        };
        let _ = write!(
            told,
            "Rehearsed on the finished month {}: {}{version}{unseen}.\n{}",
            month.id,
            heading(sample),
            numbers_told(&sample.numbers)
        );
    }
    if !told.is_empty() {
        told.push_str("No signature covers what the rehearsals say. They are files of this computer, and a program that runs under your account can change them.\n");
    }
    told
}

fn aspect(aspect: &Aspect) -> String {
    match aspect {
        Aspect::Set => "set".to_owned(),
        Aspect::Link => "partner".to_owned(),
        Aspect::Value(name) => name.clone(),
        Aspect::Reasons => "reasons".to_owned(),
    }
}

fn said(value: Option<&str>) -> &str {
    match value {
        None | Some("") => "nothing",
        Some(value) => value,
    }
}

/// What only a person at the terminal sees.
fn details(fresh: &Fresh, unlike: Option<&str>) -> String {
    let mut told = String::new();
    let comparison = &fresh.comparison;
    if !comparison.differences.is_empty() {
        told.push_str("\nWhat differs:\n");
    }
    for (n, one) in (1_usize..).zip(&comparison.differences) {
        let silent = if one.silent { ", silent" } else { "" };
        let value = one.value.as_ref();
        let value = value.map_or(String::new(), |value| format!(", {value}"));
        let places = one.key_places.iter().chain(&one.result_places);
        let places: Vec<&str> = places.map(String::as_str).collect();
        let _ = writeln!(
            told,
            "{n}. {}{silent}: {}{value}\n   your table: {}; the program: {}\n   {}",
            one.kind.name().replace('_', " "),
            one.unit,
            said(Some(&one.key)),
            said(Some(&one.result)),
            places.join("; ")
        );
    }
    if !comparison.uncompared.is_empty() {
        told.push_str("\nWhat could not be compared, since one side does not say it:\n");
    }
    for one in &comparison.uncompared {
        let _ = writeln!(told, "- {}: {}", one.unit, aspect(&one.aspect));
    }
    for (whose, rows) in [
        ("your table", &comparison.other_rows_of_key),
        ("the result", &comparison.other_rows_of_result),
    ] {
        if !rows.is_empty() {
            let _ = writeln!(
                told,
                "\nRows of {whose} that name no unit and were not compared:\n- {}",
                rows.join("\n- ")
            );
        }
    }
    if let Some(unlike) = unlike {
        let _ = writeln!(
            told,
            "\nNo result of {unlike} is kept for this month. So nothing here shows what the new model does differently from it."
        );
    }
    let month = fresh.month.as_ref();
    let earlier = month.and_then(|month| month.earlier(&fresh.sample));
    let whose = earlier.as_ref().map_or(String::new(), |earlier| {
        format!(
            "the result with {}{}",
            model_names(&earlier.sample.model),
            if earlier.is_read {
                ""
            } else {
                ", which no person has read"
            }
        )
    });
    match &fresh.changes {
        None => {}
        Some(Err(fault)) => {
            let _ = writeln!(
                told,
                "\nThe new result cannot be laid beside {whose}: {fault}"
            );
        }
        Some(Ok(changes)) if changes.same_bytes => {
            let _ = writeln!(told, "\nNothing changed since {whose}, byte for byte.");
        }
        Some(Ok(changes)) => {
            let _ = writeln!(told, "\nWhat changed since {whose}:");
            for one in &changes.changes {
                let _ = writeln!(
                    told,
                    "- {}, {}: before {}, now {}; your table: {}",
                    one.unit,
                    aspect(&one.aspect),
                    said(one.old.as_deref()),
                    said(one.new.as_deref()),
                    said(one.key.as_deref())
                );
            }
            if changes.changes.is_empty() {
                told.push_str(
                    "- something that the map does not name. Compare the two files yourself.\n",
                );
            }
            if let (Some(month), Some(earlier)) = (month, earlier) {
                let _ = writeln!(
                    told,
                    "The two files: {} and {}",
                    month.folder.join(earlier.of).join("result").display(),
                    month.folder.join("next").join("result").display()
                );
            }
        }
    }
    told
}

fn not_compared(fault: &RehearseFault, is_person: bool) -> Fail {
    let what = if is_person {
        fault.to_string()
    } else {
        format!(
            "{}. What is wrong is shown only to a person, in a terminal",
            fault.rule()
        )
    };
    Fail::new(
        "not_compared",
        format!("The two tables cannot be laid beside each other: {what}."),
    )
}

fn read(path: &Path) -> Result<Vec<u8>, Fail> {
    std::fs::read(path).map_err(|e| Fail::storage(path.display(), &e))
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Refuses a finished table that lies where the program reads.
fn apart(key: &Path, inputs: &BTreeMap<String, PathBuf>) -> Result<(), Fail> {
    let whole =
        |path: &Path| std::fs::canonicalize(path).map_err(|e| Fail::storage(path.display(), &e));
    let key = whole(key)?;
    for input in inputs.values() {
        if key.starts_with(whole(input)?) {
            return Err(Fail::named("key_in_input"));
        }
    }
    Ok(())
}

/// Refuses an input that has the bytes of the finished table under any name.
fn no_copy(key: &[u8], inputs: &BTreeMap<String, PathBuf>) -> Result<(), Fail> {
    let size = u64::try_from(key.len()).unwrap_or(u64::MAX);
    let is_copy = |path: &Path| {
        std::fs::metadata(path).is_ok_and(|about| about.is_file() && about.len() == size)
            && std::fs::read(path).is_ok_and(|bytes| bytes == key)
    };
    for input in inputs.values() {
        let entries = std::fs::read_dir(input).into_iter().flatten().flatten();
        let mut files = entries.map(|entry| entry.path());
        if is_copy(input) || files.any(|path| is_copy(&path)) {
            return Err(Fail::named("key_in_input"));
        }
    }
    Ok(())
}

/// The file that is compared: the one that a person names, or else the one that
/// was compared before, or the only one.
fn compared<'r>(
    files: &'r [Written],
    said: Option<&str>,
    before: Option<&About>,
) -> Option<&'r Written> {
    let only = |is_it: &dyn Fn(&Written) -> bool| {
        let mut fitting = files.iter().filter(|one| is_it(one));
        fitting.next().filter(|_| fitting.next().is_none())
    };
    let Some(said) = said else {
        let same = before.and_then(|about| {
            only(&|one| one.0 == about.output && one.1 == about.file)
                .or_else(|| only(&|one| one.0 == about.output))
        });
        return same.or_else(|| only(&|_| true));
    };
    only(&|one| one.0 == said || one.1 == said)
        .or_else(|| only(&|one| format!("{}/{}", one.0, one.1) == said))
}

/// Runs in a process of its own and says how the run stands.
fn apart_run(request: &Json) -> Result<Json, Fail> {
    use std::io::Write as _;
    let failed = |e: std::io::Error| Fail::storage("the process of the run", &e);
    let program = std::env::current_exe().map_err(failed)?;
    let mut child = Command::new(program)
        .arg(REHEARSAL)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let given = child.stdin.take().map(|mut stdin| {
        let request = request.to_canonical();
        stdin.write_all(request.as_bytes())
    });
    let output = child.wait_with_output().map_err(failed)?;
    let is_given = given.is_some_and(|given| given.is_ok());
    let came = Json::read(output.stdout.trim_ascii_end());
    let came = came.ok().filter(|_| is_given).unwrap_or(NULL);
    let error = get(&came, "error");
    if error != &NULL {
        let code = int(error, "code").and_then(|code| u8::try_from(code).ok());
        return Err(Fail {
            code: code.unwrap_or(code::FAILED),
            ..Fail::new(text(error, "reason"), text(error, "message"))
        });
    }
    if text(&came, "run").is_empty() {
        return Err(Fail {
            code: code::STORAGE,
            ..Fail::named("rehearsal_cut_off")
        });
    }
    Ok(came)
}

/// The run of a rehearsal. What it is to do stands on its standard input, and
/// no word there says where the finished table is.
fn run_here(request: &Json) -> Result<Json, Fail> {
    let session = Session::open()?;
    let source = load(Path::new(text(request, "program")))?;
    let package = source.package_here(&session.home, &session.local)?;
    let paths = members(get(request, "paths"));
    let paths = paths.map(|(name, path)| {
        let path = PathBuf::from(as_text(path).unwrap_or_default());
        (name.to_owned(), path)
    });
    let answers = as_text(get(request, "answers"));
    let answers = answers.map(|path| read_answers(Path::new(path)));
    let order = Order {
        package: &package,
        mode: "test",
        input: get(request, "input"),
        paths: paths.collect(),
        answers: answers.transpose()?,
    };
    let seen = session.start(&order)?;
    let notes = session.local.take_notes();
    Ok(object([
        ("needs", seen.needs().map_or(NULL, word)),
        ("notes", Json::List(notes.into_iter().map(word).collect())),
        ("reason", word(&seen.reason)),
        ("run", word(&seen.run)),
        ("sentence", word(seen.sentence())),
        ("state", word(&seen.state)),
    ]))
}

/// The process of a run of a rehearsal.
#[must_use]
pub fn rehearsal() -> u8 {
    use std::io::{Read as _, Write as _};
    let mut request = Vec::new();
    let read = std::io::stdin().read_to_end(&mut request);
    let request = read.ok().and_then(|_| Json::read(&request).ok());
    let came = run_here(&request.unwrap_or(NULL)).unwrap_or_else(|fail| {
        let error = object([
            ("code", number(fail.code)),
            ("message", word(&fail.message)),
            ("reason", word(&fail.reason)),
        ]);
        object([("error", error)])
    });
    let written = std::io::stdout().write_all(came.to_canonical().as_bytes());
    if written.is_err() {
        code::STORAGE
    } else {
        code::DONE
    }
}

/// What the ledger has of a run before its files are made.
struct Stored {
    package: String,
    module: String,
    asked: Json,
    input: Json,
    manifest: Json,
    writes: Vec<(String, Json)>,
}

fn stored(
    tx: &mut Tx<'_>,
    run: &str,
) -> Result<Result<Stored, &'static str>, mandate_ledger::Error> {
    let known = tx.run(run)?;
    if known.state().name() != "succeeded" {
        return Ok(Err("run_not_done"));
    }
    let accepted = known.accepted().clone();
    let actions = known.actions().values();
    let writes: Vec<(String, String)> = actions
        .filter(|action| matches!(action.outcome, "would_apply" | "applied"))
        .map(|action| {
            let effect = text(&action.data, "effect");
            let operation = effect.rsplit('.').next().unwrap_or_default();
            let params = text(get(&action.data, "params"), "commit");
            (operation.to_owned(), params.to_owned())
        })
        .filter(|(operation, _)| {
            matches!(operation.as_str(), "write_new_csv" | "write_new_workbook")
        })
        .collect();
    let value = |commit: &str| match tx.payload(commit) {
        Err(mandate_ledger::Error::KeyLost) => Ok(None),
        found => found.map(|found| found.map(|payload| payload.value)),
    };
    let input = value(text(get(&accepted, "input"), "commit"))?;
    let manifest = value(text(get(&accepted, "manifest"), "commit"))?;
    let mut all = Vec::new();
    for (operation, params) in writes {
        let Some(params) = value(&params)? else {
            return Ok(Err("payload_erased"));
        };
        all.push((operation, params));
    }
    let (Some(input), Some(manifest)) = (input, manifest) else {
        return Ok(Err("payload_erased"));
    };
    let package = text(&accepted, "package").to_owned();
    let (_, program) = tx.package(&package)?;
    let binding = tx.binding(text(&accepted, "binding"))?;
    Ok(Ok(Stored {
        module: text(&program, "module").to_owned(),
        asked: binding.map_or(NULL, |binding| asked_of(&binding)),
        package,
        input,
        manifest,
        writes: all,
    }))
}

impl Session {
    fn ran(&self, run: &str) -> Result<Ran, Fail> {
        let stored = self.engine(&[], |engine| engine.look(|tx| stored(tx, run)))?;
        let stored = stored.map_err(Fail::named)?;
        let mut files = Vec::new();
        for (operation, params) in &stored.writes {
            let bytes = core::file(operation, params, self.home.language());
            let bytes = bytes.map_err(|refusal| Fail::named(&refusal.fault))?;
            let (output, name) = (text(params, "output"), text(params, "name"));
            files.push((output.to_owned(), name.to_owned(), bytes));
        }
        Ok(Ran {
            run: run.to_owned(),
            package: stored.package,
            module: stored.module,
            asked: stored.asked,
            input: stored.input,
            taken: taken(&stored.manifest),
            files,
        })
    }

    /// The bytes that a run read from one file, if a copy or the file itself
    /// still has them.
    fn bytes_of(&self, taken: &Json, file: &Json) -> Option<Vec<u8>> {
        let digest = Digest::parse(text(file, "digest"))?;
        let frozen = Frozen {
            name: text(file, "name").to_owned(),
            bytes: u64::try_from(int(file, "bytes")?).ok()?,
            digest: digest.clone(),
        };
        let folder = self.home.place("inputs").join(text(taken, "store"));
        let copy = folder.is_dir().then(|| Store::open(&folder).ok());
        let copy = copy.flatten().and_then(|store| store.read(&frozen).ok());
        copy.or_else(|| {
            let path = PathBuf::from(text(taken, "path"));
            let path = if text(taken, "kind") == "folder" {
                path.join(&frozen.name)
            } else {
                path
            };
            let bytes = std::fs::read(path).ok()?;
            let is_same = mandate_lang::canonical::raw_digest(&bytes) == digest;
            is_same.then_some(bytes)
        })
    }

    /// Keeps the inputs of a run, or nothing when one of them is gone.
    fn keep_inputs(&self, id: &str, about: About, ran: &Ran) -> Result<Option<Month>, Fail> {
        let mut all = Vec::new();
        for (input, taken) in &ran.taken {
            for file in list(taken, "files") {
                let Some(bytes) = self.bytes_of(taken, file) else {
                    return Ok(None);
                };
                all.push((input, text(file, "name"), bytes));
            }
        }
        let month = self.home.new_month(id, about)?;
        for input in ran.taken.keys() {
            month.make_input(input)?;
        }
        for (input, name, bytes) in all {
            month.keep_input(input, name, &bytes)?;
        }
        Ok(Some(month))
    }

    /// Lays the result of a run beside the finished table and keeps both.
    fn lay(
        &self,
        ran: &Ran,
        map: Vec<u8>,
        key: (String, Vec<u8>),
        wish: &Wish<'_>,
    ) -> Result<Fresh, Fail> {
        let kept = kept_of(&ran.taken);
        let key_digest = hex_of(&key.1);
        if kept.iter().any(|one| one.sha256 == key_digest) {
            return Err(Fail::named("key_in_input"));
        }
        let commands = || -> String {
            let names = ran.files.iter().map(|one| format!("{}/{}", one.0, one.1));
            names
                .map(|name| wish.with_output(&ran.run, Some(&name)))
                .collect()
        };
        let id = id_of(&ran.module, &ran.input, &kept);
        let mut month = self.home.month(&id)?;
        let about = month.as_ref().map(|month| &month.about);
        let Some((output, name, bytes)) = compared(&ran.files, wish.output, about) else {
            return Err(Fail::usage(if ran.files.is_empty() {
                "The run wrote no table that could be compared.".to_owned()
            } else {
                format!(
                    "Say which file is compared. Each of these commands takes one and asks no model:{}",
                    commands()
                )
            }));
        };
        let one = |name: &str, bytes: &[u8]| Kept {
            input: String::new(),
            name: name.to_owned(),
            sha256: hex_of(bytes),
        };
        let files = Files {
            map,
            key,
            result: (name.clone(), bytes.clone()),
        };
        let (map, comparison) = files.compared(wish.is_person)?;
        let mut sample = Sample::new(
            &ran.package,
            ran.asked.clone(),
            kept,
            [
                one("map", &files.map),
                one(&files.key.0, &files.key.1),
                one(name, bytes),
            ],
            &comparison.numbers,
        );
        let before = month.as_ref();
        if let Some(before) =
            before.and_then(|month| month.next.as_ref().or(month.current.as_ref()))
        {
            sample.attempt = before.attempt.saturating_add(1);
            sample.blind = before.blind;
            for id in before.key_wrong() {
                let _ = sample.say_key_is_wrong(&comparison, id);
            }
        }
        if month.is_none() {
            let is_folder = |one: &Json| text(one, "kind") == "folder";
            let folders = ran.taken.iter();
            let about = About {
                module: ran.module.clone(),
                input: ran.input.clone(),
                folders: folders
                    .map(|(name, one)| (name.clone(), is_folder(one)))
                    .collect(),
                output: output.clone(),
                file: name.clone(),
                map: String::new(),
                is_base_read: false,
            };
            month = self.keep_inputs(&id, about, ran)?;
        }
        if let Some(month) = &mut month {
            month.about.output.clone_from(output);
            month.about.file.clone_from(name);
            let used = self.used(&ran.module, &ran.package)?;
            let kept = [&files.map, &files.key.1, bytes].map(Vec::as_slice);
            month.keep_next(sample.clone(), kept, used.as_ref())?;
            month.save_about()?;
        }
        let changes = month
            .as_ref()
            .map_or(Ok(None), |month| month.changed(&map, &files, &sample))?;
        Ok(Fresh {
            run: Some(ran.run.clone()),
            month,
            sample,
            files,
            comparison,
            changes,
        })
    }

    fn runs(&self) -> Result<BTreeSet<String>, Fail> {
        let runs = self.engine(&[], |engine| engine.look(|tx| tx.runs(None)))?;
        Ok(runs.into_iter().map(|info| info.run).collect())
    }

    /// Names the run of a process that ended without an answer, and the way on.
    fn cut_off(
        &self,
        fail: Fail,
        before: &BTreeSet<String>,
        package: &Package,
        wish: &Wish<'_>,
    ) -> Fail {
        let Ok((runs, _)) = self.all() else {
            return fail;
        };
        let runs = runs.iter().filter(|seen| {
            !before.contains(&seen.run)
                && seen.mode == "test"
                && seen.package == package.package_digest.as_str()
        });
        let mut told = "The process of the run ended without an answer.".to_owned();
        let mut is_none = true;
        for seen in runs {
            is_none = false;
            let _ = write!(told, " The run {} is {}.", seen.run, seen.state);
            if matches!(seen.state.as_str(), "failed" | "cancelled") {
                let _ = write!(told, " {} Rehearse again.", seen.sentence());
                continue;
            }
            if let Some(needs) = seen.needs() {
                let _ = write!(
                    told,
                    " {}. When it has succeeded, lay it",
                    needs.trim_end_matches('.')
                );
            } else {
                told.push_str(" Lay it");
            }
            let _ = write!(told, " beside your table:{}", wish.with_run(&seen.run));
        }
        if is_none {
            told.push_str(" It had started no run. Rehearse again.");
        }
        Fail {
            message: told,
            ..fail
        }
    }

    /// Runs a program over a month in a process of its own.
    fn turn(
        &self,
        package: &Package,
        request: &Json,
        map: Vec<u8>,
        key: (String, Vec<u8>),
        wish: &Wish<'_>,
    ) -> Result<Turn, Fail> {
        let before = self.runs()?;
        let came = apart_run(request).map_err(|fail| {
            if fail.reason == "rehearsal_cut_off" {
                self.cut_off(fail, &before, package, wish)
            } else {
                fail
            }
        })?;
        let notes = list(&came, "notes").iter().filter_map(as_text);
        self.local.note_all(notes.map(str::to_owned).collect());
        let run = text(&came, "run").to_owned();
        match text(&came, "state") {
            "succeeded" => {}
            "failed" | "cancelled" => {
                return Err(Fail {
                    code: code::FAILED,
                    ..Fail::new(
                        text(&came, "reason"),
                        format!(
                            "The run {run} failed. {} status {run} tells more.",
                            text(&came, "sentence")
                        ),
                    )
                });
            }
            _ => {
                return Ok(Turn::Waits {
                    needs: text(&came, "needs").to_owned(),
                    run,
                });
            }
        }
        let ran = self.ran(&run);
        let fresh = ran.and_then(|ran| self.lay(&ran, map, key, wish));
        let fresh = fresh.map_err(|fail| {
            let kept = format!("The run {run} itself has succeeded and is kept.");
            let message = match fail.reason.as_str() {
                "usage" => format!("{kept} {}", fail.message),
                "not_compared" if wish.key.is_none() => format!(
                    "{} {kept} Do not run the month again, but lay the run beside your table with a map that fits. Put their names for FILE:{}",
                    fail.message,
                    Wish {
                        key: Some("FILE"),
                        map: Some("FILE"),
                        ..wish.clone()
                    }
                    .with_run(&run)
                ),
                _ => format!(
                    "{} {kept} When that is mended, do not run the month again, but lay the run beside your table:{}",
                    fail.message,
                    wish.with_run(&run)
                ),
            };
            Fail {
                code: fail.code.max(code::FAILED),
                message,
                ..fail
            }
        })?;
        Ok(Turn::Fresh(Box::new(fresh)))
    }

    /// Does a month for the first time, or lays an ended run beside it.
    fn first(&self, package: &Package, wish: &Wish<'_>) -> Result<Turn, Fail> {
        let named = match (wish.key, wish.map) {
            (Some(key), Some(map)) => Some((absolute(Path::new(key))?, read(Path::new(map))?)),
            (None, None) if wish.run.is_some() => None,
            _ => {
                return Err(Fail::usage(
                    "Name the finished table and the map together: --key FILE --map FILE. docs/cli-1.0.md shows a map.",
                ));
            }
        };
        if let Some((_, map)) = &named {
            Map::read(map).map_err(|fault| not_compared(&fault, true))?;
        }
        let key_of = |path: &Path| read(path).map(|bytes| (name_of(path), bytes));
        if let Some(run) = wish.run {
            let ran = self.ran(run)?;
            if ran.module != package.program.module {
                return Err(Fail::usage(format!(
                    "The run {run} is one of another program, {}.",
                    harmless_name(&ran.module)
                )));
            }
            let (map, key) = match named {
                Some((key, map)) => (map, key_of(&key)?),
                None => {
                    let id = id_of(&ran.module, &ran.input, &kept_of(&ran.taken));
                    let month = self.home.month(&id)?;
                    let files = month.map(|month| month.newest()).transpose()?.flatten();
                    let files = files.ok_or_else(|| {
                        Fail::usage("No finished table is kept for the month of this run. Name it: --key FILE --map FILE")
                    })?;
                    (files.map, files.key)
                }
            };
            let fresh = self.lay(&ran, map, key, wish)?;
            return Ok(Turn::Fresh(Box::new(fresh)));
        }
        let Some((key, map)) = named else {
            return Err(Fail::named("usage"));
        };
        let bound = self.home.bound(package.package_digest.as_str())?;
        let mut paths = bound.map(|bound| bound.paths).unwrap_or_default();
        let given = wish.paths.iter();
        paths.extend(given.map(|(name, path)| (name.clone(), path.to_string_lossy().into_owned())));
        let spots = places(&package.program).into_iter();
        let spots = spots.filter(|spot| spot.input.is_some());
        let inputs = spots.filter_map(|spot| {
            let path = PathBuf::from(paths.get(&spot.name)?);
            Some((spot.name, path))
        });
        let inputs = inputs.collect();
        apart(&key, &inputs)?;
        let key = key_of(&key)?;
        no_copy(&key.1, &inputs)?;
        let request = request(wish, wish.input.as_ref().unwrap_or(&NULL), &wish.paths)?;
        self.turn(package, &request, map, key, wish)
    }

    /// Does the kept months of a program again, except those that were done
    /// with this version and this model already.
    pub(crate) fn again(&self, package: &Package, wish: &Wish<'_>) -> Result<Came, Fail> {
        let months = self.home.months(Some(&package.program.module))?;
        if months.is_empty() {
            return Err(Fail::usage(
                "No finished month is kept for this program. Name one: rehearse PROGRAM --key FILE --map FILE",
            ));
        }
        let digest = package.package_digest.as_str();
        let bound = self.home.bound(digest)?;
        let asked = bound.filter(|_| wish.answers.is_none());
        let asked = asked.map(|bound| asked_of(&bound.binding));
        let is_done = |month: &Month| {
            let newest = month.next.as_ref().or(month.current.as_ref());
            newest.is_some_and(|one| Some(&one.model) == asked.as_ref() && one.package == digest)
        };
        let is_all = months.iter().all(|one| is_done(one) && one.next.is_none());
        let mut turns = Vec::new();
        for month in months {
            let id = month.id.clone();
            let turn = if is_all || !is_done(&month) {
                self.once_more(package, &month, wish)
            } else if month.next.is_some() {
                month
                    .fresh(wish.is_person)
                    .map(|one| Turn::Fresh(Box::new(one)))
            } else {
                continue;
            };
            turns.push((id, turn));
        }
        self.show_all(package, wish, turns)
    }

    fn once_more(&self, package: &Package, month: &Month, wish: &Wish<'_>) -> Result<Turn, Fail> {
        let files = month.newest()?;
        let files = files.ok_or_else(|| Fail::named("damaged"))?;
        let inputs = month.about.folders.keys();
        let paths = inputs.filter_map(|input| Some((input.clone(), month.input(input)?)));
        let request = request(wish, &month.about.input, &paths.collect())?;
        self.turn(package, &request, files.map, files.key, wish)
    }

    pub(crate) fn rehearse(&self, wish: &Wish<'_>) -> Result<Came, Fail> {
        if wish.is_person {
            person()?;
        }
        let source = load(Path::new(wish.program))?;
        let package = source.package_here(&self.home, &self.local)?;
        if (wish.key, wish.map, wish.run) == (None, None, None) {
            return self.again(&package, wish);
        }
        let turn = self.first(&package, wish)?;
        self.show_all(&package, wish, vec![(String::new(), Ok(turn))])
    }

    fn show_all(
        &self,
        package: &Package,
        wish: &Wish<'_>,
        turns: Vec<(String, Result<Turn, Fail>)>,
    ) -> Result<Came, Fail> {
        let mut told = String::new();
        let mut all = Vec::new();
        let mut code = code::DONE;
        let mut left: Option<Fail> = None;
        let mut unread = Vec::new();
        let mut to_read = wish.alone();
        for note in self.local.take_notes() {
            let _ = writeln!(told, "Note: {}", harmless_name(&note));
        }
        for (id, turn) in turns {
            let json = match turn {
                Err(fail) => {
                    code = code.max(fail.code);
                    let _ = writeln!(told, "Month {id}: {} [{}]", fail.message, fail.reason);
                    object([
                        ("error", word(&fail.reason)),
                        ("message", word(&fail.message)),
                        ("month", word(&id)),
                        ("shown", Json::Bool(false)),
                    ])
                }
                Ok(Turn::Waits { run, needs }) => {
                    code = code.max(code::WAITS);
                    let next = format!(
                        "{needs} When the run has succeeded, lay it beside the month:{}",
                        wish.with_run(&run)
                    );
                    told.push_str(&next);
                    object([
                        ("next", word(next)),
                        ("run", word(run)),
                        ("shown", Json::Bool(false)),
                    ])
                }
                Ok(Turn::Fresh(fresh)) => {
                    let again = wish.again(&fresh);
                    if let (None, Some(run)) = (&fresh.month, &fresh.run) {
                        to_read = wish.with_run(run);
                    }
                    let shown = if left.is_none() {
                        self.show_one(package, wish, *fresh, &mut told)
                    } else {
                        Ok((NULL, false))
                    };
                    let (json, is_shown) = shown.unwrap_or_else(|fail| {
                        if fail.reason != "left" {
                            code = code.max(fail.code);
                        }
                        left = Some(fail);
                        (NULL, false)
                    });
                    if !is_shown {
                        code = code.max(code::WAITS);
                        unread.push(again);
                    }
                    json
                }
            };
            all.push(json);
        }
        if let Some(left) = left {
            let _ = write!(told, "{}", unread.concat());
            return Err(Fail {
                code,
                message: format!("{}\n{told}", left.message),
                ..left
            });
        }
        let next = if unread.is_empty() {
            NULL
        } else {
            let next = format!("A person reads what differs, in a terminal:{to_read}");
            told.push_str(&next);
            word(next)
        };
        Ok(Came {
            code,
            told,
            json: object([("months", Json::List(all)), ("next", next)]),
        })
    }

    /// Shows one comparison: all of it to a person, and to anybody else the
    /// numbers.
    fn show_one(
        &self,
        package: &Package,
        wish: &Wish<'_>,
        fresh: Fresh,
        told: &mut String,
    ) -> Result<(Json, bool), Fail> {
        let kept = fresh.month.as_ref();
        let name = kept.map_or_else(
            || {
                "The month is not kept, because a file that the run read is gone or changed"
                    .to_owned()
            },
            |month| format!("Month {}", month.id),
        );
        let summary = format!(
            "{name}: {}\n{}",
            heading(&fresh.sample),
            numbers_told(&fresh.sample.numbers)
        );
        let run = fresh.run.clone().map_or(NULL, word);
        let json = |month: Option<&Month>, sample: &Sample, is_shown: bool| {
            let mut json = month.map_or_else(
                || {
                    object([
                        ("attempt", number(sample.attempt)),
                        ("month", NULL),
                        ("numbers", sample.numbers.clone()),
                    ])
                },
                Month::json,
            );
            if let Json::Object(all) = &mut json {
                all.insert("run".to_owned(), run.clone());
                all.insert("shown".to_owned(), Json::Bool(is_shown));
            }
            json
        };
        if !wish.is_person {
            told.push_str(&summary);
            return Ok((json(kept, &fresh.sample, false), false));
        }
        let mut whole = String::new();
        let mut is_noted = false;
        let map = hex_of(&fresh.files.map);
        if kept.is_none_or(|month| month.about.map != map) {
            let _ = writeln!(
                whole,
                "This map says how your table and the result are read. A wrong one hides errors, so read it first:\n{}\n",
                harmless(&String::from_utf8_lossy(&fresh.files.map))
            );
        }
        whole.push_str(&summary);
        let module = package.program.module.as_str();
        let standing = self.standing_of(module, &fresh.sample.package, &fresh.sample.model)?;
        let is_changed = standing != Standing::Known;
        let unlike = if is_changed {
            let used = self.used(module, &fresh.sample.package)?;
            let earlier = kept.and_then(|month| month.earlier(&fresh.sample));
            let is_like = earlier.is_some_and(|earlier| {
                let model = &earlier.sample.model;
                is_real(model) && used.as_ref().is_none_or(|used| used == model)
            });
            (!is_like).then(|| {
                used.as_ref()
                    .map_or("another model".to_owned(), model_names)
            })
        } else {
            None
        };
        whole.push_str(&harmless(&details(&fresh, unlike.as_deref())));
        show(&whole).map_err(|fail| leaves(fail, false))?;
        let Fresh {
            month,
            mut sample,
            comparison,
            ..
        } = fresh;
        loop {
            let mut choices = vec![("yes", "say that you have read this")];
            if !comparison.differences.is_empty() {
                choices.push(("key", "say of a difference that your table is wrong"));
            }
            if sample.blind {
                choices.push((
                    "share",
                    "say that whoever writes the program gets to know what differs",
                ));
            }
            let choice = choose(&choices).map_err(|fail| leaves(fail, is_noted))?;
            match choices.get(choice).map(|(choice, _)| *choice) {
                Some("key") => {
                    let said = listen("The number of the difference\n> ")
                        .map_err(|fail| leaves(fail, is_noted))?;
                    let nth = said.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                    let one = nth.and_then(|nth| comparison.differences.get(nth));
                    is_noted |= one.is_some() && month.is_some();
                    let told = if let Some(one) = one {
                        let noted = sample.say_key_is_wrong(&comparison, &one.id());
                        noted.map_err(|fault| not_compared(&fault, true))?;
                        format!(
                            "Noted: your table is wrong in {said}. {}, {}\n",
                            one.kind.name().replace('_', " "),
                            one.unit
                        )
                    } else {
                        format!(
                            "Nothing was noted: there is no difference {said}. They have the numbers 1 to {}.\n",
                            comparison.differences.len()
                        )
                    };
                    tell(&harmless(&told))?;
                }
                Some("share") => {
                    sample.blind = false;
                    is_noted |= month.is_some();
                }
                _ => break,
            }
            if let Some(month) = &month {
                month.save_next(&sample)?;
            }
        }
        let Some(mut month) = month else {
            told.push_str("You have read it. The month is not kept, so it is not done again when the model changes.\n");
            return Ok((json(None, &sample, true), true));
        };
        month.about.map = map;
        if is_changed {
            self.has_read(module, &sample.model)?;
        }
        let _ = writeln!(
            told,
            "You have read the month {}: {}. It is kept, and is done again when the model changes. This is no signature: approve lets the program write.",
            month.id,
            heading(&sample)
        );
        month.seen(sample.clone())?;
        Ok((json(Some(&month), &sample, true), true))
    }
}

/// What is said to a person who leaves: other months may be read already, so
/// not that nothing was decided.
fn leaves(fail: Fail, is_noted: bool) -> Fail {
    if fail.reason != "left" {
        return fail;
    }
    let told = if is_noted {
        "You left. What you noted before that is kept."
    } else {
        "You left."
    };
    Fail::new("left", told)
}

/// What the process of the run is told.
fn request(wish: &Wish<'_>, input: &Json, paths: &BTreeMap<String, PathBuf>) -> Result<Json, Fail> {
    let paths = paths.iter();
    let paths = paths.map(|(name, path)| (name.clone(), word(path.to_string_lossy())));
    let answers = wish.answers.map(|path| absolute(Path::new(path)));
    let answers = answers.transpose()?;
    Ok(object([
        (
            "answers",
            answers.map_or(NULL, |path| word(path.to_string_lossy())),
        ),
        ("input", input.clone()),
        ("paths", Json::Object(paths.collect())),
        ("program", word(wish.program)),
    ]))
}

impl Files {
    fn compared(&self, is_person: bool) -> Result<(Map, Comparison), Fail> {
        let of_run = |fail: Fail| Fail {
            code: code::FAILED,
            ..fail
        };
        let map = Map::read(&self.map).map_err(|fault| of_run(not_compared(&fault, true)))?;
        let comparison = compare(&map, file(&self.key), file(&self.result));
        let comparison = comparison.map_err(|fault| of_run(not_compared(&fault, is_person)))?;
        Ok((map, comparison))
    }
}

fn file((name, bytes): &(String, Vec<u8>)) -> File<'_> {
    File { name, bytes }
}

impl Month {
    /// The files of the last comparison.
    fn newest(&self) -> Result<Option<Files>, Fail> {
        let (of, sample) = match (&self.next, &self.current) {
            (Some(next), _) => ("next", next),
            (None, Some(current)) => ("current", current),
            (None, None) => return Ok(None),
        };
        Ok(Some(Files {
            map: self.file(of, "map")?,
            key: (sample.key.name.clone(), self.file(of, "key")?),
            result: (sample.result.name.clone(), self.file(of, "result")?),
        }))
    }

    /// What is different from the earlier result.
    fn changed(
        &self,
        map: &Map,
        files: &Files,
        new: &Sample,
    ) -> Result<Option<Result<Changes, RehearseFault>>, Fail> {
        let Some(earlier) = self.earlier(new) else {
            return Ok(None);
        };
        let old = (
            earlier.sample.result.name.clone(),
            self.file(earlier.of, "result")?,
        );
        Ok(Some(changes(
            map,
            file(&files.key),
            file(&old),
            file(&files.result),
        )))
    }

    /// The comparison that no person has seen.
    fn fresh(self, is_person: bool) -> Result<Fresh, Fail> {
        let damaged = || Fail::named("damaged");
        let files = self.newest()?.ok_or_else(damaged)?;
        let sample = self.next.clone().ok_or_else(damaged)?;
        let (map, comparison) = files.compared(is_person)?;
        let changes = self.changed(&map, &files, &sample)?;
        Ok(Fresh {
            run: None,
            month: Some(self),
            sample,
            files,
            comparison,
            changes,
        })
    }
}
