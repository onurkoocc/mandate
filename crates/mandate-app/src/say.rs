use mandate_engine::Error;
use mandate_lang::{Position, Problem};

use crate::mcp::Refused;
use crate::reasons::known;

/// What the program ends with. The page `docs/cli-1.0.md` explains each.
pub(crate) mod code {
    pub(crate) const DONE: u8 = 0;
    pub(crate) const PROBLEMS: u8 = 1;
    pub(crate) const USAGE: u8 = 2;
    pub(crate) const REFUSED: u8 = 3;
    pub(crate) const WAITS: u8 = 4;
    pub(crate) const FAILED: u8 = 5;
    pub(crate) const STORAGE: u8 = 6;
    pub(crate) const DIVERGED: u8 = 7;
}

/// What means that the ledger, a file or the system failed.
const FAILURES: [&str; 16] = [
    "damaged",
    "disk_full",
    "lost_ledger",
    "no_ledger_key",
    "no_permission",
    "no_space",
    "payload_key_lost",
    "secret_not_kept",
    "settings",
    "storage",
    "vault_bus_refused",
    "vault_denied",
    "vault_entry_locked",
    "vault_locked",
    "vault_twice",
    "vault_unavailable",
];

/// A text without anything that a terminal would obey. Lines stay lines.
pub(crate) fn harmless(text: &str) -> String {
    let one = |line: &str| line.chars().map(shown).collect::<String>();
    text.split('\n').map(one).collect::<Vec<_>>().join("\n")
}

/// The same for a name, which is one line.
pub(crate) fn harmless_name(name: &str) -> String {
    name.chars().map(shown).collect()
}

/// A word of a command line as the shell of this system takes it: `sh`, or
/// `PowerShell` on Windows.
pub(crate) fn quoted(word: &str) -> String {
    let is_windows = cfg!(windows);
    let is_plain =
        |c: char| c.is_alphanumeric() || "-_./:".contains(c) || (is_windows && c == '\\');
    if !word.is_empty() && !word.starts_with('-') && word.chars().all(is_plain) {
        return word.to_owned();
    }
    if !is_windows {
        return format!("'{}'", word.replace('\'', r"'\''"));
    }
    if !word.contains(['$', '`', '"', '\u{201c}', '\u{201d}', '\u{201e}']) {
        return format!("\"{word}\"");
    }
    let mut out = String::from("'");
    for c in word.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

fn shown(c: char) -> String {
    if c.is_control() || mandate_lang::is_unseen(c) {
        format!("[U+{:04X}]", u32::from(c))
    } else {
        c.to_string()
    }
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fail {
    pub(crate) code: u8,
    pub(crate) reason: String,
    pub(crate) message: String,
}

impl Fail {
    /// A refusal in its own words.
    pub(crate) fn new(reason: &str, message: impl Into<String>) -> Fail {
        let code = if FAILURES.contains(&reason) {
            code::STORAGE
        } else {
            code::REFUSED
        };
        Fail {
            code,
            reason: reason.to_owned(),
            message: message.into(),
        }
    }

    pub(crate) fn usage(message: impl Into<String>) -> Fail {
        Fail {
            code: code::USAGE,
            ..Fail::new("usage", message)
        }
    }

    pub(crate) fn storage(what: impl std::fmt::Display, error: &std::io::Error) -> Fail {
        use std::io::ErrorKind;
        let what = harmless_name(&what.to_string());
        if matches!(
            error.kind(),
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded
        ) {
            return Fail::about("no_space", &what);
        }
        if error.kind() == ErrorKind::NotFound {
            let told = format!(
                "{what} is not there. Look at the name and the folder that it is in, then give the command again."
            );
            return Fail::new("storage", told);
        }
        Fail::new("storage", format!("{what}: {error}"))
    }

    /// A refusal by the name of its reason, and what it is about.
    pub(crate) fn about(reason: &str, what: &str) -> Fail {
        let told = format!("{} ({})", sentence(reason), harmless_name(what));
        Fail::new(reason, told)
    }

    /// For a model: the reason and its fixed sentence. The message of a
    /// person may name files and folders, which are data of a run (JNL-8).
    pub(crate) fn bare(self) -> Refused {
        let told = sentence(&self.reason);
        Refused::new(&self.reason, told)
    }

    /// A refusal by the name of its reason.
    pub(crate) fn named(reason: &str) -> Fail {
        Fail::new(reason, sentence(reason))
    }

    pub(crate) fn problems(problems: &[Problem]) -> Fail {
        let all: Vec<String> = problems.iter().map(problem).collect();
        let reason = problems.first().map_or("problems", |one| one.reason);
        Fail {
            code: code::PROBLEMS,
            ..Fail::new(reason, all.join("\n"))
        }
    }
}

pub(crate) fn problem(one: &Problem) -> String {
    let place = match &one.position {
        Position::Line { line, column } => format!("line {line}, column {column}: "),
        Position::Member(path) if path.is_empty() => String::new(),
        Position::Member(path) => format!("{path}: "),
    };
    format!("{place}{} ({})", one.message, one.reason)
}

impl From<Error> for Fail {
    fn from(error: Error) -> Fail {
        let reason = error.reason().to_owned();
        match error {
            Error::Diverged(seq) => Fail {
                code: code::DIVERGED,
                ..Fail::new(
                    &reason,
                    format!("Event {seq} of the run does not come out again as it is stored."),
                )
            },
            Error::Ledger(error) => Fail {
                code: code::STORAGE,
                ..of_ledger(&reason, &error)
            },
            Error::Stopped => Fail::new(
                &reason,
                "The process was told to stop. `resume` goes on with the run.",
            ),
            Error::Refused(_) => Fail::named(&reason),
        }
    }
}

fn of_ledger(reason: &str, error: &mandate_ledger::Error) -> Fail {
    use mandate_ledger::Error;
    match error {
        Error::Broken { run, seq, .. } if !run.is_empty() => {
            let what = format!("{reason}, event {seq} of the run {run}");
            let told = Fail::about("damaged_ledger", &what);
            Fail::new(reason, told.message)
        }
        Error::Broken { .. } => {
            let told = Fail::about("damaged_ledger", reason);
            Fail::new(reason, told.message)
        }
        Error::Storage(what) | Error::NetworkDrive(what) => Fail::about(reason, what),
        _ => Fail::named(reason),
    }
}

impl From<mandate_vault::Fault> for Fail {
    fn from(fault: mandate_vault::Fault) -> Fail {
        Fail::named(fault.name())
    }
}

impl From<mandate_ledger::Error> for Fail {
    fn from(error: mandate_ledger::Error) -> Fail {
        Fail::from(Error::from(error))
    }
}

impl From<mandate_host::Refused> for Fail {
    fn from(refused: mandate_host::Refused) -> Fail {
        let sentence = match refused.reason {
            "missing_input" => "There is nothing at this path.".to_owned(),
            "wrong_input" => {
                "This is a folder where a file is expected, or the other way round.".to_owned()
            }
            reason => sentence(reason),
        };
        let told = format!("{sentence} ({})", harmless_name(&refused.name));
        Fail::new(refused.reason, told)
    }
}

impl From<Fail> for Refused {
    fn from(fail: Fail) -> Refused {
        let is_of_program = matches!(fail.code, code::PROBLEMS | code::USAGE);
        if is_of_program {
            return Refused::new(&fail.reason, fail.message);
        }
        fail.bare()
    }
}

const PAGES: &[(&str, &str)] = &[
    (
        "canonical.md",
        include_str!("../../../spec/v1/canonical.md"),
    ),
    ("decision.md", include_str!("../../../spec/v1/decision.md")),
    ("ir.md", include_str!("../../../spec/v1/ir.md")),
    ("journal.md", include_str!("../../../spec/v1/journal.md")),
    ("lock.md", include_str!("../../../spec/v1/lock.md")),
];

/// One plain sentence for a reason.
pub(crate) fn sentence(reason: &str) -> String {
    known(reason).map_or_else(
        || format!("It is refused as `{reason}`. `explain {reason}` tells more."),
        str::to_owned,
    )
}

/// What a reason means for whoever reads an export, where a rule of the
/// journal or of what stands in it has the reason.
pub(crate) fn of_export(reason: &str, rules: &[Rule]) -> Option<&'static str> {
    let is_of_export =
        |(page, _): &Rule| matches!(page.as_str(), "canonical.md" | "decision.md" | "journal.md");
    (crate::reasons::is_of_rules(reason) && rules.iter().any(is_of_export)).then_some(
        "When `verify-journal` gives this reason, the export does not hold what the ledger signed: it was changed, cut or damaged, or the document with the keys to trust is another one. Do not rely on that file. Ask whoever gave it to you for a new export, and for the keys by another way.",
    )
}

/// A page of the specification and the text of one of its rules.
pub(crate) type Rule = (String, String);

/// The sentence of a reason and the rules of the specification that name it.
pub(crate) fn explained(reason: &str) -> Option<(Option<&'static str>, Vec<Rule>)> {
    let quoted = format!("`{reason}`");
    let mut rules = Vec::new();
    for (page, text) in PAGES {
        let mut rule: Option<String> = None;
        let mut keep = |rule: Option<String>| {
            if let Some(rule) = rule.filter(|rule| rule.contains(&quoted)) {
                rules.push(((*page).to_owned(), rule));
            }
        };
        for line in text.lines() {
            if line.starts_with("- **") {
                keep(rule.replace(line.trim_start_matches("- ").to_owned()));
            } else if let Some(open) = rule.as_mut().filter(|_| line.starts_with("  ")) {
                open.push(' ');
                open.push_str(line.trim());
            } else {
                keep(rule.take());
            }
        }
        keep(rule);
    }
    let sentence = known(reason);
    (sentence.is_some() || !rules.is_empty()).then_some((sentence, rules))
}
