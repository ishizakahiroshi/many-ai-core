use many_ai_core::opencode_overlay::permissions;
use serde_json::{Value, json};

#[test]
fn overlay_preserves_unrelated_settings_and_prior_deny_patterns() {
    let before = br#"{"theme":"dark","permission":{"read":"ask","bash":{"private*":"deny"}}}"#;
    let after = permissions(Some(before), "ask", &["publish*".into()]).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&after).unwrap(),
        json!({"theme":"dark","permission":{"read":"ask","*":"ask",
               "bash":{"*":"ask","private*":"deny","publish*":"deny"}}})
    );
    for input in [None, Some("null".as_bytes()), Some("{}".as_bytes())] {
        let after = permissions(input, "ask", &[]).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&after).unwrap(),
            json!({"permission":{"*":"ask"}})
        );
    }
    for bad in ["[]", "{", "\"invalid\""] {
        assert!(permissions(Some(bad.as_bytes()), "ask", &[]).is_err());
    }
}
