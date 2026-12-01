use many_ai_core::provider_usage::{logs, official, relay};
use serde_json::{Value, from_value, json};

fn rpc(account: Value, limits: Value) -> Option<Value> {
    let account = from_value::<official::RawAccount>(account)
        .ok()?
        .chatgpt()?;
    let limits = from_value(limits).ok()?;
    serde_json::to_value(official::usage(account, limits)?).ok()
}

#[test]
fn codex_rpc_requires_an_eligible_account_and_a_valid_window() {
    let account = json!({"account":{"type":"chatgpt","planType":"plus","email":"fixture"}});
    let limits = json!({"rateLimits":{"primary":{"usedPercent":0,"windowDurationMins":30},"credits":{"hasCredits":true,"balance":"0.00"}}});
    let usage = rpc(account.clone(), limits.clone()).unwrap();
    assert_eq!(usage["primary"]["remaining_percent"], 100.0);
    assert_eq!(usage["credits_balance"], "0.00");
    assert!(!usage.to_string().contains("fixture"));
    assert!(rpc(json!({"account":{"type":"apiKey"}}), limits).is_none());
    for window in [
        json!({"usedPercent":1}),
        json!({"windowDurationMins":5}),
        json!({"usedPercent":101,"windowDurationMins":5}),
    ] {
        assert!(rpc(account.clone(), json!({"rateLimits":{"primary":window}})).is_none());
    }
}

#[test]
fn codex_rollout_keeps_its_historical_clamp_and_unlimited_balance() {
    let usage = from_value::<logs::RateLimits>(json!({
        "secondary":{"used_percent":123.5},"plan_type":"fixture",
        "credits":{"has_credits":true,"unlimited":true,"balance":"6"}
    }))
    .unwrap()
    .usage();
    assert!(usage.primary.is_none());
    assert_eq!(usage.secondary.unwrap().used_percent, 100.0);
    assert!(usage.credits_balance.is_empty());
}

#[test]
fn grok_requires_a_billing_report_and_preserves_explicit_zero() {
    let make = |msg: &str, used: Value| {
        from_value::<logs::GrokRecord>(json!({
        "ts":"stamp","msg":msg,"ctx":{"config":{"creditUsagePercent":used,"currentPeriod":{"end":"end"}}}
    })).unwrap().usage()
    };
    assert!(make("other", json!(5)).is_none());
    assert!(make("billing: fetched credits config", Value::Null).is_none());
    let (at, usage) = make("billing: fetched credits config", json!(0)).unwrap();
    assert_eq!(at, "stamp");
    assert_eq!(usage.remaining_percent, 100.0);
    assert_eq!(usage.period_end, "end");
}

#[test]
fn relay_prefers_total_over_last_and_preserves_claude_formatting() {
    let event = from_value::<relay::Event>(json!({"payload":{
        "type":"token_count","model_context_window":32000,"info":{
            "total_token_usage":{"input_tokens":5000,"completion_tokens":12,"cached":100,"reasoning_output_tokens":2},
            "last_token_usage":{"input_tokens":1}
        }
    }})).unwrap();
    assert_eq!(event.resolve(), [5000, 12, 100, 5012, 32000, 2]);
    assert_eq!(relay::tokens(999), "999");
    assert_eq!(relay::tokens(1200), "1.2k");
    assert_eq!(relay::tokens(1500000), "1.5M");
    assert_eq!(relay::go_float_int(1.9), 1);
    assert_eq!(relay::go_float_int(f64::INFINITY), i64::MIN);
}
