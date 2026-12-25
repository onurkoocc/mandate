use super::*;
use crate::{Profile, Runs};

const KIMI: &str = include_str!("../../profiles/kimi.json");

#[test]
fn every_service_has_a_profile_with_its_pages_and_their_date() {
    let all = Profile::all();
    let names: Vec<_> = all.iter().map(|one| one.provider.as_str()).collect();
    assert_eq!(names, PROVIDERS);
    for profile in &all {
        assert!(!profile.sources.is_empty());
        for source in &profile.sources {
            assert!(source.url.starts_with("https://"), "{source:?}");
            assert_eq!(source.read, "2026-12-25");
        }
        assert!(!profile.endpoints.is_empty());
    }
    let proven: Vec<_> = all
        .iter()
        .filter(|one| one.runs == Runs::Ollama)
        .map(|one| one.provider.as_str())
        .collect();
    assert_eq!(proven, ["ollama"]);
}

#[test]
fn a_profile_with_an_unknown_field_is_refused_by_its_name() {
    assert!(Profile::read(KIMI.as_bytes()).is_ok());
    for (from, to, said) in [
        ("\"share\"", "\"made_up\": 1, \"share\"", "made_up"),
        ("\"share\": 2000,", "", "share"),
        ("\"factor\"", "\"made_up\": 1, \"factor\"", "made_up"),
        ("\"effort\"", "\"made_up\": 1, \"effort\"", "made_up"),
        ("\"read\"", "\"made_up\": 1, \"read\"", "made_up"),
        ("\"chat\"", "\"made_up\"", "protocol"),
        ("\"refused\"", "\"made_up\"", "content_filter"),
        (
            "kimi-k3.1-pro",
            "kimi-k3.1-contributor",
            "kimi-k3.1-contributor",
        ),
        (
            "\"default\": \"high\"",
            "\"default\": \"medium\"",
            "default",
        ),
    ] {
        let changed = KIMI.replacen(from, to, 1);
        assert_ne!(changed, KIMI, "{from}");
        let refused = Profile::read(changed.as_bytes()).unwrap_err();
        assert!(refused.contains(said), "{refused}");
    }
}

#[test]
fn an_address_is_one_of_the_profile() {
    let takes = |provider: &str, url: &str| Profile::named(provider).unwrap().place(url).is_some();
    for (provider, url) in BOUND.map(|one| (one.0, one.1)) {
        assert!(takes(provider, url), "{url}");
        assert!(takes(provider, &format!("{url}/")), "{url}");
    }
    assert!(takes("openai", "https://eu.api.openai.com/v1"));
    assert!(takes("ollama", "http://[::1]:7/v1"));
    assert!(takes("lmstudio", "http://localhost/v1"));
    for (provider, url) in [
        ("openai", "http://api.openai.com/v1"),
        ("openai", "https://api.openai.com"),
        ("openai", "https://api.openai.com/v1/x"),
        ("openai", "https://api.openai.com.example/v1"),
        ("openai", "http://localhost:1/v1"),
        (
            "qwen",
            "https://a.b.eu-central-1.maas.aliyuncs.com/compatible-mode/v1",
        ),
        (
            "qwen",
            "https://x.example/.eu-central-1.maas.aliyuncs.com/compatible-mode/v1",
        ),
        (
            "qwen",
            "https://.eu-central-1.maas.aliyuncs.com/compatible-mode/v1",
        ),
        (
            "qwen",
            "https://a.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
        ),
        ("ollama", "http://localhost.example:1/v1"),
        ("ollama", "http://localhost:1x/v1"),
        ("ollama", "http://192.0.2.1:11434/v1"),
        ("ollama", "http://localhost:1/v2"),
        ("ollama", "http://a@localhost:1/v1"),
    ] {
        assert!(!takes(provider, url), "{provider} {url}");
    }
}

#[test]
fn no_path_that_counts_tokens_is_written_anywhere() {
    let sources = [
        include_str!("../answer.rs"),
        include_str!("../ask.rs"),
        include_str!("../body.rs"),
        include_str!("../local.rs"),
        include_str!("../models.rs"),
        include_str!("../profile.rs"),
        include_str!("../status.rs"),
    ];
    for source in sources {
        for path in ["count_tokens", "input_tokens/", "countTokens", "tokenizers"] {
            assert!(!source.contains(path), "{path}");
        }
    }
    for (provider, ..) in BOUND {
        let body = r#"{"choices":[],"content":[],"stop_reason":"end_turn",
            "usage":{"prompt_tokens":1,"completion_tokens":1}}"#;
        let service = if provider == "lmstudio" {
            lm_studio()
        } else {
            Service::default().says(200, &[], &tags(DIGEST, ""))
        };
        let service = service
            .says(200, &[], body)
            .says(200, &[], &tags(DIGEST, ""));
        let _ = service.ask(&request(), &bound(provider), secret(provider));
        for path in service.paths() {
            let ends = ["/chat/completions", "/messages", "/api/tags"];
            assert!(ends.iter().any(|end| path.ends_with(end)), "{path}");
        }
        let one = match provider {
            "ollama" => 3,
            "lmstudio" => 2,
            _ => 1,
        };
        assert_eq!(service.paths().len(), one, "{provider}");
    }
}
