//! What stands on a card, on whole texts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mandate_card::{
    AnswerForm, Card, Erasure, Kept, LOCALE, Request, Setting, Shown, Sight, erasure, package,
    printed, question, sight,
};
use mandate_lang::canonical::digest;
use mandate_lang::ir::Type;
use mandate_lang::{compile_text, program_digest, to_json};
use mandate_runtime::{Json, Value};

const PROGRAM: &str = include_str!("claims.mdt");

/// Compares with a stored text, or stores it when `MANDATE_UPDATE_CARDS` is
/// set. A person reads the difference before it is committed.
fn golden(name: &str, text: &str, stored: &str) {
    if std::env::var_os("MANDATE_UPDATE_CARDS").is_some() {
        let path = format!("{}/tests/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        return std::fs::write(path, text).unwrap();
    }
    assert_eq!(text, stored, "{name}");
}

fn json(text: &str) -> Json {
    Json::read(text.as_bytes()).unwrap()
}

fn setting(deadline: Option<&str>) -> Setting<'_> {
    Setting {
        role: "Clerk",
        workflow: "Claims",
        deadline,
    }
}

fn shown(request: &Request) -> String {
    let stored = request.to_json();
    assert_eq!(Request::read(&stored).as_ref(), Some(request));
    let card = question(&stored, &setting(None), Kept::Software, LOCALE).unwrap();
    assert_eq!(
        Some(card.clone()),
        question(&stored, &setting(None), Kept::Software, LOCALE)
    );
    card.text
}

fn typed(name: &str, args: Vec<Type>) -> Type {
    Type {
        at: Default::default(),
        name: name.to_owned(),
        currency: None,
        args,
    }
}

fn rows(text: &str) -> Sight {
    let (reading, _) = compile_text(PROGRAM.as_bytes()).unwrap();
    let ty = typed("Table", vec![typed("Claim", vec![])]);
    let value = Value::from_json(&json(text)).unwrap();
    sight(&reading.program, Some(&ty), &value)
}

const CLAIMS: &str = r#"[
    {"$row":{"amount":{"$currency":"TRY","$money":"1250.5"},"day":{"$some":{"$date":"2026-12-31"}},"no":"C-1","state":{"$enum":"State.open"}},
     "$source":[{"input":"claims","name":"claims.csv","row":2}]},
    {"$inferred":{"amount":{"$currency":"TRY","$money":"3"},"day":null,"no":"","state":{"$enum":"State.closed"}}}]"#;

#[test]
fn a_file_is_shown_whole_with_the_labels_of_the_program() {
    let text = shown(&Request::Write {
        output: "Results".to_owned(),
        file: "C-1.csv".to_owned(),
        shown: vec![Shown {
            label: "rows".to_owned(),
            value: rows(CLAIMS),
        }],
        irreversible: false,
    });
    golden("write", &text, include_str!("write.txt"));
}

#[test]
fn a_value_cannot_pose_as_a_line_and_hides_no_character() {
    let request = Request::Ask {
        question: "Pay A\u{202e}1\u{200b}\0\nThis question has no deadline.?".to_owned(),
        shown: vec![],
        answer: AnswerForm::Bool,
    };
    let text = question(
        &request.to_json(),
        &setting(Some("2027-01-15T09:00:00.000Z")),
        Kept::Software,
        LOCALE,
    );
    let text = text.unwrap().text;
    golden("ask", &text, include_str!("ask.txt"));
}

#[test]
fn a_budget_and_a_choice_come_back_from_what_is_stored() {
    let text = shown(&Request::Budget {
        dimension: "tokens".to_owned(),
        limits: json(r#"{"asks":2,"seconds":300,"spend":{"USD":"1.5"},"tokens":1000}"#),
        used: json(r#"{"tokens":0}"#),
    });
    assert!(text.contains("money for the model: 1.5 USD\n"), "{text}");
    let other = Json::Text("made-up".to_owned());
    assert_eq!(
        question(&other, &setting(None), Kept::Software, LOCALE),
        None
    );
    let stored = Request::Ask {
        question: "Which one?".to_owned(),
        shown: vec![],
        answer: AnswerForm::Bool,
    };
    assert_eq!(
        question(&stored.to_json(), &setting(None), Kept::Software, "xx"),
        None
    );
}

/// The documents of one approval, which name each other by digest.
#[derive(Clone)]
struct Papers {
    package: Json,
    program: Json,
    binding: Json,
}

fn set(json: &mut Json, name: &str, value: Json) {
    let Json::Object(members) = json else {
        panic!("{json:?}");
    };
    members.insert(name.to_owned(), value);
}

const PINS: &str = r#"{"adapters":{"adapters.csv":{"manifest":"MANIFEST","version":"1.0.0"}},
    "assurance":{"retest":"stop","sample_rows":3,"supervised_runs":1},
    "format":"mandate/package/1.0","isolation":"defined",
    "libraries":{"std.table":{"digest":"LIBRARY","version":"1.0.0"}}}"#;

impl Papers {
    fn of(text: &str) -> Papers {
        let (reading, _) = compile_text(text.as_bytes()).unwrap();
        let manifest = json(include_str!("csv.json"));
        let manifest = digest("mandate/adapter/1.0", &manifest);
        let library = digest("mandate/library/1.0", &Json::Null);
        let pins = PINS.replace("MANIFEST", manifest.as_str());
        let mut package = json(&pins.replace("LIBRARY", library.as_str()));
        let program = program_digest(&reading.program).as_str().to_owned();
        set(&mut package, "program", Json::Text(program));
        let papers = Papers {
            package,
            program: to_json(&reading.program),
            binding: json(include_str!("binding.json")),
        };
        papers.bound()
    }

    /// The same with a binding that names the package as it is now.
    fn bound(mut self) -> Papers {
        let package = digest("mandate/package/1.0", &self.package);
        let package = Json::Text(package.as_str().to_owned());
        set(&mut self.binding, "package", package);
        self
    }

    fn with(&self, name: &str, value: &str) -> Papers {
        let mut papers = self.clone();
        set(&mut papers.binding, name, json(value));
        papers
    }

    fn card_with(&self, manifests: &[Json], mode: &str) -> Option<Card> {
        let kept = Kept::Software;
        let Papers {
            package: pins,
            program,
            binding,
        } = self;
        package(pins, program, binding, manifests, mode, kept, LOCALE)
    }

    fn card(&self) -> Option<String> {
        let card = self.card_with(&[json(include_str!("csv.json"))], "live");
        card.map(|card| card.text)
    }

    /// The card without the line that holds the digest of the binding, which
    /// every change of a binding changes and no person can read.
    fn told(&self) -> Option<String> {
        let card = self.card()?;
        let lines = card.lines();
        let told: Vec<_> = lines
            .filter(|line| !line.starts_with("  Settings of this computer "))
            .collect();
        assert_eq!(told.len().checked_add(1), Some(card.lines().count()));
        Some(told.join("\n"))
    }
}

#[test]
fn a_package_is_shown_with_what_it_may_do_and_how_often_it_asks() {
    let papers = Papers::of(PROGRAM);
    let manifests = [json(include_str!("csv.json"))];
    let live = papers.card_with(&manifests, "live").unwrap();
    golden("package", &live.text, include_str!("package.txt"));
    let supervised = papers.card_with(&manifests, "supervised").unwrap().text;
    assert!(supervised.contains("an approval by Owner for each file it writes, up to 1\n"));
    let mut auto = papers.clone();
    let looser = r#"{"retest":"auto","sample_rows":3,"supervised_runs":1}"#;
    set(&mut auto.package, "assurance", json(looser));
    let auto = auto.bound().card().unwrap();
    assert!(auto.contains("Going on with another model always needs a new approval."));
    assert!(!auto.contains("without asking you"));
    assert!(!live.text.contains("later release"));
    assert_eq!(papers.card_with(&[], "live"), None);
    assert_eq!(papers.card_with(&manifests, "test"), None);
    assert_eq!(
        live.template, "sha256:f716bcfc720d037754a96050ae5b212136a760966e33586ed16df76e61e8b09a",
        "a card that reads otherwise needs another LAYOUT or other words, and this digest"
    );
}

/// The claims program with two steps that ask a model.
fn twice() -> Papers {
    Papers::of(&PROGRAM.replace(
        "  let same = check(",
        "  let again = infer_each(c.rows, as: Read, give: r => r.no, prompt: \"Look again.\")\n  \
         ignore(again.done, \"compared\")\n  ignore(again.failed, \"compared\")\n  let same = check(",
    ))
}

const LOCAL: &str = r#"{"provider":"ollama","endpoint":"http://localhost:1/v1","model":"small:1","revision":"3f1c","effort":null,"max_output_tokens":2000,"secret":null,"destination":null}"#;
const AWAY: &str = r#"{"provider":"anthropic","endpoint":"https://models.example/v1","model":"large","revision":null,"effort":"high","max_output_tokens":77,"secret":"model.anthropic","destination":{"company":"Made-up Inc.","country":"US"}}"#;

#[test]
fn a_card_shows_all_that_the_binding_says_of_each_model() {
    let asks = |model: &str| twice().with("model", model);
    let steps = format!("{{\"again\":{AWAY}}}");
    let card = asks(LOCAL).with("models_by_step", &steps).card().unwrap();
    let (first, again) = card
        .split_once("  The step again asks another model:\n")
        .unwrap();
    for part in [
        "small:1 from ollama",
        "Exactly 3f1c.",
        "Ollama on this computer",
        "told: Read",
    ] {
        assert!(first.contains(part), "{part}: {first}");
    }
    for part in [
        "    large from anthropic, at https://models.example/v1\n",
        "at the effort high.",
        "at most 77 tokens.",
        "the secret model.anthropic of",
        "Data goes to Made-up Inc. in US.",
        "in any country",
        "not even to count its tokens",
        "told: Look again.",
    ] {
        assert!(again.contains(part), "{part}: {again}");
        assert!(!first.contains(part), "{part}: {first}");
    }
    let studio = LOCAL.replace("ollama", "lmstudio");
    let card = asks(&studio).card().unwrap();
    assert!(card.contains("Nobody can see here whether"), "{card}");
    let recorded = asks(&LOCAL.replace("ollama", "recorded")).card().unwrap();
    assert!(
        recorded.contains("No model. The answers come from a file with recorded answers, 3f1c.")
    );
    assert!(!recorded.contains("Data goes to"), "{recorded}");
    let recorded = asks(&AWAY.replace("\"anthropic\"", "\"recorded\""))
        .card()
        .unwrap();
    for part in [
        "No model.",
        "large from recorded, at https://models.example/v1",
        "at the effort high.",
        "at most 77 tokens.",
        "the secret model.anthropic of",
        "Made-up Inc. in US",
    ] {
        assert!(recorded.contains(part), "{part}: {recorded}");
    }
}

/// Documents that differ from this one in one member: each value is another one,
/// or empty, or null, and each object lacks a member or has one more.
fn changed(json: &Json, place: &str) -> Vec<(String, Json)> {
    let mut out = vec![];
    change(json, place, &mut out);
    out.retain(|(_, other)| other != json);
    out
}

fn change(json: &Json, place: &str, out: &mut Vec<(String, Json)>) {
    let word = |text: &str| Json::Text(text.to_owned());
    let others = match json {
        Json::Object(members) => {
            let mut more = members.clone();
            more.insert("another".to_owned(), word("another"));
            out.push((format!("{place}/another"), Json::Object(more)));
            for name in members.keys() {
                let mut fewer = members.clone();
                fewer.remove(name);
                out.push((format!("{place} without {name}"), Json::Object(fewer)));
            }
            for (name, value) in members {
                let mut inner = vec![];
                change(value, &format!("{place}/{name}"), &mut inner);
                for (place, value) in inner {
                    let mut members = members.clone();
                    members.insert(name.clone(), value);
                    out.push((place, Json::Object(members)));
                }
            }
            return;
        }
        Json::List(items) => {
            for (at, value) in items.iter().enumerate() {
                let mut inner = vec![];
                change(value, &format!("{place}/{at}"), &mut inner);
                for (place, value) in inner {
                    let mut items = items.clone();
                    if let Some(one) = items.get_mut(at) {
                        *one = value;
                    }
                    out.push((place, Json::List(items)));
                }
            }
            return;
        }
        Json::Text(text) if text == "stop" => vec![word("auto"), word("")],
        Json::Text(text) if text.starts_with("sha256:") => {
            vec![word(&format!("sha256:{}", "7".repeat(64))), word("")]
        }
        Json::Text(_) => vec![word("another"), word(""), Json::Null],
        Json::Number(_) => vec![Json::Number("7".to_owned()), Json::Null],
        _ => vec![word("another"), word("")],
    };
    let others = others.into_iter().map(|other| (place.to_owned(), other));
    out.extend(others);
}

/// DEC-67: whatever K and B cover changes what the card tells, or there is no
/// card.
#[test]
fn no_member_of_a_package_or_a_binding_changes_behind_the_card() {
    let mut problems = vec![];
    let (mut tried, mut told) = (0, 0);
    let recorded = LOCAL.replace("ollama", "recorded");
    let plain = twice();
    let steps = |model: &str| format!("{{\"again\":{model}}}");
    let mut all = vec![("as it is", plain.clone())];
    for model in [LOCAL, AWAY, &recorded] {
        let bound = plain.with("model", model);
        all.push((model, bound.with("models_by_step", &steps(AWAY))));
        all.push((model, bound.with("models_by_step", &steps(&recorded))));
        all.push((model, bound));
    }
    for (model, papers) in &all {
        let shown = papers.told();
        assert!(shown.is_some(), "{model}");
        let mut changes = vec![];
        for (place, package) in changed(&papers.package, "package") {
            let other = Papers {
                package,
                ..papers.clone()
            };
            changes.push((place, other.bound()));
        }
        for (place, binding) in changed(&papers.binding, "binding") {
            let other = Papers {
                binding,
                ..papers.clone()
            };
            changes.push((place, other));
        }
        for (place, other) in changes {
            tried += 1;
            let other = other.told();
            told += usize::from(other.is_some());
            if other == shown {
                problems.push(format!("{place} with {model}"));
            }
        }
    }
    println!("{tried} changes, {told} on a card");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(told > 60 && tried > 2 * told, "{tried} {told}");
}

/// Two roles may have one label (IR-40), and the card still says which of them
/// a key gets.
#[test]
fn a_card_tells_two_roles_of_one_label_apart() {
    let papers = Papers::of(&PROGRAM.replace("role clerk \"Clerk\"", "role clerk \"Owner\""));
    let key = |n: char| format!("\"sha256:{}\"", n.to_string().repeat(64));
    let (a, b, c) = (key('a'), key('b'), key('c'));
    let one = papers.with("roles", &format!(r#"{{"clerk":[{a},{b}],"owner":[{c}]}}"#));
    let other = papers.with("roles", &format!(r#"{{"clerk":[{a}],"owner":[{b},{c}]}}"#));
    assert_ne!(one.told().unwrap(), other.told().unwrap());
}

/// JNL-95, each form as it is stored.
#[test]
fn what_a_person_is_asked_is_stored_in_the_form_of_the_page() {
    let shown = vec![Shown {
        label: "Number".to_owned(),
        value: Sight::Plain(Value::Text("C-1".to_owned())),
    }];
    let row = json(
        r#"[{"$row":{"no":"C-1"},"$source":[{"input":"claims","name":"claims.csv","row":2}]},{"$inferred":{"no":"C-2"}}]"#,
    );
    let row = match rows(&row.to_canonical()) {
        Sight::List(rows) => rows,
        other => vec![other],
    };
    let ask = |answer| Request::Ask {
        question: "Which?".to_owned(),
        shown: shown.clone(),
        answer,
    };
    let choices = vec![mandate_card::Choice {
        name: "yes".to_owned(),
        label: "Yes".to_owned(),
    }];
    let enum_of = AnswerForm::Enum {
        ty: "Reply".to_owned(),
        choices,
    };
    let limits = json(r#"{"spend":{"USD":"1.5"},"tokens":1000}"#);
    let used = json(r#"{"tokens":7}"#);
    let of_question = |answer: &str| {
        format!(
            r#"{{"answer":{answer},"ask":"question","question":"Which?","shown":[{{"label":"Number","value":"C-1"}}]}}"#
        )
    };
    for (request, stored) in [
        (ask(AnswerForm::Bool), of_question(r#"{"is":"bool"}"#)),
        (ask(AnswerForm::Int), of_question(r#"{"is":"int"}"#)),
        (ask(AnswerForm::Text), of_question(r#"{"is":"text"}"#)),
        (ask(AnswerForm::Date), of_question(r#"{"is":"date"}"#)),
        (
            ask(AnswerForm::Money("TRY".to_owned())),
            of_question(r#"{"currency":"TRY","is":"money"}"#),
        ),
        (
            ask(enum_of),
            of_question(r#"{"choices":[{"label":"Yes","name":"yes"}],"is":"enum","ty":"Reply"}"#),
        ),
        (
            Request::Criterion {
                label: "It is paid".to_owned(),
                shown: shown.clone(),
            },
            r#"{"ask":"criterion","label":"It is paid","shown":[{"label":"Number","value":"C-1"}]}"#.to_owned(),
        ),
        (
            Request::Write {
                output: "Results".to_owned(),
                file: "a.csv".to_owned(),
                shown: shown.clone(),
                irreversible: false,
            },
            r#"{"ask":"write","file":"a.csv","irreversible":false,"output":"Results","shown":[{"label":"Number","value":"C-1"}]}"#.to_owned(),
        ),
        (
            Request::Reconcile {
                output: "Results".to_owned(),
                file: "a.csv".to_owned(),
                shown: shown.clone(),
            },
            r#"{"ask":"reconcile","file":"a.csv","output":"Results","shown":[{"label":"Number","value":"C-1"}]}"#.to_owned(),
        ),
        (
            Request::Budget {
                dimension: "tokens".to_owned(),
                limits,
                used,
            },
            r#"{"ask":"budget","dimension":"tokens","limits":[{"amount":{"$dec":"1.5"},"currency":"USD","name":"spend"},{"amount":1000,"name":"tokens"}],"used":[{"amount":7,"name":"tokens"}]}"#.to_owned(),
        ),
        (
            Request::Sample { rows: row, of: 9 },
            r#"{"ask":"sample","of":9,"rows":[{"fields":[{"label":"Number","value":"C-1"}],"from":{"$source":[{"input":"claims","name":"claims.csv","row":2}]}},{"$inferred":{"fields":[{"label":"Number","value":"C-2"}]}}]}"#.to_owned(),
        ),
    ] {
        assert_eq!(request.to_json().to_canonical(), stored);
        assert_eq!(Request::read(&json(&stored)), Some(request));
    }
}

#[test]
fn an_enum_value_is_stored_by_its_label_and_none_as_null() {
    let rows = match rows(CLAIMS) {
        Sight::List(rows) => rows,
        other => vec![other],
    };
    let stored = Request::Sample { rows, of: 2 }.to_json().to_canonical();
    assert_eq!(
        stored,
        concat!(
            r#"{"ask":"sample","of":2,"rows":[{"fields":[{"label":"Number","value":"C-1"},"#,
            r#"{"label":"Amount","value":{"$currency":"TRY","$money":"1250.5"}},"#,
            r#"{"label":"day","value":{"$date":"2026-12-31"}},{"label":"state","value":"Still open"}],"#,
            r#""from":{"$source":[{"input":"claims","name":"claims.csv","row":2}]}},"#,
            r#"{"$inferred":{"fields":[{"label":"Number","value":""},"#,
            r#"{"label":"Amount","value":{"$currency":"TRY","$money":"3"}},"#,
            r#"{"label":"day","value":null},{"label":"state","value":"closed"}]}}]}"#
        )
    );
}

#[test]
fn what_no_card_can_show_gets_no_card() {
    let papers = twice().with("model", LOCAL);
    let is_shown = |papers: Papers| papers.card().is_some();
    assert!(is_shown(papers.clone()));
    let more = LOCAL.replace("\"effort\"", "\"made_up\":1,\"effort\"");
    let unnamed = LOCAL.replace("\"effort\":null", "\"effort\":\"\"");
    let step = |model: &str| format!("{{\"again\":{model}}}");
    let key = format!("\"sha256:{}\"", "a".repeat(64));
    let roles = format!(r#"{{"clerk":[{key}],"owner":[{key}]}}"#);
    let ghost = roles.replace("\"owner\"", &format!("\"ghost\":[{key}],\"owner\""));
    assert!(is_shown(papers.with("roles", &roles)));
    let secrets = r#"{"adapters.csv":{"TOKEN":"a"},"adapters.other":{"KEY":"b"}}"#;
    for (name, value) in [
        ("model", more.as_str()),
        ("model", &unnamed),
        ("model", "null"),
        ("made_up", "1"),
        ("models_by_step", &step(&more)),
        ("models_by_step", &step(LOCAL).replace("again", "ghost")),
        ("roles", &ghost),
        ("roles", &format!(r#"{{"owner":[{key}]}}"#)),
        ("secrets", secrets),
    ] {
        assert!(!is_shown(papers.with(name, value)), "{name} {value}");
    }
    let mut hidden = papers.with("model", "null");
    set(&mut hidden.binding, "models_by_step", json(&step(AWAY)));
    assert!(!is_shown(hidden), "a model for a step beside none");
    let mut unbound = papers.clone();
    set(&mut unbound.binding, "package", json(&key));
    assert!(!is_shown(unbound), "a binding of another package");
    for (name, value) in [("program", key.as_str()), ("isolation", "\"isolated\"")] {
        let mut other = papers.clone();
        set(&mut other.package, name, json(value));
        assert!(!is_shown(other.bound()), "{name}");
    }
}

#[test]
fn an_erasure_says_what_stays() {
    let card = erasure(
        &Erasure {
            owner: "Owner",
            purposes: &[("params".to_owned(), 2)],
            runs: &["run_a".to_owned()],
            waiting: &["run_b".to_owned()],
        },
        Kept::Authenticator,
        LOCALE,
    );
    golden("erasure", &card.unwrap().text, include_str!("erasure.txt"));
}

#[test]
fn a_printed_program_marks_its_comments_and_stays_the_same_program() {
    let digest = |text: &str| {
        let (reading, _) = compile_text(text.as_bytes()).unwrap();
        mandate_lang::program_digest(&reading.program)
    };
    let text = printed(PROGRAM).unwrap();
    assert!(
        text.ends_with("// not signed: Pays nothing. // Honest.\n"),
        "{text}"
    );
    assert_eq!(digest(PROGRAM), digest(&text));
    assert_eq!(printed("mandate"), None);
}
