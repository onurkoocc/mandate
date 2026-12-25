use super::*;

fn of(code: &str) -> String {
    format!(r#"{{"error":{{"type":"made_up","code":"{code}","message":"No."}}}}"#)
}

fn kind(name: &str) -> String {
    format!(
        r#"{{"type":"error","error":{{"type":"{name}","message":"No."}},"request_id":"req_1"}}"#
    )
}

/// The first row: not one byte of the request left.
#[test]
fn a_request_that_did_not_leave_was_not_sent() {
    for name in [
        "name_unresolved",
        "unreachable",
        "proxy_unreachable",
        "tls_interrupted",
    ] {
        for provider in ["anthropic", "openai"] {
            let service = Service::default().fails(Kind::NotSent, name);
            let (asked, left) = service.ask(&request(), &bound(provider), Some(KEY));
            let unsent = Asked::NotSent(name.to_owned());
            assert_eq!((asked, left), (unsent, None), "{name}");
        }
    }
}

/// The second row: the service has no room for it now.
#[test]
fn a_busy_service_is_asked_later() {
    let busy = [
        ("anthropic", 429, kind("rate_limit_error")),
        ("anthropic", 529, kind("overloaded_error")),
        ("anthropic", 503, kind("overloaded_error")),
        ("anthropic", 429, r#"{"error":{"type":"rate_limit_error","details":{"error_code":"schema_compilation_rate_limit_exceeded"}}}"#.to_owned()),
        ("openai", 429, of("rate_limit_exceeded")),
        ("openai", 503, of("server_is_overloaded")),
        ("openai", 503, of("slow_down")),
        ("deepseek", 429, String::new()),
        ("deepseek", 503, "busy".to_owned()),
        ("kimi", 429, kind("engine_overloaded_error")),
        ("kimi", 429, kind("rate_limit_reached_error")),
        ("qwen", 429, of("Throttling.RateQuota")),
        ("qwen", 429, r#"{"error":{"code":"insufficient_quota","type":"insufficient_quota"}}"#.to_owned()),
        ("muse", 429, of("rate_limit_exceeded")),
        ("muse", 503, of("service_overloaded")),
        ("gemini", 429, r#"[{"error":{"code":429,"status":"RESOURCE_EXHAUSTED"}}]"#.to_owned()),
        ("gemini", 503, r#"{"error":{"code":503,"status":"UNAVAILABLE"}}"#.to_owned()),
        ("ollama", 503, r#"{"error":"server busy"}"#.to_owned()),
    ];
    for (provider, status, body) in &busy {
        let asked = answered(provider, *status, &[], body);
        assert_eq!(asked, Asked::Throttled(None), "{provider} {status} {body}");
    }
}

#[test]
fn a_busy_service_says_how_long_to_wait() {
    let ask = |headers: &[(&str, &str)]| answered("openai", 429, headers, "");
    for (headers, ms) in [
        (&[("retry-after", "7")][..], Some(7000)),
        (&[("retry-after", "0")], Some(0)),
        (&[("retry-after", "1.2")], Some(1200)),
        (&[("retry-after", "0.0004")], Some(1)),
        (
            &[("retry-after-ms", "250"), ("retry-after", "7")],
            Some(250),
        ),
        (
            &[("retry-after-ms", "soon"), ("retry-after", "7")],
            Some(7000),
        ),
        (&[("retry-after", "Fri, 25 Dec 2026 10:00:00 GMT")], None),
        (&[("retry-after", "-5")], None),
        (&[("retry-after", "1e3")], None),
        (
            &[("retry-after", "99999999999999999999999")],
            Some(i64::MAX),
        ),
    ] {
        assert_eq!(ask(headers), Asked::Throttled(ms), "{headers:?}");
    }
    let stop = [("retry-after", "7"), ("x-should-retry", "false")];
    assert_eq!(ask(&stop), refused("model_unavailable"));
}

/// The third row: a person has to do something first.
#[test]
fn money_a_key_or_a_model_that_is_missing_waits_for_a_person() {
    let limit = |what: &str| {
        format!(
            r#"{{"type":"error","error":{{"type":"invalid_request_error",
            "message":"You have reached your specified {what} usage limits. More."}}}}"#
        )
    };
    let credit = [
        ("anthropic", 400, limit("API")),
        ("anthropic", 400, limit("workspace API")),
        ("anthropic", 402, kind("billing_error")),
        ("anthropic", 429, r#"{"error":{"type":"rate_limit_error","details":{"error_code":"enforced_spend_limit_reached"}}}"#.to_owned()),
        ("openai", 429, of("credit_balance_exhausted")),
        ("openai", 429, of("organization_spend_limit_exceeded")),
        ("openai", 429, of("project_spend_limit_exceeded")),
        ("openai", 429, of("api_key_spend_limit_exceeded")),
        ("openai", 429, of("organization_usage_limit_exceeded")),
        ("openai", 429, r#"{"error":{"type":"insufficient_quota","code":null}}"#.to_owned()),
        ("deepseek", 402, String::new()),
        ("kimi", 429, kind("exceeded_current_quota_error")),
        ("qwen", 400, of("Arrearage")),
        ("qwen", 403, of("AllocationQuota.FreeTierOnly")),
        ("qwen", 429, of("PostpaidBillOverdue")),
        ("qwen", 429, r#"{"code":"BudgetLimitExceeded","message":"No."}"#.to_owned()),
        ("muse", 402, of("billing_not_configured")),
        ("gemini", 402, String::new()),
        ("gemini", 400, r#"[{"error":{"code":400,"status":"FAILED_PRECONDITION"}}]"#.to_owned()),
    ];
    for (provider, status, body) in &credit {
        let asked = answered(provider, *status, &[("retry-after", "3")], body);
        assert_eq!(asked, refused("model_credit"), "{provider} {body}");
    }
    for (provider, ..) in BOUND {
        for (status, name) in [
            (401, "model_key"),
            (403, "model_key"),
            (404, "model_missing"),
        ] {
            for body in ["", "<html>no</html>", r#"{"error":"no"}"#] {
                let asked = answered(provider, status, &[], body);
                assert_eq!(asked, refused(name), "{provider} {status}");
            }
        }
    }
    let kept = r#"{"error":{"type":"invalid_request_error","message":"In order to access this model, your organization or workspace must have data retention enabled."}}"#;
    let asked = answered("anthropic", 400, &[], kept);
    assert_eq!(asked, refused("model_missing"));
}

/// The fourth row: the request itself is wrong.
#[test]
fn a_wrong_request_ends_the_run() {
    for (provider, ..) in BOUND {
        for status in [400, 405, 413, 422] {
            let asked = answered(provider, status, &[], &of("invalid_value"));
            assert_eq!(asked, refused("model_request"), "{provider} {status}");
        }
    }
}

/// The fifth row: it may have been carried out.
#[test]
fn an_answer_that_did_not_come_is_lost() {
    for (provider, ..) in BOUND {
        for status in [201, 204, 408, 500, 502, 504, 520] {
            let asked = answered(provider, status, &[], "");
            assert_eq!(asked, Asked::Lost, "{provider} {status}");
        }
    }
    let silent = [
        ("anthropic", 503, String::new()),
        ("openai", 503, String::new()),
        ("kimi", 503, kind("server_unavailable")),
        ("muse", 503, of("backend_unavailable")),
        ("qwen", 503, of("ModelUnavailable")),
        ("anthropic", 500, kind("timeout_error")),
    ];
    for (provider, status, body) in &silent {
        let asked = answered(provider, *status, &[], body);
        assert_eq!(asked, Asked::Lost, "{provider}");
    }
    let stop = [("x-should-retry", "false")];
    for (provider, ..) in BOUND {
        for status in [500, 502, 504] {
            let asked = answered(provider, status, &stop, "");
            assert_eq!(asked, held("model_failed"), "{provider} {status}");
        }
        let again = [("x-should-retry", "true")];
        assert_eq!(answered(provider, 500, &again, ""), Asked::Lost);
    }
    for name in ["answer_late", "connection_lost"] {
        let service = Service::default().fails(Kind::Lost, name);
        let (asked, left) = service.ask(&request(), &bound("openai"), Some(KEY));
        assert_eq!(asked, Asked::Lost, "{name}");
        assert_eq!(left.unwrap().bytes_out, 700);
    }
}

#[test]
fn an_address_that_redirects_is_not_asked_again() {
    let service = Service::default().fails(Kind::Lost, "model_redirected");
    let (asked, left) = service.ask(&request(), &bound("openai"), Some(KEY));
    assert_eq!(asked, held("model_redirected"));
    assert_eq!(left.unwrap().bytes_out, 700);
    for provider in ["ollama", "lmstudio"] {
        let service = Service::default().fails(Kind::Lost, "model_redirected");
        let asked = service.ask(&request(), &bound(provider), None).0;
        assert_eq!(asked, refused("model_redirected"), "{provider}");
        assert_eq!(service.paths(), ["/api/tags"]);
    }
}

#[test]
fn what_the_gate_refuses_keeps_its_name() {
    for name in [
        "address_private",
        "egress_class",
        "egress_path",
        "endpoint",
        "model_request",
        "proxy_auth_required",
        "proxy_refused",
        "proxy_unsupported",
        "request_too_large",
        "tls_certificate",
        "tls_private_root",
        "tls_refused",
    ] {
        let service = Service::default().fails(Kind::Refused, name);
        let (asked, left) = service.ask(&request(), &bound("openai"), Some(KEY));
        assert_eq!((asked, left), (refused(name), None));
    }
}

#[test]
fn a_text_that_the_service_will_not_read_puts_aside_its_row_alone() {
    let wanted = Asked::Text {
        raw: Vec::new(),
        tokens: None,
        revision: None,
        fault: Some("model_refused".to_owned()),
    };
    let mut bodies = vec![("kimi", kind("content_filter"))];
    for code in [
        "DataInspectionFailed",
        "data_inspection_failed",
        "FaqRuleBlocked",
        "CustomRoleBlocked",
        "IPInfringementSuspect",
    ] {
        bodies.push(("qwen", of(code)));
        bodies.push(("qwen", format!(r#"{{"code":"{code}","message":"No."}}"#)));
    }
    for code in [
        "safety",
        "recitation",
        "language",
        "prohibited_content",
        "spii",
        "blocklist",
        "content_blocked",
    ] {
        bodies.push(("gemini", of(code)));
    }
    for (provider, body) in &bodies {
        assert_eq!(answered(provider, 400, &[], body), wanted, "{body}");
    }
}

#[test]
fn what_no_profile_knows_is_not_asked() {
    let openai = "https://api.openai.com/v1";
    for (binding, name) in [
        (bound_to("made_up", openai, "x", "null"), "model_missing"),
        (
            bound_to("openai", openai, "gpt-made-up", "null"),
            "model_missing",
        ),
        (
            bound_to("openai", "https://api.deepseek.com", "gpt-6.2-sol", "null"),
            "model_missing",
        ),
        (
            bound_to("ollama", "https://api.openai.com/v1", "x", "null"),
            "model_missing",
        ),
        (json("{}"), "model_missing"),
    ] {
        let service = Service::default();
        let asked = service.ask(&request(), &binding, Some(KEY)).0;
        assert_eq!(asked, refused(name), "{binding:?}");
        assert!(service.paths().is_empty());
    }
    let service = Service::default();
    let asked = service.ask(&json("{}"), &bound("openai"), Some(KEY)).0;
    assert_eq!(asked, refused("model_request"));
    let asked = service.ask(&request(), &bound("openai"), None).0;
    assert_eq!(asked, refused("missing_secret"));
    let asked = service
        .ask(&request(), &bound("openai"), Some("made\nup"))
        .0;
    assert_eq!(asked, refused("model_key"));
    assert!(service.paths().is_empty());
}
