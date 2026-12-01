//! Evaluate non-secret observations from a trusted local collector. This module
//! never reads credentials, invokes a provider, or confers execution authority.
use crate::{Request, validate};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct HostEvidence {
    profile: String,
    observed_at_ms: u64,
    expires_at_ms: u64,
    auth: Option<String>,
    billing: Option<String>,
    overages: Option<bool>,
    extra_credits: Option<bool>,
    custom_endpoint: Option<bool>,
    bounded: Option<bool>,
    process_tree_contained: Option<bool>,
    quota_available: Option<bool>,
}

#[derive(Serialize)]
pub struct Preflight {
    pub state: &'static str,
    pub blocked_by: &'static str,
    pub executable: &'static str,
    pub args: &'static [&'static str],
    pub prompt_transport: &'static str,
}

pub fn preflight(
    request: &Request,
    evidence: &HostEvidence,
    now_ms: u64,
) -> Result<Preflight, &'static str> {
    validate(request)?;
    let blocked_by = if evidence.profile != request.profile
        || evidence.observed_at_ms > now_ms
        || now_ms >= evidence.expires_at_ms
        || now_ms - evidence.observed_at_ms > 900_000
    {
        "stale_or_wrong_profile"
    } else if evidence.auth.as_deref() != Some("oauth-personal") {
        "auth_required"
    } else if matches!(evidence.billing.as_deref(), Some("api_key" | "adc"))
        || evidence.overages == Some(true)
        || evidence.extra_credits == Some(true)
        || evidence.custom_endpoint == Some(true)
    {
        "billing_mismatch"
    } else if evidence.billing.as_deref() != Some("subscription")
        || evidence.overages != Some(false)
        || evidence.extra_credits != Some(false)
        || evidence.custom_endpoint != Some(false)
    {
        "billing_unverified"
    } else if evidence.bounded != Some(true) || evidence.process_tree_contained != Some(true) {
        "unsupported_permission"
    } else if evidence.quota_available != Some(true) {
        "quota_unavailable"
    } else {
        "host_acceptance_required"
    };
    Ok(Preflight {
        state: "hold",
        blocked_by,
        executable: "agy",
        args: &[
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--mode",
            "default",
            "--sandbox",
        ],
        prompt_transport: "stdin_user_event",
    })
}
