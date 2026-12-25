//! What the run cases do not reach: the modes that send nothing, retention,
//! a replay without its values, and an owner with a new key.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod computer;

use std::cell::Cell;
use std::rc::Rc;

use mandate_engine::{Asked, Called, Deed, Form};
use mandate_lang::ir::Class;
use mandate_lang::lock::{Assurance, Library, Package, Retest, sample};
use mandate_runtime::Json;

use computer::{
    Computer, DAY, Key, PROGRAM, approve, binding, count, get, journal, json, keyed, manifest,
    package, package_of, refused, start, text,
};

#[test]
fn a_test_and_a_dry_run_need_no_approval_and_send_nothing() {
    let (computer, key, package) = (Computer::new("dry"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    for mode in ["test", "dry_run"] {
        let (run, state) = start(&mut engine, &package, &binding, mode, "A-1").unwrap();
        assert_eq!(state, "succeeded", "{mode}");
        let events = journal(&mut engine, &run);
        assert_eq!(count(&events, "action_would_apply"), 1);
        assert_eq!(count(&events, "action_committed"), 0);
        assert!(engine.replay(&run, None).unwrap().complete);
    }
    assert!(computer.writes.borrow().is_empty());
    for mode in ["supervised", "live"] {
        let started = start(&mut engine, &package, &binding, mode, "A-1");
        assert_eq!(refused(started), "package_not_approved");
    }
    let started = start(&mut engine, &package, &binding, "made_up", "A-1");
    assert_eq!(refused(started), "unknown_mode");
    assert_eq!(engine.runs().unwrap().len(), 2);
}

#[test]
fn an_approval_for_supervised_runs_is_none_for_live_ones() {
    let (computer, key, package) = (Computer::new("modes"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "supervised", &key);
    let started = start(&mut engine, &package, &binding, "live", "A-1");
    assert_eq!(refused(started), "package_not_approved");
    let (run, state) = start(&mut engine, &package, &binding, "supervised", "A-1").unwrap();
    assert_eq!(state, "waiting");
    assert!(computer.writes.borrow().is_empty());
    let form = Form::Question {
        run: &run,
        nth: 1,
        deed: Deed::Approve,
    };
    let prepared = engine.prepare("ana", &form).unwrap();
    let forged = Key::new(2).sign(&prepared.record);
    assert_eq!(refused(engine.decide(&forged, None)), "signature_invalid");
    let signed = key.sign(&prepared.record);
    let report = engine.decide(&signed, None).unwrap().unwrap();
    assert_eq!(report.state, "succeeded");
    assert_eq!(computer.writes.borrow().len(), 1);
    let again = engine.decide(&signed, None).unwrap().unwrap();
    assert_eq!(again.state, "succeeded");
    assert_eq!(computer.writes.borrow().len(), 1);
}

#[test]
fn a_halt_refuses_a_start_until_it_is_lifted() {
    let (computer, key, package) = (Computer::new("halt"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "live", &key);
    engine.halt().unwrap();
    drop(engine);
    let mut engine = computer.engine(&[&key], None);
    let started = start(&mut engine, &package, &binding, "live", "A-1");
    assert_eq!(refused(started), "halted");
    engine.lift().unwrap();
    let (_, state) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    assert_eq!(state, "succeeded");
}

#[test]
fn what_is_kept_too_long_is_erased_and_the_replay_says_so() {
    let (computer, key, package) = (Computer::new("retention"), Key::new(1), package());
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], Some(2));
    approve(&mut engine, &package, &binding, "live", &key);
    let (run, _) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    computer.now.set(computer.now.get() + 2 * DAY - 1);
    engine.tick().unwrap();
    assert_eq!(count(&journal(&mut engine, &run), "payload_erased"), 0);
    assert!(engine.replay(&run, None).unwrap().complete);
    computer.now.set(computer.now.get() + 1);
    engine.tick().unwrap();
    let events = journal(&mut engine, &run);
    assert!(count(&events, "payload_erased") > 0);
    let report = engine.replay(&run, None).unwrap();
    assert_eq!(
        (report.state.as_str(), report.complete),
        ("succeeded", false)
    );
    engine.tick().unwrap();
    assert_eq!(journal(&mut engine, &run).len(), events.len());
    drop(engine);
    computer.engine(&[&key], Some(2));
}

#[test]
fn the_rows_to_check_are_spread_and_a_replay_shows_them_again() {
    let (mut computer, key) = (Computer::new("sample"), Key::new(1));
    computer.assurance = Some(Assurance {
        supervised_runs: 0,
        sample_rows: 4,
        retest: Retest::Stop,
    });
    let program = PROGRAM
        .replace("role owner", "use std.table.{check}\nrole owner")
        .replace("(no: Text)", "(rows: Table<Row>)")
        .replace(
            "\nworkflow",
            "\ncontract Named(r: Row) { accept named \"It has a number\" by static len(r.no) > 0 }\nworkflow",
        )
        .replace("\"{no}.csv\", [Row { no: no }]", "\"all.csv\", c.accepted")
        .replace(
            "  write_new_csv",
            "  let c = check(rows, Named)\n  ignore(c.open, \"none\")\n  write_new_csv",
        );
    let package = package_of(&program, &computer.manifest, &[Library::std_table()]);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "live", &key);
    let rows: Vec<_> = (0..40)
        .map(|at| format!(r#"{{"no":"R{at:02}"}}"#))
        .collect();
    let input = json(&format!(r#"{{"rows":[{}]}}"#, rows.join(",")));
    let no = json("false");
    let mut seen = Vec::new();
    for _ in 0..3 {
        let begun = engine
            .start(&package, &binding, None, "live", &input)
            .unwrap();
        assert_eq!(begun.state, "waiting");
        let form = Form::Question {
            run: &begun.run,
            nth: 1,
            deed: Deed::Answer(&no),
        };
        let prepared = engine.prepare("ana", &form).unwrap();
        let shown: Vec<_> = (0..40)
            .filter(|at| prepared.card.contains(&format!("R{at:02}")))
            .collect();
        assert_eq!(shown, sample(&begun.run, 40, 4), "{}", prepared.card);
        let signed = key.sign(&prepared.record);
        let done = engine.decide(&signed, Some(&no)).unwrap().unwrap();
        assert_eq!(done.state, "failed");
        assert!(engine.replay(&begun.run, None).unwrap().complete);
        seen.push(shown);
    }
    seen.dedup();
    assert_eq!(seen.len(), 3, "{seen:?}");
}

#[test]
fn a_model_for_one_step_is_refused_by_its_name() {
    let (computer, key) = (Computer::new("steps"), Key::new(1));
    let program = PROGRAM
        .replace("role owner", "use std.table.{infer_each}\nrole owner")
        .replace("(no: Text)", "(rows: Table<Row>, no: Text)")
        .replace(
            "fs.write_new(out)",
            "fs.write_new(out), model.infer(max_class: confidential)",
        )
        .replace("time: 5m", "time: 5m, tokens: 1k, spend: 1.00 USD")
        .replace(
            "  write_new_csv",
            "  let read = infer_each(rows, as: Row, give: r => r.no, prompt: \"Read it.\")\n  \
             ignore(read.done, \"looked at\")\n  ignore(read.failed, \"none\")\n  \
             let again = infer_each(rows, as: Row, give: r => r.no, prompt: \"Again.\")\n  \
             ignore(again.done, \"looked at\")\n  ignore(again.failed, \"none\")\n  write_new_csv",
        );
    let package = package_of(&program, &computer.manifest, &[Library::std_table()]);
    let model = r#"{"destination":null,"effort":null,"endpoint":"http://localhost:1/v1",
        "max_output_tokens":10,"model":"made-up","provider":"openai_compatible",
        "revision":null,"secret":null}"#;
    let plain = binding(&package, &[&key]).to_canonical();
    let one = plain.replace("\"model\":null", &format!("\"model\":{model}"));
    let steps = format!("\"models_by_step\":{{\"again\":{model}}},\"package\"");
    let two = one.replace("\"package\"", &steps);
    let mut engine = computer.engine(&[&key], None);
    let mut shown = |binding: &str| {
        let form = Form::Package {
            package: &package,
            binding: &json(binding),
            mode: "live",
        };
        refused(engine.prepare("ana", &form))
    };
    assert_eq!(shown(&one), "nothing refused it");
    assert_eq!(shown(&two), "models_by_step");
    let input = json(r#"{"no":"A-1","rows":[]}"#);
    let begun = engine.start(&package, &json(&two), None, "test", &input);
    assert_eq!(refused(begun), "models_by_step");
}

#[test]
fn each_call_to_a_model_names_its_step_and_its_model() {
    let (computer, key) = (Computer::new("calls"), Key::new(1));
    let program = PROGRAM
        .replace("role owner", "use std.table.{infer_each}\nrole owner")
        .replace("(no: Text)", "(rows: Table<Row>, no: Text)")
        .replace(
            "fs.write_new(out)",
            "fs.write_new(out), model.infer(max_class: confidential)",
        )
        .replace("time: 5m", "time: 5m, tokens: 10k, spend: 1.00 USD")
        .replace(
            "  write_new_csv",
            "  let read = infer_each(rows, as: Row, give: r => r.no, prompt: \"Read it.\")\n  \
             ignore(read.done, \"looked at\")\n  ignore(read.failed, \"none\")\n  \
             let many = if len(rows) > 1 {\n    \
             let again = infer_each(rows, as: Row, give: r => r.no, prompt: \"Again.\")\n    \
             ignore(again.done, \"looked at\")\n    ignore(again.failed, \"none\")\n    \
             len(rows)\n  } else { 0 }\n  ignore(many, \"counted\")\n  write_new_csv",
        );
    let package = package_of(&program, &computer.manifest, &[Library::std_table()]);
    let model = r#"{"destination":null,"effort":null,"endpoint":"http://localhost:1/v1",
        "max_output_tokens":10,"model":"made-up","provider":"openai_compatible",
        "revision":null,"secret":null}"#;
    let plain = binding(&package, &[&key]).to_canonical();
    let binding = json(&plain.replace("\"model\":null", &format!("\"model\":{model}")));
    let tariff = json(
        r#"{"format":"mandate/tariff/1.0","provider":"openai_compatible","model":"made-up",
        "currency":"USD","source":{"kind":"table","ref":"made-up"},
        "as_of":"2027-01-01T00:00:00.000Z","bands":[{"from":0,"to":1440,"input":"1",
        "output":"1","cache_read":"1","cache_write":"1"}]}"#,
    );
    for _ in 0..4 {
        computer.answers.borrow_mut().push_back(Asked::Text {
            raw: br#"{"no":"A-1"}"#.to_vec(),
            tokens_in: Some(10),
            tokens_out: Some(5),
            revision: None,
        });
    }
    let mut engine = computer.engine(&[&key], None);
    let input = json(r#"{"no":"A-1","rows":[{"no":"A-1"},{"no":"B-1"}]}"#);
    let begun = engine
        .start(&package, &binding, Some(&tariff), "test", &input)
        .unwrap();
    assert_eq!(begun.state, "succeeded");
    let export = String::from_utf8(engine.export(&begun.run).unwrap()).unwrap();
    let lines: Vec<_> = export
        .lines()
        .map(|line| Json::read(line.as_bytes()).unwrap())
        .collect();
    let of = |kind: &str| -> Vec<&Json> {
        lines
            .iter()
            .filter(|line| text(line, "line") == kind)
            .collect()
    };
    let payloads = of("payload");
    let mut steps = Vec::new();
    for line in of("event") {
        let event = get(line, "event");
        let data = get(event, "data");
        if text(event, "type") != "command_dispatched" || text(data, "kind") != "infer" {
            continue;
        }
        let commit = text(get(data, "request"), "commit");
        let request = payloads
            .iter()
            .find(|line| text(line, "commit") == commit)
            .unwrap();
        let request = get(request, "value");
        let Json::Object(members) = request else {
            panic!("{request:?}");
        };
        let names: Vec<_> = members.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["give", "model", "prompt", "provider", "schema", "step"]
        );
        for name in ["provider", "model"] {
            assert_eq!(text(request, name), text(&tariff, name));
        }
        steps.push(text(request, "step").to_owned());
    }
    assert_eq!(steps, ["read", "read", "again", "again"]);
    assert!(engine.replay(&begun.run, None).unwrap().complete);
}

/// Two runs of it write one file in common and one of their own.
fn sharing(computer: &mut Computer) -> Package {
    computer.manifest = keyed();
    let own = "  write_new_csv(out, \"{no}.csv\", [Row { no: no }])\n";
    let both = format!("  write_new_csv(out, \"all.csv\", [Row {{ no: \"all\" }}])\n{own}");
    package_of(&PROGRAM.replace(own, &both), &computer.manifest, &[])
}

#[test]
fn a_value_that_two_runs_cite_is_kept_until_it_is_due_in_both() {
    let (mut computer, key) = (Computer::new("shared"), Key::new(1));
    let package = sharing(&mut computer);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], Some(2));
    approve(&mut engine, &package, &binding, "live", &key);
    let (first, _) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    computer.now.set(computer.now.get() + DAY);
    let (second, _) = start(&mut engine, &package, &binding, "live", "A-2").unwrap();
    assert_eq!(count(&journal(&mut engine, &second), "operation_reused"), 1);
    assert_eq!(computer.writes.borrow().len(), 3);
    computer.now.set(computer.now.get() + DAY);
    engine.tick().unwrap();
    assert!(count(&journal(&mut engine, &first), "payload_erased") > 0);
    assert_eq!(count(&journal(&mut engine, &second), "payload_erased"), 0);
    assert!(engine.replay(&second, None).unwrap().complete);
    computer.now.set(computer.now.get() + DAY);
    engine.tick().unwrap();
    assert!(count(&journal(&mut engine, &second), "payload_erased") > 0);
    assert!(!engine.replay(&second, None).unwrap().complete);
}

#[test]
fn a_value_that_an_open_run_cites_waits_for_its_end() {
    let (mut computer, key) = (Computer::new("waits"), Key::new(1));
    let package = sharing(&mut computer);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "live", &key);
    let (first, _) = start(&mut engine, &package, &binding, "live", "A-1").unwrap();
    let (second, state) = start(&mut engine, &package, &binding, "supervised", "A-2").unwrap();
    assert_eq!(state, "waiting");
    assert_eq!(count(&journal(&mut engine, &second), "operation_reused"), 1);
    let form = Form::Erasure {
        run: &first,
        purpose: "receipt",
    };
    let prepared = engine.prepare("ana", &form).unwrap();
    assert!(prepared.card.contains(&second), "{}", prepared.card);
    engine.decide(&key.sign(&prepared.record), None).unwrap();
    assert_eq!(count(&journal(&mut engine, &first), "payload_erased"), 1);
    assert_eq!(count(&journal(&mut engine, &second), "payload_erased"), 0);
    assert_eq!(refused(engine.prepare("ana", &form)), "nothing_to_erase");
    assert_eq!(engine.cancel(&second).unwrap().state, "cancelled");
    let prepared = engine.prepare("ana", &form).unwrap();
    engine.decide(&key.sign(&prepared.record), None).unwrap();
    assert_eq!(count(&journal(&mut engine, &first), "payload_erased"), 2);
    assert_eq!(count(&journal(&mut engine, &second), "payload_erased"), 1);
}

#[test]
fn an_approval_holds_for_the_binding_that_it_names() {
    let (computer, key, package) = (Computer::new("bound"), Key::new(1), package());
    let approved = binding(&package, &[&key]);
    let other = binding(&package, &[&key, &Key::new(2)]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &other, "supervised", &key);
    approve(&mut engine, &package, &approved, "live", &key);
    let started = start(&mut engine, &package, &other, "live", "A-1");
    assert_eq!(refused(started), "package_not_approved");
    assert!(start(&mut engine, &package, &approved, "live", "A-1").is_ok());
}

#[test]
fn a_question_is_not_shown_to_a_role_that_may_no_longer_see_it() {
    let program = PROGRAM
        .replace("{write_new_csv}", "{read_csv, write_new_csv}")
        .replace(
            "output out",
            "input rows: File \"Rows\" class confidential\noutput out",
        )
        .replace("caps [", "caps [fs.read(rows), ")
        .replace(
            "{\n  write",
            "{\n  let r = read_csv(rows, as: Row)\n  ignore(r.rejected, \"none\")\n  write",
        )
        .replace("[Row { no: no }]", "r.rows");
    let (computer, key) = (Computer::new("sees"), Key::new(1));
    let rows = r#"{"columns":["no"],"file":"rows.csv","rows":[{"no":"A-1"}]}"#;
    let read = Called::Done(rows.as_bytes().to_vec());
    computer.said.borrow_mut().push_back(read);
    let package = package_of(&program, &computer.manifest, &[]);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "supervised", &key);
    let (run, state) = start(&mut engine, &package, &binding, "supervised", "A-1").unwrap();
    assert_eq!(state, "waiting");
    drop(engine);
    let form = Form::Question {
        run: &run,
        nth: 1,
        deed: Deed::Approve,
    };
    let public = [("owner".to_owned(), Class::Internal)];
    computer.sees.borrow_mut().extend(public);
    let mut engine = computer.engine(&[&key], None);
    assert_eq!(refused(engine.prepare("ana", &form)), "not_visible_to_role");
    drop(engine);
    computer.sees.borrow_mut().clear();
    let mut engine = computer.engine(&[&key], None);
    assert!(engine.prepare("ana", &form).is_ok());
}

#[test]
fn an_owner_with_a_new_key_erases_after_an_approval_that_names_it() {
    let (computer, old, new) = (Computer::new("keys"), Key::new(1), Key::new(2));
    let package = package();
    let first = binding(&package, &[&old]);
    let second = binding(&package, &[&new]);
    let mut engine = computer.engine(&[&old], None);
    approve(&mut engine, &package, &first, "live", &old);
    let (run, _) = start(&mut engine, &package, &first, "live", "A-1").unwrap();
    drop(engine);
    let form = Form::Erasure {
        run: &run,
        purpose: "params",
    };
    let mut engine = computer.engine(&[&new], None);
    assert_eq!(refused(engine.prepare("ana", &form)), "key_not_bound");
    approve(&mut engine, &package, &second, "live", &new);
    let prepared = engine.prepare("ana", &form).unwrap();
    engine.decide(&new.sign(&prepared.record), None).unwrap();
    let events = journal(&mut engine, &run);
    assert_eq!(count(&events, "payload_erased"), 1);
    assert_eq!(refused(engine.prepare("ana", &form)), "nothing_to_erase");
}

#[test]
fn a_package_with_another_library_is_neither_approved_nor_started() {
    let (computer, key) = (Computer::new("library"), Key::new(1));
    let other = Library {
        version: "9.9.9".to_owned(),
        ..Library::std_table()
    };
    let program = PROGRAM
        .replace("\n\nrole", "\nuse std.table.{sum}\n\nrole")
        .replace("  true\n", "  sum([1], n => n) == 1\n");
    for (library, wanted) in [(Library::std_table(), "started"), (other, "refused")] {
        let package = package_of(&program, &computer.manifest, &[library]);
        let binding = binding(&package, &[&key]);
        let mut engine = computer.engine(&[&key], None);
        let form = Form::Package {
            package: &package,
            binding: &binding,
            mode: "live",
        };
        let prepared = engine.prepare("ana", &form);
        let started = start(&mut engine, &package, &binding, "test", "A-1");
        if wanted == "started" {
            assert!(prepared.is_ok());
            assert_eq!(started.unwrap().1, "succeeded");
        } else {
            assert_eq!(refused(prepared), "library_mismatch");
            assert_eq!(refused(started), "library_mismatch");
        }
    }
}

#[test]
fn a_worker_keeps_its_run_while_a_write_may_take_long() {
    for (minutes, wanted) in [(20, "run_is_driven"), (1, "nothing refused it")] {
        let mut computer = Computer::new(&format!("slow-{minutes}"));
        computer.manifest = manifest(minutes * 60_000);
        let key = Key::new(1);
        let package = package_of(PROGRAM, &computer.manifest, &[]);
        let binding = binding(&package, &[&key]);
        let mut engine = computer.engine(&[&key], None);
        approve(&mut engine, &package, &binding, "live", &key);
        let found = Rc::new(Cell::new(None));
        let tell = Rc::clone(&found);
        *computer.during.borrow_mut() = Some(Box::new(move |computer: &Computer| {
            computer.now.set(computer.now.get() + 11 * 60_000);
            let mut other = computer.engine_of("two", &[], None);
            let run = other.runs().unwrap()[0].run.clone();
            let resumed = refused(other.resume(&run));
            other.tick().unwrap();
            tell.set(Some(resumed));
        }));
        let started = start(&mut engine, &package, &binding, "live", "A-1");
        assert_eq!(found.take().unwrap(), wanted);
        if minutes == 20 {
            assert_eq!(started.unwrap().1, "succeeded");
        } else {
            assert_eq!(refused(started), "stale_lease");
        }
        assert_eq!(computer.writes.borrow().len(), 1);
    }
}

#[test]
fn what_an_adapter_says_in_place_of_a_fault_is_no_part_of_an_event() {
    let program = PROGRAM
        .replace("{write_new_csv}", "{read_csv, write_new_csv}")
        .replace("output out", "input rows: File \"Rows\"\noutput out")
        .replace("caps [", "caps [fs.read(rows), ")
        .replace(
            "{\n  write",
            "{\n  let r = read_csv(rows, as: Row)\n  ignore(r.rejected, \"none\")\n  ignore(r.rows, \"none\")\n  write",
        );
    let (computer, key) = (Computer::new("said"), Key::new(1));
    let package = package_of(&program, &computer.manifest, &[]);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    for (said, wanted) in [
        ("tr330006100519786457841326", "adapter_failed"),
        ("file_missing", "file_missing"),
    ] {
        let refusal = Called::NotApplied(said.to_owned());
        computer.said.borrow_mut().push_back(refusal);
        let (run, state) = start(&mut engine, &package, &binding, "test", "A-1").unwrap();
        assert_eq!(state, "failed");
        let events = journal(&mut engine, &run);
        assert_eq!(
            text(computer::get(events.last().unwrap(), "data"), "fault"),
            wanted
        );
        let told = events.iter().any(|e| e.to_canonical().contains(said));
        assert_eq!(told, said == wanted);
        let export = String::from_utf8(engine.export(&run).unwrap()).unwrap();
        assert!(export.contains(said));
    }
    let refusal = Called::Refused {
        fault: "column_missing".to_owned(),
        said: "the file list.csv has no column Ayse".to_owned(),
    };
    computer.said.borrow_mut().push_back(refusal);
    let (run, _) = start(&mut engine, &package, &binding, "test", "A-1").unwrap();
    let events = journal(&mut engine, &run);
    let end = computer::get(events.last().unwrap(), "data");
    assert_eq!(text(end, "fault"), "column_missing");
    assert!(!events.iter().any(|e| e.to_canonical().contains("Ayse")));
    let export = String::from_utf8(engine.export(&run).unwrap()).unwrap();
    assert!(export.contains("no column Ayse"));
}
