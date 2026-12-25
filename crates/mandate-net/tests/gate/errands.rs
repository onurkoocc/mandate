use std::sync::Arc;

use super::service::{OK, Service};
use super::world::{Fake, MODEL, certificates, gate, model, refused, why};
use crate::errand::{Ceiling, Errand, Listing, Offer, Questions, Said, Target, Written};
use crate::outcome::Kind;
use crate::settings::Settings;

const HERE: &str = "http://localhost:11434/v1";

#[derive(Debug)]
struct Two;

impl Questions for Two {
    fn write(number: usize, target: &Target, key: Option<&str>) -> Option<Written> {
        let question = ["one", "two"].get(number)?;
        Some(Written {
            path: "/v1/messages".to_owned(),
            headers: vec![("x-api-key", key.unwrap_or_default().to_owned())],
            body: format!("{} {question}", target.model()).into_bytes(),
        })
    }
}

fn target(endpoint: &str) -> Target {
    Target::of(endpoint, "made_up", "small:1", None, 50).expect("a target")
}

fn errand(endpoint: &str, requests: u32) -> Errand<Two> {
    let offer = Offer::of(target(endpoint), Ceiling::of(requests, "1.00 USD"));
    let errand = offer
        .expect("an offer")
        .after_a_person_said(|target, ceiling| {
            assert_eq!(target.endpoint(), endpoint);
            assert_eq!(ceiling.requests(), requests);
            assert_eq!(ceiling.spend(), Some("1.00 USD"));
            Said::Yes
        });
    errand.expect("an errand")
}

#[test]
fn nothing_is_carried_before_a_person_agrees() {
    let offer = Offer::<Two>::of(target(MODEL), Ceiling::of(2, "1.00 USD"));
    let offer = offer.expect("an offer");
    assert!(offer.after_a_person_said(|_, _| Said::No).is_none());
    for ceiling in [
        Ceiling::free(2),
        Ceiling::of(2, " "),
        Ceiling::of(0, "1.00 USD"),
    ] {
        assert!(
            Offer::<Two>::of(target(MODEL), ceiling.clone()).is_none(),
            "{ceiling:?}"
        );
    }
    assert!(Offer::<Two>::of(target(HERE), Ceiling::free(2)).is_some());
}

#[test]
fn an_errand_carries_the_questions_of_its_set_and_no_more_than_agreed() {
    let service = Service::tls(certificates().server(true), OK);
    let world = model(&service);
    let gate = gate(Settings::default(), &world, certificates().store());
    let errand = errand(MODEL, 2);
    assert!(errand.listing().is_none());
    for number in [0, 1] {
        let answer = gate.carry(&errand, number, Some("made-up"));
        assert_eq!(answer.expect("an answer").status, 200);
    }
    let received = service.received();
    assert!(received.contains("x-api-key: made-up"), "{received}");
    assert!(received.contains("small:1 one"), "{received}");
    assert!(received.contains("small:1 two"), "{received}");
    assert_eq!(errand.left(), 0);
    let more = gate.carry(&errand, 0, Some("made-up"));
    assert_eq!(why(more), refused("egress_spent"));
    assert_eq!(service.connections(), 2);
}

#[test]
fn only_what_left_counts_and_nothing_else_takes_the_place_of_a_question() {
    let world = Arc::new(Fake::default());
    let gate = gate(Settings::default(), &world, certificates().store());
    let errand = errand(MODEL, 2);
    let long = "a".repeat(1025);
    for key in ["a key with spaces", "a\nb", long.as_str()] {
        let answer = gate.carry(&errand, 0, Some(key));
        assert_eq!(why(answer), refused("model_request"));
    }
    assert_eq!(why(gate.carry(&errand, 2, None)), refused("model_request"));
    assert!(world.is_untouched());
    let away = gate.carry(&errand, 0, Some("made-up"));
    assert_eq!(why(away), (Kind::NotSent, "name_unresolved"));
    assert_eq!(errand.left(), 2);
}

#[test]
fn a_listing_reads_the_list_of_this_computer_alone() {
    for endpoint in [MODEL, "https://10.0.0.1/v1", "http://model.example/v1", ""] {
        assert!(Listing::of(endpoint).is_none(), "{endpoint}");
    }
    let service = Service::plain(OK);
    let world = Arc::new(Fake::default());
    world.door("127.0.0.1:11434", &service);
    let gate = gate(Settings::default(), &world, certificates().store());
    let listing = Listing::of(HERE).expect("a listing");
    assert_eq!(gate.list(&listing).expect("an answer").body, b"ok");
    let request = service.received();
    assert!(
        request.starts_with("GET /api/tags HTTP/1.1\r\n"),
        "{request}"
    );
    assert!(!request.to_lowercase().contains("content-length"));
    assert_eq!(errand(HERE, 1).listing(), Some(listing));
}

#[test]
fn a_target_holds_names_and_no_sentence() {
    let of = |model: &str, effort| Target::of(MODEL, "made_up", model, effort, 50);
    let name = "host:5000/Made.Up-7b@q4+x_1";
    assert_eq!(of(name, Some("low")).expect("names").model(), name);
    let long = "a".repeat(201);
    for bad in ["", "two words", "a\nb", "ı", "{\"a\":1}", long.as_str()] {
        assert!(of(bad, None).is_none(), "{bad}");
        assert!(of("small", Some(bad)).is_none(), "{bad}");
        assert!(Target::of(MODEL, bad, "small", None, 50).is_none(), "{bad}");
    }
    let long = format!("{MODEL}/{}", "a".repeat(500));
    for endpoint in ["", "http://model.example/v1", long.as_str()] {
        assert!(Target::of(endpoint, "made_up", "small", None, 50).is_none());
    }
}

#[test]
fn one_place_of_the_product_writes_questions() {
    fn search(folder: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                search(&path, found);
            } else if path.extension().is_some_and(|end| end == "rs") {
                let code = std::fs::read_to_string(&path).expect("a source");
                if code.contains(&["Questions", "for"].join(" ")) {
                    found.push(path.display().to_string().replace('\\', "/"));
                }
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(crates).expect("the crates") {
        let source = entry.expect("a crate").path().join("src");
        if source.is_dir() {
            search(&source, &mut found);
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].ends_with("mandate-models/src/exam.rs"),
        "{found:?}"
    );
}
