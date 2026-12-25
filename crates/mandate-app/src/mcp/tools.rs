use std::collections::BTreeMap;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use mandate_lang::ir::{
    CapabilityKind, Class, DefinitionKind, Named, Param, Place, Program, StepKind,
};
use mandate_lang::{Position, Problem, compile_ir, compile_text, lock, print_expr, print_type};
use mandate_runtime::Json;

use super::{
    PAGE, Refused, Server, Start, Test, given::parameters, member, object, save, text, word,
};

const LONGEST_WATCH: u64 = 50;
const USUAL_WATCH: u64 = 20;
const LOOK_AGAIN: Duration = Duration::from_millis(500);
const SHOWN_LINE: usize = 200;

pub(crate) struct Tool {
    pub(crate) name: &'static str,
    about: &'static str,
    changes: bool,
    takes: &'static [Member],
}

struct Member {
    name: &'static str,
    kind: Kind,
    needed: bool,
    about: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Whole,
    Object,
    Texts,
    Mode,
}

const fn needs(name: &'static str, kind: Kind, about: &'static str) -> Member {
    Member {
        name,
        kind,
        needed: true,
        about,
    }
}

const fn may(name: &'static str, kind: Kind, about: &'static str) -> Member {
    Member {
        name,
        kind,
        needed: false,
        about,
    }
}

const FILE: Member = needs(
    "file",
    Kind::Text,
    "The saved program, such as freight-check.mdt.",
);
const PARAMETERS: Member = may(
    "parameters",
    Kind::Object,
    "The parameters of the workflow by name. A date is \"2026-12-31\", a month \"2026-12\", money \"750.00 TRY\", an enum the name of its value; null when there is none.",
);

const TOOLS: [Tool; 7] = [
    Tool {
        name: "spec",
        about: "The language on two pages: how to write a program, every function and two whole examples. Read it before you write.",
        changes: false,
        takes: &[],
    },
    Tool {
        name: "check",
        about: "Checks a program and saves nothing. Gives every problem that is found with its line, its column and what to change, or a summary of what the program reads, writes and asks.",
        changes: false,
        takes: &[
            may(
                "program",
                Kind::Text,
                "The whole text of the program. Give this or file.",
            ),
            may("file", Kind::Text, "A saved program."),
        ],
    },
    Tool {
        name: "save",
        about: "Saves a program that has no problems as a new file, or as the next version when the name is taken. A file that is there is never changed, signed or not.",
        changes: true,
        takes: &[
            needs(
                "name",
                Kind::Text,
                "Small letters, digits, - and _, such as freight-check.",
            ),
            needs("program", Kind::Text, "The whole text of the program."),
        ],
    },
    Tool {
        name: "test",
        about: "Runs a saved program in the mode test with sample files and recorded answers, and gives the state it came to and the reason of a stop, but no data. No live model is ever called: a program that is bound to one is refused as model_outside unless answers are named. No output file is written. The built-in readers only read the samples; an adapter that a person has installed really runs, and a program whose installed adapter has a secret or a destination is refused as adapter_outside. The state waiting means that nothing went wrong up to a question, of the program or about rows that a model read; a person answers it in their terminal.",
        changes: true,
        takes: &[
            FILE,
            may(
                "samples",
                Kind::Texts,
                "For every input of the program the path of a sample file or folder inside the folder of this server.",
            ),
            PARAMETERS,
            may(
                "answers",
                Kind::Text,
                "For a program that calls a model, the path of a file inside the folder of this server: {\"format\":\"mandate/recorded/1.0\",\"answers\":[{\"give\":\"the text of one row\",\"answer\":{\"code\":\"A-1\"}}]}.",
            ),
        ],
    },
    Tool {
        name: "start",
        about: "Starts a saved program that a person has already approved, with the folders that the person bound. It is refused otherwise, and as model_outside when the program is bound to a live model: a person starts that one in a terminal.",
        changes: true,
        takes: &[
            FILE,
            may(
                "mode",
                Kind::Mode,
                "supervised, where a person sees the results before they are written, or live. Without it supervised.",
            ),
            PARAMETERS,
        ],
    },
    Tool {
        name: "watch",
        about: "Waits until a run changes its state, ends or needs a person, and gives its status. When the time is over it gives the status as it is; call again.",
        changes: false,
        takes: &[
            needs("run", Kind::Text, "The id of the run."),
            may(
                "state",
                Kind::Text,
                "The state you know. The answer comes when the run has another one.",
            ),
            may(
                "seconds",
                Kind::Whole,
                "How long to wait, 0 to 50. Without it 20.",
            ),
        ],
    },
    Tool {
        name: "status",
        about: "The state of one run, or of all runs, and what waits for a person. It shows no data of a run.",
        changes: false,
        takes: &[may(
            "run",
            Kind::Text,
            "The id of the run. Without it all runs.",
        )],
    },
];

pub(crate) fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

#[cfg(test)]
pub(crate) fn list_names() -> Vec<&'static str> {
    TOOLS.iter().map(|tool| tool.name).collect()
}

pub(crate) fn unknown(name: &str) -> String {
    let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
    format!(
        "There is no tool {name:?}. The tools are {}. No tool approves, declines, answers a question, binds, makes a key or reads a secret: a person does that in their own terminal.",
        names.join(", ")
    )
}

fn schema(kind: Kind) -> BTreeMap<String, Json> {
    let kinds = |name: &str| BTreeMap::from([("type".to_owned(), word(name))]);
    let mut schema = kinds(match kind {
        Kind::Text | Kind::Mode => "string",
        Kind::Whole => "integer",
        Kind::Object | Kind::Texts => "object",
    });
    match kind {
        Kind::Mode => {
            let modes = vec![word("supervised"), word("live")];
            schema.insert("enum".to_owned(), Json::List(modes));
        }
        Kind::Texts => {
            let each = Json::Object(kinds("string"));
            schema.insert("additionalProperties".to_owned(), each);
        }
        Kind::Text | Kind::Whole | Kind::Object => {}
    }
    schema
}

pub(crate) fn list() -> Json {
    let one = |tool: &Tool| {
        let members = tool.takes.iter().map(|member| {
            let mut schema = schema(member.kind);
            schema.insert("description".to_owned(), word(member.about));
            (member.name.to_owned(), Json::Object(schema))
        });
        let needed = tool.takes.iter().filter(|member| member.needed);
        let hints = object([
            ("destructiveHint", Json::Bool(false)),
            ("openWorldHint", Json::Bool(false)),
            ("readOnlyHint", Json::Bool(!tool.changes)),
        ]);
        object([
            ("annotations", hints),
            ("description", word(tool.about)),
            (
                "inputSchema",
                object([
                    ("additionalProperties", Json::Bool(false)),
                    ("properties", Json::Object(members.collect())),
                    (
                        "required",
                        Json::List(needed.map(|member| word(member.name)).collect()),
                    ),
                    ("type", word("object")),
                ]),
            ),
            ("name", word(tool.name)),
        ])
    };
    Json::List(TOOLS.iter().map(one).collect())
}

pub(crate) fn fits(tool: &Tool, arguments: &Json) -> Result<(), Refused> {
    let wrong = |message: String| Err(Refused::new("arguments", message));
    let Json::Object(given) = arguments else {
        return wrong("The arguments are one object.".to_owned());
    };
    for name in given.keys() {
        if !tool.takes.iter().any(|member| member.name == name) {
            let names: Vec<&str> = tool.takes.iter().map(|member| member.name).collect();
            return wrong(format!(
                "The tool {} takes no {name:?}; it takes {}.",
                tool.name,
                if names.is_empty() {
                    "nothing".to_owned()
                } else {
                    names.join(", ")
                }
            ));
        }
    }
    for member in tool.takes {
        let Some(value) = given.get(member.name) else {
            if member.needed {
                return wrong(format!("The tool {} needs {:?}.", tool.name, member.name));
            }
            continue;
        };
        let (is_right, expected) = match (member.kind, value) {
            (Kind::Text, value) => (matches!(value, Json::Text(_)), "a text"),
            (Kind::Whole, value) => (
                matches!(value, Json::Number(n) if n.parse::<u64>().is_ok()),
                "a whole number",
            ),
            (Kind::Object, value) => (matches!(value, Json::Object(_)), "an object"),
            (Kind::Texts, value) => (
                matches!(value, Json::Object(all)
                    if all.values().all(|one| matches!(one, Json::Text(_)))),
                "an object of texts",
            ),
            (Kind::Mode, value) => (
                matches!(value, Json::Text(mode) if mode == "supervised" || mode == "live"),
                "supervised or live",
            ),
        };
        if !is_right {
            return wrong(format!("Write {:?} as {expected}.", member.name));
        }
    }
    Ok(())
}

impl Server<'_> {
    pub(crate) fn run(&mut self, tool: &str, arguments: &Json) -> Result<Json, Refused> {
        let given = |name| text(arguments, name);
        let needed = |name| given(name).unwrap_or_default();
        match tool {
            "check" => {
                let bytes = match (given("program"), given("file")) {
                    (Some(program), None) => program.as_bytes().to_vec(),
                    (None, Some(file)) => save::read(&self.program(file)?)?,
                    _ => {
                        return Err(Refused::new(
                            "arguments",
                            "Give the text of a program or the name of a saved file, one of the two.",
                        ));
                    }
                };
                Ok(checked(&bytes))
            }
            "save" => self.save(needed("name"), needed("program")),
            "test" => {
                let (file, program, parameters) = self.order(needed("file"), arguments)?;
                let mut samples = BTreeMap::new();
                if let Some(Json::Object(all)) = member(arguments, "samples") {
                    for (name, path) in all {
                        if let Json::Text(path) = path {
                            samples.insert(name.clone(), save::inside(&self.folder, path)?);
                        }
                    }
                }
                samples_fit(&program, &samples)?;
                let answers = given("answers").map(|path| save::inside(&self.folder, path));
                let test = Test {
                    file,
                    samples,
                    parameters,
                    answers: answers.transpose()?,
                };
                self.desk.test(&test)
            }
            "start" => {
                let (file, _, parameters) = self.order(needed("file"), arguments)?;
                let start = Start {
                    file,
                    mode: given("mode").unwrap_or("supervised").to_owned(),
                    parameters,
                };
                self.desk.start(&start)
            }
            "watch" => {
                let seconds = match member(arguments, "seconds") {
                    Some(Json::Number(n)) => n.parse().unwrap_or(LONGEST_WATCH),
                    _ => USUAL_WATCH,
                };
                self.watch(needed("run"), given("state"), seconds)
            }
            "status" => match given("run") {
                Some(run) => self.desk.status(run),
                None => Ok(object([("runs", self.desk.runs()?)])),
            },
            _ => Ok(word(PAGE)),
        }
    }

    fn program(&self, file: &str) -> Result<PathBuf, Refused> {
        if !file.ends_with(".mdt") {
            return Err(Refused::new(
                "file_name",
                "Name a program, a file that ends with .mdt.",
            ));
        }
        save::inside(&self.folder, file)
    }

    fn order(&self, file: &str, arguments: &Json) -> Result<(PathBuf, Program, Json), Refused> {
        let path = self.program(file)?;
        let bytes = save::read(&path)?;
        let program = lock::split(&bytes).map_or(&bytes[..], |parts| parts.program);
        let Ok((reading, _)) = compile_text(program) else {
            return Err(Refused::new(
                "has_problems",
                "This program has problems. Call check with its name and change what it says.",
            ));
        };
        let nothing = Json::Null;
        let given = member(arguments, "parameters").unwrap_or(&nothing);
        let parameters = parameters(&reading.program, given)?;
        Ok((path, reading.program, parameters))
    }

    fn save(&mut self, name: &str, program: &str) -> Result<Json, Refused> {
        let bytes = program.as_bytes();
        if bytes.starts_with(b"{") {
            return Err(Refused::new(
                "not_text",
                "Save the program as text, not as IR.",
            ));
        }
        if lock::split(bytes).is_ok_and(|parts| parts.portable.is_some()) {
            return Err(Refused::new(
                "trailer",
                "Give the program alone, without the line `--- mandate portable 1.0` and what follows it.",
            ));
        }
        let result = checked(bytes);
        if member(&result, "ok") != Some(&Json::Bool(true)) {
            let count = match member(&result, "problems") {
                Some(Json::List(problems)) => problems.len(),
                _ => 0,
            };
            return Err(Refused::new(
                "has_problems",
                format!(
                    "Nothing was saved: the program has {count} problems. Call check and change what it says."
                ),
            ));
        }
        let saved = save::save(&self.folder, name, program, self.desk)?;
        let told = if saved.is_new {
            "It is saved and not approved. Test it, then let a person bind and approve it in their terminal."
        } else {
            "This file already holds the same program; nothing was written."
        };
        Ok(object([
            ("file", word(&saved.file)),
            ("next", word(told)),
            (
                "previous",
                saved.previous.as_deref().map_or(Json::Null, word),
            ),
            ("saved", Json::Bool(saved.is_new)),
        ]))
    }

    fn watch(&mut self, run: &str, known: Option<&str>, seconds: u64) -> Result<Json, Refused> {
        let time = Duration::from_secs(seconds.min(LONGEST_WATCH));
        let begun = Instant::now();
        loop {
            let status = self.desk.status(run)?;
            let state = text(&status, "state").unwrap_or_default();
            let is_moving = matches!(state, "accepted" | "running");
            let is_news = known.map_or(!is_moving, |known| known != state);
            let left = time.saturating_sub(begun.elapsed());
            if is_news || left.is_zero() {
                return Ok(status);
            }
            sleep(left.min(LOOK_AGAIN));
        }
    }
}

fn samples_fit(program: &Program, samples: &BTreeMap<String, PathBuf>) -> Result<(), Refused> {
    let refuse = |message: String| Err(Refused::new("samples", message));
    let is_input = |name: &String| {
        let known = program.defs.get(name);
        known.is_some_and(|one| matches!(one.kind, DefinitionKind::Input { .. }))
    };
    if let Some(name) = samples.keys().find(|name| !is_input(name)) {
        return refuse(format!("The program has no input {name:?}."));
    }
    let mut inputs = program.defs.keys().filter(|name| is_input(name));
    match inputs.find(|name| !samples.contains_key(*name)) {
        Some(name) => refuse(format!(
            "Give a sample for the input {name:?}; a test never reads the real files."
        )),
        None => Ok(()),
    }
}

fn checked(bytes: &[u8]) -> Json {
    if bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'{')
    {
        return match compile_ir(bytes) {
            Ok((program, _)) => summary(&program, &[]),
            Err(problems) => refused(bytes, &problems),
        };
    }
    let program = match lock::split(bytes) {
        Ok(parts) => parts.program,
        Err(refusal) => return refused(bytes, &[Problem::in_text(bytes, refusal)]),
    };
    match compile_text(program) {
        Ok((reading, _)) => summary(&reading.program, &reading.dropped),
        Err(problems) => refused(program, &problems),
    }
}

fn refused(source: &[u8], problems: &[Problem]) -> Json {
    let one = |problem: &Problem| {
        let mut all = BTreeMap::from([
            ("change".to_owned(), word(&problem.message)),
            ("reason".to_owned(), word(problem.reason)),
        ]);
        if let Some(name) = &problem.name {
            all.insert("name".to_owned(), word(name));
        }
        match &problem.position {
            Position::Line { line, column } => {
                let written = source.split(|b| *b == b'\n').nth(line.saturating_sub(1));
                let written = String::from_utf8_lossy(written.unwrap_or_default());
                let written: String = written.trim().chars().take(SHOWN_LINE).collect();
                all.insert("line".to_owned(), Json::Number(line.to_string()));
                all.insert("column".to_owned(), Json::Number(column.to_string()));
                all.insert("text".to_owned(), Json::Text(written));
            }
            Position::Member(path) => {
                all.insert("path".to_owned(), word(path));
            }
        }
        Json::Object(all)
    };
    object([
        (
            "next",
            word(
                "Change these and check again; names are looked at before types, so more may follow.",
            ),
        ),
        ("ok", Json::Bool(false)),
        ("problems", Json::List(problems.iter().map(one).collect())),
    ])
}

fn class_name(class: Class) -> &'static str {
    match class {
        Class::Public => "public",
        Class::Internal => "internal",
        Class::Confidential => "confidential",
        Class::Restricted => "restricted",
    }
}

fn summary(program: &Program, dropped: &[Named]) -> Json {
    let mut result = BTreeMap::from([
        (
            "digest".to_owned(),
            word(mandate_lang::program_digest(program).as_str()),
        ),
        ("ok".to_owned(), Json::Bool(true)),
    ]);
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for (name, one) in program.defs.iter() {
        match &one.kind {
            DefinitionKind::Input {
                place,
                label,
                class,
            } => inputs.push(object([
                ("class", word(class_name(*class))),
                ("label", word(label)),
                ("name", word(name)),
                (
                    "type",
                    word(match place {
                        Place::File => "File",
                        Place::Folder => "Folder",
                    }),
                ),
            ])),
            DefinitionKind::Output { label } => {
                outputs.push(object([("label", word(label)), ("name", word(name))]));
            }
            DefinitionKind::Workflow(flow) => {
                let one = |param: &Param| (param.name.clone(), word(&print_type(&param.ty)));
                let ignored = flow.body.steps.iter().filter_map(|step| match &step.kind {
                    StepKind::Ignore { value, reason } => Some(object([
                        ("reason", word(reason)),
                        ("value", word(&print_expr(value))),
                    ])),
                    _ => None,
                });
                let model = flow.caps.iter().find_map(|cap| match &cap.kind {
                    CapabilityKind::Infer { max_class } => Some(word(class_name(*max_class))),
                    _ => None,
                });
                let whole = |n: Option<u64>| n.map_or(Json::Null, |n| Json::Number(n.to_string()));
                let spend = flow.budget.spend.as_ref();
                let spend = spend.map(|s| Json::Text(format!("{} {}", s.amount, s.currency)));
                result.extend([
                    ("workflow".to_owned(), word(name)),
                    ("owner".to_owned(), word(&flow.owner.name)),
                    (
                        "parameters".to_owned(),
                        Json::Object(flow.params.iter().map(one).collect()),
                    ),
                    ("ignored".to_owned(), Json::List(ignored.collect())),
                    ("model_sees_up_to".to_owned(), model.unwrap_or(Json::Null)),
                    (
                        "budget".to_owned(),
                        object([
                            ("asks", whole(flow.budget.asks)),
                            ("minutes", whole(Some(flow.budget.time_minutes))),
                            ("spend", spend.unwrap_or(Json::Null)),
                            ("tokens", whole(flow.budget.tokens)),
                        ]),
                    ),
                ]);
            }
            _ => {}
        }
    }
    let unused = dropped.iter().map(|named| word(&named.name)).collect();
    result.extend([
        ("inputs".to_owned(), Json::List(inputs)),
        ("outputs".to_owned(), Json::List(outputs)),
        ("unused_imports".to_owned(), Json::List(unused)),
    ]);
    Json::Object(result)
}
