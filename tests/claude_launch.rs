use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(command: &str, input: &Value) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_many-ai-core"))
        .args([command, "--request-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn claude_launch_wire_matches_library_and_rejects_extra_fields() {
    let mut input = json!({
        "protocol_version": 1,
        "billing": "explicit_api_key",
        "output_format": "json",
        "permission_mode": "plan"
    });
    for format in ["json", "stream-json"] {
        input["output_format"] = json!(format);
        let output = run("claude-launch-plan", &input);
        assert!(output.status.success());
        let request = serde_json::from_value(input.clone()).unwrap();
        let plan = many_ai_core::claude_launch::plan(&request).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!(plan)
        );
    }
    input["prompt"] = json!("private-fixture-marker");
    let output = run("claude-launch-plan", &input);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-fixture-marker"));
}

#[test]
fn claude_launch_rejects_competing_auth_routes_without_disclosing_names() {
    let mut input = json!({
        "protocol_version":1, "billing":"explicit_api_key",
        "output_format":"json", "permission_mode":"plan",
        "ambient_auth_names":["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"]
    });
    assert!(run("claude-launch-plan", &input).status.success());
    for name in [
        "ANTHROPIC_BASE_URL",
        "anthropic_auth_token",
        "CLAUDE_CODE_USE_BEDROCK",
        "CCR_SESSION_PROFILE",
    ] {
        input["ambient_auth_names"] = json!([name]);
        let output = run("claude-launch-plan", &input);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap().trim(),
            "billing_conflict"
        );
    }
}

#[test]
fn claude_result_status_requires_a_consistent_terminal_frame() {
    let valid = json!({
        "protocol_version":1, "exit_success":true, "message_type":"result",
        "has_result_text":true, "is_error":null, "subtype":null
    });
    for (key, value, expected) in [
        ("is_error", json!(false), "success"),
        ("subtype", json!("success"), "success"),
        ("has_result_text", json!(false), "invalid_result"),
        ("message_type", Value::Null, "invalid_result"),
        ("exit_success", json!(false), "failed"),
        ("permission_denied", json!(true), "failed"),
        ("is_error", json!(true), "failed"),
        ("subtype", json!("other"), "failed"),
    ] {
        let mut input = valid.clone();
        input[key] = value;
        let output = run("claude-result-status", &input);
        assert_eq!(output.status.code(), Some(i32::from(expected != "success")));
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"protocol_version":1, "outcome":expected})
        );
    }
    for (key, value) in [
        ("is_error", json!("false")),
        ("protocol_version", json!(2)),
        ("subtype", json!("private-fixture-marker")),
        ("result", json!("private-fixture-marker")),
    ] {
        let mut input = valid.clone();
        input[key] = value;
        let output = run("claude-result-status", &input);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private-fixture-marker"));
    }
}
