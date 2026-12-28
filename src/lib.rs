//! Portable protocol and bounded stdout framing. All host authorization stays with the caller.
pub mod claude_launch;
pub mod core_receipt;
pub mod framing;
pub mod opencode_overlay;
pub mod preflight;
pub mod process;
macro_rules! embedded_manifest {
    ($id:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/manifests/",
            $id,
            ".json"
        ))
    };
}
pub mod provider_contract;
pub mod provider_launch;
pub mod provider_session;
pub mod provider_usage;
pub mod registry;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PROTOCOL: u8 = 1;
pub const INPUT_LIMIT: usize = 1024 * 1024;

#[derive(Deserialize)]
pub struct Request {
    pub protocol_version: u32,
    pub run_id: String,
    pub provider: String,
    pub mode: String,
    pub billing: String,
    pub permission_preset: String,
    pub profile: String,
    pub cwd: String,
    pub prompt: String,
    pub timeout_ms: u64,
    pub log_policy: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub resume: Option<Value>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Terminal<'a> {
    pub v: u8,
    pub run_id: &'a str,
    pub seq: u64,
    pub event: &'static str,
    pub outcome: &'static str,
    pub error: Option<&'static str>,
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn validate(req: &Request) -> Result<(), &'static str> {
    if req.protocol_version != u32::from(PROTOCOL) {
        return Err("protocol_mismatch");
    }
    if !id_ok(&req.run_id)
        || !id_ok(&req.profile)
        || req.prompt.is_empty()
        || !std::path::Path::new(&req.cwd).is_absolute()
        || req.timeout_ms == 0
        || req.timeout_ms > 86_400_000
    {
        return Err("invalid_request");
    }
    if req.provider != "antigravity" || req.mode != "headless" || req.resume.is_some() {
        return Err("unsupported_mode");
    }
    if req.permission_preset != "bounded" || req.log_policy != "minimal" {
        return Err("unsupported_permission");
    }
    if req.billing != "subscription_required" {
        return Err("billing_mismatch");
    }
    if req.model.is_some() || req.effort.is_some() {
        return Err("unsupported_mode");
    }
    Ok(())
}

/// No execution profile has completed host acceptance. A valid request receives one
/// terminal event. No login, billing probe, spawn or fallback occurs here.
pub fn run(req: &Request) -> Result<Terminal<'_>, &'static str> {
    validate(req)?;
    Ok(terminal(
        &req.run_id,
        "needs_review",
        Some("billing_unverified"),
    ))
}

fn terminal<'a>(id: &'a str, outcome: &'static str, error: Option<&'static str>) -> Terminal<'a> {
    Terminal {
        v: PROTOCOL,
        run_id: id,
        seq: 1,
        event: "run_finished",
        outcome,
        error,
    }
}

/// Normalize an already captured official JSON result. The consumer verifies the
/// artifact independently. Only status is returned; response text stays at source.
pub fn classify_capture<'a>(
    run_id: &'a str,
    exit_code: Option<i32>,
    stderr_empty: bool,
    envelope: Option<&Value>,
) -> Result<Terminal<'a>, &'static str> {
    if !id_ok(run_id) {
        return Err("invalid_request");
    }
    let Some(exit) = exit_code else {
        return Ok(terminal(run_id, "unknown", Some("process_lost")));
    };
    if exit != 0 {
        return Ok(terminal(run_id, "failed", Some("provider_failed")));
    }
    let Some(result) = envelope else {
        return Ok(terminal(run_id, "unknown", Some("output_lost")));
    };
    let status = result.get("status").and_then(Value::as_str);
    let reply = result.get("response").and_then(Value::as_str);
    let has_error = result
        .get("error")
        .is_some_and(|error| !error.is_null() && error.as_str() != Some(""));
    if status == Some("ERROR") || has_error {
        return Ok(terminal(run_id, "failed", Some("provider_failed")));
    }
    if !stderr_empty {
        return Ok(terminal(run_id, "needs_review", Some("diagnostic_present")));
    }
    if status != Some("SUCCESS") || reply.is_none_or(|text| text.trim().is_empty()) {
        return Ok(terminal(run_id, "unknown", Some("invalid_output")));
    }
    Ok(terminal(run_id, "success", None))
}

pub fn descriptor() -> Value {
    json!({"id":"antigravity","runtime":"agy","adapter":"capture-v1","host_acceptance":"unknown",
           "modes":{"pty":false,"headless":false,"acp":false,"resume":false}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captured_status() {
        let ok = json!({"status":"SUCCESS","response":"fixture answer"});
        for (exit, quiet, result, expected) in [
            (Some(0), true, Some(&ok), "success"),
            (Some(0), false, Some(&ok), "needs_review"),
            (Some(0), true, None, "unknown"),
            (None, true, Some(&ok), "unknown"),
            (Some(1), true, Some(&ok), "failed"),
        ] {
            assert_eq!(
                classify_capture("example", exit, quiet, result)
                    .unwrap()
                    .outcome,
                expected
            );
        }
    }

    #[test]
    fn diagnostics_do_not_mask_provider_errors() {
        for result in [
            json!({"status":"ERROR","response":"fixture answer"}),
            json!({"status":"SUCCESS","response":"fixture answer","error":"fixture error"}),
        ] {
            assert_eq!(
                classify_capture("example", Some(0), false, Some(&result)).unwrap(),
                terminal("example", "failed", Some("provider_failed"))
            );
        }
    }

    #[test]
    fn failed_receipt_round_trips_escaped_error_text() {
        let failed = terminal("example", "failed", Some("fixture \"error\"\n"));
        let stream = serde_json::to_string(&failed).unwrap();
        assert_eq!(core_receipt::outcome(&stream, "example"), Ok("failed"));
    }
}
