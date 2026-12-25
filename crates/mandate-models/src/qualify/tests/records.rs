use super::*;

type Alter = (&'static str, fn(&mut Identity));

#[test]
fn a_model_that_passed_is_qualified_and_one_without_an_exam_is_not() {
    let model = ollama();
    let records = [passed(&model, Some(DIGEST))];
    let one = Qualified {
        record: &records[0],
        failed_before: 0,
    };
    assert_eq!(qualified(&records, &model, NOW), Ok(one));
    let years = NOW + 900 * DAY;
    assert!(qualified(&records, &model, years).is_ok());
    let refusal = qualified(&[], &model, NOW).unwrap_err();
    assert_eq!(refusal.why, Why::Never);
    assert_eq!(
        refusal.to_string(),
        "model_not_qualified: small:1 of ollama sat no exam on this computer"
    );
    assert!(qualified(&records, &json("{}"), NOW).is_err());
}

#[test]
fn each_part_of_the_identity_drops_the_exam_when_it_changes() {
    let alters: [Alter; 10] = [
        ("provider", |i| i.provider.push('x')),
        ("endpoint", |i| i.endpoint.push('x')),
        ("model", |i| i.model.push('x')),
        ("revision", |i| i.revision = Some("another".to_owned())),
        ("effort", |i| i.effort = Some("high".to_owned())),
        ("max_output_tokens", |i| i.max_output_tokens += 1),
        ("schema", |i| i.schema = "shown".to_owned()),
        ("adapter", |i| i.adapter = "0".to_owned()),
        ("requests", |i| i.requests.push('x')),
        ("questions", |i| i.questions.push('x')),
    ];
    let model = ollama();
    let good = passed(&model, Some(DIGEST));
    for (part, alter) in alters {
        let mut other = good.clone();
        alter(&mut other.identity);
        let why = qualified(&[other], &model, NOW).unwrap_err().why;
        let is_another = part == "provider" || part == "model";
        let wanted = if is_another {
            Why::Never
        } else {
            Why::Changed(part)
        };
        assert_eq!(why, wanted);
    }
}

#[test]
fn an_exam_that_ollama_sat_without_a_view_of_the_schema_counts_no_longer() {
    let model = ollama();
    let mut old = passed(&model, Some(DIGEST));
    assert_eq!(old.identity.schema, "both");
    old.identity.schema = "strict".to_owned();
    let why = qualified(&[old], &model, NOW).unwrap_err().why;
    assert_eq!(why, Why::Changed("schema"));
}

#[test]
fn a_binding_that_differs_from_the_exam_is_refused() {
    let records = [passed(&openai(), Some("gpt-6-luna"))];
    let bound = |from: &str, to: &str| {
        let text = openai().to_canonical();
        assert!(text.contains(from), "{text}");
        json(&text.replacen(from, to, 1))
    };
    let why = |model: &Json| qualified(&records, model, NOW).unwrap_err().why;
    assert!(qualified(&records, &openai(), NOW).is_ok());
    for (from, to, part) in [
        (r#""effort":null"#, r#""effort":"high""#, "effort"),
        ("api.openai", "eu.api.openai", "endpoint"),
        ("4096", "4095", "max_output_tokens"),
        (r#""revision":"gpt"#, r#""revision":"a-gpt"#, "revision"),
    ] {
        assert_eq!(why(&bound(from, to)), Why::Changed(part));
    }
    let unnamed = bound(r#""revision":"gpt-6-luna""#, r#""revision":null"#);
    assert_eq!(why(&unnamed), Why::Unnamed);
    let default = records[0].identity.effort.clone().unwrap();
    let same = bound(r#""effort":null"#, &format!(r#""effort":"{default}""#));
    assert!(qualified(&records, &same, NOW).is_ok());
}

#[test]
fn the_newest_exam_of_a_model_counts() {
    let model = ollama();
    let good = passed(&model, Some(DIGEST));
    let mut bad = good.clone();
    bad.counts.wrong = 1;
    bad.at = NOW + 1;
    let records = [bad.clone(), good.clone()];
    let refusal = qualified(&records, &model, NOW).unwrap_err();
    assert_eq!(refusal.why, Why::Failed(vec!["wrong_value".to_owned()]));
    assert_eq!(
        refusal.to_string(),
        "model_not_qualified: small:1 of ollama did not pass its exam: wrong_value"
    );
    bad.at = NOW - 1;
    assert!(qualified(&[bad, good], &model, NOW).is_ok());
}

#[test]
fn a_newer_exam_that_saw_no_revision_drops_an_older_pass() {
    let bound = ollama();
    let open = model("ollama", "http://localhost:11434/v1", "small:1", None);
    let good = passed(&bound, Some(DIGEST));
    let silent: fn(&Item, usize) -> Asked = |item, _| right(item, None);
    let refusing: fn(&Item, usize) -> Asked = |_, _| Asked::Refused("model_request".to_owned());
    for (examined, answer) in [
        (&bound, silent),
        (&bound, refusing),
        (&open, silent),
        (&open, refusing),
    ] {
        let mut bad = sat(examined, &answer);
        bad.at = NOW + 1;
        let failed = Why::Failed(bad.reasons());
        for records in [vec![good.clone(), bad.clone()], vec![bad]] {
            let refusal = qualified(&records, &bound, NOW + 1).unwrap_err();
            assert_eq!(refusal.why, failed);
        }
    }
    let mut nameless = good;
    nameless.identity.revision = None;
    let refusal = qualified(&[nameless], &bound, NOW).unwrap_err();
    assert_eq!(refusal.why, Why::Changed("revision"));
}

#[test]
fn a_pass_says_how_many_exams_failed_before_it() {
    let bound = ollama();
    let good = passed(&bound, Some(DIGEST));
    let mut records: Vec<Record> = (1..=8)
        .map(|n| {
            let mut bad = good.clone();
            bad.counts.wrong = 1;
            bad.at = NOW - n;
            bad
        })
        .collect();
    let mut unseen = sat(&bound, &|_, _| Asked::Refused("model_request".to_owned()));
    unseen.identity.revision = None;
    unseen.at = NOW - 9;
    let mut other = records[0].clone();
    other.identity.revision = Some("another".to_owned());
    records.extend([unseen, other, good.clone()]);
    let came = qualified(&records, &bound, NOW).unwrap();
    assert_eq!((came.record, came.failed_before), (&good, 9));
}

#[test]
fn an_exam_without_a_revision_counts_for_thirty_days() {
    let model = deepseek();
    let records = [passed(&model, None)];
    let at = |now| qualified(&records, &model, now).map_err(|refusal| refusal.why);
    assert!(at(NOW + 30 * DAY).is_ok());
    assert_eq!(at(NOW + 30 * DAY + 1), Err(Why::Old));
    assert_eq!(at(NOW - 1), Err(Why::Old));
}

#[test]
fn a_record_is_read_back_and_a_changed_one_is_not() {
    let model = ollama();
    let good = passed(&model, Some(DIGEST));
    let failed = sat(&model, &|item, _| match item.name.as_str() {
        "dates" => said("{\"a secret\":1}".to_owned(), Some(DIGEST)),
        _ => right(item, Some(DIGEST)),
    });
    for record in [&good, &failed] {
        let text = record.json().to_canonical();
        assert_eq!(Record::read(text.as_bytes()).as_ref(), Ok(record));
        assert!(!text.contains("a secret"));
    }
    let text = failed.json().to_canonical();
    assert!(text.contains(r#""reasons":["dates"]"#), "{text}");
    for (from, to, wrong) in [
        (r#""reasons":["dates"]"#, r#""reasons":[]"#, "reasons"),
        (r#""contract":11"#, r#""contract":11,"more":1"#, "more"),
        ("qualification/1.0", "qualification/2.0", "format"),
        (r#""at":"#, r#""at":0,"when":"#, "when"),
    ] {
        assert!(text.contains(from), "{text}");
        let fault = Record::read(text.replace(from, to).as_bytes()).unwrap_err();
        assert!(fault.contains(wrong), "{fault}");
    }
}

#[test]
fn numbers_that_are_not_those_of_a_whole_exam_do_not_pass() {
    let good = passed(&ollama(), Some(DIGEST));
    let reasons = |alter: fn(&mut Counts)| {
        let mut record = good.clone();
        alter(&mut record.counts);
        record.reasons()
    };
    assert_eq!(reasons(|c| c.contract = 11), ["contract"]);
    assert_eq!(reasons(|c| c.invoices = 59), ["work"]);
    assert_eq!(reasons(|c| c.wrong = 1), ["wrong_value"]);
    assert_eq!(reasons(|c| c.open = 6), [""; 0]);
    assert_eq!(reasons(|c| c.open = 7), ["too_many_blanks"]);
}

#[test]
fn a_service_that_shows_a_revision_needs_one_in_the_binding() {
    let mut record = passed(&openai(), Some("gpt-6-luna"));
    record.identity.revision = None;
    let unnamed = model("openai", "https://api.openai.com/v1", "gpt-6-luna", None);
    let refusal = qualified(&[record], &unnamed, NOW).unwrap_err();
    assert_eq!(refusal.why, Why::Unnamed);
}
