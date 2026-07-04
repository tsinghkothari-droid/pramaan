//! Phase 32.5 parity tests between the built-in Rust policy behavior and the
//! exported policy artifacts (`policy/*.json` profile fixtures and the
//! `pramaan export rego` starter policy).
//!
//! The Rust built-ins are the v0.1 ground truth (`docs/policy.md`); these
//! tests fail whenever an exported artifact drifts from what the Rust gate
//! actually enforces.

mod policy_support;

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use policy_support::{
    fail_fixture_receipts, fixture_receipt, pass_fixture_receipts, security_fixture_receipts,
    stage_evidence, waiver_fixture_receipts, warn_fixture_receipts, workspace_root,
    write_fixture_bundle,
};
use pramaan_bundle::BundleManifest;
use pramaan_core::{
    builtin_policy_profiles, default_policy_profile, evaluate_policy, PolicyProfile, Receipt,
    StageStatus,
};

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

/// Runs `pramaan export rego` and returns the exported policy text.
fn export_rego() -> String {
    let out_dir = workspace_root()
        .join("target")
        .join("pramaan-policy-fixture-tests")
        .join(format!("{}-rego", std::process::id()));
    fs::create_dir_all(&out_dir).expect("create rego export dir");
    let rego_path = out_dir.join("pramaan-default.rego");
    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(workspace_root())
        .args([
            "export",
            "rego",
            "--out",
            rego_path.to_str().expect("utf-8 rego path"),
        ])
        .output()
        .expect("run pramaan export rego");
    assert!(
        output.status.success(),
        "rego export failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    fs::read_to_string(&rego_path).expect("read exported rego")
}

/// Extracts a Rego set literal (`name := {"a", "b"}`) from the exported text.
fn parse_rego_set(rego: &str, name: &str) -> BTreeSet<String> {
    let prefix = format!("{name} := {{");
    let line = rego
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("exported rego is missing the `{name}` set"));
    let inner = line
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or_else(|| panic!("exported rego `{name}` set is not a single-line literal"));
    inner
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Rule-shape markers the structural interpreter below depends on. If any of
/// these disappear from the export, set parity alone would be meaningless.
const REGO_RULE_MARKERS: [&str; 8] = [
    "hard_statuses[stage.status]",
    "not stage_ids[required]",
    "required_stages[stage.id]",
    "stage.stage_budget.exhausted",
    "count(stage.residual_risks) > 0",
    "count(stage.not_applicable_risks) > 0",
    "stage.stage_budget.partial_evidence",
    "warning_statuses[stage.status]",
];

/// Interprets the exported gate sets with the exact rule shapes asserted via
/// `REGO_RULE_MARKERS`. This is structural parity — no OPA runtime is
/// involved, so it proves the exported artifact encodes the same gates and
/// thresholds, not that an OPA deployment evaluates them.
fn rego_structural_decision(rego: &str, manifest: &BundleManifest) -> String {
    for marker in REGO_RULE_MARKERS {
        assert!(
            rego.contains(marker),
            "exported rego lost the gate rule containing `{marker}`"
        );
    }
    let hard_statuses = parse_rego_set(rego, "hard_statuses");
    let required_stages = parse_rego_set(rego, "required_stages");
    let warning_statuses = parse_rego_set(rego, "warning_statuses");

    let stage_ids = manifest
        .stages
        .iter()
        .map(|stage| stage.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut hard_failure = required_stages
        .iter()
        .any(|required| !stage_ids.contains(required.as_str()));
    let mut warning = false;
    for stage in &manifest.stages {
        if hard_statuses.contains(&stage.status) {
            hard_failure = true;
        }
        if required_stages.contains(&stage.id) && warning_statuses.contains(&stage.status) {
            hard_failure = true;
        }
        if let Some(budget) = &stage.stage_budget {
            if budget.exhausted {
                hard_failure = true;
            } else if budget.partial_evidence {
                warning = true;
            }
        }
        if !stage.residual_risks.is_empty() || !stage.not_applicable_risks.is_empty() {
            warning = true;
        }
        if !required_stages.contains(&stage.id) && warning_statuses.contains(&stage.status) {
            warning = true;
        }
    }
    if hard_failure {
        "failed"
    } else if warning {
        "warning"
    } else {
        "passed"
    }
    .to_string()
}

#[test]
fn exported_rego_encodes_default_profile_gates() {
    let rego = export_rego();
    let profile = default_policy_profile();

    let as_set = |items: &[String]| items.iter().cloned().collect::<BTreeSet<_>>();
    assert_eq!(
        parse_rego_set(&rego, "hard_statuses"),
        as_set(&profile.hard_gate_statuses),
        "exported rego hard statuses diverge from the Rust default profile"
    );
    assert_eq!(
        parse_rego_set(&rego, "required_stages"),
        as_set(&profile.required_stages),
        "exported rego required stages diverge from the Rust default profile"
    );
    assert_eq!(
        parse_rego_set(&rego, "warning_statuses"),
        as_set(&profile.warning_statuses),
        "exported rego warning statuses diverge from the Rust default profile"
    );

    // Decision vocabulary parity with PolicyOutcome::as_str().
    assert!(rego.contains(r#"default decision := "passed""#));
    assert!(rego.contains(r#"decision := "failed" if hard_failure"#));
    assert!(rego.contains(r#"decision := "warning" if"#));

    for marker in REGO_RULE_MARKERS {
        assert!(
            rego.contains(marker),
            "exported rego is missing the gate rule containing `{marker}`"
        );
    }
}

#[test]
fn exported_rego_structurally_matches_rust_decisions_for_all_five_fixtures() {
    let rego = export_rego();
    let profile = default_policy_profile();
    let cases: Vec<(&str, Vec<Receipt>)> = vec![
        ("parity-pass", pass_fixture_receipts()),
        ("parity-warn", warn_fixture_receipts()),
        ("parity-fail", fail_fixture_receipts()),
        ("parity-waiver", waiver_fixture_receipts()),
        ("parity-security", security_fixture_receipts()),
    ];

    for (name, receipts) in cases {
        let (_bundle, manifest) = write_fixture_bundle(name, &receipts);
        let rust = evaluate_policy(&profile, &stage_evidence(&manifest));
        let exported = rego_structural_decision(&rego, &manifest);
        assert_eq!(
            rust.decision.decision, exported,
            "Rust default policy and exported rego diverge on fixture `{name}`"
        );
    }
}

/// Evaluates the exported Rego with a real Rego v1 interpreter (regorus) and
/// returns the `decision` value for a manifest used as input. Unlike the
/// structural checks above, this catches parse errors, deleted rules, and
/// semantic drift — a `package pramaan.default` reserved-keyword parse error
/// once shipped past the structural tests, which is why this exists.
fn rego_interpreter_decision(rego: &str, manifest: &BundleManifest) -> String {
    let mut engine = regorus::Engine::new();
    engine
        .add_policy("pramaan-default.rego".to_string(), rego.to_string())
        .expect("exported rego must parse in a real Rego v1 interpreter");
    let input = serde_json::to_string(manifest).expect("serialize manifest for rego input");
    engine.set_input(regorus::Value::from_json_str(&input).expect("manifest json to rego value"));
    let value = engine
        .eval_rule("data.pramaan.default_policy.decision".to_string())
        .expect("evaluate exported rego decision");
    value
        .as_string()
        .expect("rego decision must be a string")
        .to_string()
}

#[test]
fn exported_rego_evaluates_in_a_real_interpreter_matching_rust() {
    let rego = export_rego();
    let profile = default_policy_profile();

    let skipped_required = vec![
        fixture_receipt("claim_scope", StageStatus::Passed, vec!["R-003"], vec![], vec![]),
        fixture_receipt("sandbox_setup", StageStatus::Skipped, vec![], vec![], vec![]),
    ];
    let missing_required = vec![fixture_receipt(
        "claim_scope",
        StageStatus::Passed,
        vec!["R-003"],
        vec![],
        vec![],
    )];
    let cases: Vec<(&str, Vec<Receipt>)> = vec![
        ("interp-pass", pass_fixture_receipts()),
        ("interp-warn", warn_fixture_receipts()),
        ("interp-fail", fail_fixture_receipts()),
        ("interp-waiver", waiver_fixture_receipts()),
        ("interp-security", security_fixture_receipts()),
        ("interp-skipped-required", skipped_required),
        ("interp-missing-required", missing_required),
    ];

    for (name, receipts) in cases {
        let (_bundle, manifest) = write_fixture_bundle(name, &receipts);
        let rust = evaluate_policy(&profile, &stage_evidence(&manifest));
        let interpreted = rego_interpreter_decision(&rego, &manifest);
        assert_eq!(
            rust.decision.decision, interpreted,
            "real Rego interpreter and Rust default policy diverge on fixture `{name}`"
        );
    }
}

#[test]
fn exported_rego_stays_fail_closed_for_skipped_and_missing_stages() {
    let rego = export_rego();
    let profile = default_policy_profile();

    let skipped_required = vec![
        fixture_receipt("claim_scope", StageStatus::Passed, vec!["R-003"], vec![], vec![]),
        fixture_receipt("sandbox_setup", StageStatus::Skipped, vec![], vec![], vec![]),
    ];
    let missing_required = vec![fixture_receipt(
        "claim_scope",
        StageStatus::Passed,
        vec!["R-003"],
        vec![],
        vec![],
    )];
    let mut skipped_optional = pass_fixture_receipts();
    skipped_optional.push(fixture_receipt(
        "static_checks",
        StageStatus::Skipped,
        vec![],
        vec![],
        vec![],
    ));

    let cases: Vec<(&str, Vec<Receipt>)> = vec![
        ("parity-skipped-required", skipped_required),
        ("parity-missing-required", missing_required),
        ("parity-skipped-optional", skipped_optional),
    ];
    for (name, receipts) in cases {
        let (_bundle, manifest) = write_fixture_bundle(name, &receipts);
        let rust = evaluate_policy(&profile, &stage_evidence(&manifest));
        let exported = rego_structural_decision(&rego, &manifest);
        assert_eq!(
            rust.decision.decision, exported,
            "Rust default policy and exported rego diverge on fixture `{name}`"
        );
        assert_ne!(
            exported, "passed",
            "exported rego must stay fail-closed for fixture `{name}`"
        );
    }
}
