use mandate_runtime::Json;

use crate::Refusal;
use crate::ir::At;
use crate::refusal::shown;

/// Where a person or a tool finds what is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Position {
    /// A line and a character of it, both counted from 1.
    Line {
        /// The line.
        line: usize,
        /// The character.
        column: usize,
    },
    /// The path to a value of a JSON document, such as
    /// `defs.Pay.body.steps[0]`; empty for the document itself.
    Member(String),
}

/// A refusal with its position worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The reason name of the specification.
    pub reason: &'static str,
    /// What the reason is about, where the specification asks for its name.
    pub name: Option<String>,
    /// Where it is.
    pub position: Position,
    /// One plain sentence that says what to change.
    pub message: String,
}

impl Problem {
    fn new(refusal: Refusal, position: Position) -> Problem {
        Problem {
            reason: refusal.reason,
            name: refusal.name,
            position,
            message: refusal.message,
        }
    }

    /// A refusal of a text, or of bytes that are no JSON.
    #[must_use]
    pub fn in_text(source: &[u8], refusal: Refusal) -> Problem {
        let offset = usize::try_from(refusal.at.0).unwrap_or(usize::MAX);
        let before = source.get(..offset).unwrap_or(source);
        let line = before
            .split(|b| *b == b'\n')
            .next_back()
            .unwrap_or_default();
        let lines = before.iter().filter(|b| **b == b'\n').count();
        Problem::new(
            refusal,
            Position::Line {
                line: lines.saturating_add(1),
                column: String::from_utf8_lossy(line)
                    .chars()
                    .count()
                    .saturating_add(1),
            },
        )
    }

    /// A refusal of a value that was read from `json`.
    #[must_use]
    pub fn in_json(json: &Json, refusal: Refusal) -> Problem {
        let path = path(json, refusal.at);
        Problem::new(refusal, Position::Member(path))
    }
}

/// The values of a document are counted in the order of their members' names,
/// each before what it holds.
fn path(json: &Json, at: At) -> String {
    let mut steps = Vec::new();
    find(json, &mut at.0.clone(), &mut steps);
    let path: String = steps
        .iter()
        .map(|step| match step {
            Inside::Item(i) => format!("[{i}]"),
            Inside::Member(name) => format!(".{}", shown(name)),
        })
        .collect();
    path.strip_prefix('.').map(str::to_owned).unwrap_or(path)
}

enum Inside<'a> {
    Item(usize),
    Member(&'a str),
}

fn find<'a>(json: &'a Json, left: &mut u32, steps: &mut Vec<Inside<'a>>) -> bool {
    if *left == 0 {
        return true;
    }
    *left = left.saturating_sub(1);
    let mut inside = |step, value: &'a Json| {
        steps.push(step);
        let found = find(value, left, steps);
        if !found {
            steps.pop();
        }
        found
    };
    match json {
        Json::List(items) => items
            .iter()
            .enumerate()
            .any(|(i, item)| inside(Inside::Item(i), item)),
        Json::Object(members) => members
            .iter()
            .any(|(name, value)| inside(Inside::Member(name), value)),
        _ => false,
    }
}
