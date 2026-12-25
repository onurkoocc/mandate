//! What an evaluator that gives something else than the one before it may do
//! with a run that was begun: nothing. An update of the program is such one.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

#[path = "../../tests/computer/mod.rs"]
mod computer;

use mandate_lang::lock::Library;
use mandate_runtime::Value;

use super::*;
use crate::Called;
use crate::json::{object, text, word};
use crate::seam::{
    Approval, Ask, Core, Ended, Halted, Infer, Proof, Read, Stop, Verdict, Why, Write,
};
use computer::{Computer, Key, approve, binding, package_of, refused, start};

const PROGRAM: &str = r#"mandate @ 1.0
module test.runs @ 1.0
use adapters.csv.{read_csv, write_new_csv}
use std.table.{sum}

role owner "Owner"
input rows: File "Rows"
output out: Folder "Results"
type Row = { no: Text }
contract Seen(name: Text) {
  accept long "It is long" by static len(name) > 2
  accept seen "The owner agrees" by human.approve(role: owner)
}

workflow Case(no: Text) -> Int
  owner owner
  caps [fs.read(rows), fs.write_new(out)]
  budget { time: 5m, asks: 2 }
{
  let r = read_csv(rows, as: Row)
  ignore(r.rejected, "none")
  let name = ask(role: owner, question: "Which name, {no}?", answer: Text)
  let sure = verify name against Seen(name)
  write_new_csv(out, "{sure}.csv", [Row { no: sure }])
  sum(r.rows, x => 1)
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Read,
    Ask,
    Proof,
    Proofs,
    Approval,
    Row,
    File,
}

struct Updated<'u, 'd, 'j, 'h> {
    drive: &'u mut Drive<'d, 'j, 'h>,
    change: Change,
}

fn other() -> Value {
    Value::Text("OTHER".to_owned())
}

impl Core for Updated<'_, '_, '_, '_> {
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop> {
        let mut params = read.params.clone();
        if self.change == Change::Read {
            params = object([("input", word("rows")), ("sheet", word("OTHER"))]);
        }
        self.drive.read(&Read { params, ..*read })
    }

    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop> {
        self.drive.infer(infer)
    }

    fn ask(&mut self, asks: &[Ask]) -> Result<Vec<Value>, Stop> {
        let mut asks = asks.to_vec();
        if self.change == Change::Ask {
            "OTHER?".clone_into(&mut asks[0].question);
        }
        self.drive.ask(&asks)
    }

    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop> {
        let mut proofs = proofs.to_vec();
        match self.change {
            Change::Proof => proofs[0].subject = other(),
            Change::Proofs => proofs.push(proofs[0].clone()),
            _ => {}
        }
        self.drive.prove(command, &proofs)
    }

    fn approve(&mut self, approval: &Approval) -> Result<Verdict, Stop> {
        let mut approval = approval.clone();
        if self.change == Change::Approval {
            approval.subject = other();
        }
        self.drive.approve(&approval)
    }
}

fn changed(write: &mut Write, change: Change) {
    let Json::Object(params) = &mut write.params else {
        panic!("no parameters");
    };
    match change {
        Change::Row => {
            let row = Json::Object([("no".to_owned(), word("OTHER"))].into());
            params.insert("rows".to_owned(), Json::List(vec![row]));
        }
        Change::File => {
            "OTHER.csv".clone_into(&mut write.file);
            params.insert("name".to_owned(), word("OTHER.csv"));
        }
        _ => {}
    }
}

/// Drives a run on with an evaluator that gives something else.
fn updated(engine: &mut Engine<'_>, run: &str, change: Change) -> Error {
    let outside = engine.outside;
    let kit = Rc::new(engine.kit(run).unwrap());
    let fence = engine.write(|tx| Ok(tx.acquire(run, "one", "resume", 0)?));
    let journal = Journal::live(&mut engine.ledger, run, fence.unwrap()).unwrap();
    let mut drive = Drive {
        outside: &outside,
        settings: &engine.settings,
        journal,
        kit: Rc::clone(&kit),
        asks: Asks::Never,
    };
    let input = text(json::get(&kit.accepted, "input"), "commit");
    let input = drive.journal.value(input).unwrap();
    let mut core = Updated {
        drive: &mut drive,
        change,
    };
    let ended = crate::eval::run(&kit.program, &kit.checked, &input, &mut core);
    let done = ended.and_then(|mut ended: Ended| {
        changed(&mut ended.writes[0], change);
        drive.finish(&ended)
    });
    drive.journal.release().unwrap();
    match done {
        Err(Stop::Core(Halted(Why::Error(error)))) => *error,
        done => panic!("{change:?}: {done:?}"),
    }
}

fn say(engine: &mut Engine<'_>, key: &Key, run: &str, deed: Deed<'_>) -> Report {
    let form = Form::Question { run, nth: 1, deed };
    let prepared = engine.prepare("ana", &form).unwrap();
    let answer = match deed {
        Deed::Answer(answer) => Some(answer),
        _ => None,
    };
    let signed = key.sign(&prepared.record);
    engine.decide(&signed, answer).unwrap().unwrap()
}

#[test]
fn what_a_person_was_shown_covers_nothing_else() {
    let (computer, key) = (Computer::new("updated"), Key::new(1));
    let package = package_of(PROGRAM, &computer.manifest, &[Library::std_table()]);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    approve(&mut engine, &package, &binding, "supervised", &key);
    let rows = br#"{"file":"rows.csv","rows":[]}"#.to_vec();
    computer.said.borrow_mut().push_back(Called::Done(rows));
    let (run, state) = start(&mut engine, &package, &binding, "supervised", "A-1").unwrap();
    assert_eq!(state, "waiting");
    let name = word("PAYEE");
    assert_eq!(
        say(&mut engine, &key, &run, Deed::Answer(&name)).state,
        "waiting"
    );
    assert_eq!(say(&mut engine, &key, &run, Deed::Approve).state, "waiting");
    let before = engine.read(|tx| Ok(tx.run(&run)?.revision())).unwrap();
    for change in [
        Change::Read,
        Change::Ask,
        Change::Proof,
        Change::Proofs,
        Change::Approval,
        Change::Row,
        Change::File,
    ] {
        let error = updated(&mut engine, &run, change);
        assert!(matches!(error, Error::Diverged(_)), "{change:?}: {error:?}");
    }
    let after = engine.read(|tx| Ok(tx.run(&run)?.revision())).unwrap();
    assert_eq!(before, after);
    assert!(computer.writes.borrow().is_empty());
    assert_eq!(
        say(&mut engine, &key, &run, Deed::Approve).state,
        "succeeded"
    );
    let writes = computer.writes.borrow();
    assert_eq!(writes.len(), 1);
    assert_eq!(text(&writes[0], "name"), "PAYEE.csv");
}

#[test]
fn a_run_whose_library_is_gone_goes_no_further_and_can_be_cancelled() {
    let (computer, key) = (Computer::new("gone"), Key::new(1));
    let package = package_of(PROGRAM, &computer.manifest, &[Library::std_table()]);
    let binding = binding(&package, &[&key]);
    let mut engine = computer.engine(&[&key], None);
    let rows = br#"{"file":"rows.csv","rows":[]}"#.to_vec();
    computer.said.borrow_mut().push_back(Called::Done(rows));
    let (run, _) = start(&mut engine, &package, &binding, "test", "A-1").unwrap();
    let old = engine.write(|tx| {
        let mut accepted = tx.run(&run)?.accepted().clone();
        let (mut document, program) = tx.package(text(&accepted, "package"))?;
        let Json::Object(members) = &mut document else {
            panic!("no document");
        };
        let pin = object([
            ("digest", word(&format!("sha256:{}", "0".repeat(64)))),
            ("version", word("9.9.9")),
        ]);
        members.insert("libraries".to_owned(), object([("std.table", pin)]));
        let Json::Object(members) = &mut accepted else {
            panic!("no data");
        };
        let package = word(&mandate_ledger::digest(&document));
        members.insert("package".to_owned(), package);
        Ok(tx.accept(&document, &program, accepted)?)
    });
    let old = old.unwrap();
    assert_eq!(refused(engine.resume(&old)), "library_mismatch");
    assert_eq!(refused(engine.tick()), "library_mismatch");
    assert_eq!(refused(engine.replay(&old, None)), "library_mismatch");
    assert_eq!(engine.cancel(&old).unwrap().state, "cancelled");
}
