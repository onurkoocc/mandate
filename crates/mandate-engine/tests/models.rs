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

use mandate_engine::{Asked, Called, Deed, Engine, Form, Sent, Tokens};
use mandate_lang::ir::Class;
use mandate_lang::lock::{Library, Package};
use mandate_ledger::raw_digest;
use mandate_runtime::Json;

use computer::{
    Computer, DAY, Key, PROGRAM, approve, approve_until, binding, count, get, journal, json, keyed,
    package_of, refused, text,
};

/// What the answer of `read(10, 5)` costs at a price of 1 for each kind.
const SMALL: &str = r#"{"by_kind":{"cache_read":0,"cache_write":0,"input":10,"output":5},
    "spend":{"USD":"0.000015"},"tokens":15}"#;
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
    let trust = engine.trust();
    if get(&trust, "member_keys") == &Json::List(Vec::new()) {
        return;
    }
    let trust = verify_journal::read(trust.to_canonical().as_bytes()).unwrap();
    let report = verify_journal::verify(&engine.export(run).unwrap(), &trust);
    assert_eq!(verify_journal::exit_code(&report), 0, "{report}");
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
fn the_card_shows_the_model_of_each_step() {
    let (computer, key) = (Computer::new("card"), Key::new(1));
    let package = package(&computer);
    let one = model("small", "null", "null");
    let again = model("large", OUT, "null");
    let mut engine = computer.engine(&[&key], None);
    let form = Form::Package {
        package: &package,
        binding: &bound(&package, &key, &one, Some(&again)),
        mode: "live",
    };
    let card = engine.prepare("ana", &form).unwrap().card;
    for part in ["small from", "The step again", "large from"] {
        assert!(card.contains(part), "{part}: {card}");
    }
}

#[test]
fn a_model_that_may_hand_the_question_on_needs_the_approval_of_one_elsewhere() {
    let (computer, key) = (Computer::new("hands_on"), Key::new(1));
    computer.hands_on.set(true);
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let input = rows(&["A-1"]);
    for mode in ["test", "dry_run", "supervised", "live"] {
        let begun = engine.start(&package, &binding, &tariffs, mode, &input);
        assert_eq!(refused(begun), "egress_not_approved", "{mode}");
    }
    assert!(computer.asked.borrow().is_empty());
    approve(&mut engine, &package, &binding, "supervised", &key);
    computer.answers.borrow_mut().push_back(read(10, 5));
    let begun = engine.start(&package, &binding, &tariffs, "test", &input);
    let begun = begun.unwrap();
    assert_eq!(begun.state, "succeeded");
    let events = journal(&mut engine, &begun.run);
    assert_eq!(count(&events, "egress_approved"), 1);
    assert!(computer.asked.borrow()[0].2.decision.is_some());
    is_whole(&mut engine, &begun.run);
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
    for (binding, named) in [(&away, 1), (&here, 0)] {
        computer.asked.borrow_mut().clear();
        computer.answers.borrow_mut().push_back(read(10, 5));
        let begun = engine.start(&package, binding, &tariffs, "test", &input);
        let begun = begun.unwrap();
        assert_eq!(begun.state, "succeeded");
        let events = journal(&mut engine, &begun.run);
        assert_eq!(count(&events, "package_approved"), 0);
        let leave = of(&events, "egress_approved");
        assert_eq!(leave.len(), named);
        for data in &leave {
            assert_eq!(text(data, "mode"), "supervised");
            assert_eq!(get(data, "origin"), &Json::Null);
            assert_ne!(get(data, "card"), &Json::Null);
        }
        let asked = computer.asked.borrow();
        let (_, sent_to, permit) = &asked[0];
        let decision = leave.first().map(|data| text(data, "decision"));
        assert_eq!(permit.decision.as_deref(), decision);
        assert_eq!(permit.mode, "test");
        assert_eq!(permit.max_class, Class::Confidential);
        assert_eq!(permit.endpoint, text(sent_to, "endpoint"));
        assert_eq!(permit.package, package.package_digest.as_str());
        let accepted = of(&events, "run_accepted");
        assert_eq!(permit.binding, text(accepted[0], "binding"));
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
    put_secret(&computer);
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
    put_secret(&computer);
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
        Asked::NotSent("name_unresolved".to_owned()),
        Asked::Throttled(Some(7500)),
    ];
    computer.answers.borrow_mut().extend(first);
    let away = |name: &str| Asked::NotSent(name.to_owned());
    let next = [away("unreachable"), away("made-up words"), read(10, 5)];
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
    let wanted = [
        "throttled",
        "name_unresolved",
        "throttled",
        "unreachable",
        "not_sent",
    ];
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
    assert_eq!(
        cost,
        &json(
            r#"{"by_kind":{"cache_read":1001,"cache_write":200,"input":100,"output":10},"spend":{"USD":"0.001501"},"tokens":1311}"#
        )
    );
    is_whole(&mut engine, &begun.run);
}

/// Another price in the second half of the day, and an answer that is written
/// down after it began. What was asked before costs the price from before.
#[test]
fn a_call_costs_the_price_of_the_minute_in_which_it_was_sent() {
    let (computer, key) = (Computer::new("bands"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariff = tariff("small", ["1", "1", "1", "1"]).to_canonical();
    let (start, band) = tariff.split_once("\"bands\":[").unwrap();
    let (band, end) = band.split_once(']').unwrap();
    let early = band.replace("1440", "481");
    let late = band
        .replace("\"from\":0", "\"from\":481")
        .replace("\"1\"", "\"2\"");
    let tariff = json(&format!("{start}\"bands\":[{early},{late}]{end}"));
    computer.answers.borrow_mut().push_back(read(10, 5));
    *computer.during_request.borrow_mut() = Some(Box::new(|computer: &Computer| {
        computer.now.set(computer.now.get() + 60_000);
    }));
    let mut engine = computer.engine(&[&key], None);
    let begun = engine.start(&package, &binding, &[tariff], "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    let events = journal(&mut engine, &begun.run);
    let cost = get(of(&events, "command_completed")[0], "cost");
    assert_eq!(text(get(cost, "spend"), "USD"), "0.000015");
    is_whole(&mut engine, &begun.run);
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

fn put_secret(computer: &Computer) {
    let entry = ("models".to_owned(), "made-up".to_owned());
    computer.secrets.borrow_mut().extend([entry]);
}

fn last_reason(events: &[Json]) -> &str {
    let asks = of(events, "run_attention_required");
    text(asks.last().unwrap(), "reason")
}

/// A run whose first request has to wait an hour, and whose approval has ended
/// when it goes on: nothing leaves until there is a new one.
fn ends_before_it_goes_on(name: &str, mode: &str, key: &Key, expires: Json, later: &[&Key]) {
    let computer = Computer::new(name);
    let package = package(&computer);
    let away = bound(&package, key, &model("small", OUT, "\"models\""), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    put_secret(&computer);
    let mut engine = computer.engine(&[key], None);
    approve_until(&mut engine, &package, &away, mode, key, expires);
    let mode = if mode == "live" { "live" } else { "test" };
    let busy = Asked::Throttled(Some(3_600_000));
    computer.answers.borrow_mut().push_back(busy);
    let input = rows(&["A-1"]);
    let begun = engine.start(&package, &away, &tariffs, mode, &input);
    let run = begun.unwrap().run;
    assert_eq!(last_reason(&journal(&mut engine, &run)), "model_busy");

    computer.now.set(computer.now.get() + 40 * DAY);
    computer.answers.borrow_mut().push_back(read(10, 5));
    let mut engine = computer.engine(later, None);
    let begun = engine.start(&package, &away, &tariffs, mode, &input);
    assert_eq!(refused(begun), "egress_not_approved");
    let reads = computer.secret_reads.get();
    for _ in 0..2 {
        assert_eq!(engine.resume(&run).unwrap().state, "attention_required");
    }
    assert_eq!(computer.asked.borrow().len(), 1);
    assert_eq!(computer.secret_reads.get(), reads);
    let events = journal(&mut engine, &run);
    assert_eq!(last_reason(&events), "egress_not_approved");
    assert_eq!(count(&events, "charge_possible"), 0);
    is_whole(&mut engine, &run);

    let key = Key::new(1);
    let mut engine = computer.engine(&[&key], None);
    is_whole(&mut engine, &run);
    approve(&mut engine, &package, &away, "live", &key);
    assert_eq!(engine.resume(&run).unwrap().state, "succeeded");
    let events = journal(&mut engine, &run);
    let leave = of(&events, "egress_approved");
    let named = text(leave.last().unwrap(), "decision");
    let asked = computer.asked.borrow();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].2.decision.as_deref(), Some(named));
    assert_ne!(asked[0].2.decision, asked[1].2.decision);
    drop(asked);
    is_whole(&mut engine, &run);
}

#[test]
fn nothing_leaves_after_the_approval_has_expired() {
    let key = Key::new(1);
    let end = Json::Text("2027-01-16T09:00:00.000Z".to_owned());
    ends_before_it_goes_on("expired", "supervised", &key, end.clone(), &[&key]);
    ends_before_it_goes_on("expired-writes", "live", &key, end, &[&key]);
}

#[test]
fn nothing_leaves_after_the_key_of_the_approval_has_ended() {
    let key = Key::until(1, "2027-01-15T09:00:00.000Z");
    ends_before_it_goes_on("key-ended", "supervised", &key, Json::Null, &[&key]);
}

#[test]
fn nothing_leaves_after_the_key_of_the_approval_is_taken_away() {
    let key = Key::new(1);
    ends_before_it_goes_on("key-gone", "supervised", &key, Json::Null, &[]);
}

/// No way to take a run up asks, looks or decides anything while its models may
/// not be asked. Only a cancel does what it does.
#[test]
fn a_run_with_an_unfit_model_is_not_taken_up_in_any_way() {
    const UNFIT: &str = "model_not_qualified";
    let mut computer = Computer::new("unfit");
    let plain = keyed().to_canonical();
    let once = r#""reconcile":null,"retry":"idempotent""#;
    let found = r#""reconcile":"read_csv","retry":"reconcilable""#;
    assert!(plain.contains(once), "{plain}");
    computer.manifest = json(&plain.replace(once, found));
    let computer = computer;
    let key = Key::new(1);
    let package = package(&computer);
    let here = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &here, "live", &key);
    let begin = |engine: &mut Engine<'_>| {
        let busy = Asked::Throttled(Some(3_600_000));
        computer.answers.borrow_mut().push_back(busy);
        let begun = engine.start(&package, &here, &tariffs, "live", &rows(&["A-1"]));
        begun.unwrap().run
    };
    let (run, other) = (begin(&mut engine), begin(&mut engine));
    computer.now.set(computer.now.get() + DAY);
    let is_held = |engine: &mut Engine<'_>, what: &str| {
        let before = (journal(engine, &run).len(), computer.asked.borrow().len());
        computer.unfit.set(Some(UNFIT));
        assert_eq!(refused(engine.goes_on(&run)), UNFIT, "{what}");
        let done = match what {
            "resume" => engine.resume(&run),
            _ => engine.reconcile(&run),
        };
        assert_eq!(refused(done), UNFIT, "{what}");
        let after = (journal(engine, &run).len(), computer.asked.borrow().len());
        assert_eq!(before, after, "{what}");
        computer.unfit.set(None);
    };
    is_held(&mut engine, "resume");
    computer.answers.borrow_mut().push_back(read(10, 5));
    let lost = Called::Unknown("made up".to_owned());
    computer.said.borrow_mut().push_back(lost);
    engine.resume(&run).unwrap();
    is_held(&mut engine, "reconcile");
    engine.reconcile(&run).unwrap();

    computer.unfit.set(Some(UNFIT));
    let ask = Form::Question {
        run: &run,
        nth: 1,
        deed: Deed::Reconcile("applied"),
    };
    assert_eq!(refused(engine.prepare("ana", &ask)), UNFIT);
    assert_eq!(engine.cancel(&other).unwrap().state, "cancelled");
}

/// The newest approval ends while a run waits, and an older one without an end
/// is of no worth for writing.
#[test]
fn an_approval_that_counts_no_longer_does_not_take_the_place_of_one_that_ended() {
    for (mode, end_state) in [("supervised", "waiting"), ("live", "succeeded")] {
        let (computer, key) = (Computer::new(&format!("uncounted-{mode}")), Key::new(1));
        let package = package(&computer);
        let away = bound(&package, &key, &model("small", OUT, "null"), None);
        let tariffs = [tariff("small", ["1", "1", "1", "1"])];
        let input = rows(&["A-1"]);
        let mut engine = computer.engine(&[&key], None);
        approve(&mut engine, &package, &away, "live", &key);
        let old = engine.look(|tx| tx.approvals(package.package_digest.as_str()));
        computer.uncounted.borrow_mut().extend(old.unwrap());
        let mut engine = computer.engine(&[&key], None);
        let begun = engine.start(&package, &away, &tariffs, mode, &input);
        assert_eq!(refused(begun), "package_not_approved");
        let end = Json::Text("2027-01-16T09:00:00.000Z".to_owned());
        approve_until(&mut engine, &package, &away, "live", &key, end);
        let busy = Asked::Throttled(Some(3_600_000));
        computer.answers.borrow_mut().push_back(busy);
        let begun = engine.start(&package, &away, &tariffs, mode, &input);
        let run = begun.unwrap().run;
        assert_eq!(last_reason(&journal(&mut engine, &run)), "model_busy");

        computer.now.set(computer.now.get() + 40 * DAY);
        computer.answers.borrow_mut().push_back(read(10, 5));
        assert_eq!(engine.resume(&run).unwrap().state, "attention_required");
        assert_eq!(computer.asked.borrow().len(), 1);
        let events = journal(&mut engine, &run);
        assert_eq!(last_reason(&events), "egress_not_approved");

        let tried = engine.start(&package, &away, &tariffs, "test", &input);
        assert_eq!(tried.unwrap().state, "succeeded");
        assert_eq!(computer.asked.borrow().len(), 2);

        computer.answers.borrow_mut().push_back(read(10, 5));
        approve(&mut engine, &package, &away, "live", &key);
        assert_eq!(engine.resume(&run).unwrap().state, end_state);
        assert_eq!(computer.asked.borrow().len(), 3);
        is_whole(&mut engine, &run);
    }
}

/// A model of this computer needs no approval for its questions, so only the
/// one of the start says that the run may write.
#[test]
fn a_run_on_a_local_model_is_not_taken_up_on_an_approval_that_counts_no_longer() {
    for mode in ["supervised", "live"] {
        let (computer, key) = (Computer::new(&format!("here-{mode}")), Key::new(1));
        let package = package(&computer);
        let here = bound(&package, &key, &model("small", "null", "null"), None);
        let tariffs = [tariff("small", ["1", "1", "1", "1"])];
        let input = rows(&["A-1"]);
        let mut engine = computer.engine(&[&key], None);
        approve(&mut engine, &package, &here, "live", &key);
        let mut runs = Vec::new();
        for mode in [mode, mode, "test"] {
            let busy = Asked::Throttled(Some(3_600_000));
            computer.answers.borrow_mut().push_back(busy);
            let begun = engine.start(&package, &here, &tariffs, mode, &input);
            runs.push(begun.unwrap().run);
        }
        assert_eq!(computer.asked.borrow().len(), 3);
        computer.now.set(computer.now.get() + DAY);
        let old = engine.look(|tx| tx.approvals(package.package_digest.as_str()));
        computer.uncounted.borrow_mut().extend(old.unwrap());

        let mut engine = computer.engine(&[&key], None);
        let before = journal(&mut engine, &runs[0]).len();
        assert_eq!(refused(engine.resume(&runs[0])), "sign_again");
        assert_eq!(computer.asked.borrow().len(), 3);
        assert_eq!(journal(&mut engine, &runs[0]).len(), before);
        assert_eq!(engine.cancel(&runs[1]).unwrap().state, "cancelled");
        computer.answers.borrow_mut().push_back(read(10, 5));
        assert_eq!(engine.resume(&runs[2]).unwrap().state, "succeeded");

        approve(&mut engine, &package, &here, "live", &key);
        computer.answers.borrow_mut().push_back(read(10, 5));
        let end = if mode == "live" {
            "succeeded"
        } else {
            "waiting"
        };
        assert_eq!(engine.resume(&runs[0]).unwrap().state, end);
        assert_eq!(computer.asked.borrow().len(), 5);
        is_whole(&mut engine, &runs[0]);
    }
}

/// A person has answered, and the process ends before the run asks its model
/// for the next thing. The answer is no exam.
#[test]
fn an_answered_question_does_not_take_the_place_of_a_passed_exam() {
    const UNFIT: &str = "model_not_qualified";
    for how in ["resume", "tick"] {
        let (computer, key) = (Computer::new(&format!("answered-{how}")), Key::new(1));
        let program = PROGRAM
            .replace("role owner", "use std.table.{infer_each}\nrole owner")
            .replace("(no: Text)", "(rows: Table<Row>, no: Text)")
            .replace(
                "fs.write_new(out)",
                "fs.write_new(out), model.infer(max_class: confidential)",
            )
            .replace("time: 5m", "time: 5m, tokens: 900k, spend: 9.00 USD, asks: 1")
            .replace(
                "  write_new_csv",
                "  let sure = ask(role: owner, question: \"Go on?\", answer: Bool)\n  \
                 ignore(sure, \"made up\")\n  \
                 let read = infer_each(rows, as: Row, give: r => r.no, prompt: \"Read it.\")\n  \
                 ignore(read.done, \"looked at\")\n  ignore(read.failed, \"none\")\n  write_new_csv",
            );
        let package = package_of(&program, &computer.manifest, &[Library::std_table()]);
        let here = bound(&package, &key, &model("small", "null", "null"), None);
        let tariffs = [tariff("small", ["1", "1", "1", "1"])];
        let mut engine = computer.engine(&[&key], None);
        approve(&mut engine, &package, &here, "live", &key);
        let begun = engine.start(&package, &here, &tariffs, "live", &rows(&["A-1"]));
        let begun = begun.unwrap();
        assert_eq!(begun.state, "waiting");
        let yes = Json::Bool(true);
        let ask = Form::Question {
            run: &begun.run,
            nth: 1,
            deed: Deed::Answer(&yes),
        };
        let signed = key.sign(&engine.prepare("ana", &ask).unwrap().record);
        computer.dies_after.set(Some("run_running"));
        assert!(engine.decide(&signed, Some(&yes)).is_err());
        assert_eq!(computer.dies_after.get(), None);
        drop(engine);
        assert_eq!(computer.asked.borrow().len(), 0);

        computer.unfit.set(Some(UNFIT));
        let mut engine = computer.engine(&[&key], None);
        let before = journal(&mut engine, &begun.run);
        assert_eq!(count(&before, "decision_received"), 1, "{before:?}");
        let go_on = |engine: &mut Engine<'_>| match how {
            "resume" => engine.resume(&begun.run).map(|_| ()),
            _ => engine.tick(),
        };
        assert_eq!(refused(go_on(&mut engine)), UNFIT, "{how}");
        assert_eq!(computer.asked.borrow().len(), 0, "{how}");
        assert_eq!(journal(&mut engine, &begun.run).len(), before.len());
        computer.unfit.set(None);
        computer.answers.borrow_mut().push_back(read(10, 5));
        go_on(&mut engine).unwrap();
        assert_eq!(computer.asked.borrow().len(), 1, "{how}");
        is_whole(&mut engine, &begun.run);
    }
}

/// The model has answered, and only the write is left.
#[test]
fn no_write_is_decided_on_an_approval_that_counts_no_longer() {
    let (computer, key) = (Computer::new("here-decide"), Key::new(1));
    let package = package(&computer);
    let here = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &here, "supervised", &key);
    computer.answers.borrow_mut().push_back(read(10, 5));
    let begun = engine.start(&package, &here, &tariffs, "supervised", &rows(&["A-1"]));
    let begun = begun.unwrap();
    assert_eq!(begun.state, "waiting");
    let form = Form::Question {
        run: &begun.run,
        nth: 1,
        deed: Deed::Approve,
    };
    let signed = key.sign(&engine.prepare("ana", &form).unwrap().record);
    let old = engine.look(|tx| tx.approvals(package.package_digest.as_str()));
    computer.uncounted.borrow_mut().extend(old.unwrap());

    let mut engine = computer.engine(&[&key], None);
    let before = journal(&mut engine, &begun.run).len();
    assert_eq!(refused(engine.prepare("ana", &form)), "sign_again");
    assert_eq!(refused(engine.decide(&signed, None)), "sign_again");
    assert_eq!(journal(&mut engine, &begun.run).len(), before);
    assert!(computer.writes.borrow().is_empty());

    approve(&mut engine, &package, &here, "supervised", &key);
    let done = engine.decide(&signed, None).unwrap().unwrap();
    assert_eq!(done.state, "succeeded");
    assert_eq!(computer.writes.borrow().len(), 1);
    is_whole(&mut engine, &begun.run);
}

#[test]
fn an_approval_that_ends_between_two_rows_lets_no_other_row_leave() {
    let (computer, key) = (Computer::new("between"), Key::new(1));
    let package = package(&computer);
    let away = bound(&package, &key, &model("small", OUT, "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let end = Json::Text("2027-01-15T08:01:00.000Z".to_owned());
    approve_until(&mut engine, &package, &away, "supervised", &key, end);
    *computer.during_request.borrow_mut() = Some(Box::new(|computer: &Computer| {
        computer.now.set(computer.now.get() + 61_000);
    }));
    for _ in 0..4 {
        computer.answers.borrow_mut().push_back(read(10, 5));
    }
    let input = rows(&["A-1", "B-1"]);
    let begun = engine.start(&package, &away, &tariffs, "test", &input);
    let begun = begun.unwrap();
    assert_eq!(begun.state, "attention_required");
    assert_eq!(computer.asked.borrow().len(), 1);
    let events = journal(&mut engine, &begun.run);
    assert_eq!(last_reason(&events), "egress_not_approved");
    is_whole(&mut engine, &begun.run);
}

#[test]
fn an_approval_that_ends_while_the_safe_is_opened_lets_nothing_leave() {
    let (computer, key) = (Computer::new("safe"), Key::new(1));
    let package = package(&computer);
    let away = bound(&package, &key, &model("small", OUT, "\"models\""), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    put_secret(&computer);
    let mut engine = computer.engine(&[&key], None);
    let end = Json::Text("2027-01-15T08:01:00.000Z".to_owned());
    approve_until(&mut engine, &package, &away, "supervised", &key, end);
    computer.opens_in.set(61_000);
    let begun = engine.start(&package, &away, &tariffs, "test", &rows(&["A-1"]));
    assert_eq!(refused(begun), "egress_not_approved");
    computer.now.set(1_800_000_000_000);
    computer.opens_in.set(31_000);
    let begun = engine.start(&package, &away, &tariffs, "test", &rows(&["A-1"]));
    let begun = begun.unwrap();
    assert_eq!(begun.state, "attention_required");
    assert!(computer.asked.borrow().is_empty());
    is_whole(&mut engine, &begun.run);
}

#[test]
fn no_secret_is_read_before_the_approval_is_found() {
    let (computer, key) = (Computer::new("order"), Key::new(1));
    let package = package(&computer);
    let away = bound(&package, &key, &model("small", OUT, "\"models\""), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let input = rows(&["A-1"]);
    for mode in ["test", "dry_run", "supervised", "live"] {
        let begun = engine.start(&package, &away, &tariffs, mode, &input);
        assert_eq!(refused(begun), "egress_not_approved", "{mode}");
    }
    assert_eq!(computer.secret_reads.get(), 0);
    approve(&mut engine, &package, &away, "live", &key);
    let begun = engine.start(&package, &away, &tariffs, "test", &input);
    assert_eq!(refused(begun), "missing_secret");
    assert!(engine.runs().unwrap().is_empty());
}

#[test]
fn a_count_that_no_event_can_hold_is_an_unknown_cost() {
    let (computer, key) = (Computer::new("count"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    for (input, is_known) in [
        (9_007_199_254_740_986, true),
        (9_007_199_254_740_987, false),
        (9_007_199_254_740_993, false),
        (i64::MAX, false),
    ] {
        computer.asked.borrow_mut().clear();
        computer.answers.borrow_mut().push_back(read(input, 5));
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
        let begun = begun.unwrap();
        let state = if is_known { "failed" } else { "succeeded" };
        assert_eq!(begun.state, state, "{input}");
        assert_eq!(computer.asked.borrow().len(), 1);
        let events = journal(&mut engine, &begun.run);
        let cost = get(of(&events, "command_completed")[0], "cost");
        assert_eq!(cost != &Json::Null, is_known, "{input}");
        is_whole(&mut engine, &begun.run);
    }
}

#[test]
fn a_process_that_dies_in_a_wait_leaves_the_rest_of_it() {
    let (computer, key) = (Computer::new("rest"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    for (away, left) in [(0, 29_000), (9_000, 20_000), (60_000, 0)] {
        let busy = Asked::Throttled(Some(30_000));
        computer.answers.borrow_mut().extend([busy, read(10, 5)]);
        computer.dies_in_wait.set(true);
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
        assert_eq!(refused(begun), "stopped");
        let run = engine.runs().unwrap().last().unwrap().run.clone();
        computer.waits.borrow_mut().clear();
        computer.now.set(computer.now.get() + away);
        assert_eq!(engine.resume(&run).unwrap().state, "succeeded");
        assert_eq!(computer.waits.borrow().iter().sum::<i64>(), left);
        is_whole(&mut engine, &run);
    }
}

#[test]
fn a_process_that_dies_before_it_turns_to_a_person_does_so_after() {
    let (computer, key) = (Computer::new("turn"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    for (away, state) in [(60_000, "attention_required"), (90_000, "succeeded")] {
        computer.asked.borrow_mut().clear();
        let busy = Asked::Throttled(Some(90_000));
        computer.answers.borrow_mut().extend([busy, read(10, 5)]);
        computer.dies_after.set(Some("x_model_wait"));
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
        assert_eq!(refused(begun), "stopped");
        let run = engine.runs().unwrap().last().unwrap().run.clone();
        computer.now.set(computer.now.get() + away);
        assert_eq!(engine.resume(&run).unwrap().state, state);
        if state == "attention_required" {
            assert_eq!(last_reason(&journal(&mut engine, &run)), "model_busy");
            assert_eq!(computer.asked.borrow().len(), 1);
            assert_eq!(engine.resume(&run).unwrap().state, "succeeded");
        }
        is_whole(&mut engine, &run);
    }
}

#[test]
fn a_process_that_keeps_dying_does_not_ask_without_end() {
    let (computer, key) = (Computer::new("dying"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let busy = vec![Asked::Throttled(None); 20];
    computer.answers.borrow_mut().extend(busy);
    computer.dies_after.set(Some("x_model_wait"));
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    assert_eq!(refused(begun), "stopped");
    let run = engine.runs().unwrap()[0].run.clone();
    let mut state = String::new();
    for _ in 0..20 {
        computer.dies_after.set(Some("x_model_wait"));
        if let Ok(report) = engine.resume(&run) {
            state = report.state;
            break;
        }
    }
    computer.dies_after.set(None);
    assert_eq!(state, "attention_required");
    assert_eq!(computer.asked.borrow().len(), 6);
    let events = journal(&mut engine, &run);
    assert_eq!(last_reason(&events), "model_unavailable");
    is_whole(&mut engine, &run);
}

fn paid(fault: &str, revision: Option<&str>, tokens: Option<Tokens>) -> Asked {
    Asked::Text {
        raw: br#"{"no":"A-1"}"#.to_vec(),
        tokens,
        revision: revision.map(str::to_owned),
        fault: Some(fault.to_owned()),
    }
}

#[test]
fn a_request_that_left_and_must_not_be_repeated_waits_for_a_person() {
    let (computer, key) = (Computer::new("held"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    for (said, reason) in [
        ("model_redirected", "model_redirected"),
        ("model_failed", "model_failed"),
        ("made-up words of a service", "model_failed"),
    ] {
        computer.asked.borrow_mut().clear();
        let held = Asked::Held(said.to_owned());
        computer.answers.borrow_mut().push_back(held);
        let input = rows(&["A-1", "B-1"]);
        let begun = engine.start(&package, &binding, &tariffs, "test", &input);
        let begun = begun.unwrap();
        assert_eq!(begun.state, "attention_required", "{said}");
        assert_eq!(computer.asked.borrow().len(), 1);
        assert!(computer.waits.borrow().is_empty());
        let events = journal(&mut engine, &begun.run);
        assert_eq!(last_reason(&events), reason);
        assert_eq!(count(&events, "command_throttled"), 0);
        assert_eq!(count(&events, "charge_settled"), 0);
        let sent = of(&events, "command_dispatched");
        let lost = of(&events, "charge_possible");
        assert_eq!(lost.len(), 1);
        assert_eq!(get(lost[0], "reserved"), get(sent[0], "reserved"));
        is_whole(&mut engine, &begun.run);

        let answers = [read(10, 5), read(10, 5), read(10, 5), read(10, 5)];
        computer.answers.borrow_mut().extend(answers);
        assert_eq!(engine.resume(&begun.run).unwrap().state, "succeeded");
        assert_eq!(computer.asked.borrow().len(), 5);
        is_whole(&mut engine, &begun.run);
    }
}

#[test]
fn a_process_that_dies_after_such_a_request_does_not_repeat_it() {
    let (computer, key) = (Computer::new("held-dead"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let held = Asked::Held("model_redirected".to_owned());
    computer.answers.borrow_mut().extend([held, read(10, 5)]);
    computer.dies_after.set(Some("charge_possible"));
    let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
    assert_eq!(refused(begun), "stopped");
    let run = engine.runs().unwrap()[0].run.clone();
    assert_eq!(engine.resume(&run).unwrap().state, "attention_required");
    assert_eq!(computer.asked.borrow().len(), 1);
    let events = journal(&mut engine, &run);
    assert_eq!(last_reason(&events), "model_redirected");
    is_whole(&mut engine, &run);
    assert_eq!(engine.resume(&run).unwrap().state, "succeeded");
    assert_eq!(computer.asked.borrow().len(), 2);
    is_whole(&mut engine, &run);
}

#[test]
fn a_model_that_is_another_one_or_elsewhere_is_paid_once_and_waits_for_a_person() {
    let (computer, key) = (Computer::new("another"), Key::new(1));
    let package = package(&computer);
    let plain = model("small", "null", "null");
    let fixed = plain.replace("\"revision\":null", "\"revision\":\"one\"");
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let tokens = Some(Tokens {
        input: 10,
        output: 5,
        ..Tokens::default()
    });
    for (model, fault, tokens) in [
        (&plain, "model_changed", tokens),
        (&plain, "model_changed", None),
        (&plain, "model_not_local", tokens),
        (&fixed, "model_not_local", tokens),
    ] {
        computer.asked.borrow_mut().clear();
        let binding = bound(&package, &key, model, None);
        let answers = [paid(fault, None, tokens)];
        computer.answers.borrow_mut().extend(answers);
        let input = rows(&["A-1", "B-1"]);
        let begun = engine.start(&package, &binding, &tariffs, "test", &input);
        let begun = begun.unwrap();
        assert_eq!(begun.state, "attention_required", "{fault}");
        assert_eq!(computer.asked.borrow().len(), 1);
        let events = journal(&mut engine, &begun.run);
        assert_eq!(last_reason(&events), fault);
        assert_eq!(count(&events, "charge_possible"), 1);
        assert_eq!(count(&events, "command_completed"), 0);
        let known = of(&events, "charge_settled");
        assert_eq!(known.len(), usize::from(tokens.is_some()));
        for one in known {
            let cost = json(SMALL);
            assert_eq!(get(one, "cost"), &cost);
        }
        is_whole(&mut engine, &begun.run);

        let mut right = read(10, 5);
        if let Asked::Text { revision, .. } = &mut right {
            *revision = Some("one".to_owned());
        }
        let answers = vec![right; 4];
        computer.answers.borrow_mut().extend(answers);
        assert_eq!(engine.resume(&begun.run).unwrap().state, "succeeded");
        assert_eq!(computer.asked.borrow().len(), 5);
        is_whole(&mut engine, &begun.run);
    }
}

#[test]
fn another_revision_than_the_approved_one_ends_the_run_before_the_next_row() {
    let (computer, key) = (Computer::new("revision"), Key::new(1));
    let package = package(&computer);
    let one = model("small", "null", "null");
    let one = one.replace("\"revision\":null", "\"revision\":\"one\"");
    let binding = bound(&package, &key, &one, None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let tokens = Some(Tokens {
        input: 10,
        output: 5,
        ..Tokens::default()
    });
    for revision in [None, Some("two")] {
        computer.asked.borrow_mut().clear();
        let answers = [paid("model_changed", revision, tokens)];
        computer.answers.borrow_mut().extend(answers);
        let input = rows(&["A-1", "B-1"]);
        let begun = engine.start(&package, &binding, &tariffs, "test", &input);
        let begun = begun.unwrap();
        assert_eq!(begun.state, "failed");
        assert_eq!(computer.asked.borrow().len(), 1);
        let events = journal(&mut engine, &begun.run);
        assert_eq!(text(of(&events, "run_failed")[0], "fault"), "model_changed");
        let cost = get(of(&events, "command_completed")[0], "cost");
        assert_eq!(cost, &json(SMALL));
        is_whole(&mut engine, &begun.run);
    }
}

/// Every name that the network gate and the vault give to a request that did
/// not leave, as their sources write them: first those after which trying again
/// may help, then those that need a person.
fn names_of_the_gate_and_the_vault() -> [std::collections::BTreeSet<String>; 2] {
    [
        names_after(&["not_sent(\"", "Kind::NotSent, \""], &[]),
        names_after(&["refused(\"", "refusal = Some(\""], &["=> \"vault"]),
    ]
}

fn names_after(gate: &[&str], vault: &[&str]) -> std::collections::BTreeSet<String> {
    let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut names = std::collections::BTreeSet::new();
    let mut take = |folder: &str, starts: &[&str]| {
        for entry in std::fs::read_dir(own.join(folder)).unwrap() {
            let code = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
            for start in starts {
                for rest in code.split(start).skip(1) {
                    names.insert(rest.split('"').next().unwrap().to_owned());
                }
            }
        }
    };
    take("../mandate-net/src", gate);
    take("../mandate-vault/src", vault);
    let whole = names.into_iter().map(|name| match name.strip_prefix('_') {
        Some(rest) => format!("vault_{rest}"),
        None => name,
    });
    whole.collect()
}

#[test]
fn a_person_sees_each_name_of_the_gate_and_the_vault() {
    let [unsent, names] = names_of_the_gate_and_the_vault();
    let four = [
        "name_unresolved",
        "proxy_unreachable",
        "tls_interrupted",
        "unreachable",
    ];
    assert!(unsent.iter().eq(four), "{unsent:?}");
    for name in [
        "address_private",
        "tls_certificate",
        "tls_private_root",
        "vault_denied",
        "vault_twice",
    ] {
        assert!(names.contains(name), "the search misses {name}");
    }
    let (computer, key) = (Computer::new("names"), Key::new(1));
    let package = package(&computer);
    let binding = bound(&package, &key, &model("small", "null", "null"), None);
    let tariffs = [tariff("small", ["1", "1", "1", "1"])];
    let mut engine = computer.engine(&[&key], None);
    let mut other = Vec::new();
    for name in &unsent {
        computer.asked.borrow_mut().clear();
        let answers = vec![Asked::NotSent(name.clone()); 6];
        computer.answers.borrow_mut().extend(answers);
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
        let begun = begun.unwrap();
        assert_eq!(begun.state, "attention_required", "{name}");
        assert_eq!(computer.asked.borrow().len(), 6, "{name}");
        let events = journal(&mut engine, &begun.run);
        let said = last_reason(&events);
        if said != name {
            other.push(format!("{name} is told as {said}"));
        }
        computer.answers.borrow_mut().push_back(read(10, 5));
        assert_eq!(engine.resume(&begun.run).unwrap().state, "succeeded");
        is_whole(&mut engine, &begun.run);
    }
    for name in &names {
        let answer = Asked::Refused(name.clone());
        computer.answers.borrow_mut().push_back(answer);
        let begun = engine.start(&package, &binding, &tariffs, "test", &rows(&["A-1"]));
        let begun = begun.unwrap();
        let events = journal(&mut engine, &begun.run);
        assert_eq!(count(&events, "command_throttled"), 1, "{name}");
        let is_ours = matches!(name.as_str(), "model_request" | "request_too_large");
        let said = if is_ours {
            assert_eq!(begun.state, "failed", "{name}");
            text(of(&events, "run_failed")[0], "fault")
        } else {
            assert_eq!(begun.state, "attention_required", "{name}");
            last_reason(&events)
        };
        if said != name {
            other.push(format!("{name} is told as {said}"));
        }
    }
    assert!(other.is_empty(), "{other:#?}");
}
