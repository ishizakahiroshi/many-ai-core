//! Manifest declarations from the existing interactive CLI. They describe
//! legacy behavior; the Core runtime never infers effective permission from them.
use serde_json::{Value, json};

pub fn providers() -> Result<Vec<Value>, &'static str> {
    let mut rows = Vec::new();
    for manifest in [
        include_str!("../manifests/claude.json"),
        include_str!("../manifests/codex.json"),
        include_str!("../manifests/copilot.json"),
        include_str!("../manifests/cursor-agent.json"),
        include_str!("../manifests/opencode.json"),
        include_str!("../manifests/grok.json"),
        include_str!("../manifests/command-code.json"),
    ] {
        let declared: Value = serde_json::from_str(manifest).map_err(|_| "invalid_manifest")?;
        rows.push(
            json!({"id":declared["id"],"adapter":"legacy_consumer","declared":declared,
                        "host_acceptance":"unknown","core_runtime_enabled":false}),
        );
    }
    rows.push(super::descriptor());
    Ok(rows)
}
