//! Manifest declarations from the existing interactive CLI. They describe
//! legacy behavior; the Core runtime never infers effective permission from them.
use serde_json::{Value, json};

pub fn providers() -> Result<Vec<Value>, &'static str> {
    let mut rows = Vec::new();
    for declared in
        crate::provider_contract::embedded(|bytes| serde_json::from_slice::<Value>(bytes))
            .map_err(|_| "invalid_manifest")?
    {
        rows.push(
            json!({"id":declared["id"],"adapter":"legacy_consumer","declared":declared,
                        "host_acceptance":"unknown","core_runtime_enabled":false}),
        );
    }
    rows.push(super::descriptor());
    Ok(rows)
}
