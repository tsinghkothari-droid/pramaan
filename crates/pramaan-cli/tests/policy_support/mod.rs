//! Shared Phase 32.5 policy fixture support.
//!
//! Builds the five deterministic policy fixture bundles (receipts + manifest,
//! using the same `Receipt::synthetic` + `build_manifest` helpers the smoke
//! tests use) consumed by both `policy_fixtures.rs` and `policy_parity.rs`.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pramaan_bundle::{build_manifest, write_manifest, BundleBuildOptions, BundleManifest};
use pramaan_core::{
    risks, OverrideDecision, PolicyStageEvidence, Receipt, ReceiptSummary, ReviewerOverride,
    RiskRefs, StageStatus,
};

pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf()
}

pub fn fixture_receipt(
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
pub fn write_fixture_bundle(name: &str, receipts: &[Receipt]) -> (PathBuf, BundleManifest) {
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
pub fn stage_evidence(manifest: &BundleManifest) -> Vec<PolicyStageEvidence> {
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

pub fn policy_explain(bundle: &Path, profile: Option<&str>) -> String {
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
