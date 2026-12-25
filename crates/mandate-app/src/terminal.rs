use std::io::{IsTerminal as _, Write as _};

use mandate_card::{AnswerForm, Kept, Request, Setting};
use mandate_engine::{Deed, Engine, Error, Form, Prepared};
use mandate_host::files::{Found, OutputFolder};
use mandate_lang::canonical::signed_bytes;
use mandate_lang::lock::Package;
use mandate_runtime::{Date, Int, Json, Value};

use crate::home::{base64url, random};
use crate::json::{as_text, get, list, members, object, text, word};
use crate::program::money;
use crate::say::Fail;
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

fn tell(text: &str) -> Result<(), Fail> {
    let mut out = std::io::stdout().lock();
    let done = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    done.map_err(|e| failed(&e))
}

fn left() -> Fail {
    Fail::new("left", "You left. Nothing was decided.")
}

fn listen(prompt: &str) -> Result<String, Fail> {
    tell(prompt)?;
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    if read.map_err(|e| failed(&e))? == 0 {
        return Err(left());
    }
    Ok(line.trim().to_owned())
}

/// Shows a whole card, page after page.
fn show(card: &str) -> Result<(), Fail> {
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

fn choose(choices: &[(&str, &str)]) -> Result<usize, Fail> {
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
        choose(&[("yes", "approve and sign")])?;
        let envelope = self.sign(&member, &prepared)?;
        self.engine(&[], |engine| engine.decide(&envelope, None))?;
        Ok(member)
    }

    /// Shows what would be erased and signs it.
    pub(crate) fn erase(&self, run: &str, purpose: &str, named: Option<&str>) -> Result<(), Fail> {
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
        person()?;
        let seen = self.seen(run)?;
        let wait = nth.checked_sub(1).and_then(|at| seen.waits.get(at));
        let Some(wait) = wait else {
            return Err(Fail::named("no_question"));
        };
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
                Ok((
                    request.map(|one| one.value),
                    binding,
                    manifest.map(|one| one.value),
                ))
            })
        })?;
        let (Some(request), binding, manifest) = asked else {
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
            tell(&self.found(manifest.as_ref(), output, file))?;
        }
        show(&card.text)?;
        let said = say(&read)?;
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
    fn found(&self, manifest: Option<&Json>, output: &str, file: &str) -> String {
        let nothing = Json::Null;
        let paths = get(manifest.unwrap_or(&nothing), "paths");
        let mut told = String::from("\nWhat this computer finds now:\n");
        for (_, path) in members(paths) {
            let path = as_text(path).unwrap_or_default();
            let Some(plan) = self.home.noted_write(path, file) else {
                continue;
            };
            let Ok(folder) = OutputFolder::open(std::path::Path::new(path)) else {
                continue;
            };
            told.push_str(match folder.look(&plan) {
                Found::Nothing => "  The file is not there. It was not written.\n",
                Found::Same => "  The file is there, whole, as the run wanted to write it.\n",
                Found::Other => "  Something of this name is there, and it is not what the run wanted to write.\n",
            });
            return told;
        }
        told.push_str(&format!(
            "  Nothing is known about {file} in {output}. Look yourself.\n"
        ));
        told
    }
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
        Request::Sample { .. } | Request::Retest { .. } => Said::Answer(Json::Bool(yes_no()? == 0)),
        Request::Reconcile { .. } => {
            let answers = ["applied", "not_applied", "unknown"];
            let at = choose(&[
                ("written", "say that the file was written"),
                ("missing", "say that it was not written"),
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
