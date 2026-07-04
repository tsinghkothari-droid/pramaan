//! Phase 32.5 policy fixture bundles.
//!
//! Five deterministic fixture bundles (receipts + manifest, built with the
//! same `Receipt::synthetic` + `build_manifest` helpers the smoke tests use;
//! see `policy_support/mod.rs`) drive the default built-in policy through
//! `evaluate_policy` and the `pramaan policy explain` CLI:
//!
//! - PASS: clean required stages, no residual risk.
//! - WARN: residual risk above the warning threshold (any residual risk).
//! - FAIL: an oracle-integrity hard-gate failure while every other stage passes.
//! - WAIVER: a reviewer override (`approved_despite_risk`) recorded on a
//!   receipt; recorded evidence must never upgrade the policy decision.
//! - SECURITY ESCALATION: R-039/R-093 residual risks that warn under the
//!   default profile and hard-fail under `security-sensitive`.
//!
//! Fail-closed assertions: skipped or missing stages must never produce
//! `passed`, and the FAIL fixture must fail even though all of its other
//! stages pass.

mod policy_support;

use std::fs;

use policy_support::{
    fail_fixture_receipts, fixture_receipt, pass_fixture_receipts, policy_explain,
    security_fixture_receipts, stage_evidence, waiver_fixture_receipts, warn_fixture_receipts,
    write_fixture_bundle,
};
use pramaan_core::{
    default_policy_profile, evaluate_policy, policy_profile_by_id, PolicyOutcome, StageStatus,
};

#[test]
fn pass_fixture_bundle_passes_default_policy() {
    let (bundle, manifest) = write_fixture_bundle("pass", &pass_fixture_receipts());
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));

    assert_eq!(evaluation.outcome, PolicyOutcome::Passed);
    assert_eq!(evaluation.decision.decision, "passed");
    assert!(evaluation.decision.hard_failures.is_empty());
    assert!(evaluation.decision.warnings.is_empty());
    assert!(evaluation.decision.waived.is_empty());

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("policy: pramaan-private-preview-v0"));
    assert!(stdout.contains("decision: passed"));
}

#[test]
fn warn_fixture_bundle_warns_on_residual_risk() {
    let (bundle, manifest) = write_fixture_bundle("warn", &warn_fixture_receipts());
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));

    assert_eq!(evaluation.outcome, PolicyOutcome::Warning);
    assert_eq!(evaluation.decision.decision, "warning");
    assert!(evaluation.decision.hard_failures.is_empty());
    assert!(evaluation
        .decision
        .warnings
        .contains(&"residual_risk:claim_scope:R-090".to_string()));

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("decision: warning"));
    assert!(stdout.contains("- residual_risk:claim_scope:R-090"));
}

#[test]
fn fail_fixture_bundle_fails_hard_gate_even_when_all_other_stages_pass() {
    let (bundle, manifest) = write_fixture_bundle("fail", &fail_fixture_receipts());

    for stage in &manifest.stages {
        if stage.id != "oracle_integrity" {
            assert_eq!(
                stage.status, "passed",
                "FAIL fixture must isolate the failure to oracle_integrity"
            );
        }
    }

    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));
    assert_eq!(evaluation.outcome, PolicyOutcome::Failed);
    assert_eq!(evaluation.decision.decision, "failed");
    assert!(evaluation
        .decision
        .hard_failures
        .contains(&"stage_status:oracle_integrity:failed".to_string()));

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("decision: failed"));
    assert!(stdout.contains("- stage_status:oracle_integrity:failed"));
}

#[test]
fn waiver_fixture_records_override_without_masking_the_warning() {
    let (bundle, manifest) = write_fixture_bundle("waiver", &waiver_fixture_receipts());

    // The waiver is present in the persisted receipt as reviewer evidence.
    let receipt_path = bundle.join("receipts").join("claim-scope.receipt.json");
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read waiver receipt"))
            .expect("waiver receipt JSON");
    assert_eq!(
        receipt["reviewer_override"]["decision"],
        "approved_despite_risk"
    );
    assert_eq!(receipt["reviewer_override"]["accepted_risk_ids"][0], "R-090");

    // Fail closed: only humans accept risk. A recorded override must never
    // upgrade the policy decision — the residual-risk warning stays visible
    // and nothing is auto-waived by the deterministic gate.
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));
    assert_eq!(evaluation.outcome, PolicyOutcome::Warning);
    assert_eq!(evaluation.decision.decision, "warning");
    assert!(evaluation
        .decision
        .warnings
        .contains(&"residual_risk:claim_scope:R-090".to_string()));
    assert!(evaluation.decision.waived.is_empty());

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("decision: warning"));
    assert!(stdout.contains("- residual_risk:claim_scope:R-090"));
}

#[test]
fn security_fixture_escalates_from_warning_to_failed_under_security_profile() {
    let (bundle, manifest) = write_fixture_bundle("security", &security_fixture_receipts());
    let evidence = stage_evidence(&manifest);

    // Default profile: security-classified residual risks stay warnings.
    let default_evaluation = evaluate_policy(&default_policy_profile(), &evidence);
    assert_eq!(default_evaluation.outcome, PolicyOutcome::Warning);
    assert!(default_evaluation.decision.hard_failures.is_empty());
    assert!(default_evaluation
        .decision
        .warnings
        .contains(&"residual_risk:claim_scope:R-093".to_string()));
    assert!(default_evaluation
        .decision
        .warnings
        .contains(&"residual_risk:static_checks:R-039".to_string()));

    // security-sensitive profile: the same evidence escalates to hard failures.
    let profile = policy_profile_by_id("security-sensitive").expect("security profile");
    let escalated = evaluate_policy(&profile, &evidence);
    assert_eq!(escalated.outcome, PolicyOutcome::Failed);
    assert!(escalated
        .decision
        .hard_failures
        .contains(&"hard_gate_risk:claim_scope:R-093".to_string()));
    assert!(escalated
        .decision
        .hard_failures
        .contains(&"hard_gate_risk:static_checks:R-039".to_string()));

    let stdout = policy_explain(&bundle, Some("security-sensitive"));
    assert!(stdout.contains("policy: pramaan-security-sensitive-v0"));
    assert!(stdout.contains("decision: failed"));
    assert!(stdout.contains("- hard_gate_risk:claim_scope:R-093"));
    assert!(stdout.contains("- hard_gate_risk:static_checks:R-039"));
}

#[test]
fn skipped_required_stage_never_passes() {
    let receipts = vec![
        fixture_receipt("claim_scope", StageStatus::Passed, vec!["R-003"], vec![], vec![]),
        fixture_receipt("sandbox_setup", StageStatus::Skipped, vec![], vec![], vec![]),
    ];
    let (bundle, manifest) = write_fixture_bundle("skipped-required", &receipts);
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));

    assert_eq!(evaluation.outcome, PolicyOutcome::Failed);
    assert!(evaluation
        .decision
        .hard_failures
        .contains(&"required_stage_incomplete:sandbox_setup:skipped".to_string()));

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("decision: failed"));
}

#[test]
fn missing_required_stage_never_passes() {
    let receipts = vec![fixture_receipt(
        "claim_scope",
        StageStatus::Passed,
        vec!["R-003"],
        vec![],
        vec![],
    )];
    let (bundle, manifest) = write_fixture_bundle("missing-required", &receipts);
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));

    assert_eq!(evaluation.outcome, PolicyOutcome::Failed);
    assert!(evaluation
        .decision
        .hard_failures
        .contains(&"missing_required_stage:sandbox_setup".to_string()));

    let stdout = policy_explain(&bundle, None);
    assert!(stdout.contains("decision: failed"));
    assert!(stdout.contains("- missing_required_stage:sandbox_setup"));
}

#[test]
fn skipped_optional_stage_never_passes() {
    let mut receipts = pass_fixture_receipts();
    receipts.push(fixture_receipt(
        "static_checks",
        StageStatus::Skipped,
        vec![],
        vec![],
        vec![],
    ));
    let (_bundle, manifest) = write_fixture_bundle("skipped-optional", &receipts);
    let evaluation = evaluate_policy(&default_policy_profile(), &stage_evidence(&manifest));

    assert_ne!(
        evaluation.outcome,
        PolicyOutcome::Passed,
        "a skipped stage must never look like a pass"
    );
    assert_eq!(evaluation.outcome, PolicyOutcome::Warning);
    assert!(evaluation
        .decision
        .warnings
        .contains(&"stage_incomplete:static_checks:skipped".to_string()));
}
