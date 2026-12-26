use super::*;
use crate::Profile;
use crate::fields::{get, text};

const GOLDEN: [(&str, &str); 9] = [
    (
        "anthropic",
        include_str!("../../tests/golden/anthropic.json"),
    ),
    ("deepseek", include_str!("../../tests/golden/deepseek.json")),
    ("gemini", include_str!("../../tests/golden/gemini.json")),
    ("kimi", include_str!("../../tests/golden/kimi.json")),
    ("lmstudio", include_str!("../../tests/golden/lmstudio.json")),
    ("muse", include_str!("../../tests/golden/muse.json")),
    ("ollama", include_str!("../../tests/golden/ollama.json")),
    ("openai", include_str!("../../tests/golden/openai.json")),
    ("qwen", include_str!("../../tests/golden/qwen.json")),
];

fn sent(provider: &str, request: &Json, binding: &Json) -> Service {
    let service = if provider == "ollama" {
        Service::default().says(200, &[], &tags(DIGEST, ""))
    } else if provider == "lmstudio" {
        lm_studio()
    } else {
        Service::default()
    };
    let service = service.fails(Kind::Lost, "connection_lost");
    let _ = service.ask(request, binding, secret(provider));
    service
}

fn body(provider: &str, request: &Json, binding: &Json) -> String {
    let service = sent(provider, request, binding);
    let mut asked = service.asked.take();
    asked.pop().unwrap().body.unwrap()
}

#[test]
fn each_service_gets_its_golden_body() {
    for (provider, golden) in GOLDEN {
        let body = body(provider, &request(), &bound(provider));
        assert_eq!(body, golden.trim_end(), "{provider}");
    }
}

#[test]
fn each_service_gets_its_path_and_its_headers() {
    let chat = "/chat/completions";
    for (provider, path) in [
        ("anthropic", "/v1/messages".to_owned()),
        ("openai", format!("/v1{chat}")),
        ("deepseek", chat.to_owned()),
        ("kimi", format!("/v1{chat}")),
        ("qwen", format!("/compatible-mode/v1{chat}")),
        ("muse", format!("/v1{chat}")),
        ("gemini", format!("/v1beta/openai{chat}")),
        ("ollama", format!("/v1{chat}")),
        ("lmstudio", format!("/v1{chat}")),
    ] {
        let service = sent(provider, &request(), &bound(provider));
        let asked = service.asked.borrow();
        let last = asked.last().unwrap();
        assert_eq!(last.path, path, "{provider}");
        let mut wanted = vec![("content-type", "application/json")];
        match provider {
            "anthropic" => {
                wanted.push(("anthropic-version", "2026-10-21"));
                wanted.push(("x-api-key", KEY));
            }
            "ollama" | "lmstudio" => {}
            _ => wanted.push(("authorization", "Bearer made-up")),
        }
        let headers: Vec<_> = last
            .headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_eq!(headers, wanted, "{provider}");
    }
}

#[test]
fn the_effort_of_the_binding_is_sent_and_an_unknown_one_ends_the_run() {
    let url = "https://api.anthropic.com/v1";
    let low = bound_to("anthropic", url, "claude-haiku-5-5", "\"low\"");
    assert!(body("anthropic", &request(), &low).contains(r#""effort":"low""#));
    let wrong = bound_to("anthropic", url, "claude-haiku-5-5", "\"minimal\"");
    let service = Service::default();
    assert_eq!(
        service.ask(&request(), &wrong, Some(KEY)).0,
        refused("model_request")
    );
    assert!(service.paths().is_empty());
}

#[test]
fn a_root_that_is_no_object_is_wrapped_and_its_value_is_taken_out() {
    let schema = r#"{"type":"array","items":{"type":"string"}}"#;
    let list = question("x", "Read.", schema);
    for (provider, ..) in BOUND {
        let body = body(provider, &list, &bound(provider));
        let wrapped = r#"{"additionalProperties":false,"properties":{"value":{"items":{"type":"string"},"type":"array"}},"required":["value"],"type":"object"}"#;
        let shown = wrapped.replace('"', "\\\"");
        assert!(
            body.contains(wrapped) || body.contains(&shown),
            "{provider}"
        );
    }
    let answer = |content: &str| {
        let body = format!(
            r#"{{"choices":[{{"finish_reason":"stop","message":{{"content":"{content}"}}}}],
            "usage":{{"prompt_tokens":9,"completion_tokens":2}}}}"#
        );
        let service = Service::default().says(200, &[], &body);
        service.ask(&list, &bound("kimi"), Some(KEY)).0
    };
    let taken = |content: &str| match answer(content) {
        Asked::Text { raw, fault, .. } => (String::from_utf8(raw).unwrap(), fault),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        taken(r#"{\"value\": [\"a\",\"b\"]}"#),
        (r#"["a","b"]"#.to_owned(), None)
    );
    for other in [r"[1]", r#"{\"value\":1,\"more\":2}"#, "none"] {
        assert_eq!(taken(other).1.as_deref(), Some("model_schema"), "{other}");
    }
}

/// Ollama keeps the answer to the schema and never shows it to the model.
#[test]
fn ollama_gets_the_schema_as_a_limit_and_in_the_text() {
    let list = question(
        "x",
        "Read.",
        r#"{"type":"array","items":{"type":"string"}}"#,
    );
    for request in [request(), list] {
        let body = json(&body("ollama", &request, &bound("ollama")));
        let Json::List(messages) = get(&body, "messages") else {
            panic!("{body:?}");
        };
        let rules = text(&messages[0], "content").unwrap();
        let format = get(&body, "response_format");
        assert_eq!(text(format, "type"), Some("json_schema"));
        let schema = get(get(format, "json_schema"), "schema").to_canonical();
        let shown = format!("\n\nThe JSON schema of the answer:\n{schema}");
        assert!(rules.ends_with(&shown), "{rules}");
    }
}

#[test]
fn nothing_beyond_the_question_is_asked_for() {
    for (provider, golden) in GOLDEN {
        for word in [
            "\"tools\"",
            "\"stream\"",
            "\"thinking\"",
            "budget_tokens",
            "temperature",
            "top_p",
            "top_k",
            "tool_choice",
            "cache_control",
            "fallback",
        ] {
            assert!(!golden.contains(word), "{provider} {word}");
        }
    }
}

/// A project or a workspace may have another default, at another price.
#[test]
fn the_price_level_of_the_table_is_asked_for() {
    for (provider, said) in [
        ("anthropic", r#""inference_geo":"global""#),
        ("openai", r#""service_tier":"default""#),
    ] {
        let body = body(provider, &request(), &bound(provider));
        assert!(body.contains(said), "{provider}");
    }
}

#[test]
fn the_share_covers_what_the_adapter_adds() {
    for (provider, golden) in GOLDEN {
        let (Json::Object(asked), Some(profile)) = (request(), Profile::named(provider)) else {
            panic!("{provider}");
        };
        let given: usize = asked
            .values()
            .map(|one| match one {
                Json::Text(text) => text.len(),
                other => panic!("{other:?}"),
            })
            .sum();
        let added = i64::try_from(golden.len() - given).unwrap();
        assert!(added < profile.share, "{provider} {added}");
    }
}
