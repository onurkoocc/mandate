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
        assert_eq!(ask(&service), Asked::NotSent);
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
