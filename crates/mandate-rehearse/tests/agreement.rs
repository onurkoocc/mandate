//! The numbers against those of a scorer that shares no code with this
//! crate, on random faults in a made-up month (`agreement.json`).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use mandate_rehearse::{File, Kind, Map, compare};
use mandate_runtime::Json;

const CASES: &str = include_str!("agreement.json");

fn get<'j>(json: &'j Json, name: &str) -> &'j Json {
    let Json::Object(members) = json else {
        panic!("no object");
    };
    &members[name]
}

fn text(json: &Json) -> &str {
    let Json::Text(text) = json else {
        panic!("no text: {json:?}");
    };
    text
}

#[test]
fn the_numbers_are_those_of_the_other_scorer() {
    let all = Json::read(CASES.as_bytes()).unwrap();
    let map = Map::read(get(&all, "map").to_canonical().as_bytes()).unwrap();
    let key = File {
        name: "key.csv",
        bytes: text(get(&all, "key")).as_bytes(),
    };
    let Json::List(cases) = get(&all, "cases") else {
        panic!("no cases");
    };
    let mut seen = 0_usize;
    for (at, case) in cases.iter().enumerate() {
        let result = File {
            name: "result.csv",
            bytes: text(get(case, "result")).as_bytes(),
        };
        let found = compare(&map, key, result).unwrap();
        let numbers = &found.numbers;
        let of = |kind| numbers.of(kind).to_string();
        let sum = |a, b| numbers.of(a).saturating_add(numbers.of(b)).to_string();
        let ours = [
            ("units", numbers.units.to_string()),
            ("silent", numbers.silent.to_string()),
            ("silent_match", of(Kind::SilentMatch)),
            ("missing", of(Kind::Missing)),
            ("twice", of(Kind::Twice)),
            ("extra", of(Kind::Extra)),
            ("two_sets", of(Kind::TwoSets)),
            ("unknown_set", of(Kind::UnknownSet)),
            ("wrong_link", of(Kind::WrongLink)),
            ("link_not_given", of(Kind::LinkNotGiven)),
            (
                "not_matched",
                sum(Kind::NeedlessQuestion, Kind::MissedMatch),
            ),
            ("missing_reason", of(Kind::MissingReason)),
            ("extra_reason", of(Kind::ExtraReason)),
            ("other_set", of(Kind::OtherSet)),
            ("conserved", numbers.conserved().to_string()),
        ];
        for (name, ours) in ours {
            let theirs = get(get(case, "numbers"), name).to_canonical();
            assert_eq!(ours, theirs, "case {at}, {name}: {:#?}", found.differences);
        }
        seen = seen.saturating_add(1);
    }
    assert!(seen > 20, "{seen} cases");
    println!("{seen} cases agree");
}
