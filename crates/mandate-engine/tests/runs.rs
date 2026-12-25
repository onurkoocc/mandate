//! What the run cases do not reach: the modes that send nothing, retention,
//! a replay without its values, and an owner with a new key.
#![cfg(not(target_family = "wasm"))]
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

use mandate_engine::{Called, Deed, Form};
use mandate_lang::lock::Library;

use computer::{
    Computer, DAY, Key, PROGRAM, approve, binding, count, journal, manifest, package, package_of,
    refused, start, text,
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
