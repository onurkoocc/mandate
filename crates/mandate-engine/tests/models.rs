//! What leaves for a model, with whose leave, what it costs, and what a run does
//! when a request brings nothing.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod computer;

use mandate_engine::{Asked, Engine, Form, Sent, Tokens};
use mandate_lang::ir::Class;
use mandate_lang::lock::{Library, Package};
use mandate_ledger::raw_digest;
use mandate_runtime::Json;

use computer::{
    Computer, Key, PROGRAM, approve, binding, count, get, journal, json, package_of, refused, text,
};

const OUT: &str = r#"{"company":"Made Up Ltd","country":"US"}"#;

/// Reads each row, and reads it again when there are two.
fn package(computer: &Computer) -> Package {
    let program = PROGRAM
        .replace("role owner", "use std.table.{infer_each}\nrole owner")
        .replace("(no: Text)", "(rows: Table<Row>, no: Text)")
        .replace(
            "fs.write_new(out)",
            "fs.write_new(out), model.infer(max_class: confidential)",
        )
        .replace("time: 5m", "time: 5m, tokens: 900k, spend: 9.00 USD")
        .replace(
            "  write_new_csv",
            "  let read = infer_each(rows, as: Row, give: r => r.no, prompt: \"Read it.\")\n  \
             ignore(read.done, \"looked at\")\n  ignore(read.failed, \"none\")\n  \
             let many = if len(rows) > 1 {\n    \
             let again = infer_each(rows, as: Row, give: r => r.no, prompt: \"Again.\")\n    \
             ignore(again.done, \"looked at\")\n    ignore(again.failed, \"none\")\n    \
             len(rows)\n  } else { 0 }\n  ignore(many, \"counted\")\n  write_new_csv",
        );
    package_of(&program, &computer.manifest, &[Library::std_table()])
}

fn model(name: &str, destination: &str, secret: &str) -> String {
    let at = if destination == "null" {
        "http://localhost:1/v1"
    } else {
        "https://models.example/v1"
    };
    format!(
        r#"{{"destination":{destination},"effort":null,"endpoint":"{at}","max_output_tokens":10,
        "model":"{name}","provider":"openai_compatible","revision":null,"secret":{secret}}}"#
    )
}

fn bound(package: &Package, key: &Key, model: &str, again: Option<&str>) -> Json {
    let plain = binding(package, &[key]).to_canonical();
    let mut all = plain.replace("\"model\":null", &format!("\"model\":{model}"));
    if let Some(again) = again {
        let steps = format!("\"models_by_step\":{{\"again\":{again}}},\"package\"");
        all = all.replace("\"package\"", &steps);
    }
    let words: Vec<_> = all.split('\n').map(str::trim).collect();
    Json::read_outside(words.concat().as_bytes()).unwrap()
}

fn tariff(name: &str, prices: [&str; 4]) -> Json {
    let [input, cache_read, cache_write, output] = prices;
    json(&format!(
        r#"{{"format":"mandate/tariff/1.0","provider":"openai_compatible","model":"{name}",
        "currency":"USD","source":{{"kind":"table","ref":"made-up"}},
        "as_of":"2027-01-01T00:00:00.000Z","bands":[{{"from":0,"to":1440,"input":"{input}",
        "output":"{output}","cache_read":"{cache_read}","cache_write":"{cache_write}"}}]}}"#
    ))
}

fn answer(tokens: Tokens) -> Asked {
    Asked::Text {
        raw: br#"{"no":"A-1"}"#.to_vec(),
        tokens: Some(tokens),
        revision: None,
        fault: None,
    }
}

fn read(input: i64, output: i64) -> Asked {
    answer(Tokens {
        input,
        output,
        ..Tokens::default()
    })
}

fn rows(names: &[&str]) -> Json {
    let rows: Vec<_> = names
        .iter()
        .map(|no| format!(r#"{{"no":"{no}"}}"#))
        .collect();
    let input = format!(r#"{{"no":"A-1","rows":[{}]}}"#, rows.join(","));
    Json::read_outside(input.as_bytes()).unwrap()
}

fn of<'e>(events: &'e [Json], kind: &str) -> Vec<&'e Json> {
    let kept = events.iter().filter(|event| text(event, "type") == kind);
    kept.map(|event| get(event, "data")).collect()
}

fn is_whole(engine: &mut Engine<'_>, run: &str) {
    assert!(engine.replay(run, None).unwrap().complete);
}

/// The requests in the journal: step, model.
fn requests(engine: &mut Engine<'_>, run: &str) -> Vec<(String, String)> {
    let export = String::from_utf8(engine.export(run).unwrap()).unwrap();
    let lines = export
        .lines()
        .map(|line| Json::read(line.as_bytes()).unwrap());
    let payloads: Vec<_> = lines
        .filter(|line| text(line, "line") == "payload")
        .collect();
    let events = journal(engine, run);
    let sent = of(&events, "command_dispatched");
    let sent = sent.iter().filter(|data| text(data, "kind") == "infer");
    let named = sent.map(|data| {
        let commit = text(get(data, "request"), "commit");
        let mut payloads = payloads.iter();
        let found = payloads.find(|line| text(line, "commit") == commit);
        let request = get(found.unwrap(), "value");
        let Json::Object(members) = request else {
            panic!("{request:?}");
        };
        let names: Vec<_> = members.keys().map(String::as_str).collect();
        let wanted = ["give", "model", "prompt", "provider", "schema", "step"];
        assert_eq!(names, wanted);
        assert_eq!(text(request, "provider"), "openai_compatible");
        let name = |member| text(request, member).to_owned();
        (name("step"), name("model"))
    });
    named.collect()
}

#[test]
fn each_step_asks_its_own_model_at_its_own_price() {
    let (computer, key) = (Computer::new("steps"), Key::new(1));
    let package = package(&computer);
    let (one, two) = (
        model("small", "null", "null"),
        model("large", "null", "null"),
    );
    let binding = bound(&package, &key, &one, Some(&two));
    let small = tariff("small", ["1", "1", "1", "1"]);
    let large = tariff("large", ["3", "3", "3", "5"]);
    let other = tariff("other", ["1", "1", "1", "1"]);
    let mut engine = computer.engine(&[&key], None);
    let input = rows(&["A-1", "B-1"]);
    for (tariffs, reason) in [
        (vec![small.clone()], "no_tariff"),
        (
            vec![small.clone(), large.clone(), small.clone()],
            "two_tariffs",
        ),
    ] {
        let begun = engine.start(&package, &binding, &tariffs, "test", &input);
        assert_eq!(refused(begun), reason);
    }
    for _ in 0..4 {
        computer.answers.borrow_mut().push_back(read(10, 5));
    }
    let tariffs = [large, other, small];
    let begun = engine.start(&package, &binding, &tariffs, "test", &input);
    let begun = begun.unwrap();
    assert_eq!(begun.state, "succeeded");
    let wanted = [
        ("read", "small"),
        ("read", "small"),
        ("again", "large"),
        ("again", "large"),
    ];
    let wanted = wanted.map(|(step, model)| (step.to_owned(), model.to_owned()));
    assert_eq!(requests(&mut engine, &begun.run), wanted);
    let asked = computer.asked.borrow();
    let asked: Vec<_> = asked
        .iter()
        .map(|(_, model, _)| text(model, "model"))
        .collect();
    assert_eq!(asked, ["small", "small", "large", "large"]);
    let events = journal(&mut engine, &begun.run);
    assert_eq!(count(&events, "tariff_recorded"), 2);
    let costs = of(&events, "command_completed");
    let costs = costs.iter().map(|data| get(get(data, "cost"), "spend"));
    let costs: Vec<_> = costs.map(|spend| text(spend, "USD").to_owned()).collect();
    assert_eq!(costs, ["0.000015", "0.000015", "0.000055", "0.000055"]);
    is_whole(&mut engine, &begun.run);
}

#[test]
fn a_card_that_cannot_show_the_model_of_each_step_is_not_made() {
    let (computer, key) = (Computer::new("card"), Key::new(1));
    let package = package(&computer);
    let one = model("small", "null", "null");
    let mut engine = computer.engine(&[&key], None);
    let mut shown = |again: Option<&str>| {
        let form = Form::Package {
            package: &package,
            binding: &bound(&package, &key, &one, again),
            mode: "live",
        };
        refused(engine.prepare("ana", &form))
    };
    assert_eq!(shown(None), "nothing refused it");
    assert_eq!(shown(Some(&one)), "models_by_step");
}

#[test]
fn data_leaves_only_with_an_approval_of_this_package_and_binding() {
    let (computer, key) = (Computer::new("leave"), Key::new(1));
    let package = package(&computer);
    let away = bound(&package, &key, &model("small", OUT, "null"), None);
    let here = bound(&package, &key, &model("small", "null", "null"), None);
    let one = model("small", "null", "null");
    let step = bound(&package, &key, &one, Some(&model("small", OUT, "null")));
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let input = rows(&["A-1"]);
    approve(&mut engine, &package, &here, "live", &key);
    for mode in ["test", "dry_run", "supervised", "live"] {
        for binding in [&away, &step] {
            let begun = engine.start(&package, binding, &tariffs, mode, &input);
            assert_eq!(refused(begun), "egress_not_approved", "{mode}");
        }
    }
    assert!(computer.asked.borrow().is_empty());
    assert!(engine.runs().unwrap().is_empty());

    approve(&mut engine, &package, &away, "supervised", &key);
    let begun = engine.start(&package, &away, &tariffs, "live", &input);
    assert_eq!(refused(begun), "package_not_approved");
    for (binding, notes) in [(&away, 1), (&here, 0)] {
        computer.asked.borrow_mut().clear();
        computer.answers.borrow_mut().push_back(read(10, 5));
        let begun = engine.start(&package, binding, &tariffs, "test", &input);
        let begun = begun.unwrap();
        assert_eq!(begun.state, "succeeded");
        let events = journal(&mut engine, &begun.run);
        assert_eq!(count(&events, "package_approved"), 0);
        let leave = of(&events, "x_egress");
        assert_eq!(leave.len(), notes);
        let asked = computer.asked.borrow();
        let (_, sent_to, permit) = &asked[0];
        let decision = leave.first().map(|data| text(data, "decision"));
        assert_eq!(permit.decision(), decision);
        assert_eq!(permit.mode(), "test");
        assert_eq!(permit.max_class(), Class::Confidential);
        assert_eq!(permit.endpoint(), text(sent_to, "endpoint"));
        assert_eq!(permit.package(), package.package_digest.as_str());
        let accepted = of(&events, "run_accepted");
        assert_eq!(permit.binding(), text(accepted[0], "binding"));
        drop(asked);
        is_whole(&mut engine, &begun.run);
    }
}

#[test]
fn a_key_that_is_gone_makes_the_run_wait_and_fails_no_row() {
    let (computer, key) = (Computer::new("key"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "\"models\""), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let input = rows(&["A-1", "B-1"]);
    let begun = engine.start(&package, &binding, &tariffs, "test", &input);
    assert_eq!(refused(begun), "missing_secret");
    let put = |computer: &Computer| {
        let entry = ("models".to_owned(), "made-up".to_owned());
        computer.secrets.borrow_mut().extend([entry]);
    };
    put(&computer);
    *computer.during_request.borrow_mut() = Some(Box::new(|computer: &Computer| {
        computer.secrets.borrow_mut().clear();
    }));
    for _ in 0..4 {
        computer.answers.borrow_mut().push_back(read(10, 5));
    }
    let begun = engine.start(&package, &binding, &tariffs, "test", &input);
    let run = begun.unwrap().run;
    for _ in 0..2 {
        let events = journal(&mut engine, &run);
        let asks = of(&events, "run_attention_required");
        assert_eq!(text(asks.last().unwrap(), "reason"), "missing_secret");
        assert_eq!(computer.asked.borrow().len(), 1);
        assert_eq!(engine.resume(&run).unwrap().state, "attention_required");
    }
    put(&computer);
    assert_eq!(engine.resume(&run).unwrap().state, "succeeded");
    assert_eq!(computer.asked.borrow().len(), 4);
    let events = journal(&mut engine, &run);
    assert_eq!(count(&events, "command_throttled"), 3);
    for map in of(&events, "map_ended") {
        assert_eq!(get(map, "failed"), &Json::Number("0".to_owned()));
    }
    let completed = of(&events, "command_completed");
    assert!(
        completed
            .iter()
            .all(|data| text(data, "outcome") == "succeeded")
    );
    is_whole(&mut engine, &run);
}

/// A run of one row whose first request has to wait, with what happens in the
/// first second of the wait.
fn stopped_while_it_waits(name: &str, stop: fn(&mut Engine<'_>, &str)) {
    let (computer, key) = (Computer::new(name), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let throttled = Asked::Throttled(Some(30_000));
    computer
        .answers
        .borrow_mut()
        .extend([throttled, read(10, 5)]);
    *computer.during_wait.borrow_mut() = Some(Box::new(move |computer: &Computer| {
        let mut other = computer.engine_of("two", &[], None);
        let run = other.runs().unwrap()[0].run.clone();
        stop(&mut other, &run);
    }));
    let mut engine = computer.engine(&[&key], None);
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    assert_eq!(begun.state, "cancelled");
    assert_eq!(computer.asked.borrow().len(), 1);
    assert_eq!(computer.waits.borrow()[..], [1000]);
    is_whole(&mut engine, &begun.run);
}

#[test]
fn a_cancel_ends_a_wait() {
    stopped_while_it_waits("cancel", |other, run| {
        other.cancel(run).unwrap();
    });
}

#[test]
fn a_halt_ends_a_wait() {
    stopped_while_it_waits("halt", |other, _| other.halt().unwrap());
}

#[test]
fn the_waits_grow_and_the_journal_shows_each() {
    let (computer, key) = (Computer::new("waits"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let first = [
        Asked::Throttled(None),
        Asked::NotSent,
        Asked::Throttled(Some(7500)),
    ];
    computer.answers.borrow_mut().extend(first);
    let next = [Asked::NotSent, Asked::NotSent, read(10, 5)];
    computer.answers.borrow_mut().extend(next);
    let mut engine = computer.engine(&[&key], None);
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    assert_eq!(begun.state, "succeeded");
    let events = journal(&mut engine, &begun.run);
    let mut all = 0;
    let bounds = [
        (2000, 2500),
        (4000, 5000),
        (7500, 7500),
        (16_000, 20_000),
        (32_000, 40_000),
    ];
    let notes = of(&events, "x_model_wait");
    assert_eq!(notes.len(), bounds.len());
    for (note, (least, most)) in notes.iter().zip(bounds) {
        let Json::Number(ms) = get(note, "ms") else {
            panic!("{note:?}");
        };
        let ms: i64 = ms.parse().unwrap();
        assert!((least..=most).contains(&ms), "{ms}");
        all += ms;
    }
    let reasons: Vec<_> = notes.iter().map(|note| text(note, "reason")).collect();
    let wanted = ["throttled", "not_sent", "throttled", "not_sent", "not_sent"];
    assert_eq!(reasons, wanted);
    assert_eq!(computer.waits.borrow().iter().sum::<i64>(), all);
    assert_eq!(count(&events, "command_throttled"), 5);
    is_whole(&mut engine, &begun.run);
}

#[test]
fn each_kind_of_token_costs_its_own_price() {
    let (computer, key) = (Computer::new("prices"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["3", "0.3", "3.75", "15"])];
    computer.answers.borrow_mut().push_back(answer(Tokens {
        input: 100,
        cache_read: 1001,
        cache_write: 200,
        output: 10,
    }));
    let mut engine = computer.engine(&[&key], None);
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    let events = journal(&mut engine, &begun.run);
    let cost = get(of(&events, "command_completed")[0], "cost");
    assert_eq!(cost, &json(r#"{"spend":{"USD":"0.001501"},"tokens":1311}"#));
}

#[test]
fn a_row_that_is_too_large_is_put_aside_and_never_sent() {
    let (computer, key) = (Computer::new("large"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    for (row, sent) in [
        ("x".repeat(99_000), 1),
        ("x".repeat(100_001), 0),
        ("<".repeat(20_000), 0),
    ] {
        computer.asked.borrow_mut().clear();
        computer.answers.borrow_mut().clear();
        computer.answers.borrow_mut().push_back(read(10, 5));
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&[&row]));
        let begun = begun.unwrap();
        assert_eq!(begun.state, "succeeded");
        assert_eq!(computer.asked.borrow().len(), sent);
        let events = journal(&mut engine, &begun.run);
        assert_eq!(count(&events, "command_dispatched"), sent);
        let failed = get(of(&events, "map_ended")[0], "failed");
        assert_eq!(failed, &Json::Number((1 - sent).to_string()));
        is_whole(&mut engine, &begun.run);
    }
}

#[test]
fn a_note_says_what_left_and_keeps_the_address_apart() {
    let (computer, key) = (Computer::new("sent"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let sent = |bytes_in| Sent {
        body: raw_digest(b"made-up").to_string(),
        address: "models.example".to_owned(),
        bytes_out: 700,
        bytes_in,
        proxy: true,
        private_root: false,
    };
    computer.left.borrow_mut().extend([sent(0), sent(90)]);
    computer
        .answers
        .borrow_mut()
        .extend([Asked::Lost, read(10, 5)]);
    let mut engine = computer.engine(&[&key], None);
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    let events = journal(&mut engine, &begun.run);
    let notes = of(&events, "x_model_sent");
    assert_eq!(notes.len(), 2);
    assert_eq!(get(notes[1], "bytes_in"), &Json::Number("90".to_owned()));
    assert_eq!(get(notes[1], "proxy"), &Json::Bool(true));
    assert!(
        events
            .iter()
            .all(|e| !e.to_canonical().contains("models.example"))
    );
    is_whole(&mut engine, &begun.run);
}
