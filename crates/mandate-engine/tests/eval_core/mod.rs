//! A core that answers from a script and tells what it was asked.
#![allow(dead_code, reason = "not every test asks for everything")]

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use mandate_engine::eval;
use mandate_engine::seam::{
    Approval, Ask, Core, Ended, Infer, Proof, Read, Returned, Stop, Verdict,
};
use mandate_lang::check::{Checked, Place, Shape};
use mandate_lang::ir::{Class, Program};
use mandate_lang::{compile_text, read_text};
use mandate_runtime::{Json, Value};

pub fn repo(path: &str) -> PathBuf {
    let own = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("MANDATE_REPO")
        .map_or(own, PathBuf::from)
        .join(path)
}

pub fn file(path: &str) -> String {
    std::fs::read_to_string(repo(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn json(text: &str) -> Json {
    Json::read(text.as_bytes()).unwrap_or_else(|e| panic!("{text}: {e}"))
}

#[derive(Default)]
pub struct Script {
    pub files: BTreeMap<String, String>,
    pub model: VecDeque<String>,
    pub answers: VecDeque<Value>,
    /// Answers a question by itself, in place of the list.
    pub answers_by: Option<fn(&Ask) -> Value>,
    pub refuse: bool,
    pub log: Vec<String>,
    pub given: Vec<String>,
    pub schema: String,
    pub asks: Vec<Ask>,
    pub approvals: Vec<Approval>,
    pub proofs: Vec<Proof>,
}

impl Script {
    pub fn file(mut self, input: &str, answer: &str) -> Script {
        self.files.insert(input.to_owned(), answer.to_owned());
        self
    }

    pub fn model(mut self, answers: &[&str]) -> Script {
        self.model.extend(answers.iter().map(|a| (*a).to_owned()));
        self
    }

    pub fn answer(mut self, answer: &str) -> Script {
        self.answers
            .push_back(Value::from_json(&json(answer)).unwrap());
        self
    }
}

impl Core for Script {
    fn read(&mut self, read: &Read<'_>) -> Result<Value, Stop> {
        self.log.push(format!(
            "read {} {} {}",
            read.command,
            read.operation,
            read.params.to_canonical()
        ));
        let Json::Object(params) = &read.params else {
            panic!("no parameters");
        };
        let Some(Json::Text(input)) = params.get("input") else {
            panic!("no input");
        };
        (read.fit)(self.files[input].as_bytes()).map_err(|name| Stop::fault(&name))
    }

    fn infer(&mut self, infer: &Infer<'_>) -> Result<Vec<Result<Value, String>>, Stop> {
        self.log
            .push(format!("infer {} {}", infer.command, infer.give.len()));
        self.schema = infer.schema.to_canonical();
        let mut out = Vec::new();
        for given in &infer.give {
            self.given.push(given.to_canonical());
            let answer = self.model.pop_front().expect("an answer of the model");
            out.push((infer.fit)(answer.as_bytes()));
        }
        Ok(out)
    }

    fn ask(&mut self, asks: &[Ask]) -> Result<Vec<Value>, Stop> {
        for ask in asks {
            self.log.push(format!(
                "ask {} {}: {}",
                ask.command, ask.role, ask.question
            ));
            self.asks.push(ask.clone());
        }
        if let Some(answer) = self.answers_by {
            return Ok(asks.iter().map(answer).collect());
        }
        let answers = asks.iter().map(|_| self.answers.pop_front());
        Ok(answers.collect::<Option<_>>().expect("an answer"))
    }

    fn prove(&mut self, command: &str, proofs: &[Proof]) -> Result<Vec<String>, Stop> {
        let mut ids = Vec::new();
        for (i, proof) in proofs.iter().enumerate() {
            self.log.push(format!(
                "prove {command} {}.{} {}",
                proof.contract, proof.criterion, proof.passed
            ));
            self.proofs.push(proof.clone());
            ids.push(format!("{command}#{i}"));
        }
        Ok(ids)
    }

    fn approve(&mut self, approval: &Approval) -> Result<Verdict, Stop> {
        self.log
            .push(format!("approve {} {}", approval.command, approval.role));
        self.approvals.push(approval.clone());
        Ok(Verdict {
            passed: !self.refuse,
            evidence: approval.command.clone(),
        })
    }
}

pub fn compiled(source: &str) -> (Program, Checked) {
    match compile_text(source.as_bytes()) {
        Ok((reading, checked)) => (reading.program, checked),
        Err(problems) => panic!("{problems:?}\n{source}"),
    }
}

/// A program that no check has seen, with the class of every place.
pub fn unchecked(source: &str) -> (Program, Checked) {
    let reading = read_text(source.as_bytes()).unwrap_or_else(|r| panic!("{r:?}\n{source}"));
    let place = Place {
        class: Class::Confidential,
        row: Shape::Any,
    };
    let places = 0..u32::try_from(source.len()).unwrap();
    let checked = Checked {
        sums: BTreeMap::new(),
        places: places.map(|at| (at, place.clone())).collect(),
        reasons: BTreeMap::new(),
        result: Class::Confidential,
    };
    (reading.program, checked)
}

pub fn run_of(
    (program, checked): &(Program, Checked),
    input: &str,
    core: &mut Script,
) -> Result<Ended, String> {
    let input = eval::bind(program, &json(input))?;
    eval::run(program, checked, &input, core).map_err(name)
}

pub fn name(stop: Stop) -> String {
    match stop {
        Stop::Fault(fault) => match fault.detail.as_deref() {
            Some((Value::Text(reason), _)) => format!("{}: {reason}", fault.name),
            _ => fault.name,
        },
        Stop::Core(_) => "core".to_owned(),
    }
}

pub fn result(ended: &Ended) -> String {
    match &ended.result {
        Returned::Value(value, _) => value.to_canonical(),
        Returned::Receipt(place) => format!("receipt {place}"),
    }
}

/// What the program gives, or the name of its fault.
pub fn gives(source: &str, input: &str, core: &mut Script) -> String {
    match run_of(&compiled(source), input, core) {
        Ok(ended) => result(&ended),
        Err(fault) => fault,
    }
}
