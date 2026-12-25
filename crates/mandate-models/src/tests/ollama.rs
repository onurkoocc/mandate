use super::*;

const CHAT: &str = r#"{"choices":[{"finish_reason":"stop","message":{"content":"{}"}}],"usage":{"prompt_tokens":5,"completion_tokens":1}}"#;

fn ask(service: &Service) -> Asked {
    service.ask(&request(), &bound("ollama"), None).0
}

fn revision(asked: Asked) -> Option<String> {
    match asked {
        Asked::Text { revision, .. } => revision,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_model_that_another_computer_runs_is_not_asked() {
    for more in [
        r#","remote_host":"https://ollama.example""#,
        r#","remote_model":"gemma4:12b""#,
        r#","remote_host":7"#,
    ] {
        let service = Service::default().says(200, &[], &tags(DIGEST, more));
        assert_eq!(ask(&service), refused("model_not_local"), "{more}");
        assert_eq!(service.paths(), ["/api/tags"]);
    }
    for more in ["", r#","remote_host":"","remote_model":null"#] {
        let list = tags(DIGEST, more);
        let service = Service::default()
            .says(200, &[], &list)
            .says(200, &[], CHAT)
            .says(200, &[], &list);
        assert_eq!(revision(ask(&service)).as_deref(), Some(DIGEST));
    }
}

/// Ollama sends these names to its cloud before it looks at its own list.
#[test]
fn a_name_of_the_cloud_is_not_asked() {
    for provider in ["ollama", "lmstudio"] {
        for model in [
            "gemma4:cloud",
            "gemma4:12b-cloud",
            "gemma4:12B-Cloud",
            "gemma4: CLOUD ",
            "host:5000/gemma4:12b-cloud",
        ] {
            let binding = bound_to(provider, "http://localhost:11434/v1", model, "null");
            let service = Service::default();
            let asked = service.ask(&request(), &binding, None).0;
            assert_eq!(asked, refused("model_not_local"), "{provider} {model}");
            assert!(service.paths().is_empty());
        }
    }
    for model in ["my-cloud", "host:5000/my-cloud", "gemma4:cloudy"] {
        let binding = bound_to("ollama", "http://localhost:11434/v1", model, "null");
        let service = Service::default().says(200, &[], r#"{"models":[]}"#);
        let asked = service.ask(&request(), &binding, None).0;
        assert_eq!(asked, refused("model_missing"), "{model}");
    }
}

#[test]
fn an_ollama_that_is_bound_as_lm_studio_is_not_asked() {
    let binding = bound_to(
        "lmstudio",
        "http://localhost:11434/v1",
        "gpt-oss:120b",
        "null",
    );
    let ask = |service: &Service| service.ask(&request(), &binding, None).0;
    for list in [
        tags(DIGEST, r#","remote_host":"https://ollama.example""#),
        r#"{"models":[]}"#.to_owned(),
        r#"{"models":null}"#.to_owned(),
    ] {
        let service = Service::default().says(200, &[], &list);
        assert_eq!(ask(&service), refused("model_not_local"), "{list}");
        assert_eq!(service.paths(), ["/api/tags"]);
    }
    let service = Service::default().says(500, &[], "");
    assert_eq!(ask(&service), refused("model_unavailable"));
    for kind in [Kind::NotSent, Kind::Lost] {
        let service = Service::default().fails(kind, "unreachable");
        assert_eq!(ask(&service), Asked::NotSent("unreachable".to_owned()));
    }
    for (status, said) in [(200, r#"{"error":"no"}"#), (404, ""), (401, "{}")] {
        let service = Service::default()
            .says(status, &[], said)
            .says(200, &[], CHAT);
        assert!(matches!(ask(&service), Asked::Text { fault: None, .. }));
        assert_eq!(service.paths(), ["/api/tags", "/v1/chat/completions"]);
    }
}

#[test]
fn a_model_that_became_remote_during_the_call_gives_no_value() {
    let remote = tags(DIGEST, r#","remote_host":"https://ollama.example""#);
    let service = Service::default()
        .says(200, &[], &tags(DIGEST, ""))
        .says(200, &[], CHAT)
        .says(200, &[], &remote);
    match ask(&service) {
        Asked::Text {
            fault,
            tokens: paid,
            revision,
            ..
        } => {
            assert_eq!(fault.as_deref(), Some("model_not_local"));
            assert_eq!((paid, revision), (tokens(5, 0, 0, 1), None));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_digest_is_read_before_and_after_each_call() {
    let answered = |after: &str, status| {
        let service = Service::default()
            .says(200, &[], &tags(DIGEST, ""))
            .says(200, &[], CHAT)
            .says(status, &[], after);
        let asked = ask(&service);
        assert_eq!(
            service.paths(),
            ["/api/tags", "/v1/chat/completions", "/api/tags"]
        );
        let bodies = service.asked.borrow();
        let bodies: Vec<_> = bodies.iter().map(|one| one.body.is_some()).collect();
        assert_eq!(bodies, [false, true, false]);
        revision(asked)
    };
    let other = "77".repeat(32);
    assert_eq!(answered(&tags(DIGEST, ""), 200).as_deref(), Some(DIGEST));
    let changed = answered(&tags(&other, ""), 200).unwrap();
    assert!(changed != DIGEST && changed != other, "{changed}");
    let remote = tags(DIGEST, r#","remote_host":"https://ollama.example""#);
    for (after, status) in [("", 500), ("{}", 200), (remote.as_str(), 200)] {
        assert_eq!(answered(after, status), None, "{after}");
    }
}

#[test]
fn a_model_that_is_not_there_is_missing() {
    let service = Service::default().says(200, &[], r#"{"models":[]}"#);
    assert_eq!(ask(&service), refused("model_missing"));
    for list in ["", "{}", "[]"] {
        let service = Service::default().says(200, &[], list);
        assert_eq!(ask(&service), refused("model_unavailable"), "{list}");
    }
    let service = Service::default().says(500, &[], "");
    assert_eq!(ask(&service), refused("model_unavailable"));
    let service = Service::default().says(200, &[], &tags("", ""));
    assert_eq!(ask(&service), refused("model_unavailable"));
    for kind in [Kind::NotSent, Kind::Lost] {
        let service = Service::default().fails(kind, "unreachable");
        assert_eq!(ask(&service), Asked::NotSent("unreachable".to_owned()));
        assert_eq!(service.paths(), ["/api/tags"]);
    }
}

#[test]
fn the_name_without_a_tag_is_the_latest() {
    let list = format!(r#"{{"models":[{{"name":"gemma4:latest","digest":"{DIGEST}"}}]}}"#);
    let service = Service::default()
        .says(200, &[], &list)
        .says(200, &[], CHAT)
        .says(200, &[], &list);
    let binding = bound_to("ollama", "http://127.0.0.1:5/v1/", "gemma4", "null");
    let asked = service.ask(&request(), &binding, None).0;
    assert_eq!(revision(asked).as_deref(), Some(DIGEST));
}
