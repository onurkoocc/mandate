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
        r#"{{"adapters":{},"assurance":{{"retest":"stop","sample_rows":3,"supervised_runs":1}}}}"#,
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
    assert!(auto.contains("allows a later release to run the saved tests again"));
    assert!(!live.text.contains("later release"));
    assert_eq!(card("live", &[]), None);
    assert_eq!(card("test", &manifests), None);
    assert_eq!(
        live.template, "sha256:c5dfc70ab8c9760527185f4f1cdd3a4721897c5d341d113c491cbaafe93735a8",
        "a card that reads otherwise needs another LAYOUT or other words, and this digest"
    );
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
