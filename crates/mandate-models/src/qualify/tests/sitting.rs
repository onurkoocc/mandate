use mandate_net::errand::Said;

use super::super::questions::Part;
use super::*;

const SHOWN: Option<&str> = Some(DIGEST);

fn with(item: &Item, name: &str, value: Json) -> String {
    let Json::Object(mut members) = item.expected.clone() else {
        panic!("{:?}", item.expected)
    };
    members.insert(name.to_owned(), value);
    Json::Object(members).to_canonical()
}

fn unsent() -> Asked {
    Asked::NotSent("unreachable".to_owned())
}

#[test]
fn a_model_without_a_mistake_passes() {
    let sat = sit_with(&paper(&ollama(), None), &|item, _| right(item, SHOWN));
    let record = sat.came.unwrap();
    assert!(record.is_passed());
    let whole = Counts {
        contract: 12,
        invoices: 60,
        wrong: 0,
        open: 0,
    };
    assert_eq!(record.counts, whole);
    assert_eq!(record.identity.revision.as_deref(), SHOWN);
    assert_eq!((record.spend, record.tokens), (0, 72 * 1100));
    assert_eq!(sat.asked.len(), 72);
}

#[test]
fn one_wrong_answer_ends_the_contract_and_no_invoice_is_asked_about() {
    for question in items().iter().take(CONTRACT) {
        let sat = sit_with(&paper(&ollama(), None), &|item, _| {
            if item.id != question.id {
                right(item, SHOWN)
            } else if item.most_output.is_some() {
                said(r#"{"codes":["KT-1"]}"#.to_owned(), SHOWN)
            } else {
                faulty("model_empty", SHOWN)
            }
        });
        let record = sat.came.unwrap();
        assert_eq!(record.reasons(), [question.name.as_str()]);
        assert_eq!(record.counts.contract, 11);
        assert_eq!(sat.asked.len(), 12);
    }
}

#[test]
fn one_wrong_amount_in_sixty_invoices_is_enough_to_fail() {
    let record = sat(&ollama(), &|item, _| match item.id.as_str() {
        "i60" => {
            let other = json(r#"{"amount":"1.01","currency":"TRY"}"#);
            said(with(item, "total", other), SHOWN)
        }
        _ => right(item, SHOWN),
    });
    assert_eq!(record.reasons(), ["wrong_value"]);
    assert_eq!((record.counts.wrong, record.counts.open), (1, 0));
    assert_eq!(record.failures.len(), 1);
    assert_eq!(record.failures[0].question, "i60");
    assert_eq!(record.failures[0].fields, ["total"]);
}

#[test]
fn a_tenth_of_the_invoices_may_stay_open() {
    let open = |most: usize| {
        sat(&ollama(), &|item, _| {
            let n: usize = item.id[1..].parse().unwrap();
            if item.part == Part::Contract || n > most {
                right(item, SHOWN)
            } else if n.is_multiple_of(2) {
                faulty("model_refused", SHOWN)
            } else {
                said(with(item, "total", Json::Null), SHOWN)
            }
        })
    };
    let six = open(6);
    assert!(six.is_passed());
    assert_eq!((six.counts.open, six.failures.len()), (6, 6));
    assert_eq!(open(7).reasons(), ["too_many_blanks"]);
}

#[test]
fn an_answer_has_to_say_its_tokens_and_its_revision() {
    let model = model("openai", "https://api.openai.com/v1", "gpt-6-luna", None);
    let record = sat(&model, &|item, _| right(item, None));
    assert_eq!(record.reasons(), ["no_revision"]);
    let later = sat(&model, &|item, _| {
        right(item, (item.id != "c05").then_some("gpt-6-luna"))
    });
    assert_eq!(later.reasons(), ["no_revision"]);
    let record = sat(&model, &|item, _| match right(item, Some("gpt-6-luna")) {
        Asked::Text {
            raw,
            revision,
            fault,
            ..
        } => Asked::Text {
            raw,
            tokens: None,
            revision,
            fault,
        },
        other => other,
    });
    assert_eq!(record.reasons(), ["no_usage"]);
    assert_eq!(record.failures.len(), 1);
    assert!(sat(&deepseek(), &|item, _| right(item, None)).is_passed());
}

#[test]
fn another_model_in_the_middle_leaves_no_record() {
    let bound = ollama();
    let open = model("ollama", "http://localhost:11434/v1", "small:1", None);
    type Answers = fn(&Item) -> Asked;
    let cases: [(&Json, Answers); 4] = [
        (&bound, |item| right(item, Some("another"))),
        (&open, |item| {
            right(
                item,
                if item.id == "i05" {
                    Some("another")
                } else {
                    SHOWN
                },
            )
        }),
        (&bound, |_| faulty("model_changed", SHOWN)),
        (&bound, |_| faulty("model_not_local", SHOWN)),
    ];
    let names = [
        "model_changed",
        "model_changed",
        "model_changed",
        "model_not_local",
    ];
    for ((model, answer), name) in cases.into_iter().zip(names) {
        let sat = sit_with(&paper(model, None), &|item, _| answer(item));
        assert_eq!(sat.came.unwrap_err().reason, name);
    }
    let named = model(
        "deepseek",
        "https://api.deepseek.com",
        "deepseek-flash",
        Some("x"),
    );
    let sat = sit_with(&paper(&named, dollars("9")), &|item, _| right(item, None));
    assert_eq!(sat.came.unwrap_err().reason, "model_changed");
}

#[test]
fn a_question_is_asked_again_only_when_that_may_help() {
    let sat = sit_with(
        &paper(&ollama(), None),
        &|item, before| match (item.id.as_str(), before) {
            ("c01", 0) => Asked::Throttled(Some(700)),
            ("c01", 1) => unsent(),
            ("c02", 0 | 1) => Asked::Lost,
            _ => right(item, SHOWN),
        },
    );
    assert!(sat.came.unwrap().is_passed());
    assert_eq!(sat.waited, [700, 4_000, 2_000, 4_000]);
    assert_eq!(sat.asked.len(), 76);

    let ends = |answer: fn(usize) -> Asked| {
        let sat = sit_with(&paper(&ollama(), None), &|_, before| answer(before));
        let ended = sat.came.unwrap_err();
        assert_eq!(ended.question, "c01");
        (ended.reason, sat.asked.len())
    };
    let gone = |many| ("model_unavailable".to_owned(), many);
    assert_eq!(ends(|_| unsent()), ("unreachable".to_owned(), 6));
    assert_eq!(ends(|_| Asked::Lost), gone(3));
    let busy = |many| ("model_busy".to_owned(), many);
    assert_eq!(ends(|_| Asked::Throttled(Some(60_001))), busy(1));
    assert_eq!(ends(|_| Asked::Throttled(None)), busy(6));
    assert_eq!(
        ends(|_| Asked::Refused("model_key".to_owned())),
        ("model_key".to_owned(), 1)
    );
    assert_eq!(
        ends(|_| Asked::Held("model_failed".to_owned())),
        ("model_failed".to_owned(), 1)
    );
    assert_eq!(ends(|_| Asked::Stopped), ("stopped".to_owned(), 1));
}

#[test]
fn an_exam_stops_when_its_wait_is_cut() {
    let paper = paper(&ollama(), None);
    let came = sit::sit(&paper, &mut |_| unsent(), NOW, &|_| false, &mut |_| ());
    assert_eq!(came.unwrap_err().reason, "stopped");
}

#[test]
fn a_model_that_cannot_take_a_page_fails_at_that_page() {
    let record = sat(&ollama(), &|item, _| match item.name.as_str() {
        "long_input" => Asked::Refused("model_request".to_owned()),
        _ => right(item, SHOWN),
    });
    assert_eq!(record.reasons(), ["long_input"]);
    assert_eq!(record.failures[0].fault.as_deref(), Some("model_request"));
}

#[test]
fn the_money_that_a_person_agreed_to_is_never_passed() {
    let model = openai();
    let exam = Exam::of(&model, &tariff(&model), dollars("0.01")).unwrap();
    assert!(exam.most() > 10_000);
    let whole = exam.most();
    for limit in ["0.01", "0.05", "0.1"] {
        for answer in [
            (|item, _| right(item, Some("gpt-6-luna"))) as fn(&Item, usize) -> Asked,
            |item, before| {
                if before < 2 {
                    Asked::Lost
                } else {
                    right(item, Some("gpt-6-luna"))
                }
            },
        ] {
            let sat = sit_with(&paper(&model, dollars(limit)), &answer);
            let limit = Dec::parse(limit).unwrap();
            let most = limit.times(Dec::new(1_000_000, 0).unwrap()).unwrap();
            let spend = match sat.came {
                Ok(record) => record.spend,
                Err(ended) => {
                    assert_eq!(ended.reason, "spend_limit");
                    ended.spend
                }
            };
            assert!(i128::from(spend) <= most.coefficient(), "{spend} {limit}");
        }
    }
    let sat = sit_with(&paper(&model, dollars("50")), &|item, _| {
        right(item, Some("gpt-6-luna"))
    });
    let spend = sat.came.unwrap().spend;
    assert_eq!(spend, 72 * 190);
    assert!(spend < whole);
}

#[test]
fn an_exam_needs_a_model_its_prices_and_a_limit() {
    let refused = |model: &Json, tariff: &Json, limit| Exam::of(model, tariff, limit).err();
    let (model, prices) = (openai(), tariff(&openai()));
    assert_eq!(refused(&model, &prices, None), Some("spend_limit"));
    let lira = Some(Money::parse("90", "TRY").unwrap());
    assert_eq!(refused(&model, &prices, lira), Some("spend_limit"));
    assert_eq!(refused(&model, &json("{}"), dollars("1")), Some("tariff"));
    assert_eq!(
        refused(&model, &tariff(&ollama()), dollars("1")),
        Some("tariff")
    );
    assert_eq!(
        refused(&json("{}"), &prices, dollars("1")),
        Some("model_missing")
    );
    assert!(refused(&ollama(), &tariff(&ollama()), None).is_none());
}

#[test]
fn a_person_sees_the_target_and_the_money_and_may_say_no() {
    let model = openai();
    let exam = || Exam::of(&model, &tariff(&model), dollars("2.5")).unwrap();
    let agreed = exam().after_a_person_said(|target, ceiling| {
        assert_eq!(target.model(), "gpt-6-luna");
        assert_eq!(ceiling.spend(), Some("2.5 USD"));
        assert_eq!(ceiling.requests(), 72 * 6);
        Said::Yes
    });
    assert!(agreed.is_some());
    assert!(exam().after_a_person_said(|_, _| Said::No).is_none());
}

#[test]
fn progress_is_told_after_each_question() {
    let paper = paper(&ollama(), None);
    let all = items();
    let mut told = Vec::new();
    let came = sit::sit(
        &paper,
        &mut |number| right(&all[number], SHOWN),
        NOW,
        &|_| true,
        &mut |seen| told.push((seen.done, seen.of)),
    );
    assert!(came.is_ok());
    assert_eq!(told.len(), 72);
    assert_eq!((told[0], told[71]), ((1, 72), (72, 72)));
}

#[test]
fn what_may_have_cost_something_counts_as_the_most_it_can_cost() {
    let model = openai();
    let paper = paper(&model, dollars("50"));
    let first = paper.most(0, &items()[0]).unwrap();
    let spend = |answer: fn(&Item, usize) -> Asked| {
        let sat = sit_with(&paper, &answer);
        sat.came
            .map_or_else(|ended| ended.spend, |record| record.spend)
    };
    let shown = Some("gpt-6-luna");
    let lost = spend(|item, before| match (item.id.as_str(), before) {
        ("c01", 0 | 1) => Asked::Lost,
        _ => right(item, Some("gpt-6-luna")),
    });
    assert_eq!(lost, 72 * 190 + 2 * first);
    assert_eq!(spend(|_, _| Asked::Held("model_failed".to_owned())), first);
    let untold = sit_with(&paper, &|item, _| match item.id.as_str() {
        "c01" => Asked::Text {
            raw: item.expected.to_canonical().into_bytes(),
            tokens: None,
            revision: shown.map(str::to_owned),
            fault: None,
        },
        _ => right(item, shown),
    });
    assert_eq!(untold.came.unwrap().spend, 11 * 190 + first);
}

#[test]
fn the_answer_that_is_to_be_cut_off_gets_fewer_tokens_than_the_others() {
    let target = crate::exam::target(&openai()).unwrap();
    let bodies = crate::exam::bodies::<Questions>(&target).unwrap();
    for (item, body) in items().iter().zip(bodies) {
        let body = String::from_utf8(body).unwrap();
        let most = item.most_output.unwrap_or(4096);
        let limit = format!(r#""max_completion_tokens":{most}"#);
        assert!(body.contains(&limit), "{}", item.id);
    }
}
