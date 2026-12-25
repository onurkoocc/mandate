use mandate_engine::Error;
use mandate_lang::{Position, Problem};

use crate::mcp::Refused;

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
        Fail {
            code: code::REFUSED,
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
        Fail {
            code: code::STORAGE,
            ..Fail::new("storage", format!("{what}: {error}"))
        }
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
            Error::Ledger(_) => Fail {
                code: code::STORAGE,
                ..Fail::named(&reason)
            },
            Error::Refused(_) | Error::Stopped => Fail::named(&reason),
        }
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
            "input_in_use" => "Another program has this file open for writing.".to_owned(),
            "unreadable" => "The system does not let this account read it.".to_owned(),
            reason => sentence(reason),
        };
        let told = format!("{sentence} ({})", refused.name);
        Fail::new(refused.reason, told)
    }
}

impl From<Fail> for Refused {
    fn from(fail: Fail) -> Refused {
        Refused::new(&fail.reason, fail.message)
    }
}

const SENTENCES: &[(&str, &str)] = &[
    (
        "adapter_failed",
        "The reader or writer gave no answer that can be used.",
    ),
    (
        "adapter_mismatch",
        "A reader or writer on this computer is not the one that the program pins. Run `adapter verify` with the program.",
    ),
    (
        "adapter_schema",
        "The manifest of the adapter has a schema that 1.0 does not take.",
    ),
    (
        "adapter_secret",
        "The secrets in the binding are not those that the adapter names. Bind the program again.",
    ),
    ("adapter_start", "The adapter does not start."),
    (
        "adapter_target",
        "The program of the adapter is not the one in its manifest, or the manifest has none for this system.",
    ),
    (
        "adapter_tools",
        "The adapter offers other tools than its manifest.",
    ),
    (
        "answer_too_late",
        "The time for this answer is over. The run asks again when it is still needed.",
    ),
    (
        "asks",
        "The run has asked as many questions as its budget allows.",
    ),
    (
        "binding",
        "The binding does not fit the program. Bind it again.",
    ),
    (
        "binding_package",
        "The binding belongs to another version of the program. Bind this version.",
    ),
    ("cancelled", "The run was cancelled."),
    (
        "column_missing",
        "The file has no row with all the column names that the program wants.",
    ),
    ("column_twice", "The file has a column name twice."),
    (
        "file_damaged",
        "The file is damaged or is not of this kind.",
    ),
    ("file_missing", "There is no such file."),
    (
        "file_name",
        "This is no name for a new file: use letters, digits, spaces, `-`, `_` and `.`.",
    ),
    (
        "halted",
        "Everything is halted. A person ends the halt with `lift`.",
    ),
    (
        "input_changed",
        "The input changed while it was read. Start again.",
    ),
    ("input_size", "The input is larger than one run may take."),
    ("key_ended", "The key of this member is past its end date."),
    (
        "key_not_bound",
        "The key of this member is not bound to the role. Bind the program again.",
    ),
    (
        "library_mismatch",
        "The program pins another version of the library than this Mandate has.",
    ),
    (
        "link",
        "A link stands where a file or folder is expected. Name the real place.",
    ),
    (
        "lost_ledger",
        "The ledger of this data folder is gone but its key is there. Put the ledger back; a new one would forget what was written.",
    ),
    (
        "missing_input",
        "A parameter of the workflow is missing. Give it with `--set name=value`.",
    ),
    (
        "missing_path",
        "An input or output has no file or folder. Give it with `--in name=path` or `--out name=path`, or bind it.",
    ),
    (
        "missing_secret",
        "A secret has no value: its variable is not set or its file cannot be read.",
    ),
    (
        "model_changed",
        "Another model answered than the approved one.",
    ),
    (
        "model_unavailable",
        "The model gave no answer. With recorded answers this means that a row has none.",
    ),
    (
        "no_question",
        "The run has no open question with this number.",
    ),
    ("no_random", "The system gives no secure random numbers."),
    ("no_space", "The disk is full."),
    (
        "no_tariff",
        "The program has a limit in money and the binding has no prices in that currency.",
    ),
    (
        "not_accepted",
        "The program used a value of the model that nobody has accepted.",
    ),
    (
        "not_private",
        "Other accounts can read this file or folder. Take their permission away.",
    ),
    (
        "not_reconcilable",
        "There is no write that an adapter can be asked about. A question about it is answered with `decide`.",
    ),
    (
        "not_utf8",
        "The text file is not in UTF-8. Save it as UTF-8.",
    ),
    (
        "not_visible_to_role",
        "The role may not see values of this class.",
    ),
    (
        "not_sent",
        "A write could not be sent. Nothing left this computer for it.",
    ),
    (
        "no_home",
        "There is no folder for the data of this account. Name one in MANDATE_HOME.",
    ),
    (
        "no_ledger_key",
        "The key of the ledger is gone from this data folder. Put the file ledger.key back.",
    ),
    ("no_model", "The program asks a model and none is bound."),
    (
        "no_terminal",
        "Only a person in an interactive terminal decides.",
    ),
    (
        "not_bound",
        "This version of the program is not bound to this computer. Run `bind`.",
    ),
    (
        "not_locked",
        "The file does not say which readers and writers it was made with. Run `adapter pin`.",
    ),
    (
        "open_actions",
        "Nobody knows yet whether a file was written.",
    ),
    (
        "operation_held",
        "Another run holds the same write and has not finished it.",
    ),
    (
        "output_exists",
        "A file of this name is there already. Nothing is replaced.",
    ),
    (
        "output_folder",
        "The output folder is not there or cannot be used.",
    ),
    (
        "package_not_approved",
        "This program is not approved here with this binding for this mode. Run `approve`.",
    ),
    ("payload_erased", "What this needs was erased."),
    (
        "refinement_failed",
        "A parameter does not hold the condition that the program sets for it.",
    ),
    ("role_not_held", "This member does not hold the role."),
    ("run_ended", "The run has ended."),
    ("run_is_driven", "Another process works on this run now."),
    (
        "sample_refused",
        "A person said that the shown rows are not right.",
    ),
    ("seconds", "The run used all the time of its budget."),
    ("sheet_missing", "The workbook has no sheet of this name."),
    ("spend", "The run reached its limit in money."),
    ("stale_lease", "Another process took over this run."),
    ("stopped", "The process was told to stop."),
    (
        "stored_changed",
        "The copy of an input that the run took has changed or is gone.",
    ),
    (
        "supervised_runs_missing",
        "This version needs more supervised runs that succeeded before a live one.",
    ),
    ("tokens", "The run reached its limit of tokens."),
    ("too_large", "The file is larger than one reading may take."),
    (
        "unknown_input",
        "The workflow has no parameter of this name.",
    ),
    (
        "unknown_key",
        "There is no key of this member here. Run `key new`.",
    ),
    (
        "unknown_run",
        "There is no run with this id. `status` lists them.",
    ),
    (
        "workbook_kind",
        "Only .xlsx workbooks without a password are read.",
    ),
    (
        "wrong_answer",
        "This is not an answer that the question takes.",
    ),
    ("wrong_input", "A parameter is not of its type."),
    ("wrong_kind", "This question is not decided in this way."),
];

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

fn known(reason: &str) -> Option<&'static str> {
    let found = SENTENCES.iter().find(|(name, _)| *name == reason);
    found.map(|(_, sentence)| *sentence)
}

/// One plain sentence for a reason.
pub(crate) fn sentence(reason: &str) -> String {
    known(reason).map_or_else(
        || format!("It is refused as `{reason}`. `explain {reason}` tells more."),
        str::to_owned,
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
