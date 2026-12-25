#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::integer_division
)]

mod made;
mod marking;
mod records;
mod sitting;

use std::cell::RefCell;

use mandate_engine::{Asked, Tokens};
use mandate_runtime::{Currency, Date, Dec, Json, Money};

use super::questions::{Item, items};
use super::sit::Paper;
use super::*;
use crate::tariff::Table;

const DIGEST: &str = "3f1c0000000000000000000000000000000000000000000000000000000000aa";
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn json(text: &str) -> Json {
    Json::read_outside(text.as_bytes()).unwrap()
}

fn model(provider: &str, endpoint: &str, name: &str, revision: Option<&str>) -> Json {
    let revision = revision.map_or("null".to_owned(), |named| format!("\"{named}\""));
    json(&format!(
        r#"{{"destination":null,"effort":null,"endpoint":"{endpoint}","max_output_tokens":4096,
        "model":"{name}","provider":"{provider}","revision":{revision},"secret":null}}"#
    ))
}

fn ollama() -> Json {
    model(
        "ollama",
        "http://localhost:11434/v1",
        "small:1",
        Some(DIGEST),
    )
}

fn openai() -> Json {
    model(
        "openai",
        "https://api.openai.com/v1",
        "gpt-6-luna",
        Some("gpt-6-luna"),
    )
}

fn deepseek() -> Json {
    model(
        "deepseek",
        "https://api.deepseek.com",
        "deepseek-flash",
        None,
    )
}

fn tariff(model: &Json) -> Json {
    let table = Table::of_package().unwrap();
    let day = Date::parse("2026-12-25").unwrap();
    let dollar = Currency::parse("USD").unwrap();
    table.tariff(model, dollar, day, None).unwrap()
}

fn dollars(amount: &str) -> Option<Money> {
    Some(Money::parse(amount, "USD").unwrap())
}

const TOKENS: Tokens = Tokens {
    input: 900,
    cache_read: 0,
    cache_write: 0,
    output: 200,
};

fn said(raw: String, revision: Option<&str>) -> Asked {
    Asked::Text {
        raw: raw.into_bytes(),
        tokens: Some(TOKENS),
        revision: revision.map(str::to_owned),
        fault: None,
    }
}

fn faulty(fault: &str, revision: Option<&str>) -> Asked {
    Asked::Text {
        raw: Vec::new(),
        tokens: Some(TOKENS),
        revision: revision.map(str::to_owned),
        fault: Some(fault.to_owned()),
    }
}

/// The answer of a model that makes no mistake.
fn right(item: &Item, revision: Option<&str>) -> Asked {
    if item.most_output.is_some() {
        return faulty("model_cut_off", revision);
    }
    said(item.expected.to_canonical(), revision)
}

struct Sat {
    came: Result<Record, Unfinished>,
    asked: Vec<String>,
    waited: Vec<i64>,
}

/// Puts the exam to a made-up model. `answer` gets the question and how often
/// it was asked before.
fn sit_with(paper: &Paper, answer: &dyn Fn(&Item, usize) -> Asked) -> Sat {
    let all = items();
    let mut asked: Vec<String> = Vec::new();
    let waited = RefCell::new(Vec::new());
    let mut ask = |number: usize| {
        let item = &all[number];
        let before = asked.iter().filter(|id| **id == item.id).count();
        asked.push(item.id.clone());
        answer(item, before)
    };
    let wait = |ms| {
        waited.borrow_mut().push(ms);
        true
    };
    let came = sit::sit(paper, &mut ask, NOW, &wait, &mut |_| ());
    Sat {
        came,
        asked,
        waited: waited.into_inner(),
    }
}

fn paper(model: &Json, limit: Option<Money>) -> Paper {
    Exam::of(model, &tariff(model), limit).unwrap().paper
}

fn sat(model: &Json, answer: &dyn Fn(&Item, usize) -> Asked) -> Record {
    let sat = sit_with(&paper(model, dollars("50")), answer);
    sat.came.unwrap()
}

fn passed(model: &Json, revision: Option<&str>) -> Record {
    let record = sat(model, &|item, _| right(item, revision));
    assert_eq!(record.reasons(), [""; 0]);
    record
}
