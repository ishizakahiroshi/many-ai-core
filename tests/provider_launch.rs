use many_ai_core::provider_contract;
use many_ai_core::provider_launch::{
    LaunchDefinition, LaunchRequest, effort_args, headless_argv, model_args, resolve_launch,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Provider {
    id: String,
    launch: LaunchDefinition,
}

#[test]
fn builtins_retain_candidate_order_and_prompt_placement() {
    let providers: Vec<Provider> =
        provider_contract::embedded(|bytes| serde_json::from_slice(bytes)).unwrap();
    let expected: &[(&str, &[&str], &[&str])] = &[
        (
            "claude",
            &["claude"],
            &["-p", "--output-format", "stream-json", "--verbose"],
        ),
        ("codex", &["codex"], &[]),
        (
            "copilot",
            &["copilot", "gh"],
            &["--output-format", "text", "-s", "-p", "a b"],
        ),
        (
            "cursor-agent",
            &["cursor-agent"],
            &["-p", "--output-format", "text", "a b"],
        ),
        (
            "opencode",
            &["opencode"],
            &["run", "--format", "default", "a b"],
        ),
        (
            "grok",
            &["grok"],
            &["--output-format", "plain", "-p", "a b"],
        ),
        (
            "command-code",
            &["command-code"],
            &["--output-format", "text", "-p", "a b"],
        ),
    ];
    assert_eq!(providers.len(), expected.len());
    for (provider, &(id, candidates, argv)) in providers.iter().zip(expected) {
        assert_eq!(provider.id, id);
        let request = LaunchRequest {
            prompt: "a b".into(),
            headless: true,
            ..Default::default()
        };
        let plan = resolve_launch(id, Some(&provider.launch), "r1", &request).unwrap();
        assert_eq!(plan.executable_candidates.unwrap(), candidates);
        assert_eq!(plan.args.unwrap_or_default(), argv, "{id}");
        assert_eq!(plan.revision, "r1");
        let interactive =
            resolve_launch(id, Some(&provider.launch), "r1", &LaunchRequest::default()).unwrap();
        assert!(interactive.args.is_none(), "{id}");
        assert_eq!(
            model_args(Some(&provider.launch), "a b").unwrap(),
            ["--model", "a b"]
        );
    }
}

#[test]
fn an_argument_prompt_is_never_read_as_an_option() {
    let providers: Vec<Provider> =
        provider_contract::embedded(|bytes| serde_json::from_slice(bytes)).unwrap();
    let by_argument = [
        "copilot",
        "cursor-agent",
        "opencode",
        "grok",
        "command-code",
    ];
    for provider in &providers {
        let request = LaunchRequest {
            prompt: "--help".into(),
            headless: true,
            ..Default::default()
        };
        let plan = resolve_launch(&provider.id, Some(&provider.launch), "r1", &request).unwrap();
        let args = plan.args.unwrap_or_default();
        assert!(!args.iter().any(|arg| arg == "--help"), "{}", provider.id);
        if by_argument.contains(&provider.id.as_str()) {
            assert_eq!(
                args.last().map(String::as_str),
                Some(" --help"),
                "{}",
                provider.id
            );
        }
    }
    let argv = |prompt: &str| headless_argv(&["-p".into()], "arg", &["tail".into()], prompt);
    assert_eq!(argv("-"), ["-p", " -", "tail"]);
    assert_eq!(argv("- item"), ["-p", " - item", "tail"]);
    assert_eq!(argv("a -b"), ["-p", "a -b", "tail"]);
    assert_eq!(argv(" -x"), ["-p", " -x", "tail"]);
}

#[test]
fn custom_definitions_keep_null_empty_and_invalid_placeholder_behavior() {
    let launch: LaunchDefinition = serde_json::from_value(json!({
        "executable": "first", "executable_candidates": ["other", null],
        "args": ["base"], "headless": {"prompt_via":"stdin","args":["pipe"]},
        "effort_levels":["high"], "effort_args": ["--effort={effort}"],
        "model_args":["--model={missing}"], "allowed_env":["TERM"],
        "permission_args": {"default":null}
    }))
    .unwrap();
    let request = LaunchRequest {
        prompt: "synthetic".into(),
        headless: true,
        effort: "high".into(),
        ..Default::default()
    };
    let result = resolve_launch("custom", Some(&launch), "r2", &request).unwrap();
    assert_eq!(
        result.executable_candidates.unwrap(),
        ["first", "other", ""]
    );
    assert_eq!(result.args.unwrap(), ["base", "pipe", "--effort=high"]);
    assert_eq!(result.allowed_env.unwrap(), ["TERM"]);
    assert!(effort_args("custom", Some(&launch), "unknown").is_err());
    assert!(model_args(Some(&launch), "a b").is_err());
    assert!(resolve_launch("missing", None, "r2", &request).is_err());
    assert!(resolve_launch("empty", Some(&LaunchDefinition::default()), "r2", &request).is_err());
    assert_eq!(
        headless_argv(&["-p".into()], " arg ", &["tail".into()], ""),
        ["-p", "", "tail"]
    );
    assert_eq!(
        headless_argv(&["-p".into()], "unknown", &[], "synthetic"),
        ["-p"]
    );
}

#[test]
fn interactive_profile_and_effort_keep_existing_limits() {
    use many_ai_core::{provider_launch::interactive, provider_session as session};
    assert_eq!(
        interactive::effort_providers(),
        ["claude", "codex", "opencode"]
    );
    assert_eq!(
        interactive::effort_args("codex", "high"),
        ["-c", r#"model_reasoning_effort="high""#]
    );
    assert!(interactive::validate_effort("opencode", "variant.2").is_ok());
    assert!(interactive::validate_effort("codex", "unknown").is_err());
    assert!(interactive::validate_effort("grok", "high").is_err());
    assert_eq!(
        interactive::model_args("{literal model}"),
        ["--model", "{literal model}"]
    );
    for value in ["x", "x_1.2", "3-other"] {
        assert!(session::validate_subscription_id(value).is_ok());
    }
    for value in ["auto", "A1", ".a", "a..b", "a/b"] {
        assert!(session::validate_subscription_id(value).is_err());
    }
}

#[test]
fn portable_session_identity_retains_thread_and_resume_boundaries() {
    use many_ai_core::provider_session as session;
    for source in ["", "user"] {
        assert!(session::codex_user_thread("", source));
        assert!(!session::codex_user_thread("other", source));
    }
    assert!(!session::codex_user_thread("", "subagent"));
    assert!(session::claude_session_flag_present(&[
        "--resume=fixture".into()
    ]));
    assert!(!session::claude_session_flag_present(&[
        "--model".into(),
        "new".into()
    ]));
    assert_eq!(session::claude_project_name("C:\\a😀b"), "C--a--b");
    assert!(session::uuid("00000000-0000-0000-0000-000000000000"));
    assert!(!session::uuid("../other"));
}

#[test]
fn acp_negotiation_preserves_version_and_absent_capabilities() {
    use many_ai_core::provider_session::acp::parse_initialize;
    let result = json!({
        "protocolVersion":1,"agentCapabilities":{
            "loadSession":true,"sessionCapabilities":{"resume":{},"close":false},
            "promptCapabilities":{"audio":null}
        },"authMethods":[{"id":"login"},{"name":"missing id"}],"future":true
    });
    let response = parse_initialize(result.clone()).unwrap();
    assert_eq!(response.raw, result);
    assert!(response.capabilities.load_session && response.capabilities.resume_session);
    assert!(!response.capabilities.close_session && !response.capabilities.list_sessions);
    assert!(!response.capabilities.audio);
    assert_eq!(response.auth_methods.len(), 1);
    assert_eq!(response.auth_methods[0].kind, "agent");
    assert!(parse_initialize(json!({})).is_err());
    assert!(parse_initialize(json!({"protocolVersion":2})).is_err());
}

#[test]
fn permission_flags_keep_exact_mode_and_argument_boundaries() {
    use many_ai_core::provider_launch::{allowed_tool_args, permission_args};
    use std::collections::BTreeMap;
    let modes = BTreeMap::from([
        ("*".into(), vec!["--mode={mode}".into()]),
        ("bounded".into(), vec![]),
    ]);
    assert_eq!(
        permission_args(Some(&modes), "bounded"),
        (vec![], String::new())
    );
    assert_eq!(
        permission_args(Some(&modes), "plan"),
        (vec!["--mode=plan".into()], "plan".into())
    );
    assert_eq!(permission_args(None, "plan"), (vec![], String::new()));
    let tools = vec!["read file".into(), "edit".into()];
    assert_eq!(
        allowed_tool_args(&["--allow".into(), "{tools}".into()], &tools),
        ["--allow", "read file", "edit"]
    );
    assert_eq!(
        allowed_tool_args(&["--allow={tool}".into()], &tools),
        ["--allow=read file", "--allow=edit"]
    );
}

#[test]
fn grok_history_preserves_url_decoding_and_uuid_timestamp() {
    use many_ai_core::provider_session::{grok_path_unescape, grok_uuid_millis};
    assert_eq!(grok_path_unescape("a%20b%2Fc").as_deref(), Some("a b/c"));
    assert!(grok_path_unescape("bad%4").is_none());
    assert_eq!(
        grok_uuid_millis("00000000-0010-7000-8000-000000000000"),
        Some(16)
    );
    assert!(grok_uuid_millis("00000000-0010-4000-8000-000000000000").is_none());
}
