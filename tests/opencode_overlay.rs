use many_ai_core::opencode_overlay::permissions;
use serde_json::{Value, json};

fn overlay(before: Value, permission: &str, deny: &[&str]) -> Value {
    let before = serde_json::to_vec(&before).unwrap();
    let deny: Vec<String> = deny.iter().map(|p| (*p).into()).collect();
    serde_json::from_slice(&permissions(Some(&before), permission, &deny).unwrap()).unwrap()
}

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

#[test]
fn a_restrictive_level_raises_every_looser_rule_including_agent_overrides() {
    let after = overlay(
        json!({"permission":{"edit":"allow","webfetch":"deny",
                             "bash":{"git status":"allow","rm *":"deny"}},
               "agent":{"build":{"model":"m","permission":{"edit":"allow","bash":"allow"}},
                        "plan":{"permission":{"read":"deny"}}},
               "mode":{"build":{"permission":{"write":"allow"}}}}),
        "ask",
        &[],
    );
    assert_eq!(
        after,
        json!({"permission":{"*":"ask","edit":"ask","webfetch":"deny",
                             "bash":{"git status":"ask","rm *":"deny"}},
               "agent":{"build":{"model":"m","permission":{"edit":"ask","bash":"ask"}},
                        "plan":{"permission":{"read":"deny"}}},
               "mode":{"build":{"permission":{"write":"ask"}}}})
    );
}

#[test]
fn the_overlay_never_loosens_a_stricter_default() {
    let after = overlay(
        json!({"permission":{"*":"deny","bash":"deny"}}),
        "ask",
        &["git push*"],
    );
    assert_eq!(
        after,
        json!({"permission":{"*":"deny","bash":{"*":"deny","git push*":"deny"}}})
    );
    // A bare level applies to every tool and is kept when stricter.
    assert_eq!(
        overlay(json!({"permission":"deny"}), "allow", &[]),
        json!({"permission":{"*":"deny"}})
    );
    assert_eq!(
        overlay(json!({"permission":"allow"}), "ask", &[]),
        json!({"permission":{"*":"ask"}})
    );
}

#[test]
fn no_later_bash_rule_can_turn_a_denied_pattern_into_allow() {
    // Keys are written in sorted order and OpenCode applies the last matching
    // pattern, so "git push-*" would follow the denied "git push*".
    // "cat *" sorts before every denied pattern, so the user's exception stays.
    let after = overlay(
        json!({"permission":{"bash":{"cat *":"allow","git push-*":"allow","ls":"allow","rm *":"ask"}},
               "agent":{"build":{"permission":{"bash":{"*":"allow","git push-x":"allow"}}},
                        "plan":{"permission":{"bash":"allow"}},
                        "review":{"permission":{"edit":"ask","bash":{"zip *":"allow"}}},
                        "docs":{"permission":{"edit":"allow"}},
                        "wide":{"permission":{"*":"allow"}},
                        "plain":{"model":"m"}}}),
        "allow",
        &["git push*"],
    );
    assert_eq!(
        after,
        json!({"permission":{"*":"allow",
                             "bash":{"*":"allow","cat *":"allow","git push*":"deny","rm *":"ask"}},
               "agent":{"build":{"permission":{"bash":{"*":"allow","git push*":"deny"}}},
                        "plan":{"permission":{"bash":{"*":"allow","git push*":"deny"}}},
                        "review":{"permission":{"edit":"ask","bash":{"git push*":"deny"}}},
                        "docs":{"permission":{"edit":"allow","bash":{"git push*":"deny"}}},
                        "wide":{"permission":{"*":"allow","bash":{"git push*":"deny"}}},
                        "plain":{"model":"m"}}})
    );
}

#[test]
fn an_unknown_level_is_rejected() {
    for level in ["", "Allow", "prompt"] {
        assert!(permissions(None, level, &[]).is_err(), "{level:?}");
    }
}
