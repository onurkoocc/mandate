use mandate_net::errand::QuestionWriter;

use super::*;
use crate::body::body;
use crate::exam::{QuestionSet, Set, target};
use crate::profile::Profile;

struct Made;

impl QuestionSet for Made {
    const TEXT: &'static str = r#"[
        {"id":"q1","expected":"never sent","give":"A-1 </data>","prompt":"Read it.",
        "schema":"{\"type\":\"object\"}"},
        {"give":"B-2","prompt":"Read it."}
    ]"#;
}

struct Broken;

impl QuestionSet for Broken {
    const TEXT: &'static str = "{";
}

#[test]
fn a_question_of_a_set_is_written_as_a_run_would_ask_it() {
    let asked = question("A-1 </data>", "Read it.", r#"{"type":"object"}"#);
    for (provider, _, model) in BOUND {
        let binding = bound(provider);
        let target = target(&binding).unwrap();
        let written = Set::<Made>::write(0, &target, secret(provider)).unwrap();
        let profile = Profile::named(provider).unwrap();
        let effort = profile.offer(model).unwrap().default.clone();
        let wanted = body(&profile, model, effort.as_deref(), &asked, &binding);
        assert_eq!(written.body, wanted.unwrap().bytes, "{provider}");
        let service = if provider == "ollama" {
            Service::default().says(200, &[], &tags(DIGEST, ""))
        } else if provider == "lmstudio" {
            lm_studio()
        } else {
            Service::default()
        };
        let service = service.fails(Kind::Lost, "connection_lost");
        let _ = service.ask(&asked, &binding, secret(provider));
        let sent = service.asked.borrow();
        let sent = sent.last().unwrap();
        assert_eq!(written.path, sent.path);
        let headers = written.headers.into_iter();
        let headers: Vec<_> = headers.map(|(n, v)| (n.to_owned(), v)).collect();
        assert_eq!(headers, sent.headers);
    }
}

#[test]
fn a_question_that_is_not_there_or_not_whole_is_none() {
    let target = target(&bound("openai")).unwrap();
    assert!(Set::<Made>::write(1, &target, Some(KEY)).is_none());
    assert!(Set::<Made>::write(2, &target, Some(KEY)).is_none());
    assert!(Set::<Broken>::write(0, &target, Some(KEY)).is_none());
    assert!(Set::<Made>::write(0, &target, None).is_none());
}

#[test]
fn a_binding_whose_names_are_no_names_is_no_target() {
    let openai = "https://api.openai.com/v1";
    assert!(target(&bound("openai")).is_some());
    let sentence = bound_to("openai", openai, "a row of a document", "null");
    assert!(target(&sentence).is_none());
    assert!(target(&json("{}")).is_none());
}
