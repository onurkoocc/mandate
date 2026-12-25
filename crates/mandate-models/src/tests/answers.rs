use super::*;

const TEXT: &str = r#"{\"no\":\"A-1\",\"total\":null}"#;

fn message(stop: &str, content: &str) -> String {
    format!(
        r#"{{"id":"msg_1","type":"message","model":"claude-opus-5-6","new_field":1.5,
        "content":[{content}],"stop_reason":"{stop}","usage":{{"input_tokens":100,
        "cache_read_input_tokens":20,"cache_creation_input_tokens":30,"output_tokens":7}}}}"#
    )
}

fn block(text: &str) -> String {
    format!(r#"{{"type":"thinking","thinking":""}},{{"type":"text","text":"{text}"}}"#)
}

fn choice(provider: &str, stop: &str, message: &str) -> String {
    let model = match provider {
        "openai" => "gpt-6.2-sol-2026-11-01",
        _ => BOUND.iter().find(|one| one.0 == provider).unwrap().2,
    };
    format!(
        r#"{{"id":"c_1","model":"{model}","choices":[{{"index":0,
        "finish_reason":"{stop}","message":{{"role":"assistant",{message}}}}}],
        "usage":{{"prompt_tokens":150,"completion_tokens":7,"total_tokens":157,
        "prompt_tokens_details":{{"cached_tokens":20,"cache_write_tokens":30}}}}}}"#
    )
}

fn content(text: &str) -> String {
    format!(r#""content":"{text}","refusal":null"#)
}

fn read(provider: &str, body: &str) -> (String, Option<Tokens>, Option<String>, Option<String>) {
    match answered(provider, 200, &[], body) {
        Asked::Text {
            raw,
            tokens,
            revision,
            fault,
        } => (String::from_utf8(raw).unwrap(), tokens, revision, fault),
        other => panic!("{provider} {body} {other:?}"),
    }
}

/// The last row: a value.
#[test]
fn an_answer_keeps_its_text_its_tokens_and_its_revision() {
    let plain = r#"{"no":"A-1","total":null}"#.to_owned();
    let paid = tokens(100, 20, 30, 7);
    let said = read("anthropic", &message("end_turn", &block(TEXT)));
    let revision = Some("claude-opus-5-6".to_owned());
    assert_eq!(said, (plain.clone(), paid, revision, None));
    for (provider, ..) in BOUND.iter().filter(|one| one.0 != "anthropic") {
        let revision = match *provider {
            "openai" => Some("gpt-6.2-sol-2026-11-01"),
            "ollama" => Some(DIGEST),
            _ => None,
        };
        let said = read(provider, &choice(provider, "stop", &content(TEXT)));
        let wanted = (plain.clone(), paid, revision.map(str::to_owned), None);
        assert_eq!(said, wanted, "{provider}");
    }
}

/// The sixth row: a 200 that is paid for and is no value.
#[test]
fn a_misleading_200_is_a_fault_of_its_row_with_its_price() {
    let paid = tokens(100, 20, 30, 7);
    for (stop, blocks, fault) in [
        ("refusal", String::new(), "model_refused"),
        ("refusal", block("I will not."), "model_refused"),
        ("max_tokens", block(TEXT), "model_cut_off"),
        (
            "model_context_window_exceeded",
            block(TEXT),
            "model_cut_off",
        ),
        ("server_timeout", block(TEXT), "model_cut_off"),
        ("pause_turn", block(TEXT), "model_cut_off"),
        ("made_up_reason", block(TEXT), "model_cut_off"),
        ("schema_enforcement_failed", String::new(), "model_schema"),
        ("schema_enforcement_failed", block(TEXT), "model_schema"),
        ("tool_use", block(TEXT), "model_schema"),
        ("end_turn", String::new(), "model_empty"),
        ("end_turn", block(r"  \n"), "model_empty"),
    ] {
        let said = read("anthropic", &message(stop, &blocks));
        assert_eq!(said.1, paid, "{stop}");
        assert_eq!(said.3.as_deref(), Some(fault), "{stop}");
    }
    let refusal = r#""content":null,"refusal":"No.""#.to_owned();
    for (provider, ..) in BOUND.iter().filter(|one| one.0 != "anthropic") {
        for (stop, message, fault) in [
            ("stop", refusal.clone(), "model_refused"),
            ("content_filter", content(TEXT), "model_refused"),
            ("length", content(TEXT), "model_cut_off"),
            (
                "insufficient_system_resource",
                content(TEXT),
                "model_cut_off",
            ),
            ("aborted", content(TEXT), "model_cut_off"),
            ("made_up_reason", content(TEXT), "model_cut_off"),
            ("tool_calls", r#""content":null"#.to_owned(), "model_schema"),
            ("function_call", content(""), "model_schema"),
            ("stop", r#""content":null"#.to_owned(), "model_empty"),
            ("stop", content("     "), "model_empty"),
        ] {
            let said = read(provider, &choice(provider, stop, &message));
            assert_eq!(said.1, paid, "{provider} {stop}");
            assert_eq!(said.3.as_deref(), Some(fault), "{provider} {stop}");
        }
    }
    let none = r#"{"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":0}}"#;
    let said = read("openai", none);
    assert_eq!(
        (said.1, said.3.as_deref()),
        (tokens(5, 0, 0, 0), Some("model_empty"))
    );
}

#[test]
fn more_than_one_choice_is_no_answer() {
    let one = |stop: &str, text: &str| {
        format!(r#"{{"finish_reason":"{stop}","message":{{"content":"{text}"}}}}"#)
    };
    for (provider, ..) in BOUND.iter().filter(|one| one.0 != "anthropic") {
        for second in [one("stop", "{}"), one("content_filter", "")] {
            let body = format!(
                r#"{{"choices":[{},{second}],"usage":{{"prompt_tokens":9,"completion_tokens":4}}}}"#,
                one("stop", TEXT)
            );
            let said = read(provider, &body);
            assert_eq!(said.1, tokens(9, 0, 0, 4), "{provider}");
            assert_eq!(said.3.as_deref(), Some("model_schema"), "{provider}");
        }
    }
}

#[test]
fn an_answer_of_another_model_is_no_value() {
    let paid = tokens(100, 20, 30, 7);
    for (provider, _, model) in BOUND.iter().filter(|one| one.0 != "ollama") {
        let of = |name: &str| {
            let body = if *provider == "anthropic" {
                message("end_turn", &block(TEXT))
            } else {
                choice("kimi", "stop", &content(TEXT))
            };
            let body = body
                .replace("claude-opus-5-6", name)
                .replace("kimi-k3", name);
            read(provider, &body)
        };
        assert_eq!(of(model).3, None, "{provider}");
        for other in ["some-other-model".to_owned(), format!("{model}-mini")] {
            let said = of(&other);
            assert_eq!(said.1, paid, "{provider} {other}");
            assert_eq!(
                said.3.as_deref(),
                Some("model_changed"),
                "{provider} {other}"
            );
        }
        let is_named = matches!(*provider, "anthropic" | "openai");
        for day in ["2026-11-01", "20261101"] {
            let dated = format!("{model}-{day}");
            let said = of(&dated);
            assert_eq!(said.3.is_none(), is_named, "{dated}");
            assert_eq!(said.2, is_named.then_some(dated));
        }
    }
}

#[test]
fn a_200_that_is_no_answer_of_the_service_is_lost() {
    for body in ["", "<html>", "[]", r#"{"error":{"code":"x"}}"#, "{}"] {
        for provider in ["anthropic", "openai"] {
            assert_eq!(answered(provider, 200, &[], body), Asked::Lost, "{body}");
        }
    }
}

#[test]
fn tokens_are_counted_once_and_never_too_few() {
    let usage = |usage: &str| {
        let body = format!(
            r#"{{"choices":[{{"finish_reason":"stop","message":{{{}}}}}]{usage}}}"#,
            content(TEXT)
        );
        read("gemini", &body).1
    };
    for (said, wanted) in [
        ("", None),
        (r#","usage":null"#, None),
        (r#","usage":{"prompt_tokens":5}"#, None),
        (
            r#","usage":{"prompt_tokens":-5,"completion_tokens":1}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":5,"completion_tokens":1.5}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":0,"completion_tokens":0}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":0,"completion_tokens":3}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":5,"completion_tokens":0}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":5,"completion_tokens":1,"prompt_tokens_details":null}"#,
            tokens(5, 0, 0, 1),
        ),
        (
            r#","usage":{"prompt_tokens":5,"completion_tokens":1,"prompt_tokens_details":{"cached_tokens":9}}"#,
            None,
        ),
        (
            r#","usage":{"prompt_tokens":5,"completion_tokens":1,"total_tokens":46}"#,
            tokens(5, 0, 0, 41),
        ),
        (
            r#","usage":{"prompt_tokens":50,"completion_tokens":1,"prompt_tokens_details":{"cache_creation_input_tokens":9}}"#,
            tokens(41, 0, 9, 1),
        ),
    ] {
        assert_eq!(usage(said), wanted, "{said}");
    }
}

#[test]
fn a_text_that_cost_no_token_is_not_free() {
    for (from, to) in [
        (r#""output_tokens":7"#, r#""output_tokens":0"#),
        (
            r#""input_tokens":100,
        "cache_read_input_tokens":20,"cache_creation_input_tokens":30"#,
            r#""input_tokens":0"#,
        ),
    ] {
        let body = message("end_turn", &block(TEXT));
        let changed = body.replace(from, to);
        assert_ne!(changed, body);
        assert_eq!(read("anthropic", &changed).1, None, "{to}");
    }
}

#[test]
fn what_left_is_told_and_the_key_is_not() {
    let body = message("end_turn", &block(TEXT));
    let service = Service::default().says(200, &[], &body);
    let (asked, left) = service.ask(&request(), &bound("anthropic"), Some(KEY));
    let left = left.unwrap();
    let golden = include_str!("../../tests/golden/anthropic.json").trim_end();
    let digest = mandate_lang::canonical::raw_digest(golden.as_bytes());
    assert_eq!(left.body, digest.as_str());
    assert_eq!(left.address, "192.0.2.1:443");
    assert_eq!((left.bytes_out, left.bytes_in), (700, 300));
    assert!(!left.proxy && !left.private_root);
    assert!(!format!("{asked:?}{left:?}").contains(KEY));
    assert!(!golden.contains(KEY));
    let echo = format!(r#"{{"error":{{"message":"Wrong key {KEY}"}}}}"#);
    for status in [400, 401, 429, 500] {
        let asked = answered("openai", status, &[], &echo);
        assert!(!format!("{asked:?}").contains(KEY));
    }
}
