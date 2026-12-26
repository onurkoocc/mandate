use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mandate_engine::{Adapters as _, Due, Ticked};
use mandate_lang::Position;
use mandate_lang::binding::{Binding, Needs};
use mandate_lang::lock::Retest;
use mandate_models::tariff::Rate;
use mandate_runtime::{Currency, Date, Dec, Json, Money};

use crate::home::{Bound, Home};
use crate::json::{as_text, get, members, number, object, text, word, words};
use crate::keys::Opened;
use crate::local::Local;
use crate::mcp::Server;
use crate::months::{Month, Standing};
use crate::program::{self, load, parameters, places, roles};
use crate::rehearse::{Came, Wish, evidence, numbers_told};
use crate::say::{Fail, code, explained, harmless, harmless_name, of_export, problem, quoted};
use crate::session::{Order, Paths, Planned, Seen, Session, absolute, read_answers};
use crate::target::{Chosen, Wanted, goes_out, is_live, models, rate_json};
use crate::terminal::{PURPOSES, Placed, agree, agree_to, places_told, unseen};
use crate::why::{Which, why};
use crate::{desk, example};

const HELP: &str = "\
mandate runs office programs that a person has approved, on this computer.

Write and look
  new FOLDER                  make an example that runs: invoices against a payment list
  new --pattern NAME FOLDER   make a program to start from, with made-up files: NAME is
       invoice-payment, two-tables or question-list
  check PROGRAM               find every problem of a program
  fmt PROGRAM [--write]       print it in the usual form, or write it back
  ir PROGRAM                  print the IR
  hash PROGRAM                print the digests of the program and its package
  explain [REASON]            say what a reason means and which rule gives it

Get ready
  key new NAME                make the key of a member, a file on this computer
  ledger new [--plain]        make the ledger; it is encrypted when --plain is not given
  secret set NAME             type a secret, which goes into the key store of this computer
  adapter pin PROGRAM [--previous OLD]   lock a program to the readers and writers here
  adapter pin --manifest FILE --program FILE   install an adapter
  adapter verify [PROGRAM]    compare the adapters here with their manifests and the lock
  adapter list                list the adapters of this computer
  bind PROGRAM --role ROLE=MEMBER [--in NAME=PATH] [--out NAME=PATH]
       [--secret ADAPTER.NAME=vault:NAME|env:VARIABLE|file:PATH]
       [--model [STEP=]PROVIDER/MODEL] [--endpoint [STEP=]ADDRESS] [--country [STEP=]CC]
       [--effort [STEP=]EFFORT] [--max-output [STEP=]TOKENS]
       [--secret model.PROVIDER=vault:NAME|env:VARIABLE|file:PATH] | [--answers FILE]
       name who decides, the places, and the model that a program asks
  qualify PROVIDER/MODEL [--endpoint ADDRESS] [--effort EFFORT] [--max-output TOKENS]
       [--country CC] [--secret model.PROVIDER=vault:NAME|env:VARIABLE|file:PATH]
       [--limit \"AMOUNT USD\"]
       put the exam to a model, which bind and run ask for
  rate LIRA --day DAY --from WHERE   the lira for a dollar, for a limit in TRY
  rate FILE                   the same from a saved bulletin of the central bank
  card PROGRAM [--mode supervised|live] [--as MEMBER]   show what an approval would allow
  approve PROGRAM [--mode supervised|live] [--as MEMBER]   read the card and sign it

Run
  run PROGRAM [--mode test|dry_run|supervised|live] [--set NAME=VALUE]
      [--in NAME=PATH] [--out NAME=PATH] [--answers FILE]
  status [RUN]                the state of the runs, or of one
  waits                       the open questions
  decide RUN [--nth N] [--as MEMBER]   read a question and answer it
  resume RUN                  go on after a stop
  tick                        do what is due: stopped runs, deadlines, retention
  cancel RUN | halt | lift    stop one run, stop everything, end the halt
  reconcile RUN               ask the adapters about writes without an answer

Rehearse
  rehearse PROGRAM --key FILE --map FILE [--set NAME=VALUE] [--in NAME=PATH]
      [--answers FILE] [--output NAME]
       do a month again that people have finished, and see what differs from their table
  rehearse PROGRAM --key FILE --map FILE --run RUN   the same with a run that has ended
  rehearse PROGRAM            do the kept months again, as after a change of the model
  sample list | sample forget MONTH   the finished months that are kept

Prove
  why RUN --row N [--sheet NAME] [--file NAME]   say where row N of a written file comes
       from, which rules it was held to, who said what, and what was not read
  replay RUN                  compute a run again from its journal
  export RUN --out FILE [--trust FILE]   write a run for verify-journal
  erase RUN PURPOSE [--as MEMBER]   erase stored values for good; PURPOSE is
       input, manifest, request, result, params, receipt, detail, subject,
       card, decision_payload, file or tariff

  mcp [FOLDER]                serve a model that writes programs in FOLDER

Every command takes --json. docs/cli-1.0.md tells more and lists the exit codes.
";

/// What a command came to.
#[derive(Debug)]
struct Done {
    code: u8,
    told: String,
    json: Json,
}

impl Done {
    fn new(told: impl Into<String>, json: Json) -> Done {
        Done {
            code: code::DONE,
            told: told.into(),
            json,
        }
    }
}

/// The words of a command line after the name of the command.
struct Args {
    words: Vec<String>,
    options: BTreeMap<String, Vec<String>>,
}

const SWITCHES: [&str; 3] = ["json", "plain", "write"];

impl Args {
    fn read(given: &[String]) -> Result<Args, Fail> {
        let mut args = Args {
            words: Vec::new(),
            options: BTreeMap::new(),
        };
        let mut rest = given.iter();
        while let Some(one) = rest.next() {
            let Some(option) = one.strip_prefix("--") else {
                args.words.push(one.clone());
                continue;
            };
            let (name, value) = match option.split_once('=') {
                Some((name, value)) if !SWITCHES.contains(&name) => (name, value.to_owned()),
                _ if SWITCHES.contains(&option) => (option, String::new()),
                _ => {
                    let value = rest.next().cloned();
                    let value = value.ok_or_else(|| {
                        Fail::usage(format!("The option --{option} needs a value."))
                    })?;
                    (option, value)
                }
            };
            args.options.entry(name.to_owned()).or_default().push(value);
        }
        Ok(args)
    }

    fn takes(&self, options: &[&str], least: usize, most: usize) -> Result<(), Fail> {
        for name in self.options.keys() {
            if name != "json" && !options.contains(&name.as_str()) {
                return Err(Fail::usage(format!(
                    "This command has no option --{name}. help lists the commands."
                )));
            }
        }
        if (least..=most).contains(&self.words.len()) {
            Ok(())
        } else {
            Err(Fail::usage(
                "This command takes other words than these. help shows how it is written.",
            ))
        }
    }

    fn word(&self, at: usize) -> &str {
        self.words.get(at).map_or("", String::as_str)
    }

    fn one(&self, option: &str) -> Result<Option<&str>, Fail> {
        match self.options.get(option).map(Vec::as_slice) {
            None => Ok(None),
            Some([one]) => Ok(Some(one)),
            Some(_) => Err(Fail::usage(format!("Give --{option} once."))),
        }
    }

    fn has(&self, switch: &str) -> bool {
        self.options.contains_key(switch)
    }

    fn pairs(&self, option: &str) -> Result<BTreeMap<String, String>, Fail> {
        let mut pairs = BTreeMap::new();
        for one in self.options.get(option).into_iter().flatten() {
            let Some((name, value)) = one.split_once('=') else {
                return Err(Fail::usage(format!("Write --{option} NAME=VALUE.")));
            };
            if pairs.insert(name.to_owned(), value.to_owned()).is_some() {
                return Err(Fail::usage(format!("--{option} names {name} twice.")));
            }
        }
        Ok(pairs)
    }

    fn mode<'a>(&'a self, usual: &'a str, all: &[&str]) -> Result<&'a str, Fail> {
        let mode = self.one("mode")?.unwrap_or(usual);
        if all.contains(&mode) {
            Ok(mode)
        } else {
            Err(Fail::usage(format!(
                "The mode is one of {}.",
                all.join(", ")
            )))
        }
    }

    /// What an option says for each step. The empty name stands for every step
    /// that is not named.
    fn steps(&self, option: &str) -> Result<BTreeMap<String, String>, Fail> {
        let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let mut steps = BTreeMap::new();
        for one in self.options.get(option).into_iter().flatten() {
            let named = one.split_once('=');
            let named = named.filter(|(step, _)| !step.is_empty() && step.bytes().all(is_name));
            let (step, value) = named.unwrap_or(("", one));
            if steps.insert(step.to_owned(), value.to_owned()).is_some() {
                return Err(Fail::usage(format!("Give --{option} once for each step.")));
            }
        }
        Ok(steps)
    }

    /// Files and folders of `--in` and `--out`, as whole paths.
    fn paths(&self) -> Result<Paths, Fail> {
        let mut paths = Paths::new();
        for option in ["in", "out"] {
            for (name, path) in self.pairs(option)? {
                paths.insert(name, absolute(Path::new(&path))?);
            }
        }
        Ok(paths)
    }
}

/// Runs one command line, without the name of the program, and gives the exit
/// code.
#[must_use]
pub fn run(given: &[String]) -> u8 {
    let as_json = given.iter().any(|one| one == "--json");
    let done = command(given).map_err(crate::home::explained);
    let is_program = matches!(given.first().map(String::as_str), Some("fmt" | "ir"));
    let (code, told, json) = match done {
        Ok(done) => (done.code, done.told, done.json),
        Err(fail) => {
            let error = object([
                ("message", word(&fail.message)),
                ("reason", word(&fail.reason)),
            ]);
            if !as_json {
                eprintln!("{} [{}]", harmless(&fail.message), fail.reason);
                return fail.code;
            }
            (fail.code, String::new(), object([("error", error)]))
        }
    };
    let out = if as_json {
        let mut out = json.to_canonical();
        out.push('\n');
        out
    } else if is_program {
        told
    } else {
        harmless(&told)
    };
    use std::io::Write as _;
    let written = std::io::stdout().write_all(out.as_bytes());
    if written.is_err() {
        code::STORAGE
    } else {
        code
    }
}

fn command(given: &[String]) -> Result<Done, Fail> {
    let Some((name, rest)) = given.split_first() else {
        return Ok(Done::new(HELP, word(HELP)));
    };
    let args = Args::read(rest)?;
    match name.as_str() {
        "help" | "--help" | "-h" => Ok(Done::new(HELP, word(HELP))),
        "version" | "--version" => {
            let version = env!("CARGO_PKG_VERSION");
            Ok(Done::new(
                format!("mandate {version}\n"),
                object([("version", word(version))]),
            ))
        }
        "new" => new(&args),
        "check" => check(&args),
        "fmt" => fmt(&args),
        "ir" => ir(&args),
        "hash" => hash(&args),
        "explain" => explain(&args),
        "key" => key(&args),
        "ledger" => ledger(&args),
        "secret" => secret(&args),
        "adapter" => adapter(&args),
        "bind" => bind(&args),
        "qualify" => qualify(&args),
        "rate" => rate(&args),
        "rehearse" => rehearse(&args),
        "sample" => sample(&args),
        "card" => card(&args),
        "approve" => approve(&args),
        "run" => start(&args),
        "status" => status(&args),
        "waits" => waits(&args),
        "decide" => decide(&args),
        "resume" => {
            args.takes(&[], 1, 1)?;
            driven(&args, |engine, run| engine.resume(run))
        }
        "cancel" => cancel(&args),
        "reconcile" => {
            args.takes(&[], 1, 1)?;
            driven(&args, |engine, run| engine.reconcile(run))
        }
        "tick" => tick(&args),
        "halt" => halt(&args, true),
        "lift" => halt(&args, false),
        "why" => row(&args),
        "replay" => replay(&args),
        "erase" => erase(&args),
        "export" => export(&args),
        "mcp" => mcp(&args),
        other => Err(Fail::usage(format!(
            "There is no command {other:?}. help lists the commands."
        ))),
    }
}

fn new(args: &Args) -> Result<Done, Fail> {
    args.takes(&["pattern"], 1, 1)?;
    let pattern = args.one("pattern")?;
    if let Some(name) = pattern.filter(|name| !example::names().contains(name)) {
        return Err(Fail::usage(format!(
            "There is no pattern {}. The patterns are: {}.",
            harmless_name(name),
            example::names().join(", ")
        )));
    }
    let home = Home::open()?;
    let local = Local::new(&home)?;
    let folder = PathBuf::from(args.word(0));
    let files = example::make(&home, &local, &folder, pattern)?;
    let made = pattern.unwrap_or("an example");
    let mut told = format!("Made {made} in {}:\n", folder.display());
    for file in &files {
        let _ = writeln!(told, "  {file}");
    }
    told.push_str("Read README.md there: it shows the commands that run it.\n");
    Ok(Done::new(
        told,
        object([
            ("folder", word(folder.to_string_lossy())),
            ("files", words(files.iter().map(String::as_str))),
        ]),
    ))
}

fn check(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let source = load(Path::new(args.word(0)))?;
    let text = source.text()?;
    let problems = if text.trim_ascii_start().starts_with(b"{") {
        mandate_lang::compile_ir(text).err()
    } else {
        mandate_lang::compile_text(text).err()
    };
    let problems = match problems {
        None if source.is_locked() => {
            source.package()?;
            Vec::new()
        }
        problems => problems.unwrap_or_default(),
    };
    let mut told = String::new();
    let mut all = Vec::new();
    for one in &problems {
        let _ = writeln!(told, "{}: {}", args.word(0), problem(one));
        let (line, column, member) = match &one.position {
            Position::Line { line, column } => (number(line), number(column), Json::Null),
            Position::Member(path) => (Json::Null, Json::Null, word(path)),
        };
        all.push(object([
            ("column", column),
            ("line", line),
            ("member", member),
            ("message", word(&one.message)),
            ("name", one.name.as_ref().map_or(Json::Null, word)),
            ("reason", word(one.reason)),
        ]));
    }
    let ok = problems.is_empty();
    if ok {
        told.push_str(if source.is_locked() {
            "No problems. The program is locked.\n"
        } else {
            "No problems. The program is not locked yet: adapter pin locks it.\n"
        });
    }
    Ok(Done {
        code: if ok { code::DONE } else { code::PROBLEMS },
        told,
        json: object([
            ("locked", Json::Bool(source.is_locked())),
            ("ok", Json::Bool(ok)),
            ("problems", Json::List(all)),
        ]),
    })
}

fn fmt(args: &Args) -> Result<Done, Fail> {
    args.takes(&["write"], 1, 1)?;
    let path = Path::new(args.word(0));
    let source = load(path)?;
    let text = source.words()?;
    let printed = mandate_lang::print(&source.program()?);
    let comments = mandate_lang::comments(&text).unwrap_or_default();
    if !args.has("write") {
        let json = object([
            ("comments", number(comments.len())),
            ("text", word(&printed)),
        ]);
        if !comments.is_empty() && !args.has("json") {
            eprintln!(
                "The usual form has no place for the {} comments of the file; they are left out.",
                comments.len()
            );
        }
        return Ok(Done::new(printed, json));
    }
    if !comments.is_empty() {
        return Err(Fail::new(
            "comments",
            "The file has comments, and the usual form keeps none in its place. Print it without --write and copy what you want.",
        ));
    }
    let whole = if source.is_locked() {
        mandate_lang::lock::join(&printed, &source.package()?.portable)
    } else {
        printed
    };
    let changed = whole.as_bytes() != source.bytes;
    if changed {
        std::fs::write(path, whole).map_err(|e| Fail::storage(path.display(), &e))?;
    }
    let told = if changed {
        "Written.\n"
    } else {
        "Nothing to change.\n"
    };
    Ok(Done::new(told, object([("changed", Json::Bool(changed))])))
}

fn ir(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let ir = mandate_lang::to_json(&load(Path::new(args.word(0)))?.program()?);
    Ok(Done::new(format!("{}\n", ir.to_canonical()), ir))
}

fn hash(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let source = load(Path::new(args.word(0)))?;
    let program = mandate_lang::program_digest(&source.program()?);
    let package = if source.is_locked() {
        Some(source.package()?.package_digest)
    } else {
        None
    };
    let mut told = format!("program {}\n", program.as_str());
    match &package {
        Some(package) => {
            let _ = writeln!(told, "package {}", package.as_str());
        }
        None => told.push_str("package: none, the file is not locked\n"),
    }
    let package = package.map_or(Json::Null, |package| word(package.as_str()));
    Ok(Done::new(
        told,
        object([("package", package), ("program", word(program.as_str()))]),
    ))
}

fn explain(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let reason = args.word(0);
    let Some((sentence, rules)) = explained(reason) else {
        return Err(Fail::new(
            "unknown_reason",
            format!("No rule and no message has the name {reason:?}."),
        ));
    };
    let mut told = String::new();
    if let Some(sentence) = sentence {
        let _ = writeln!(told, "{sentence}");
    }
    let of_export = of_export(reason, &rules);
    if let Some(sentence) = of_export {
        let _ = writeln!(told, "{sentence}");
    }
    for (page, rule) in &rules {
        let _ = writeln!(told, "\nspec/v1/{page}\n  {}", rule.replace("**", ""));
    }
    let rule =
        |(page, rule): &(String, String)| object([("page", word(page)), ("rule", word(rule))]);
    Ok(Done::new(
        told,
        object([
            ("message", sentence.or(of_export).map_or(Json::Null, word)),
            ("reason", word(reason)),
            ("rules", Json::List(rules.iter().map(rule).collect())),
        ]),
    ))
}

fn key(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 2, 2)?;
    if args.word(0) != "new" {
        return Err(Fail::usage("Write: key new NAME"));
    }
    let home = Home::open()?;
    let record = home.new_member(args.word(1))?;
    let place = home.place("members").join(format!("{}.key", args.word(1)));
    let told = format!(
        "{} has the key {}.\nIt is a file: {}\nProtection: software. Any program that runs under your account can sign with it.\n",
        args.word(1),
        text(&record, "key"),
        place.display()
    );
    let json = object([
        ("file", word(place.to_string_lossy())),
        ("key", get(&record, "key").clone()),
        ("member", get(&record, "member").clone()),
        ("protection", get(&record, "protection").clone()),
    ]);
    Ok(Done::new(told, json))
}

fn ledger(args: &Args) -> Result<Done, Fail> {
    args.takes(&["plain"], 1, 1)?;
    if args.word(0) != "new" {
        return Err(Fail::usage("Write: ledger new, or ledger new --plain"));
    }
    let is_encrypted = Home::open()?.new_ledger(args.has("plain"))?;
    let told = if is_encrypted {
        "Made the ledger.\n"
    } else {
        "Made a ledger that is not encrypted: whoever can read the data folder can read what the runs read and wrote.\n"
    };
    let json = object([("encrypted", Json::Bool(is_encrypted))]);
    Ok(Done::new(told, json))
}

fn secret(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 2, 2)?;
    if args.word(0) != "set" {
        return Err(Fail::usage("Write: secret set NAME"));
    }
    let name = args.word(1);
    crate::keys::of_secret(name)?;
    let home = Home::open()?;
    let value = unseen(&format!(
        "The value of {name}, which is not shown. Enter ends it, Ctrl-C leaves.\n> "
    ))?;
    home.keep_secret(name, &value)?;
    let spaced = if value.trim() == value {
        ""
    } else {
        "It begins or ends with a space, which no key of a model has. If that is a slip, set it again.\n"
    };
    Ok(Done::new(
        format!(
            "The key store of this computer has the secret.\n{spaced}For the key of a model: bind PROGRAM --secret model.PROVIDER=vault:{name}\nFor a secret of an adapter: bind PROGRAM --secret ADAPTER.NAME=vault:{name}\n"
        ),
        object([("place", word(format!("vault:{name}")))]),
    ))
}

fn adapter(args: &Args) -> Result<Done, Fail> {
    let home = Home::open()?;
    let local = Local::new(&home)?;
    match args.word(0) {
        "list" => {
            args.takes(&[], 1, 1)?;
            let mut told = String::new();
            let mut all = Vec::new();
            for (name, installed) in local.names() {
                let manifest = local.manifest(&name).unwrap_or(Json::Null);
                let version = text(&manifest, "version");
                let digest = local.digest(&name);
                let digest = digest.as_ref().map_or("", |digest| digest.as_str());
                let kind = if installed { "installed" } else { "built in" };
                let _ = writeln!(told, "{name} {version}, {kind}\n  {digest}");
                all.push(object([
                    ("installed", Json::Bool(installed)),
                    ("manifest", word(digest)),
                    ("name", word(&name)),
                    ("version", word(version)),
                ]));
            }
            Ok(Done::new(told, object([("adapters", Json::List(all))])))
        }
        "verify" => {
            args.takes(&[], 1, 2)?;
            let wanted: Vec<(String, String)> = if args.words.len() == 2 {
                let package = load(Path::new(args.word(1)))?.package()?;
                let pins = package.portable.adapters.iter();
                pins.map(|(name, pin)| (name.clone(), pin.digest.as_str().to_owned()))
                    .collect()
            } else {
                let names = local.names().into_keys();
                names
                    .filter_map(|name| {
                        let digest = local.digest(&name)?.as_str().to_owned();
                        Some((name, digest))
                    })
                    .collect()
            };
            for (name, pin) in &wanted {
                let same = local
                    .digest(name)
                    .is_some_and(|digest| digest.as_str() == pin);
                let ready = if same {
                    local.ready(name, pin)
                } else {
                    Err("adapter_mismatch".to_owned())
                };
                if let Err(reason) = ready {
                    let fail = local.explained(Fail::named(&reason));
                    return Err(Fail::new(&reason, format!("{name}: {}", fail.message)));
                }
            }
            let names = wanted.iter().map(|(name, _)| name.as_str());
            Ok(Done::new(
                format!("{} adapters are as they should be.\n", wanted.len()),
                object([("verified", words(names))]),
            ))
        }
        "pin" if args.words.len() == 1 => {
            args.takes(&["manifest", "program"], 1, 1)?;
            let (Some(manifest), Some(program)) = (args.one("manifest")?, args.one("program")?)
            else {
                return Err(Fail::usage(
                    "Name a program to lock, or --manifest FILE and --program FILE to install an adapter.",
                ));
            };
            let bytes = std::fs::read(manifest).map_err(|e| Fail::storage(manifest, &e))?;
            let read = Json::read(&bytes)
                .map_err(|_| Fail::new("adapter_mismatch", "The manifest is no JSON."))?;
            let one = local.install(&read, Path::new(program))?;
            Ok(Done::new(
                format!(
                    "Installed {} {}.\nPrograms that use it have to be locked, bound and approved again.\n",
                    one.name, one.version
                ),
                object([
                    ("manifest", word(one.digest.as_str())),
                    ("name", word(&one.name)),
                    ("version", word(&one.version)),
                ]),
            ))
        }
        "pin" => {
            args.takes(&["previous"], 2, 2)?;
            let path = Path::new(args.word(1));
            let source = load(path)?;
            let words = source.words()?;
            let previous = match args.one("previous")? {
                Some(old) => Some(load(Path::new(old))?.package()?),
                None if source.is_locked() => source.package().ok(),
                None => None,
            };
            let whole = program::locked(&home, &local, &words, previous.as_ref())?;
            let new = program::Source {
                bytes: whole.clone().into_bytes(),
            };
            let package = new.package()?.package_digest;
            let same = source.is_locked()
                && source
                    .package()
                    .is_ok_and(|old| old.package_digest == package);
            if !same {
                std::fs::write(path, whole).map_err(|e| Fail::storage(path.display(), &e))?;
            }
            let told = if same {
                format!("The program is locked already: {}\n", package.as_str())
            } else {
                format!("Locked. The package is {}\n", package.as_str())
            };
            Ok(Done::new(
                told,
                object([
                    ("changed", Json::Bool(!same)),
                    ("package", word(package.as_str())),
                ]),
            ))
        }
        _ => Err(Fail::usage(
            "Write: adapter pin, adapter verify or adapter list",
        )),
    }
}

/// A number that is written with a comma, the way that `rate` takes it.
fn with_point(given: &str) -> Option<String> {
    let is_number = given
        .bytes()
        .all(|b| b.is_ascii_digit() || b",.".contains(&b));
    let (whole, part) = given.rsplit_once(',').filter(|_| is_number)?;
    let written = if part.contains('.') || whole.contains(',') {
        given.replace(',', "")
    } else {
        format!("{}.{part}", whole.replace('.', ""))
    };
    Dec::from_outside(&written).ok().map(|_| written)
}

fn rate(args: &Args) -> Result<Done, Fail> {
    args.takes(&["day", "from"], 1, 1)?;
    let given = args.word(0);
    let (day, from) = (args.one("day")?, args.one("from")?);
    if let Some(written) = with_point(given) {
        return Err(Fail::usage(format!(
            "Write the lira with a point and without a comma: rate {written} --day 2026-12-25 --from WHERE"
        )));
    }
    let rate = if let Ok(lira) = Dec::from_outside(given) {
        let rate = day
            .and_then(|day| Date::parse(day).ok())
            .zip(from.map(harmless_name))
            .and_then(|(day, from)| Rate::by_hand(lira, day, &from));
        rate.ok_or_else(|| {
            Fail::usage(
                "Write: rate LIRA --day 2026-12-25 --from WHERE. The rate is above 0, and WHERE says where you have it from.",
            )
        })?
    } else {
        if day.is_some() || from.is_some() {
            return Err(Fail::usage(
                "A bulletin says its own day and number. Write: rate FILE",
            ));
        }
        let file = std::fs::read(given).map_err(|e| Fail::storage(given, &e))?;
        Rate::from_bulletin(&file).ok_or_else(|| Fail::named("rate_file"))?
    };
    let json = rate_json(&rate);
    Home::open()?.save_rate(&json)?;
    let told = format!(
        "1 USD = {} TRY, {} of {}. New runs count a limit in TRY with it, and with 5% more, for seven days.\n",
        rate.lira(),
        rate.from(),
        rate.day()
    );
    Ok(Done::new(told, json))
}

/// Refuses a key for a model that takes none, so that no place is kept for it.
fn no_key(given: &BTreeMap<String, String>) -> Result<(), Fail> {
    use mandate_models::{Profile, Runs};
    let mut providers = given
        .keys()
        .filter_map(|entry| entry.strip_prefix("model."));
    let local = providers.find(|provider| {
        Profile::named(provider).is_some_and(|profile| profile.runs == Runs::Ollama)
    });
    match local {
        Some(provider) => Err(Fail::usage(format!(
            "{provider} runs on this computer and needs no key. Leave --secret model.{provider} out."
        ))),
        None => Ok(()),
    }
}

/// Where a secret is found, as a person wrote it.
fn kept_at<'g>(
    given: &'g BTreeMap<String, String>,
    entry: &str,
) -> Result<Option<&'g String>, Fail> {
    let is_place = |from: &&String| {
        let is_of = |kind| from.starts_with(kind);
        ["env:", "file:", "vault:"].into_iter().any(is_of)
    };
    let from = given.get(entry).filter(is_place);
    if let Some(name) = from.and_then(|from| from.strip_prefix("vault:")) {
        crate::keys::of_secret(name)?;
    }
    Ok(from)
}

/// The models that the options name. Where data would go to one, a person at
/// the terminal reads where and agrees.
fn chosen(
    args: &Args,
    session: &Session,
    package: &mandate_lang::lock::Package,
    given: &BTreeMap<String, String>,
) -> Result<Option<Chosen>, Fail> {
    let wanted = Wanted {
        models: args.steps("model")?,
        endpoints: args.steps("endpoint")?,
        efforts: args.steps("effort")?,
        lengths: args.steps("max-output")?,
        countries: args.steps("country")?,
    };
    let has_secret = |entry: &str| given.contains_key(entry);
    if args.has("answers") && args.has("model") {
        return Err(Fail::usage(
            "Name a model with --model, or recorded answers with --answers, and not both.",
        ));
    }
    let Some(mut chosen) = wanted.choose(session, package, &has_secret)? else {
        return Ok(None);
    };
    for entry in &chosen.entries {
        if kept_at(given, entry)?.is_none() {
            return Err(Fail::usage(format!(
                "Write --secret {entry}=vault:NAME, --secret {entry}=env:VARIABLE or --secret {entry}=file:PATH"
            )));
        }
    }
    session.name_revisions(&mut chosen.usual, &mut chosen.by_step)?;
    let mut asked = Json::Object(
        [
            ("model".to_owned(), chosen.usual.clone()),
            (
                "models_by_step".to_owned(),
                Json::Object(chosen.by_step.clone()),
            ),
        ]
        .into(),
    );
    if chosen.by_step.is_empty()
        && let Json::Object(all) = &mut asked
    {
        all.remove("models_by_step");
    }
    match session.prices(package, &asked) {
        Err(fail) if !fail.reason.starts_with("rate_") => return Err(fail),
        _ => {}
    }
    session.hold_exams(&asked)?;
    if !chosen.told.is_empty() {
        let old = session.old_prices(&asked)?;
        let old = old.map_or(String::new(), |old| format!("{old}\n"));
        agree(&format!("{}{old}\n", chosen.told))?;
    }
    Ok(Some(chosen))
}

fn bind(args: &Args) -> Result<Done, Fail> {
    args.takes(
        &[
            "role",
            "in",
            "out",
            "answers",
            "secret",
            "model",
            "endpoint",
            "effort",
            "max-output",
            "country",
        ],
        1,
        1,
    )?;
    let session = Session::open()?;
    let home = &session.home;
    let package = load(Path::new(args.word(0)))?.package()?;
    let digest = package.package_digest.as_str().to_owned();
    let given = args.pairs("secret")?;
    no_key(&given)?;
    let chosen = chosen(args, &session, &package, &given)?;
    let known = roles(&package.program);
    let members = home.members()?;
    let mut holders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for one in args.options.get("role").into_iter().flatten() {
        let Some((role, member)) = one.split_once('=') else {
            return Err(Fail::usage("Write --role ROLE=MEMBER."));
        };
        if !known.contains_key(role) {
            let names: Vec<&str> = known.keys().map(String::as_str).collect();
            return Err(Fail::usage(format!(
                "The program has no role {role}. Its roles are: {}",
                names.join(", ")
            )));
        }
        home.give_role(member, role)?;
        let key = members.iter().find(|one| text(one, "member") == member);
        let key = key.map_or("", |one| text(one, "key")).to_owned();
        holders.entry(role.to_owned()).or_default().push(key);
    }
    for (role, label) in &known {
        if !holders.contains_key(role) {
            return Err(Fail::usage(format!(
                "Say who is {label}: --role {role}=MEMBER"
            )));
        }
    }
    let holders = holders.into_iter().map(|(role, mut keys)| {
        keys.sort();
        keys.dedup();
        (role, Json::List(keys.into_iter().map(word).collect()))
    });
    let holders = Json::Object(holders.collect());
    let manifests = package.portable.adapters.keys();
    let manifests = manifests.filter_map(|name| session.local.manifest(name));
    let adapters: Vec<_> = manifests
        .filter_map(|manifest| mandate_lang::adapter::Adapter::read(&manifest).ok())
        .collect();
    let mut secrets: BTreeMap<String, BTreeMap<String, Json>> = BTreeMap::new();
    let of_models = chosen.as_ref().map_or(&[][..], |chosen| &chosen.entries);
    for adapter in &adapters {
        for name in &adapter.secrets {
            let entry = format!("{}.{name}", adapter.name);
            let Some(from) = kept_at(&given, &entry)? else {
                return Err(Fail::usage(format!(
                    "Say where the secret {name} is found: --secret {entry}=vault:NAME after secret set NAME, --secret {entry}=env:VARIABLE or --secret {entry}=file:PATH"
                )));
            };
            home.save_secret(&entry, from)?;
            let of = secrets.entry(adapter.name.clone()).or_default();
            of.insert(name.clone(), word(entry));
        }
    }
    if let Some(entry) = given.keys().find(|entry| {
        !of_models.contains(entry)
            && !adapters.iter().any(|a| {
                a.secrets
                    .iter()
                    .any(|n| **entry == format!("{}.{n}", a.name))
            })
    }) {
        return Err(Fail::usage(format!(
            "No adapter of the program asks for {entry}, and no model that you name does."
        )));
    }
    for entry in of_models {
        if let Some(from) = kept_at(&given, entry)? {
            home.save_secret(entry, from)?;
        }
    }
    let secrets = secrets.into_iter();
    let secrets = secrets.map(|(name, all)| (name, Json::Object(all)));
    let answers = args
        .one("answers")?
        .map(|path| read_answers(Path::new(path)));
    let (model, tariff, by_step) = match chosen {
        Some(chosen) => (chosen.usual, None, chosen.by_step),
        None => {
            let (model, tariff) = session.model(&package, answers.transpose()?.as_ref())?;
            (model, tariff, BTreeMap::new())
        }
    };
    let mut binding = object([
        ("format", word("mandate/binding/1.0")),
        ("package", word(&digest)),
        ("model", model),
        ("roles", holders),
        ("secrets", Json::Object(secrets.collect())),
    ]);
    if let Json::Object(all) = &mut binding
        && !by_step.is_empty()
    {
        all.insert("models_by_step".to_owned(), Json::Object(by_step));
    }
    Binding::read(&binding, &Needs::of(&package, &adapters))
        .map_err(|refusal| Fail::new(refusal.reason, refusal.message))?;
    let spots = places(&package.program);
    let mut paths = BTreeMap::new();
    for (name, path) in args.paths()? {
        if !spots.iter().any(|spot| spot.name == name) {
            return Err(Fail::usage(format!(
                "The program has no input or output named {name}."
            )));
        }
        paths.insert(name, path.to_string_lossy().into_owned());
    }
    let bound = Bound {
        binding,
        tariff,
        paths,
    };
    let standing = session.standing(&package, &bound.binding)?;
    if standing == Standing::NoMonth {
        return Err(Fail::named("sample_missing"));
    }
    home.save_bound(&digest, &package.program.module, &bound)?;
    let id = mandate_ledger::digest(&bound.binding);
    let mut told = format!("Bound to this computer. The binding is {id}\n");
    for spot in &spots {
        let path = bound.paths.get(&spot.name);
        let path = path.map_or("to be named at each start", String::as_str);
        let _ = writeln!(told, "  {} ({}): {path}", spot.name, spot.label);
        let folder = bound.paths.get(&spot.name).filter(|_| spot.input.is_none());
        if folder.is_some_and(|folder| !Path::new(folder).is_dir()) {
            told.push_str("    This folder is not there yet. Make it before a run writes.\n");
        }
    }
    for model in models(&bound.binding) {
        let _ = writeln!(
            told,
            "  model: {} from {}",
            harmless_name(text(model, "model")),
            text(model, "provider")
        );
    }
    if is_live(&bound.binding) {
        match session.prices(&package, &bound.binding) {
            Err(fail) => {
                let _ = writeln!(told, "Before a run: {}", fail.message);
            }
            Ok(prices) => {
                for note in prices.notes {
                    let _ = writeln!(told, "Note: {note}");
                }
            }
        }
        for note in session.hold_exams(&bound.binding)? {
            let _ = writeln!(told, "Note: {note}");
        }
    }
    if standing == Standing::Unseen {
        let _ = writeln!(
            told,
            "The model is another one than before. The program writes nothing with it until the kept months are done again, a person has read what differs and it is approved after that: rehearse {}",
            args.word(0)
        );
        if !models(&bound.binding).into_iter().any(goes_out) {
            told.push_str(&retest(&session, &package, args.word(0)));
        }
    }
    Ok(Done::new(
        told,
        object([("binding", word(id)), ("package", word(digest))]),
    ))
}

/// Does the kept months again when the program says so, and shows numbers.
fn retest(session: &Session, package: &mandate_lang::lock::Package, program: &str) -> String {
    if package.portable.assurance.retest != Retest::Auto {
        return String::new();
    }
    let wish = Wish {
        program,
        key: None,
        map: None,
        input: None,
        paths: Paths::new(),
        answers: None,
        output: None,
        run: None,
        is_person: false,
    };
    let came = session.again(package, &wish);
    came.map_or_else(
        |fail| {
            format!(
                "The kept months were not done again: {} [{}]\n",
                fail.message, fail.reason
            )
        },
        |came| came.told,
    )
}

fn qualify(args: &Args) -> Result<Done, Fail> {
    args.takes(
        &[
            "endpoint",
            "effort",
            "max-output",
            "country",
            "secret",
            "limit",
        ],
        1,
        1,
    )?;
    let one = |option: &str| -> Result<BTreeMap<String, String>, Fail> {
        let given = args.one(option)?.into_iter();
        Ok(given.map(|one| (String::new(), one.to_owned())).collect())
    };
    let wanted = Wanted {
        models: [(String::new(), args.word(0).to_owned())].into(),
        endpoints: one("endpoint")?,
        efforts: one("effort")?,
        lengths: one("max-output")?,
        countries: one("country")?,
    };
    let limit = args.one("limit")?.map(|limit| {
        let (amount, currency) = limit.split_once(' ')?;
        let amount = Dec::from_outside(amount).ok()?;
        Money::new(amount, Currency::parse(currency).ok()?).ok()
    });
    if limit == Some(None) {
        return Err(Fail::usage(
            "Write the most that the exam may cost as --limit \"5.00 USD\".",
        ));
    }
    let given = args.pairs("secret")?;
    no_key(&given)?;
    let provider = args.word(0).split('/').next().unwrap_or_default();
    let entry = format!("model.{provider}");
    if let Some(other) = given.keys().find(|other| **other != entry) {
        return Err(Fail::usage(format!(
            "The exam asks for no secret {other}, only for {entry}."
        )));
    }
    let place = kept_at(&given, &entry)?;
    if given.len() == 1 && place.is_none() {
        return Err(Fail::usage(format!(
            "Write --secret {entry}=vault:NAME, --secret {entry}=env:VARIABLE or --secret {entry}=file:PATH"
        )));
    }
    let session = Session::open()?;
    let (told, record) = session.examine(&wanted, limit.flatten(), place.map(String::as_str))?;
    let notes = session.local.take_notes();
    let notes: String = notes.iter().map(|note| format!("Note: {note}\n")).collect();
    Ok(Done {
        code: if record.is_passed() {
            code::DONE
        } else {
            code::FAILED
        },
        told: format!("{told}{notes}"),
        json: record.json(),
    })
}

fn rehearse(args: &Args) -> Result<Done, Fail> {
    use std::io::IsTerminal as _;
    args.takes(
        &["key", "map", "set", "in", "answers", "output", "run"],
        1,
        1,
    )?;
    let session = Session::open()?;
    let run = args.one("run")?;
    let key = args.one("key")?;
    let is_first = key.is_some() && run.is_none();
    if !is_first && (args.has("set") || args.has("in")) {
        return Err(Fail::usage(
            "--set and --in belong to a month that is done for the first time, with --key and --map. A kept month and a run have their own.",
        ));
    }
    if run.is_some() && args.has("answers") {
        return Err(Fail::usage("A run that has ended takes no answers."));
    }
    let input = if is_first {
        let program = load(Path::new(args.word(0)))?.program()?;
        Some(parameters(&program, &args.pairs("set")?)?)
    } else {
        None
    };
    let is_terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let Came { code, told, json } = session.rehearse(&Wish {
        program: args.word(0),
        key,
        map: args.one("map")?,
        input,
        paths: args.paths()?,
        answers: args.one("answers")?,
        output: args.one("output")?,
        run,
        is_person: is_terminal && !args.has("json"),
    })?;
    Ok(Done { code, told, json })
}

fn sample(args: &Args) -> Result<Done, Fail> {
    let home = Home::open()?;
    match args.word(0) {
        "list" => {
            args.takes(&[], 1, 1)?;
            let months = home.months(None)?;
            let mut told = String::new();
            for month in &months {
                let json = month.json();
                let unseen = if month.next.is_some() {
                    ", and no person has seen what differs yet"
                } else {
                    ""
                };
                let _ = writeln!(
                    told,
                    "{} of {}: attempt {}, with {}{unseen}\n{}",
                    month.id,
                    harmless_name(&month.about.module),
                    get(&json, "attempt").to_canonical(),
                    text(&json, "model"),
                    numbers_told(get(&json, "numbers"))
                );
            }
            if months.is_empty() {
                told.push_str("No finished month is kept.\n");
            }
            let months = months.iter().map(Month::json).collect();
            Ok(Done::new(told, object([("months", Json::List(months))])))
        }
        "forget" => {
            args.takes(&[], 2, 2)?;
            let month = home.month(args.word(1))?;
            let month = month
                .ok_or_else(|| Fail::usage("No such month is kept. sample list names them."))?;
            let told = format!(
                "The month {} of {} is deleted with its input files, the finished table and what was compared. A program without a kept month is bound to no other model.",
                month.id,
                harmless_name(&month.about.module)
            );
            agree_to(&told, "delete it for good")?;
            month.forget()?;
            Ok(Done::new(
                "Deleted. The runs over it are still in the ledger.\n",
                object([("forgotten", word(&month.id))]),
            ))
        }
        _ => Err(Fail::usage("Write: sample list, or sample forget MONTH")),
    }
}

fn bound_program(
    session: &Session,
    path: &str,
) -> Result<(mandate_lang::lock::Package, Bound), Fail> {
    let package = load(Path::new(path))?.package()?;
    let bound = session.home.bound(package.package_digest.as_str())?;
    let bound = bound.ok_or_else(|| Fail::named("not_bound"))?;
    Ok((package, bound))
}

fn placed(package: &mandate_lang::lock::Package, bound: &Bound) -> Vec<Placed> {
    let spots = places(&package.program).into_iter();
    let one = |spot: program::Spot| Placed {
        path: bound.paths.get(&spot.name).cloned(),
        is_output: spot.input.is_none(),
        label: spot.label,
    };
    spots.map(one).collect()
}

/// What a person should know beside a card and does not sign: the places, where
/// the secrets are, how old the prices are, and a ledger that is not encrypted.
fn beside(
    session: &Session,
    package: &mandate_lang::lock::Package,
    bound: &Bound,
) -> Result<String, Fail> {
    let mut told = places_told(&placed(package, bound));
    let of_models = models(&bound.binding).into_iter();
    let of_models = of_models.map(|model| get(model, "secret"));
    let of_adapters = members(get(&bound.binding, "secrets"));
    let of_adapters = of_adapters.flat_map(|(_, all)| members(all).map(|(_, entry)| entry));
    let entries = of_models.chain(of_adapters).filter_map(as_text);
    for entry in entries.collect::<BTreeSet<_>>() {
        let place = session.home.secret_place(entry)?;
        let _ = writeln!(
            told,
            "The secret {} is read from {}.",
            harmless_name(entry),
            harmless_name(&place)
        );
    }
    if let Some(old) = session.old_prices(&bound.binding)? {
        let _ = writeln!(told, "{old}");
    }
    match session.hold_exams(&bound.binding) {
        Ok(counted) => {
            for note in counted {
                let _ = writeln!(told, "{note}");
            }
        }
        Err(fail) => {
            let _ = writeln!(told, "{}", fail.message);
        }
    }
    let months = session.home.months(Some(&package.program.module))?;
    told.push_str(&evidence(&months, package.package_digest.as_str()));
    if session.standing(package, &bound.binding)? != Standing::Known {
        told.push_str("The model is another one than before, and no person has read yet what it does differently with this version of the program in every kept month. This signature only lets the kept months be done again with it. Before the program writes with it you read what differs and sign again.\n");
    }
    if matches!(session.opened, Opened::Plain) {
        told.push_str("The ledger of this computer is not encrypted. What a run reads and what a model answers stands in it for everyone who can read the data folder.\n");
    }
    told.push('\n');
    Ok(told)
}

fn card(args: &Args) -> Result<Done, Fail> {
    args.takes(&["mode", "as"], 1, 1)?;
    let mode = args.mode("supervised", &["supervised", "live"])?;
    let session = Session::open()?;
    let (package, bound) = bound_program(&session, args.word(0))?;
    let card = session.package_card(&package, &bound.binding, mode, args.one("as")?)?;
    let places = placed(&package, &bound);
    let paths = places.iter().map(|one| {
        object([
            ("label", word(&one.label)),
            ("path", one.path.as_ref().map_or(Json::Null, word)),
        ])
    });
    let json = object([
        ("card", word(&card)),
        ("mode", word(mode)),
        ("places", Json::List(paths.collect())),
    ]);
    let beside = beside(&session, &package, &bound)?;
    Ok(Done::new(format!("{card}\n{beside}"), json))
}

fn approve(args: &Args) -> Result<Done, Fail> {
    args.takes(&["mode", "as"], 1, 1)?;
    let mode = args.mode("supervised", &["supervised", "live"])?;
    let session = Session::open()?;
    let (package, bound) = bound_program(&session, args.word(0))?;
    let standing = session.may_sign(&package, &bound.binding, mode)?;
    let beside = beside(&session, &package, &bound)?;
    let member = session.approve(&package, &bound.binding, mode, args.one("as")?, &beside)?;
    let mut told = format!("Approved by {member} for the mode {mode}.\n");
    if standing != Standing::Known {
        let _ = writeln!(
            told,
            "Now do the kept months again with the new model: rehearse {}",
            args.word(0)
        );
        told.push_str(&retest(&session, &package, args.word(0)));
    }
    Ok(Done::new(
        told,
        object([
            ("member", word(member)),
            ("mode", word(mode)),
            ("package", word(package.package_digest.as_str())),
        ]),
    ))
}

/// How many rows of a sheet are shown.
const MOST_ROWS: usize = 5;

/// The file that a trial would have written, with the first rows of each
/// sheet.
fn trial(told: &mut String, one: &Planned) {
    let _ = writeln!(
        told,
        "This mode writes nothing. The file would be {} ({}):",
        harmless_name(&one.file),
        harmless_name(&one.output)
    );
    for sheet in &one.sheets {
        let _ = writeln!(
            told,
            "  {}: {} rows",
            harmless_name(&sheet.name),
            sheet.rows.len()
        );
        if !sheet.rows.is_empty() {
            let _ = writeln!(told, "    {}", harmless_name(&sheet.columns.join(" | ")));
        }
        for row in sheet.rows.iter().take(MOST_ROWS) {
            let _ = writeln!(told, "    {}", harmless_name(&row.join(" | ")));
        }
        let more = sheet.rows.len().saturating_sub(MOST_ROWS);
        if more > 0 {
            let _ = writeln!(told, "    and {more} more");
        }
    }
}

fn trial_json(one: &Planned) -> Json {
    let sheets = one.sheets.iter().map(|sheet| {
        let rows = sheet.rows.iter().take(MOST_ROWS);
        let rows = rows.map(|row| words(row.iter().map(String::as_str)));
        object([
            ("columns", words(sheet.columns.iter().map(String::as_str))),
            ("first", Json::List(rows.collect())),
            ("name", word(&sheet.name)),
            ("rows", number(sheet.rows.len())),
        ])
    });
    object([
        ("file", word(&one.file)),
        ("output", word(&one.output)),
        ("sheets", Json::List(sheets.collect())),
    ])
}

/// How a run stands, in words and as an exit code.
fn told(seen: &Seen, notes: &[String]) -> Done {
    let mut told = format!("Run {} is {}.\n", seen.run, seen.state.replace('_', " "));
    if !seen.reason.is_empty() && seen.state == "failed" {
        let _ = writeln!(told, "{} [{}]", seen.sentence(), seen.reason);
    }
    if let Some(detail) = &seen.detail {
        let _ = writeln!(told, "Detail: {}", harmless_name(detail));
    }
    for (output, file) in &seen.files {
        let _ = writeln!(
            told,
            "Written: {} ({})",
            harmless_name(file),
            harmless_name(output)
        );
    }
    for one in &seen.planned {
        trial(&mut told, one);
    }
    for note in seen.notes.iter().chain(notes) {
        let _ = writeln!(told, "Note: {}", harmless_name(note));
    }
    if let Some(needs) = seen.needs() {
        let _ = writeln!(told, "{needs}");
    }
    let mut json = seen.json();
    if let Json::Object(all) = &mut json {
        let files = seen
            .files
            .iter()
            .map(|(output, file)| object([("file", word(file)), ("output", word(output))]));
        all.insert("files".to_owned(), Json::List(files.collect()));
        let planned = seen.planned.iter().map(trial_json).collect();
        all.insert("would_write".to_owned(), Json::List(planned));
        let detail = seen.detail.as_ref().map_or(Json::Null, word);
        all.insert("detail".to_owned(), detail);
        all.insert(
            "notes".to_owned(),
            Json::List(seen.notes.iter().chain(notes).map(word).collect()),
        );
    }
    let code = match seen.state.as_str() {
        "succeeded" => code::DONE,
        "failed" | "cancelled" => code::FAILED,
        _ => code::WAITS,
    };
    Done { code, told, json }
}

/// A session for a command that shows runs, with a word about what it cannot
/// show.
fn to_look() -> Result<Session, Fail> {
    let session = Session::to_look()?;
    if let Opened::Shut(fault) = session.opened {
        let fail = Fail::from(fault);
        eprintln!(
            "{} Until then the runs are shown without their content. [{}]",
            fail.message, fail.reason
        );
    }
    Ok(session)
}

fn start(args: &Args) -> Result<Done, Fail> {
    args.takes(&["mode", "set", "in", "out", "answers"], 1, 1)?;
    let mode = args.mode("test", &["test", "dry_run", "supervised", "live"])?;
    let answers = args.one("answers")?;
    if answers.is_some() && mode != "test" {
        return Err(Fail::usage(
            "Recorded answers for this mode belong to the binding: bind PROGRAM --answers FILE",
        ));
    }
    let session = Session::open()?;
    let source = load(Path::new(args.word(0)))?;
    let package = if mode == "test" {
        source.package_here(&session.home, &session.local)?
    } else {
        source.package()?
    };
    let input = parameters(&package.program, &args.pairs("set")?)?;
    let answers = answers.map(|path| read_answers(Path::new(path)));
    let order = Order {
        package: &package,
        mode,
        input: &input,
        paths: args.paths()?,
        answers: answers.transpose()?,
    };
    let seen = session.start(&order)?;
    Ok(told(&seen, &session.local.take_notes()))
}

fn driven(
    args: &Args,
    work: impl FnOnce(
        &mut mandate_engine::Engine<'_>,
        &str,
    ) -> Result<mandate_engine::Report, mandate_engine::Error>,
) -> Result<Done, Fail> {
    let session = Session::open()?;
    session.goes_on()?;
    let run = args.word(0);
    let seen = session.drive(run, |engine| work(engine, run))?;
    Ok(told(&seen, &session.local.take_notes()))
}

/// The request to stop is written first, and needs no key store. What is left
/// to do for the run comes after it.
fn cancel(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let run = args.word(0);
    if !Home::open()?.stop(Some(run))? {
        return Err(Fail::named("unknown_run"));
    }
    let end = || -> Result<Done, Fail> {
        let session = Session::to_look()?;
        if !session.opened.is_open() {
            let mut done = told(&session.seen(run)?, &[]);
            done.told = format!(
                "The run is asked to stop. The process that works on it ends it before its next request. If it does not end, run `cancel {run}` again once the key store gives the key of the ledger.\n"
            );
            return Ok(done);
        }
        let seen = match session.drive(run, |engine| engine.cancel(run)) {
            Err(fail) if fail.reason == "run_ended" => session.seen(run)?,
            seen => seen?,
        };
        Ok(told(&seen, &session.local.take_notes()))
    };
    end().map_err(|fail| Fail {
        message: format!(
            "The run is asked to stop. {} If the run has not ended by then, run `cancel {run}` again.",
            fail.message
        ),
        ..fail
    })
}

fn status(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 0, 1)?;
    let session = to_look()?;
    if args.words.len() == 1 {
        let mut done = told(&session.seen(args.word(0))?, &[]);
        done.code = code::DONE;
        return Ok(done);
    }
    let (runs, halted) = session.all()?;
    let mut told = String::new();
    if halted {
        told.push_str("Everything is halted. lift ends the halt.\n");
    }
    if runs.is_empty() {
        told.push_str("There is no run yet.\n");
    }
    for seen in &runs {
        let _ = write!(
            told,
            "{}  {}  {}  {}",
            seen.run, seen.state, seen.mode, seen.workflow
        );
        if !seen.waits.is_empty() {
            let _ = write!(told, "  {} open questions", seen.waits.len());
        }
        told.push('\n');
    }
    Ok(Done::new(
        told,
        object([
            ("halted", Json::Bool(halted)),
            ("runs", Json::List(runs.iter().map(Seen::json).collect())),
        ]),
    ))
}

fn waits(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 0, 0)?;
    let (runs, _) = to_look()?.all()?;
    let mut told = String::new();
    let mut all = Vec::new();
    for seen in &runs {
        for (nth, wait) in (1_usize..).zip(&seen.waits) {
            let what = match wait.kind.as_str() {
                "approve" => "asks for an approval",
                "budget" => "has reached a limit",
                "reconcile" => "does not know whether a file was written",
                _ => "has a question",
            };
            let until = wait.deadline.as_ref();
            let _ = writeln!(
                told,
                "{} {what}, for {}{}",
                seen.workflow,
                wait.label,
                until.map_or(String::new(), |d| format!(", until {d}")),
            );
            let next = if let Some(end) = seen.to_end() {
                format!("  {end}")
            } else if wait.is_over {
                format!(
                    "  The time is over. tick closes the question and the run {} fails; then start it again",
                    seen.run
                )
            } else {
                format!("  decide {} --nth {nth}", seen.run)
            };
            let _ = writeln!(told, "{next}");
            all.push(object([
                ("deadline", wait.deadline.as_ref().map_or(Json::Null, word)),
                ("kind", word(&wait.kind)),
                ("is_over", Json::Bool(wait.is_over)),
                ("nth", number(nth)),
                ("role", word(&wait.role)),
                ("run", word(&seen.run)),
                ("workflow", word(&seen.workflow)),
            ]));
        }
    }
    if all.is_empty() {
        told.push_str("Nothing waits for a person.\n");
    }
    Ok(Done::new(told, object([("waits", Json::List(all))])))
}

fn decide(args: &Args) -> Result<Done, Fail> {
    args.takes(&["nth", "as"], 1, 1)?;
    let nth = args.one("nth")?.unwrap_or("1").parse();
    let nth = nth.map_err(|_| Fail::usage("Write --nth with a number from 1."))?;
    let session = Session::open()?;
    let seen = session.decide(args.word(0), nth, args.one("as")?)?;
    Ok(told(&seen, &session.local.take_notes()))
}

fn stuck_told(run: &str, is_taken: bool, fail: &Fail) -> String {
    let how = if is_taken {
        "was taken up and broke off on the way. `status` shows how far it came."
    } else {
        "was not taken up."
    };
    format!("Run {run} {how} {} [{}]\n", fail.message, fail.reason)
}

/// What a tick says after the runs. `open` is how many wait for a person, when
/// that could be read.
fn tick_told(ticked: &Ticked, is_stuck: bool, end: Option<&Fail>, open: Option<usize>) -> String {
    let mut told = Vec::new();
    match ticked.erased.len() {
        0 => {}
        1 => told.push(
            "Erased stored values of 1 run, because the time to keep them is over.".to_owned(),
        ),
        n => told.push(format!(
            "Erased stored values of {n} runs, because the time to keep them is over."
        )),
    }
    if ticked.is_halted {
        told.push("Everything is halted, so no run went on, and no question whose time is over was closed. lift ends the halt.".to_owned());
    }
    match end {
        Some(fail) => told.push(format!(
            "The tick did not come to its end. {} [{}]",
            fail.message, fail.reason
        )),
        None if ticked.is_halted => {}
        None if is_stuck => told.push("Done what else was due.".to_owned()),
        None => told.push("Done what was due.".to_owned()),
    }
    if let Some(open) = open {
        told.push(format!("{open} runs wait for a person."));
    }
    format!("{}\n", told.join(" "))
}

fn error_json(fail: &Fail) -> Json {
    object([
        ("message", word(&fail.message)),
        ("reason", word(&fail.reason)),
    ])
}

/// Names each run that it took up also when an error comes after them.
fn tick(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 0, 0)?;
    let session = Session::open()?;
    let mut went_on = Vec::new();
    let mut stuck = Vec::new();
    let done = session.engine(&[], |engine| {
        engine.tick_each(&mut |run, due| {
            let (is_taken, error) = match due {
                Due::Done(report) => return went_on.push(report),
                Due::NotTaken(error) => (false, error),
                Due::Broken(error) => (true, error),
            };
            let fail = session.local.explained(Fail::from(error));
            stuck.push((run.to_owned(), is_taken, fail));
        })
    });
    let swept = session.sweep();
    let (ticked, mut end) = match done {
        Ok(ticked) => (ticked, swept.err()),
        Err(fail) => (Ticked::default(), Some(fail)),
    };
    let is_stuck = !stuck.is_empty();
    let is_silent = went_on.is_empty() && !is_stuck && ticked == Ticked::default();
    if let Some(fail) = end.take_if(|_| is_silent) {
        return Err(fail);
    }
    let mut all = String::new();
    let mut ran = Vec::new();
    for report in &went_on {
        match session.seen(&report.run) {
            Ok(seen) => {
                let done = told(&seen, &[]);
                all.push_str(&done.told);
                ran.push(done.json);
            }
            Err(fail) => {
                let _ = writeln!(all, "Run {} went on: {}.", report.run, report.state);
                ran.push(object([
                    ("run", word(&report.run)),
                    ("state", word(&report.state)),
                ]));
                end.get_or_insert(fail);
            }
        }
    }
    let (mut not_taken, mut broken) = (Vec::new(), Vec::new());
    let mut code = code::DONE;
    for (run, is_taken, fail) in stuck {
        let fail = crate::home::explained(fail);
        all.push_str(&stuck_told(&run, is_taken, &fail));
        let list = if is_taken {
            &mut broken
        } else {
            &mut not_taken
        };
        list.push(object([
            ("message", word(&fail.message)),
            ("reason", word(&fail.reason)),
            ("run", word(run)),
        ]));
        code = code.max(match fail.code {
            code::STORAGE | code::DIVERGED => fail.code,
            _ => code::WAITS,
        });
    }
    let notes = session.local.take_notes();
    for note in &notes {
        let _ = writeln!(all, "Note: {}", harmless_name(note));
    }
    let open = match session.all() {
        Ok((runs, _)) => Some(runs.iter().filter(|seen| !seen.waits.is_empty()).count()),
        Err(fail) => {
            end.get_or_insert(fail);
            None
        }
    };
    let end = end.map(crate::home::explained);
    code = code.max(end.as_ref().map_or(code::DONE, |fail| fail.code));
    all.push_str(&tick_told(&ticked, is_stuck, end.as_ref(), open));
    let mut json = object([
        ("broken_off", Json::List(broken)),
        ("erased", words(ticked.erased.iter().map(String::as_str))),
        ("halted", Json::Bool(ticked.is_halted)),
        ("not_taken_up", Json::List(not_taken)),
        ("notes", words(notes.iter().map(String::as_str))),
        ("waiting", open.map_or(Json::Null, number)),
        ("went_on", Json::List(ran)),
    ]);
    if let (Json::Object(json), Some(fail)) = (&mut json, &end) {
        json.insert("error".to_owned(), error_json(fail));
    }
    Ok(Done {
        code,
        told: all,
        json,
    })
}

fn halt(args: &Args, halted: bool) -> Result<Done, Fail> {
    args.takes(&[], 0, 0)?;
    let is_done = halted && Home::open()?.stop(None)?;
    if !is_done {
        Session::open()?.engine(
            &[],
            |engine| {
                if halted { engine.halt() } else { engine.lift() }
            },
        )?;
    }
    let told = if halted {
        "Everything is halted. Nothing starts, sends or goes on until lift. A run that is at work now ends as cancelled. A run that waits stays as it is, and decide and resume are refused.\n"
    } else {
        "The halt is over. decide answers what waits, and tick or resume goes on with the other runs.\n"
    };
    Ok(Done::new(told, object([("halted", Json::Bool(halted))])))
}

fn row(args: &Args) -> Result<Done, Fail> {
    args.takes(&["row", "sheet", "file"], 1, 1)?;
    let row = args.one("row")?.and_then(|row| row.parse().ok());
    let which = Which {
        row: row.ok_or_else(|| {
            Fail::usage("Name the row by its number in the spreadsheet: why RUN --row 5")
        })?,
        sheet: args.one("sheet")?,
        file: args.one("file")?,
    };
    let (told, json) = why(&Session::open()?, args.word(0), &which)?;
    Ok(Done::new(told, json))
}

fn replay(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 1, 1)?;
    let session = Session::open()?;
    let all = session.test_roles(args.word(0))?;
    let report = session.engine(&all, |engine| engine.replay(args.word(0), None))?;
    let told = if report.complete {
        "Every event came out again as it is stored. Nothing was called or written."
    } else {
        "Some values are erased, so not every event could be made again. The rules, the hashes and the signatures of the rest hold."
    };
    Ok(Done::new(
        format!("{told}\n"),
        object([
            ("complete", Json::Bool(report.complete)),
            ("run", word(report.run)),
            ("state", word(report.state)),
        ]),
    ))
}

fn erase(args: &Args) -> Result<Done, Fail> {
    if args.words.len() < 2 {
        let mut told = String::from("Write: erase RUN PURPOSE. A purpose is one of:");
        for (name, what) in PURPOSES {
            let _ = write!(told, "\n  {name}: {what}");
        }
        return Err(Fail::usage(told));
    }
    args.takes(&["as"], 2, 2)?;
    let session = Session::open()?;
    session.erase(args.word(0), args.word(1), args.one("as")?)?;
    Ok(Done::new(
        "Erased. Copies that left this ledger, such as exports and backups, are still there.\n",
        object([("erased", word(args.word(1))), ("run", word(args.word(0)))]),
    ))
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = match options.open(path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let told = format!("{} is there already. Nothing is replaced.", path.display());
            return Err(Fail::new("output_exists", told));
        }
        other => other.map_err(|e| Fail::storage(path.display(), &e))?,
    };
    let done = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if done.is_err() {
        let _ = std::fs::remove_file(path);
    }
    done.map_err(|e| Fail::storage(path.display(), &e))
}

fn export(args: &Args) -> Result<Done, Fail> {
    args.takes(&["out", "trust"], 1, 1)?;
    let Some(out) = args.one("out")? else {
        return Err(Fail::usage("Name the new file: --out FILE"));
    };
    let trust_at = args.one("trust")?;
    if let Some(trust) = trust_at
        && absolute(Path::new(trust))? == absolute(Path::new(out))?
    {
        return Err(Fail::usage(
            "Name two files: --out and --trust are the same.",
        ));
    }
    let session = Session::open()?;
    let run = args.word(0);
    let (bytes, trust, is_withheld) = session.export(run)?;
    write_new(Path::new(out), &bytes)?;
    let holds = if is_withheld {
        "The key of the ledger is lost, so the file says of every value only that it is withheld."
    } else {
        "The file holds the values of the run; give it only to those who may see them."
    };
    let mut told = format!("Exported {run} to {out}. {holds}\n");
    if let Some(path) = trust_at {
        let written = write_new(Path::new(path), trust.to_canonical().as_bytes());
        if written.is_err() {
            let _ = std::fs::remove_file(out);
        }
        written?;
        let _ = write!(
            told,
            "The keys to trust are in {path}. Hand them over by another way than the export. Then:\n  verify-journal {} --trust {}\n",
            quoted(out),
            quoted(path)
        );
    }
    Ok(Done::new(
        told,
        object([
            ("export", word(out)),
            ("run", word(run)),
            ("trust", trust_at.map_or(Json::Null, word)),
            ("withheld", Json::Bool(is_withheld)),
        ]),
    ))
}

fn mcp(args: &Args) -> Result<Done, Fail> {
    args.takes(&[], 0, 1)?;
    let folder = PathBuf::from(if args.words.is_empty() {
        "."
    } else {
        args.word(0)
    });
    let mut desk = desk::Here::open()?;
    let failed = |e: std::io::Error| Fail::storage(folder.display(), &e);
    let mut server = Server::new(&mut desk, &folder).map_err(failed)?;
    let mut input = std::io::stdin().lock();
    server
        .serve(&mut input, &mut std::io::stdout().lock())
        .map_err(failed)?;
    Ok(Done::new("", Json::Null))
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
