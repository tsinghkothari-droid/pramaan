//! Phase 32.5 parity tests between the built-in Rust policy behavior and the
//! exported policy artifacts (`policy/*.json` profile fixtures and the
//! `pramaan export rego` starter policy).
//!
//! The Rust built-ins are the v0.1 ground truth (`docs/policy.md`); these
//! tests fail whenever an exported artifact drifts from what the Rust gate
//! actually enforces.

mod policy_support;

use std::fs;

use policy_support::workspace_root;
use pramaan_core::{builtin_policy_profiles, PolicyProfile};

/// Every exported `policy/<id>.json` fixture must deserialize to exactly the
/// same profile the Rust builtin constructs — same gates, same thresholds,
/// same order. This is the drift gate that caught `security-sensitive.json`
/// and `fintech-strict.json` missing the R-094/R-095 hard gates the Rust
/// profiles (and `docs/policy.md`) promise.
#[test]
fn exported_policy_json_fixtures_match_builtin_rust_profiles() {
    let profiles = builtin_policy_profiles();
    assert_eq!(profiles.len(), 5, "expected the five built-in profiles");

    for profile in profiles {
        let file_stem = profile
            .policy_id
            .strip_prefix("pramaan-")
            .and_then(|rest| rest.strip_suffix("-v0"))
            .unwrap_or_else(|| panic!("unexpected policy id shape {}", profile.policy_id));
        let path = workspace_root()
            .join("policy")
            .join(format!("{file_stem}.json"));
        let exported: PolicyProfile = serde_json::from_slice(
            &fs::read(&path).unwrap_or_else(|error| {
                panic!("reading exported profile {}: {error}", path.display())
            }),
        )
        .unwrap_or_else(|error| panic!("parsing exported profile {}: {error}", path.display()));

        assert_eq!(
            exported, profile,
            "policy/{file_stem}.json diverges from the Rust builtin profile {}",
            profile.policy_id
        );
    }
}
