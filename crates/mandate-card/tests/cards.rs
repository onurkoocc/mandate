//! What stands on a card, on whole texts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mandate_card::{
    AnswerForm, Erasure, Kept, LOCALE, Request, Setting, Shown, Sight, erasure, package, printed,
    question, sight,
};
use mandate_lang::ir::Type;
use mandate_lang::{compile_text, to_json};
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

#[test]
fn a_package_is_shown_with_what_it_may_do_and_how_often_it_asks() {
    let (reading, _) = compile_text(PROGRAM.as_bytes()).unwrap();
    let manifest = json(include_str!("csv.json"));
    let digest = mandate_lang::canonical::digest("mandate/adapter/1.0", &manifest);
    let pins = |name: &str| {
        format!(
            r#"{{"{name}":{{"manifest":"{}","version":"1.0.0"}}}}"#,
            digest.as_str()
        )
    };
    let whole = json(&format!(
        r#"{{"adapters":{},"assurance":{{"retest":"stop","sample_rows":3,"supervised_runs":1}},"isolation":"defined","libraries":{{"std.table":{{"digest":"sha256:made-up","version":"1.0.0"}}}}}}"#,
        pins("adapters.csv")
    ));
    let binding = json(include_str!("binding.json"));
    let program = to_json(&reading.program);
    let card = |mode: &str, manifests: &[Json]| {
        package(
            &whole,
            &program,
            &binding,
            manifests,
            mode,
            Kept::Software,
            LOCALE,
        )
    };
    mandate_lang::adapter::Adapter::read(&manifest).unwrap();
    mandate_lang::read_ir(program.to_canonical().as_bytes()).unwrap();
    let manifests = [manifest];
    let live = card("live", &manifests).unwrap();
    golden("package", &live.text, include_str!("package.txt"));
    let isolated = whole.to_canonical().replace("defined", "isolated");
    let isolated = json(&isolated);
    let kept = Kept::Software;
    let isolated = package(
        &isolated, &program, &binding, &manifests, "live", kept, LOCALE,
    );
    assert_eq!(isolated, None, "a card says only what it knows");
    let supervised = card("supervised", &manifests).unwrap().text;
    assert!(supervised.contains("an approval by Owner for each file it writes, up to 1\n"));
    let auto = Json::read(whole.to_canonical().replace("stop", "auto").as_bytes()).unwrap();
    let auto = package(
        &auto,
        &program,
        &binding,
        &manifests,
        "live",
        Kept::Software,
        LOCALE,
    );
    let auto = auto.unwrap().text;
    assert!(auto.contains("Going on with another model always needs a new approval."));
    assert!(!auto.contains("without asking you"));
    assert!(!live.text.contains("later release"));
    assert_eq!(card("live", &[]), None);
    assert_eq!(card("test", &manifests), None);
    assert_eq!(
        live.template, "sha256:1e999773692bb76b68f6dd76c389c92031d60f9c364d68d3daaca13b86c9ab90",
        "a card that reads otherwise needs another LAYOUT or other words, and this digest"
    );
}

/// The card of the claims program with other models in its binding.
fn asks(model: &str, more: &str) -> Option<String> {
    let text = PROGRAM.replace(
        "  let same = check(",
        "  let again = infer_each(c.rows, as: Read, give: r => r.no, prompt: \"Look again.\")\n  \
         ignore(again.done, \"compared\")\n  ignore(again.failed, \"compared\")\n  let same = check(",
    );
    let (reading, _) = compile_text(text.as_bytes()).unwrap();
    let manifest = json(include_str!("csv.json"));
    let digest = mandate_lang::canonical::digest("mandate/adapter/1.0", &manifest);
    let whole = format!(
        r#"{{"adapters":{{"adapters.csv":{{"manifest":"{}","version":"1.0.0"}}}},"assurance":{{"retest":"stop","sample_rows":3,"supervised_runs":1}}}}"#,
        digest.as_str()
    );
    let binding = include_str!("binding.json");
    let (before, rest) = binding.split_once("\"model\":").unwrap();
    let (_, after) = rest.split_once("},").unwrap();
    let binding = format!("{before}\"model\":{model},{more}{after}");
    let card = package(
        &json(&whole),
        &to_json(&reading.program),
        &json(&binding),
        &[manifest],
        "live",
        Kept::Software,
        LOCALE,
    );
    card.map(|card| card.text)
}

const LOCAL: &str = r#"{"provider":"ollama","endpoint":"http://localhost:1/v1","model":"small:1","revision":"3f1c","effort":null,"max_output_tokens":2000,"secret":null,"destination":null}"#;
const AWAY: &str = r#"{"provider":"anthropic","endpoint":"https://models.example/v1","model":"large","revision":null,"effort":"high","max_output_tokens":77,"secret":"model.anthropic","destination":{"company":"Made-up Inc.","country":"US"}}"#;

#[test]
fn a_card_shows_all_that_the_binding_says_of_each_model() {
    let steps = format!("\"models_by_step\":{{\"again\":{AWAY}}},");
    let card = asks(LOCAL, &steps).unwrap();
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
    let card = asks(&studio, "").unwrap();
    assert!(card.contains("Nobody can see here whether"), "{card}");
    let recorded = asks(&LOCAL.replace("ollama", "recorded"), "").unwrap();
    assert!(
        recorded.contains("No model. The answers come from a file with recorded answers, 3f1c.")
    );
    assert!(!recorded.contains("Data goes to"), "{recorded}");
    let recorded = asks(&AWAY.replace("\"anthropic\"", "\"recorded\""), "").unwrap();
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

/// Changes every member of a document in turn, to its last value.
fn changed(json: &Json, place: &str, out: &mut Vec<(String, Json)>) {
    let other = match json {
        Json::Object(members) => {
            for (name, value) in members {
                let mut inner = vec![];
                changed(value, &format!("{place}/{name}"), &mut inner);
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
                changed(value, &format!("{place}/{at}"), &mut inner);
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
        Json::Text(text) if text == "stop" => Json::Text("auto".to_owned()),
        Json::Text(_) => Json::Text("another".to_owned()),
        Json::Number(_) => Json::Number("7".to_owned()),
        _ => Json::Text("another".to_owned()),
    };
    out.push((place.to_owned(), other));
}

/// DEC-67: whatever K and B cover changes the card, or there is no card. The
/// digest of the package that a binding names is not shown: the card shows the
/// package.
#[test]
fn no_member_of_a_package_or_a_binding_changes_behind_the_card() {
    let (reading, _) = compile_text(PROGRAM.as_bytes()).unwrap();
    let program = to_json(&reading.program);
    let manifest = json(include_str!("csv.json"));
    let digest = mandate_lang::canonical::digest("mandate/adapter/1.0", &manifest);
    let whole = json(&format!(
        r#"{{"adapters":{{"adapters.csv":{{"manifest":"{}","version":"1.0.0"}}}},"assurance":{{"retest":"stop","sample_rows":3,"supervised_runs":1}},"format":"mandate/package/1.0","isolation":"defined","libraries":{{"std.table":{{"digest":"sha256:made-up","version":"1.0.0"}}}}}}"#,
        digest.as_str()
    ));
    let binding = |model: &str| {
        let binding = include_str!("binding.json");
        let (before, rest) = binding.split_once("\"model\":").unwrap();
        let (_, after) = rest.split_once("},").unwrap();
        json(&format!("{before}\"model\":{model},{after}"))
    };
    let manifests = [manifest];
    let card = |whole: &Json, binding: &Json| {
        let kept = Kept::Software;
        let card = package(whole, &program, binding, &manifests, "live", kept, LOCALE);
        card.map(|card| card.text)
    };
    let mut problems = vec![];
    let mut tried = 0;
    let recorded = LOCAL.replace("ollama", "recorded");
    for model in [LOCAL, AWAY, &recorded, "null"] {
        let bound = if model == "null" {
            json(include_str!("binding.json"))
        } else {
            binding(model)
        };
        let shown = card(&whole, &bound);
        assert!(shown.is_some(), "{model}");
        let (mut packages, mut bindings) = (vec![], vec![]);
        changed(&whole, "package", &mut packages);
        changed(&bound, "binding", &mut bindings);
        for (place, other) in packages {
            tried += 1;
            if card(&other, &bound) == shown {
                problems.push(format!("{place} with {model}"));
            }
        }
        for (place, other) in bindings {
            tried += 1;
            if place != "binding/package" && card(&whole, &other) == shown {
                problems.push(format!("{place} with {model}"));
            }
        }
    }
    println!("{tried} changes");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(tried > 60);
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
fn what_no_card_can_show_gets_no_card() {
    assert!(asks(LOCAL, "").is_some());
    let more = LOCAL.replace("\"effort\"", "\"made_up\":1,\"effort\"");
    assert_eq!(asks(&more, ""), None);
    assert_eq!(asks(LOCAL, "\"made_up\":1,"), None);
    let steps = format!("\"models_by_step\":{{\"again\":{more}}},");
    assert_eq!(asks(LOCAL, &steps), None);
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
