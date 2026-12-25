use mandate_lang::canonical::raw_digest;
use mandate_runtime::Json;

use crate::exam::QuestionSet;
use crate::fields::{get, text};

/// The questions of the exam, in their order: the contract, then the work.
#[derive(Debug)]
pub struct Questions;

impl QuestionSet for Questions {
    const TEXT: &'static str = include_str!("questions.json");
}

/// The raw digest of the set of questions.
#[must_use]
pub fn set_digest() -> String {
    raw_digest(Questions::TEXT.as_bytes()).to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Contract,
    Work,
}

/// What of a question stays here.
pub(super) struct Item {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) part: Part,
    pub(super) shape: Json,
    pub(super) expected: Json,
    /// The answer cannot fit into so many tokens, and the service has to say
    /// so.
    pub(super) most_output: Option<u32>,
}

fn item(json: &Json) -> Option<Item> {
    Some(Item {
        id: text(json, "id")?.to_owned(),
        name: text(json, "name")?.to_owned(),
        part: match text(json, "part")? {
            "contract" => Part::Contract,
            "work" => Part::Work,
            _ => return None,
        },
        shape: get(json, "shape").clone(),
        expected: get(json, "expected").clone(),
        most_output: match get(json, "most_output") {
            Json::Number(most) => Some(most.parse().ok()?),
            _ => None,
        },
    })
}

/// The whole set, or nothing when a part of it cannot be read.
pub(super) fn items() -> Vec<Item> {
    let Ok(Json::List(all)) = Json::read_outside(Questions::TEXT.as_bytes()) else {
        return Vec::new();
    };
    let items: Option<Vec<Item>> = all.iter().map(item).collect();
    items.unwrap_or_default()
}
