//! Phase 32.5 policy fixture bundles.
//!
//! Five deterministic fixture bundles (receipts + manifest, built with the
//! same `Receipt::synthetic` + `build_manifest` helpers the smoke tests use)
//! drive the default built-in policy through `evaluate_policy` and the
//! `pramaan policy explain` CLI:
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

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pramaan_bundle::{build_manifest, write_manifest, BundleBuildOptions, BundleManifest};
use pramaan_core::{
    default_policy_profile, evaluate_policy, policy_profile_by_id, risks, OverrideDecision,
    PolicyOutcome, PolicyStageEvidence, Receipt, ReceiptSummary, ReviewerOverride, RiskRefs,
    StageStatus,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn fixture_receipt(
    stage: &str,
    status: StageStatus,
    mitigated: Vec<&str>,
    residual: Vec<&str>,
    not_applicable: Vec<&str>,
) -> Receipt {
    Receipt::synthetic(
        stage,
        status,
        "base",
        "head",
        vec![],
        vec![],
        ReceiptSummary {
            title: format!("Policy fixture stage {stage}"),
            details: format!("Deterministic Phase 32.5 policy fixture receipt for {stage}."),
        },
        RiskRefs {
            mitigated: mitigated.into_iter().map(str::to_string).collect(),
            residual: residual.into_iter().map(str::to_string).collect(),
            not_applicable: not_applicable.into_iter().map(str::to_string).collect(),
        },
    )
}

/// Writes a fixture bundle (receipts + manifest) under `target/` and returns
/// its root plus the built manifest.
fn write_fixture_bundle(name: &str, receipts: &[Receipt]) -> (PathBuf, BundleManifest) {
    let out = workspace_root()
        .join("target")
        .join("pramaan-policy-fixture-tests")
        .join(format!("{}-{name}", std::process::id()));
    if out.exists() {
        fs::remove_dir_all(&out).expect("clean fixture bundle output");
    }
    fs::create_dir_all(out.join("receipts")).expect("create fixture receipts dir");
    for receipt in receipts {
        let path = out
            .join("receipts")
            .join(format!("{}.receipt.json", receipt.stage.replace('_', "-")));
        fs::write(
            path,
            serde_json::to_vec_pretty(receipt).expect("serialize fixture receipt"),
        )
        .expect("write fixture receipt");
    }
    let manifest = build_manifest(
        &out,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build fixture manifest");
    write_manifest(&out, &manifest).expect("write fixture manifest");
    (out, manifest)
}

/// Mirrors the CLI's manifest-to-policy-evidence mapping so library-level
/// assertions evaluate exactly what `pramaan policy explain` evaluates.
fn stage_evidence(manifest: &BundleManifest) -> Vec<PolicyStageEvidence> {
    manifest
        .stages
        .iter()
        .map(|stage| PolicyStageEvidence {
            id: stage.id.clone(),
            status: stage.status.clone(),
            residual_risks: stage.residual_risks.clone(),
            not_applicable_risks: stage.not_applicable_risks.clone(),
            stage_budget: stage.stage_budget.clone(),
        })
        .collect()
}

fn policy_explain(bundle: &Path, profile: Option<&str>) -> String {
    let bundle_arg = bundle.to_str().expect("utf-8 bundle path");
    let mut args = vec!["policy", "explain", bundle_arg];
    if let Some(profile) = profile {
        args.extend(["--profile", profile]);
    }
    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(workspace_root())
        .args(args)
        .output()
        .expect("run pramaan policy explain");
    assert!(
        output.status.success(),
        "policy explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn pass_fixture_receipts() -> Vec<Receipt> {
    vec![
        fixture_receipt("claim_scope", StageStatus::Passed, vec!["R-003"], vec![], vec![]),
        fixture_receipt("sandbox_setup", StageStatus::Passed, vec!["R-021"], vec![], vec![]),
    ]
}

pub fn warn_fixture_receipts() -> Vec<Receipt> {
    vec![
        fixture_receipt(
            "claim_scope",
            StageStatus::Passed,
            vec!["R-003"],
            vec!["R-090"],
            vec![],
        ),
        fixture_receipt("sandbox_setup", StageStatus::Passed, vec!["R-021"], vec![], vec![]),
    ]
}

pub fn fail_fixture_receipts() -> Vec<Receipt> {
    vec![
        fixture_receipt("claim_scope", StageStatus::Passed, vec!["R-003"], vec![], vec![]),
        fixture_receipt("sandbox_setup", StageStatus::Passed, vec!["R-021"], vec![], vec![]),
        fixture_receipt("static_checks", StageStatus::Passed, vec!["R-031"], vec![], vec![]),
        fixture_receipt(
            "oracle_integrity",
            StageStatus::Failed,
            vec![],
            vec!["R-011", "R-014"],
            vec![],
        ),
    ]
}

pub fn waiver_fixture_receipts() -> Vec<Receipt> {
    let mut receipts = warn_fixture_receipts();
    receipts[0].reviewer_override = Some(ReviewerOverride {
        decision: OverrideDecision::ApprovedDespiteRisk,
        accepted_risk_ids: vec!["R-090".to_string()],
        reviewer_identity_source: "github:fixture/reviewer".to_string(),
        timestamp: "2026-07-05T00:00:00Z".to_string(),
        reason: "Fixture waiver: reviewer accepted the residual bundle-integrity risk."
            .to_string(),
        linked_outcome: Some("merged".to_string()),
        update_calibration: false,
    });
    receipts
}

pub fn security_fixture_receipts() -> Vec<Receipt> {
    vec![
        fixture_receipt(
            "claim_scope",
            StageStatus::Passed,
            vec!["R-003"],
            vec![risks::AGENTIC_WORKFLOW_INJECTION],
            vec![],
        ),
        fixture_receipt("sandbox_setup", StageStatus::Passed, vec!["R-021"], vec![], vec![]),
        fixture_receipt(
            "static_checks",
            StageStatus::Passed,
            vec![],
            vec![risks::STATIC_CHECK_SECURITY_SENSITIVE],
            vec![],
        ),
        fixture_receipt("oracle_integrity", StageStatus::Passed, vec!["R-011"], vec![], vec![]),
    ]
}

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
