use std::io::{IsTerminal as _, Write as _};

use mandate_card::{AnswerForm, Kept, Request, Setting};
use mandate_engine::{Deed, Engine, Error, Form, Prepared};
use mandate_host::files::{Found, OutputFolder};
use mandate_lang::canonical::signed_bytes;
use mandate_lang::lock::Package;
use mandate_ledger::Purpose;
use mandate_runtime::{Date, Int, Json, Value};

use crate::home::{base64url, random};
use crate::json::{as_text, get, list, members, object, text, word};
use crate::program::money;
use crate::say::{Fail, harmless_name};
use crate::session::{Seen, Session, limit};

const PAGE: usize = 20;

/// Refuses everything that is not a person in front of a terminal.
pub(crate) fn person() -> Result<(), Fail> {
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        return Ok(());
    }
    Err(Fail::new(
        "no_terminal",
        "Only a person decides, in an interactive terminal that shows the whole card. Run this command in one, without a pipe.",
    ))
}

fn failed(error: &std::io::Error) -> Fail {
    Fail::storage("the terminal", error)
}

pub(crate) fn tell(text: &str) -> Result<(), Fail> {
    let mut out = std::io::stdout().lock();
    let done = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    done.map_err(|e| failed(&e))
}

fn left() -> Fail {
    Fail::new("left", "You left. Nothing was decided.")
}

pub(crate) fn listen(prompt: &str) -> Result<String, Fail> {
    tell(prompt)?;
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    if read.map_err(|e| failed(&e))? == 0 {
        return Err(left());
    }
    Ok(line.trim().to_owned())
}

/// The value that a person types, which the terminal does not show.
pub(crate) fn unseen(prompt: &str) -> Result<String, Fail> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(Fail::new(
            "no_terminal",
            "A person types the value, in an interactive terminal. Run this command in one, without a pipe.",
        ));
    }
    let value = read_unseen(prompt)?;
    if value.is_empty() {
        return Err(Fail::named("vault_value"));
    }
    if value.chars().any(char::is_control) {
        return Err(Fail::named("secret_form"));
    }
    Ok(value)
}

/// Reads a line of which the terminal shows nothing. Ctrl-C leaves, and what
/// was typed or pasted after the line is thrown away.
#[cfg(unix)]
fn read_unseen(prompt: &str) -> Result<String, Fail> {
    use nix::sys::termios::{LocalFlags, SetArg, Termios, tcgetattr, tcsetattr};
    use std::io::Read as _;

    struct Back(Termios);
    impl Drop for Back {
        fn drop(&mut self) {
            let _ = tcsetattr(std::io::stdin(), SetArg::TCSAFLUSH, &self.0);
        }
    }

    let failed = |error: nix::errno::Errno| failed(&error.into());
    let back = Back(tcgetattr(std::io::stdin()).map_err(failed)?);
    let mut quiet = back.0.clone();
    let shown = LocalFlags::ECHO | LocalFlags::ECHONL;
    let own = LocalFlags::ICANON | LocalFlags::ISIG | LocalFlags::IEXTEN;
    quiet.local_flags.remove(shown | own);
    tcsetattr(std::io::stdin(), SetArg::TCSAFLUSH, &quiet).map_err(failed)?;
    tell(prompt)?;
    let mut line = Vec::new();
    for byte in std::io::stdin().lock().bytes() {
        match byte.map_err(|e| self::failed(&e))? {
            b'\r' | b'\n' => {
                tell("\n")?;
                return String::from_utf8(line).map_err(|_| Fail::named("secret_form"));
            }
            3 | 4 => break,
            8 | 127 => while line.pop().is_some_and(|byte| byte & 0xc0 == 0x80) {},
            byte => line.push(byte),
        }
    }
    tell("\n")?;
    Err(Fail::new("left", "You left. Nothing was stored."))
}

/// The same with a tool of Windows, since the console has no other way to it
/// without unsafe code. It hands the value over as numbers, which no code page
/// changes, and past what a transcript records.
#[cfg(windows)]
fn read_unseen(prompt: &str) -> Result<String, Fail> {
    use std::process::{Command, Stdio};
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        $typed = Read-Host -AsSecureString; \
        $whole = New-Object System.Management.Automation.PSCredential('x', $typed); \
        $units = $whole.GetNetworkCredential().Password.ToCharArray() | ForEach-Object { [int]$_ }; \
        [Console]::Out.Write('=' + ($units -join ' '))";

    tell(prompt)?;
    let system = std::env::var_os("SystemRoot").unwrap_or_default();
    let tool = std::path::Path::new(&system)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let output = Command::new(tool)
        .args(["-NoProfile", "-NoLogo", "-Command", SCRIPT])
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| failed(&e))?;
    let said = String::from_utf8(output.stdout).unwrap_or_default();
    let units = said.strip_prefix('=').filter(|_| output.status.success());
    let units = units.map(|units| units.split_whitespace().map(str::parse::<u16>));
    let units = units.and_then(|units| units.collect::<Result<Vec<u16>, _>>().ok());
    let units = units.ok_or_else(|| {
        Fail::new(
            "left",
            "Nothing was typed that can be used. Nothing was stored.",
        )
    })?;
    String::from_utf16(&units).map_err(|_| Fail::named("secret_form"))
}

/// Shows a whole card, page after page.
pub(crate) fn show(card: &str) -> Result<(), Fail> {
    let lines: Vec<&str> = card.lines().collect();
    let pages = lines.len().div_ceil(PAGE);
    tell("\n")?;
    for (n, page) in (1..).zip(lines.chunks(PAGE)) {
        tell(&format!("{}\n", page.join("\n")))?;
        if n < pages {
            let more = format!("-- page {n} of {pages}: Enter for the next, q to leave -- ");
            if listen(&more)? == "q" {
                return Err(left());
            }
        }
    }
    tell("\n")
}

/// The number that only somebody who saw the end of the card can type.
fn number() -> Result<String, Fail> {
    let [a, b] = random::<2>()?;
    let n = u16::from_be_bytes([a, b]) % 9000;
    Ok(n.saturating_add(1000).to_string())
}

pub(crate) fn choose(choices: &[(&str, &str)]) -> Result<usize, Fail> {
    let code = number()?;
    let mut prompt = String::new();
    for (choice, what) in choices {
        prompt.push_str(&format!("To {what}, type: {choice} {code}\n"));
    }
    prompt.push_str("Anything else decides nothing.\n> ");
    let said = listen(&prompt)?;
    let found = choices
        .iter()
        .position(|(choice, _)| said == format!("{choice} {code}"));
    found.ok_or_else(left)
}

/// Shows where data would go, and lets a person agree to it.
pub(crate) fn agree(told: &str) -> Result<(), Fail> {
    agree_to(told, "bind the program to it; an approval has to follow")
}

/// Shows a text, and lets a person agree to what comes next.
pub(crate) fn agree_to(told: &str, what: &str) -> Result<(), Fail> {
    person()?;
    show(told)?;
    choose(&[("yes", what)]).map(|_| ())
}

impl Session {
    /// The member who decides: the named one, or the only one who can.
    fn member(&self, named: Option<&str>, holders: &[String]) -> Result<String, Fail> {
        if let Some(name) = named {
            return Ok(name.to_owned());
        }
        let all = self.home.members()?;
        let fits = |one: &&Json| holders.iter().any(|key| key == text(one, "key"));
        let fitting: Vec<&Json> = all.iter().filter(fits).collect();
        match fitting.as_slice() {
            [] => Err(Fail::new(
                "unknown_key",
                "Nobody here holds the role that decides this. Bind the program with --role ROLE=MEMBER.",
            )),
            [one] => Ok(text(one, "member").to_owned()),
            many => {
                let names: Vec<&str> = many.iter().map(|one| text(one, "member")).collect();
                Err(Fail::usage(format!(
                    "More than one member can decide this. Say who you are: --as {}",
                    names.join(" or --as ")
                )))
            }
        }
    }

    fn sign(&self, member: &str, prepared: &Prepared) -> Result<Json, Fail> {
        let key = self.home.member_key(member)?;
        let message = signed_bytes("mandate/decision/1.0", &prepared.record);
        Ok(object([
            ("record", prepared.record.clone()),
            (
                "signature",
                object([
                    ("alg", word("ed25519")),
                    ("sig", word(base64url(&key.sign(&message)))),
                ]),
            ),
        ]))
    }

    /// The card of a program, as an approval shows it.
    pub(crate) fn package_card(
        &self,
        package: &Package,
        binding: &Json,
        mode: &str,
        named: Option<&str>,
    ) -> Result<String, Fail> {
        let owner = crate::program::workflow(&package.program);
        let owner = owner.map_or("", |(_, flow)| flow.owner.name.as_str());
        let member = self.member(named, &holders(binding, owner))?;
        let form = Form::Package {
            package,
            binding,
            mode,
        };
        let prepared = self.engine(&[], |engine| engine.prepare(&member, &form))?;
        Ok(prepared.card)
    }

    /// Shows the card of a program and signs that it may run here.
    pub(crate) fn approve(
        &self,
        package: &Package,
        binding: &Json,
        mode: &str,
        named: Option<&str>,
        places: &str,
    ) -> Result<String, Fail> {
        person()?;
        let owner = crate::program::workflow(&package.program);
        let owner = owner.map_or("", |(_, flow)| flow.owner.name.as_str());
        let member = self.member(named, &holders(binding, owner))?;
        let form = Form::Package {
            package,
            binding,
            mode,
        };
        let prepared = self.engine(&[], |engine| engine.prepare(&member, &form))?;
        show(&prepared.card)?;
        tell(places)?;
        choose(&[("yes", "approve and sign")])?;
        let envelope = self.sign(&member, &prepared)?;
        self.engine(&[], |engine| engine.decide(&envelope, None))?;
        Ok(member)
    }

    /// Shows what would be erased and signs it.
    pub(crate) fn erase(&self, run: &str, purpose: &str, named: Option<&str>) -> Result<(), Fail> {
        if Purpose::of(purpose).is_none() {
            let told = format!(
                "There is no purpose {}. The purposes are: {}.",
                harmless_name(purpose),
                PURPOSES.map(|(name, _)| name).join(", ")
            );
            return Err(Fail::usage(told));
        }
        let held = self.held(run)?;
        if !held.iter().any(|one| one == purpose) {
            let held = if held.is_empty() {
                "nothing any more".to_owned()
            } else {
                held.join(", ")
            };
            let told = format!("The run holds nothing of the purpose {purpose}. It holds: {held}.");
            return Err(Fail::new("nothing_to_erase", told));
        }
        person()?;
        let owner = self.owner(run)?;
        let member = self.member(named, &owner)?;
        let all = self.test_roles(run)?;
        let form = Form::Erasure { run, purpose };
        let prepared = self.engine(&all, |engine| engine.prepare(&member, &form))?;
        show(&prepared.card)?;
        choose(&[("yes", "erase for good and sign")])?;
        let envelope = self.sign(&member, &prepared)?;
        self.engine(&all, |engine| engine.decide(&envelope, None))?;
        Ok(())
    }

    /// The purposes of which an ended run holds values.
    fn held(&self, run: &str) -> Result<Vec<String>, Fail> {
        let (is_end, held) = self.engine(&[], |engine| {
            engine.look(|tx| {
                let is_end = tx.run(run)?.state().is_end();
                let mut commits = Vec::new();
                for (event, _) in tx.events(run, 0)? {
                    slots(get(&event, "data"), &mut commits);
                }
                let mut held = std::collections::BTreeSet::new();
                for (commit, of) in commits {
                    if !held.contains(&of) && tx.payload(&commit)?.is_some() {
                        held.insert(of);
                    }
                }
                Ok((is_end, held))
            })
        })?;
        if is_end {
            return Ok(held.into_iter().collect());
        }
        Err(Fail::new(
            "run_order",
            format!(
                "The run has not ended, and its values are needed until then. Finish it, or stop it with: cancel {run}"
            ),
        ))
    }

    fn owner(&self, run: &str) -> Result<Vec<String>, Fail> {
        self.engine(&[], |engine| {
            engine.look(|tx| {
                let accepted = tx.run(run)?.accepted().clone();
                let binding = tx.binding(text(&accepted, "binding"))?;
                Ok(holders(
                    &binding.unwrap_or(Json::Null),
                    text(&accepted, "owner"),
                ))
            })
        })
    }

    /// Shows an open question, takes the answer and signs it.
    pub(crate) fn decide(&self, run: &str, nth: usize, named: Option<&str>) -> Result<Seen, Fail> {
        self.goes_on()?;
        person()?;
        let seen = self.seen(run)?;
        let wait = nth.checked_sub(1).and_then(|at| seen.waits.get(at));
        let Some(wait) = wait else {
            return Err(Fail::named("no_question"));
        };
        wait.in_time()?;
        self.engine(&[], |engine| engine.goes_on(run))?;
        let command = wait.command.clone();
        let asked = self.engine(&[], |engine| {
            engine.look(|tx| {
                let known = tx.run(run)?;
                let accepted = known.accepted().clone();
                let data = known.waits().get(&command).map(|wait| wait.data.clone());
                let data = data.unwrap_or(Json::Null);
                let request = tx.payload(text(get(&data, "request"), "commit"))?;
                let binding = tx
                    .binding(text(&accepted, "binding"))?
                    .unwrap_or(Json::Null);
                let manifest = tx.payload(text(get(&accepted, "manifest"), "commit"))?;
                let manifest = manifest.map_or(Json::Null, |one| one.value);
                let (_, program) = tx.package(text(&accepted, "package"))?;
                Ok((
                    request.map(|one| one.value),
                    binding,
                    places_of(&program, &manifest),
                ))
            })
        })?;
        let (Some(request), binding, places) = asked else {
            return Err(Fail::named("payload_erased"));
        };
        let member = self.member(named, &holders(&binding, &wait.role))?;
        let setting = Setting {
            role: &wait.label,
            workflow: &seen.workflow,
            deadline: wait.deadline.as_deref(),
        };
        let locale = mandate_card::LOCALE;
        let card = mandate_card::question(&request, &setting, Kept::Software, locale);
        let read = Request::read(&request);
        let (Some(card), Some(read)) = (card, read) else {
            return Err(Fail::named("no_card"));
        };
        if let Request::Reconcile { output, file, .. } = &read {
            tell(&self.found(&places, output, file))?;
        }
        show(&card.text)?;
        tell(&places_told(&places))?;
        let said = say(&read)?;
        self.goes_on()?;
        let deed = match &said {
            Said::Approve => Deed::Approve,
            Said::Decline => Deed::Decline,
            Said::Answer(value) => Deed::Answer(value),
            Said::Raise(limits) => Deed::RaiseLimits(limits),
            Said::Reconcile(answer) => Deed::Reconcile(answer),
        };
        let all = self.test_roles(run)?;
        let form = Form::Question { run, nth, deed };
        let prepared = self.engine(&all, |engine| engine.prepare(&member, &form))?;
        if prepared.card != card.text {
            return Err(Fail::new(
                "shown_mismatch",
                "The question changed while you read it. Nothing was decided; look again.",
            ));
        }
        let envelope = self.sign(&member, &prepared)?;
        let payload = match &said {
            Said::Answer(value) => Some(value),
            _ => None,
        };
        let decide =
            |engine: &mut Engine<'_>| -> Result<_, Error> { engine.decide(&envelope, payload) };
        self.engine(&all, decide)?;
        self.seen(run)
    }

    /// What lies in the output folder under the name of a write without an
    /// answer.
    fn found(&self, places: &[Placed], output: &str, file: &str) -> String {
        let mut told = String::from("\nWhat this computer finds now:\n");
        let of_output = |one: &&Placed| one.is_output && one.label == output;
        let mut paths = places.iter().filter(of_output);
        let Some(path) = paths.find_map(|one| one.path.as_deref()) else {
            told.push_str("  The folder of this run is not known any more.\n");
            return told;
        };
        let (shown, file_shown) = (harmless_name(path), harmless_name(file));
        let Ok(folder) = OutputFolder::open(std::path::Path::new(path)) else {
            told.push_str(&format!(
                "  The folder {shown} is not there now, so nobody can look for {file_shown}.\n"
            ));
            return told;
        };
        let found = match self.home.noted_write(path, file) {
            Some(plan) => folder.look(&plan),
            None => {
                let there = std::path::Path::new(path).join(file).symlink_metadata();
                match there {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Found::Nothing,
                    _ => Found::Other,
                }
            }
        };
        let what = match found {
            Found::Nothing => "is not there. It was not written",
            Found::Same => "is there, whole, as the run wanted to write it",
            Found::Other => {
                "is there or cannot be looked at, and it is not known to be what the run wanted to write. Open it and compare"
            }
        };
        told.push_str(&format!("  {file_shown} in {shown} {what}.\n"));
        told
    }
}

/// What the values of a run are for, as `erase` names them.
pub(crate) const PURPOSES: [(&str, &str); 12] = [
    ("input", "the parameters it was started with"),
    ("manifest", "the paths of its files and folders"),
    ("request", "what readers, the model and people were asked"),
    (
        "result",
        "what readers and the model answered, and the result",
    ),
    ("params", "what was to be written into files"),
    ("receipt", "the name, size and digest of written files"),
    ("detail", "what was found when something failed"),
    ("subject", "what a check or a person judged"),
    ("card", "the cards that people were shown"),
    ("decision_payload", "the answers of people"),
    ("file", "the digests of written files"),
    ("tariff", "the prices of the model"),
];

fn slots(json: &Json, out: &mut Vec<(String, String)>) {
    match json {
        Json::Object(all) => {
            let slot = (text(json, "commit"), text(json, "of"));
            if slot.0.is_empty() || slot.1.is_empty() {
                all.values().for_each(|one| slots(one, out));
            } else {
                out.push((slot.0.to_owned(), slot.1.to_owned()));
            }
        }
        Json::List(all) => all.iter().for_each(|one| slots(one, out)),
        _ => {}
    }
}

/// An input or output with the file or folder it stands for here.
pub(crate) struct Placed {
    pub(crate) label: String,
    pub(crate) is_output: bool,
    pub(crate) path: Option<String>,
}

/// The places of a run, from its program and its manifest.
fn places_of(program: &Json, manifest: &Json) -> Vec<Placed> {
    let defs = members(get(program, "defs"));
    defs.filter_map(|(name, one)| {
        let is_output = match text(one, "kind") {
            "input" => false,
            "output" => true,
            _ => return None,
        };
        let path = as_text(get(get(manifest, "paths"), name)).map(|path| {
            let taken = Json::read(path.as_bytes()).unwrap_or(Json::Null);
            as_text(get(&taken, "path")).unwrap_or(path).to_owned()
        });
        Some(Placed {
            label: text(one, "label").to_owned(),
            is_output,
            path,
        })
    })
    .collect()
}

/// The places as a person reads them beside a card, which does not have them.
pub(crate) fn places_told(places: &[Placed]) -> String {
    let mut told = String::from("The files and folders on this computer:\n");
    for place in places {
        let path = place.path.as_deref();
        told.push_str(&format!(
            "  {} {}: {}\n",
            if place.is_output { "into" } else { "from" },
            harmless_name(&place.label),
            harmless_name(path.unwrap_or("to be named at each start"))
        ));
    }
    told.push_str("They are not part of what you sign: a start can name others.\n\n");
    told
}

fn holders(binding: &Json, role: &str) -> Vec<String> {
    let keys = list(get(binding, "roles"), role).iter();
    keys.filter_map(|key| as_text(key).map(str::to_owned))
        .collect()
}

enum Said {
    Approve,
    Decline,
    Answer(Json),
    Raise(Json),
    Reconcile(&'static str),
}

fn json(value: &Value) -> Json {
    Json::read(value.to_canonical().as_bytes()).unwrap_or(Json::Null)
}

fn say(request: &Request) -> Result<Said, Fail> {
    let yes_no = || choose(&[("yes", "approve and sign"), ("no", "decline and sign")]);
    Ok(match request {
        Request::Criterion { .. } | Request::Write { .. } => match yes_no()? {
            0 => Said::Approve,
            _ => Said::Decline,
        },
        Request::Sample { .. } => Said::Answer(Json::Bool(yes_no()? == 0)),
        Request::Reconcile { .. } => {
            let answers = ["applied", "not_applied", "unknown"];
            let at = choose(&[
                ("applied", "say that the file was written"),
                ("not_applied", "say that it was not written"),
                ("unknown", "say that nobody knows"),
            ])?;
            Said::Reconcile(answers.get(at).copied().unwrap_or("unknown"))
        }
        Request::Budget { limits, .. } => {
            let at = choose(&[("raise", "raise the limits"), ("no", "decline and sign")])?;
            if at == 1 {
                return Ok(Said::Decline);
            }
            let limits = raised(limits)?;
            for (name, one) in members(&limits) {
                tell(&format!("  {name}: {}\n", limit(name, one)))?;
            }
            choose(&[("yes", "sign these limits")])?;
            Said::Raise(limits)
        }
        Request::Ask { answer, .. } => {
            let value = loop {
                let said = listen("Your answer, or an empty line to leave: ")?;
                if said.is_empty() {
                    return Err(left());
                }
                match answered(answer, &said).filter(|value| answer.takes(value)) {
                    Some(value) => break value,
                    None => tell("This is not an answer that the question takes.\n")?,
                }
            };
            choose(&[("yes", "sign this answer")])?;
            Said::Answer(json(&value))
        }
    })
}

fn answered(form: &AnswerForm, said: &str) -> Option<Value> {
    Some(match form {
        AnswerForm::Bool => Value::Bool(match said.to_lowercase().as_str() {
            "yes" => true,
            "no" => false,
            _ => return None,
        }),
        AnswerForm::Int => Value::Int(Int::from_outside(said).ok()?),
        AnswerForm::Text => Value::Text(said.to_owned()),
        AnswerForm::Date => Value::Date(Date::parse(said).ok()?),
        AnswerForm::Money(currency) => {
            let with = format!("{said} {currency}");
            Value::Money(money(said).or_else(|| money(&with))?)
        }
        AnswerForm::Enum { ty, choices } => {
            let fits = |one: &&mandate_card::Choice| one.label == said || one.name == said;
            let choice = choices.iter().find(fits)?;
            Value::Enum(mandate_runtime::Enum::new(ty, &choice.name).ok()?)
        }
    })
}

fn raised(limits: &Json) -> Result<Json, Fail> {
    let Json::Object(mut all) = limits.clone() else {
        return Err(Fail::named("wrong_kind"));
    };
    for (name, one) in &mut all {
        let now = limit(name, one);
        let said = listen(&format!(
            "New limit for {name} (now {now}), or Enter to keep it: "
        ))?;
        if said.is_empty() {
            continue;
        }
        let wrong = || {
            Fail::usage(format!(
                "{said:?} is no limit for {name}. Nothing was decided."
            ))
        };
        match one {
            Json::Object(spend) => {
                let currency = spend.keys().next().cloned().unwrap_or_default();
                let money = money(&said).or_else(|| money(&format!("{said} {currency}")));
                let money = money.filter(|money| money.currency().code() == currency);
                let amount = money.ok_or_else(wrong)?.amount().to_string();
                spend.insert(currency, word(amount));
            }
            _ => {
                let n = Int::from_outside(&said).map_err(|_| wrong())?;
                *one = Json::Number(n.to_string());
            }
        }
    }
    Ok(Json::Object(all))
}
