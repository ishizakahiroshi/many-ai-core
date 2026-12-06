use many_ai_core::{
    Request,
    preflight::{HostEvidence, preflight},
};
use serde_json::{Value, json};

const NOW: u64 = 1_000_000;
#[cfg(windows)]
const PROJECT: &str = r"C:\work\public-oss";
#[cfg(not(windows))]
const PROJECT: &str = "/work/public-oss";

fn request() -> Request {
    serde_json::from_value(
        json!({"protocol_version":1,"run_id":"run-1","provider":"antigravity",
        "mode":"headless","billing":"subscription_required","permission_preset":"bounded",
        "profile":"local-pc","cwd":PROJECT,"prompt":"hello","timeout_ms":60000,
        "log_policy":"minimal"}),
    )
    .unwrap()
}

fn full() -> Value {
    json!({"profile":"local-pc","host":"pc-a","os_user":"owner","project_cwd":PROJECT,
        "execution_permitted":true,"observed_at_ms":NOW-1000,"expires_at_ms":NOW+60000,
        "auth":"oauth-personal","billing":"subscription","overages":false,"extra_credits":false,
        "custom_endpoint":false,"bounded":true,"process_tree_contained":true,
        "timeout_enforced":true,"model_pinned":true,"quota_available":true})
}

fn blocked(evidence: Value) -> &'static str {
    let e: HostEvidence = serde_json::from_value(evidence).unwrap();
    preflight(&request(), &e, NOW).unwrap().blocked_by
}

#[test]
fn complete_evidence_still_holds_for_host_acceptance() {
    assert_eq!(blocked(full()), "host_acceptance_required");
}

#[test]
fn grant_from_another_host_user_or_project_is_not_inherited() {
    for (key, value, want) in [
        ("host", Value::Null, "execution_binding_missing"),
        ("os_user", json!(" "), "execution_binding_missing"),
        (
            "execution_permitted",
            json!(false),
            "execution_binding_missing",
        ),
        ("project_cwd", json!("/work/other"), "project_mismatch"),
        ("profile", json!("vps"), "stale_or_wrong_profile"),
        ("expires_at_ms", json!(NOW), "stale_or_wrong_profile"),
    ] {
        let mut e = full();
        e[key] = value;
        assert_eq!(blocked(e), want, "{key}");
    }
}

#[test]
fn unpinned_model_or_unenforced_timeout_is_not_a_grant() {
    for key in [
        "timeout_enforced",
        "model_pinned",
        "process_tree_contained",
        "bounded",
    ] {
        let mut e = full();
        e[key] = json!(false);
        assert_eq!(blocked(e), "unsupported_permission", "{key}");
    }
}
