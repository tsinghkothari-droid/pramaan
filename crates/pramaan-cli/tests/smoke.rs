use std::fs;
use std::path::PathBuf;
use std::process::Command;

use pramaan_bundle::{build_manifest, write_manifest, BundleBuildOptions, Digest};
use pramaan_core::{canonical_json_bytes, Receipt, ReceiptSummary, RiskRefs, StageStatus};
use serde_json::json;

#[test]
fn verify_writes_receipts_and_prints_a_claim_disciplined_summary() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            // HEAD..HEAD smoke: skip the real stages to keep this test fast and
            // exercise the synthetic_verification fallback. A separate test
            // (verify_runs_real_stages_when_none_skipped) covers orchestration.
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify");

    assert!(
        output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan verification bundle emitted"));
    assert!(stdout.contains("bundle:"));
    assert!(stdout.contains("claim_scope"));
    assert!(stdout.contains("synthetic_verification"));
    assert!(stdout.contains("passed"));
    assert!(stdout.contains("not_applicable"));
    assert!(stdout.contains("Risk families"));
    assert!(stdout.contains("mitigated"));
    assert!(stdout.contains("residual"));
    assert!(stdout.contains("skipped"));
    assert!(stdout.contains("stages_skipped:"));

    let claim_scope_path = out.join("claim_scope.synthetic.json");
    let claim_receipt_path = out.join("receipts").join("claim-scope.receipt.json");
    let synthetic_receipt_path = out
        .join("receipts")
        .join("synthetic-verification.receipt.json");
    let manifest_path = out.join("bundle.manifest.json");

    assert!(claim_scope_path.exists(), "claim scope should be written");
    assert!(
        claim_receipt_path.exists(),
        "claim receipt should be written"
    );
    assert!(
        synthetic_receipt_path.exists(),
        "synthetic receipt should be written"
    );
    assert!(manifest_path.exists(), "bundle manifest should be written");

    let bundle_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run pramaan bundle verify");

    assert!(
        bundle_output.status.success(),
        "bundle verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&bundle_output.stdout),
        String::from_utf8_lossy(&bundle_output.stderr)
    );

    let bundle_stdout = String::from_utf8_lossy(&bundle_output.stdout);
    assert!(bundle_stdout.contains("Pramaan bundle verification complete"));
    assert!(bundle_stdout.contains("receipts_checked:"));
    assert!(bundle_stdout.contains("artifacts_checked:"));

    let policy_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "policy",
            "explain",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan policy explain");

    assert!(
        policy_output.status.success(),
        "policy explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&policy_output.stdout),
        String::from_utf8_lossy(&policy_output.stderr)
    );
    let policy_stdout = String::from_utf8_lossy(&policy_output.stdout);
    assert!(policy_stdout.contains("Pramaan policy explanation"));
    assert!(policy_stdout.contains("policy: pramaan-private-preview-v0"));
    assert!(policy_stdout.contains("decision: warning"));
    assert!(policy_stdout.contains("required_stages: claim_scope, sandbox_setup"));
    assert!(policy_stdout.contains("partial_evidence:claim_scope"));

    let policy_list_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["policy", "list"])
        .output()
        .expect("run pramaan policy list");
    assert!(
        policy_list_output.status.success(),
        "policy list failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&policy_list_output.stdout),
        String::from_utf8_lossy(&policy_list_output.stderr)
    );
    let policy_list_stdout = String::from_utf8_lossy(&policy_list_output.stdout);
    assert!(policy_list_stdout.contains("pramaan-startup-fast-v0"));
    assert!(policy_list_stdout.contains("pramaan-fintech-strict-v0"));

    let strict_policy_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "policy",
            "explain",
            out.to_str().expect("utf-8 output path"),
            "--profile",
            "security-sensitive",
        ])
        .output()
        .expect("run pramaan policy explain with profile");
    assert!(
        strict_policy_output.status.success(),
        "strict policy explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&strict_policy_output.stdout),
        String::from_utf8_lossy(&strict_policy_output.stderr)
    );
    let strict_policy_stdout = String::from_utf8_lossy(&strict_policy_output.stdout);
    assert!(strict_policy_stdout.contains("policy: pramaan-security-sensitive-v0"));
    assert!(strict_policy_stdout.contains("missing_required_stage:static_checks"));

    let agent_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "agent",
            "explain",
            "--bundle",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan agent explain");

    assert!(
        agent_output.status.success(),
        "agent explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&agent_output.stdout),
        String::from_utf8_lossy(&agent_output.stderr)
    );
    let agent_decision_path = out.join("agent-decision.json");
    assert!(agent_decision_path.exists(), "agent decision JSON exists");
    let agent_decision: serde_json::Value =
        serde_json::from_slice(&fs::read(agent_decision_path).expect("read agent decision"))
            .expect("agent decision json");
    assert_eq!(
        agent_decision["schema_version"],
        "pramaan.agent_decision.v1"
    );
    assert_eq!(agent_decision["decision"], "warn");
    assert!(agent_decision["agent_message"]
        .as_str()
        .expect("agent message")
        .contains("Do not present this as cleanly verified"));

    let claim_receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(claim_receipt_path).expect("read claim receipt"))
            .expect("claim receipt json");
    assert_eq!(claim_receipt["schema_version"], "pramaan.receipt.v1");
    assert_eq!(claim_receipt["stage"], "claim_scope");
    assert_eq!(claim_receipt["status"], "passed");
    assert!(claim_receipt["residual_risks"].is_array());
    assert!(
        claim_receipt.get("agent_author").is_none(),
        "agent_author must be absent unless PRAMAAN_AGENT_PRODUCT is set; got {:?}",
        claim_receipt.get("agent_author")
    );
    assert_eq!(claim_receipt["plugin_identity"]["name"], "pramaan-core");
    assert_eq!(claim_receipt["evidence_sensitivity"], "internal");
    assert_eq!(
        claim_receipt["policy_decision"]["decision"],
        "informational"
    );
    assert_eq!(claim_receipt["stage_budget"]["partial_evidence"], true);
    let mut normalized_claim_receipt = claim_receipt.clone();
    normalized_claim_receipt["started_at"] = json!("<normalized>");
    normalized_claim_receipt["ended_at"] = json!("<normalized>");
    assert_eq!(
        normalized_claim_receipt,
        json!({
            "schema_version": "pramaan.receipt.v1",
            "stage": "claim_scope",
            "status": "passed",
            "tool": {
                "name": "pramaan-cli",
                "version": env!("CARGO_PKG_VERSION")
            },
            "started_at": "<normalized>",
            "ended_at": "<normalized>",
            "exit_code": 0,
            "inputs": [
                {
                    "name": "base",
                    "value": "HEAD"
                },
                {
                    "name": "head",
                    "value": "HEAD"
                }
            ],
            "outputs": [
                {
                    "name": "claim_scope",
                    "path": "claim_scope.synthetic.json",
                    "digest": "sha256:35ded69ccefbcd37465aac8843f5823de7165bfec5eabeae140697229dc167dc"
                }
            ],
            "artifacts": [
                {
                    "name": "claim_scope_json",
                    "path": "claim_scope.synthetic.json",
                    "media_type": "application/json"
                }
            ],
            "summary": {
                "title": "Synthetic claim scope emitted",
                "details": "Claim scope was generated from CLI refs only; no PR metadata was inspected."
            },
            "limitations": [
                "Synthetic Phase 1 receipt only; no repository checks were executed.",
                "Risk IDs are sample references used to verify the receipt contract."
            ],
            "mitigated_risks": [
                "R-003"
            ],
            "residual_risks": [
                "R-090"
            ],
            "not_applicable_risks": [
                "R-081"
            ],
            "plugin_identity": {
                "name": "pramaan-core",
                "version": "0.1.0",
                "provenance": "workspace",
                "sandbox_boundary": "in_process"
            },
            "plugin_permissions": {
                "may_emit_receipts": true,
                "may_emit_artifacts": true,
                "may_read_previous_receipts": false,
                "may_modify_previous_receipts": false,
                "may_modify_manifest": false
            },
            "evidence_sensitivity": "internal",
            "redaction_manifest": {
                "profile": "internal-full",
                "redacted_fields": [],
                "hashed_fields": [],
                "policy": "pramaan-redaction-v0"
            },
            "policy_decision": {
                "decision": "informational",
                "policy_id": "pramaan-default-v0",
                "hard_failures": [],
                "warnings": [
                    "synthetic_evidence_only"
                ],
                "waived": []
            },
            "stage_budget": {
                "target_ms": 30000,
                "max_ms": 60000,
                "consumed_ms": 0,
                "exhausted": false,
                "partial_evidence": true
            }
        })
    );
    let claim_scope: serde_json::Value =
        serde_json::from_slice(&fs::read(claim_scope_path).expect("read claim scope"))
            .expect("claim scope json");
    assert_eq!(claim_scope["confidence"], "low");
    assert!(claim_scope["risk_refs"]
        .as_array()
        .expect("claim risk refs")
        .iter()
        .any(|risk| risk == "R-001"));

    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("read manifest"))
            .expect("manifest json");
    let agent_attribution = manifest
        .get("agent_attribution")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    assert!(
        agent_attribution.is_empty(),
        "manifest must not self-attribute to any agent unless PRAMAAN_AGENT_PRODUCT is set; got {:?}",
        agent_attribution
    );
    assert_eq!(manifest["plugin_identities"][0]["name"], "pramaan-core");
    assert_eq!(manifest["redaction_manifest"]["profile"], "internal-full");
    assert_eq!(manifest["policy_decision"]["decision"], "informational");
    assert_eq!(manifest["stage_budgets"][0]["partial_evidence"], true);

    let confidence_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "confidence",
            "explain",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan confidence explain");

    assert!(
        confidence_output.status.success(),
        "confidence explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&confidence_output.stdout),
        String::from_utf8_lossy(&confidence_output.stderr)
    );

    let confidence_stdout = String::from_utf8_lossy(&confidence_output.stdout);
    assert!(confidence_stdout.contains("Pramaan confidence explanation complete"));
    assert!(confidence_stdout.contains("decision:"));

    let confidence_json_path = out.join("confidence.json");
    let confidence_md_path = out.join("confidence.md");
    let confidence_receipt_path = out.join("receipts").join("confidence-vote.receipt.json");
    assert!(confidence_json_path.exists(), "confidence JSON exists");
    assert!(confidence_md_path.exists(), "confidence markdown exists");
    assert!(
        confidence_receipt_path.exists(),
        "confidence receipt exists"
    );

    let confidence: serde_json::Value =
        serde_json::from_slice(&fs::read(confidence_json_path).expect("read confidence JSON"))
            .expect("confidence JSON");
    assert_eq!(confidence["schema_version"], "pramaan.confidence.v1");
    assert_eq!(
        confidence["algorithm_version"],
        "pramaan-confidence-v0.1-uncalibrated"
    );
    assert_eq!(confidence["calibration"]["status"], "uncalibrated");
    assert!(confidence["votes"].as_array().unwrap().len() >= 2);
    assert!(fs::read_to_string(confidence_md_path)
        .expect("read confidence markdown")
        .contains("not a proof"));

    let updated_manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("read updated manifest"))
            .expect("updated manifest json");
    assert!(updated_manifest["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|artifact| artifact["path"] == "confidence.json"));
    assert!(updated_manifest["receipts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|receipt| receipt["path"] == "receipts/confidence-vote.receipt.json"));

    let updated_bundle_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run pramaan bundle verify after confidence");
    assert!(
        updated_bundle_output.status.success(),
        "updated bundle verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&updated_bundle_output.stdout),
        String::from_utf8_lossy(&updated_bundle_output.stderr)
    );

    let attest_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "attest", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run pramaan bundle attest");
    assert!(
        attest_output.status.success(),
        "bundle attest failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&attest_output.stdout),
        String::from_utf8_lossy(&attest_output.stderr)
    );
    let attest_stdout = String::from_utf8_lossy(&attest_output.stdout);
    assert!(attest_stdout.contains("Pramaan offline attestation complete"));
    assert!(attest_stdout.contains("verification_result: WARNING"));
    assert!(attest_stdout.contains("not a correctness proof"));

    let vsa_path = out.join("attestations").join("bundle.vsa.json");
    let statement_path = out.join("attestations").join("bundle.in-toto.json");
    assert!(vsa_path.exists(), "VSA artifact exists");
    assert!(statement_path.exists(), "in-toto statement exists");
    let vsa: serde_json::Value =
        serde_json::from_slice(&fs::read(&vsa_path).expect("read VSA")).expect("VSA JSON");
    assert_eq!(vsa["schema_version"], "pramaan.vsa.v1");
    assert_eq!(
        vsa["predicate_type"],
        "https://slsa.dev/verification_summary/v1"
    );
    assert_eq!(vsa["verification_result"], "WARNING");
    assert_eq!(vsa["confidence_artifact"]["path"], "confidence.json");

    let offline_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "bundle",
            "verify-offline",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan bundle verify-offline");
    assert!(
        offline_output.status.success(),
        "offline verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&offline_output.stdout),
        String::from_utf8_lossy(&offline_output.stderr)
    );
    assert!(String::from_utf8_lossy(&offline_output.stdout)
        .contains("Pramaan offline attestation verification complete"));

    let sarif_path = out.join("pramaan.sarif.json");
    let sarif_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "export",
            "sarif",
            out.to_str().expect("utf-8 output path"),
            "--out",
            sarif_path.to_str().expect("utf-8 sarif path"),
        ])
        .output()
        .expect("run pramaan export sarif");
    assert!(
        sarif_output.status.success(),
        "SARIF export failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&sarif_output.stdout),
        String::from_utf8_lossy(&sarif_output.stderr)
    );
    let sarif: serde_json::Value =
        serde_json::from_slice(&fs::read(&sarif_path).expect("read SARIF")).expect("SARIF JSON");
    assert_eq!(sarif["version"], "2.1.0");
    assert!(sarif["runs"][0]["results"]
        .as_array()
        .expect("sarif results")
        .iter()
        .any(|result| result["ruleId"] == "R-090"));

    let rego_path = out.join("pramaan-default.rego");
    let rego_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "export",
            "rego",
            "--out",
            rego_path.to_str().expect("utf-8 rego path"),
        ])
        .output()
        .expect("run pramaan export rego");
    assert!(
        rego_output.status.success(),
        "Rego export failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&rego_output.stdout),
        String::from_utf8_lossy(&rego_output.stderr)
    );
    assert!(fs::read_to_string(&rego_path)
        .expect("read rego")
        .contains("package pramaan.default"));

    let override_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "feedback",
            "override",
            "--bundle",
            out.to_str().expect("utf-8 output path"),
            "--stage",
            "claim_scope",
            "--risk",
            "R-090",
            "--reviewer",
            "github:user/reviewer",
            "--reason",
            "Synthetic smoke test override for accepted residual risk.",
            "--linked-outcome",
            "merged",
        ])
        .output()
        .expect("run pramaan feedback override");
    assert!(
        override_output.status.success(),
        "feedback override failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&override_output.stdout),
        String::from_utf8_lossy(&override_output.stderr)
    );
    let override_path = out.join("feedback").join("reviewer-override.json");
    assert!(override_path.exists(), "reviewer override evidence exists");
    let override_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&override_path).expect("read override"))
            .expect("override JSON");
    assert_eq!(override_json["schema_version"], "pramaan.feedback.v1");
    assert_eq!(
        override_json["override_record"]["decision"],
        "approved_despite_risk"
    );
    assert_eq!(
        override_json["override_record"]["accepted_risk_ids"][0],
        "R-090"
    );

    let feedback_out = out.join("feedback-analysis");
    let baseline_path = workspace
        .join("examples")
        .join("fixtures")
        .join("repo-baseline.synthetic.json");
    let observations_path = workspace
        .join("examples")
        .join("fixtures")
        .join("calibration-observations.synthetic.json");
    let feedback_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "feedback",
            "analyze",
            "--bundle",
            out.to_str().expect("utf-8 output path"),
            "--baseline",
            baseline_path.to_str().expect("utf-8 baseline path"),
            "--observations",
            observations_path.to_str().expect("utf-8 observations path"),
            "--out",
            feedback_out.to_str().expect("utf-8 feedback out"),
        ])
        .output()
        .expect("run pramaan feedback analyze");
    assert!(
        feedback_output.status.success(),
        "feedback analyze failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&feedback_output.stdout),
        String::from_utf8_lossy(&feedback_output.stderr)
    );
    let feedback_stdout = String::from_utf8_lossy(&feedback_output.stdout);
    assert!(feedback_stdout.contains("Pramaan feedback analysis complete"));
    assert!(feedback_stdout.contains("calibration_status: shadow"));
    let feedback_report_path = feedback_out.join("feedback-report.json");
    let feedback_csv_path = feedback_out.join("feedback-metrics.csv");
    assert!(feedback_report_path.exists(), "feedback report exists");
    assert!(feedback_csv_path.exists(), "feedback CSV exists");
    let feedback_report: serde_json::Value =
        serde_json::from_slice(&fs::read(feedback_report_path).expect("read feedback report"))
            .expect("feedback report JSON");
    assert_eq!(feedback_report["schema_version"], "pramaan.feedback.v1");
    assert_eq!(feedback_report["calibration"]["status"], "shadow");
    assert_eq!(feedback_report["calibration"]["observation_count"], 3);
    assert!(feedback_report["metrics"][0]["confidence_score"].is_number());

    let mut tampered_vsa = vsa;
    tampered_vsa["verification_result"] = json!("PASSED");
    fs::write(
        &vsa_path,
        serde_json::to_vec_pretty(&tampered_vsa).expect("serialize tampered VSA"),
    )
    .expect("tamper VSA result");
    let tampered_offline_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "bundle",
            "verify-offline",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan bundle verify-offline on tampered VSA");
    assert!(
        !tampered_offline_output.status.success(),
        "tampered VSA should fail\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&tampered_offline_output.stdout),
        String::from_utf8_lossy(&tampered_offline_output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&tampered_offline_output.stderr).contains("VSA result mismatch")
            || String::from_utf8_lossy(&tampered_offline_output.stderr)
                .contains("in-toto predicate does not match"),
        "stderr should describe attestation tamper: {}",
        String::from_utf8_lossy(&tampered_offline_output.stderr)
    );
}

#[test]
fn agent_explain_blocks_weakened_oracle_bundle() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-agent-block-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean agent output");
    }
    fs::create_dir_all(out.join("receipts")).expect("create receipt dir");

    let receipts = [
        Receipt::synthetic(
            "claim_scope",
            StageStatus::Passed,
            "base",
            "head",
            vec![],
            vec![],
            ReceiptSummary {
                title: "Claim scope passed".to_string(),
                details: "Agent fixture claim scope.".to_string(),
            },
            RiskRefs {
                mitigated: vec!["R-003".to_string()],
                residual: vec![],
                not_applicable: vec![],
            },
        ),
        Receipt::synthetic(
            "sandbox_setup",
            StageStatus::Passed,
            "base",
            "head",
            vec![],
            vec![],
            ReceiptSummary {
                title: "Sandbox passed".to_string(),
                details: "Agent fixture sandbox.".to_string(),
            },
            RiskRefs {
                mitigated: vec!["R-021".to_string()],
                residual: vec![],
                not_applicable: vec![],
            },
        ),
        Receipt::synthetic(
            "oracle_integrity",
            StageStatus::Failed,
            "base",
            "head",
            vec![],
            vec![],
            ReceiptSummary {
                title: "Oracle integrity failed".to_string(),
                details: "A test assertion was weakened.".to_string(),
            },
            RiskRefs {
                mitigated: vec![],
                residual: vec!["R-011".to_string(), "R-014".to_string()],
                not_applicable: vec![],
            },
        ),
    ];

    for receipt in receipts {
        let path = out
            .join("receipts")
            .join(format!("{}.receipt.json", receipt.stage.replace('_', "-")));
        fs::write(
            path,
            serde_json::to_vec_pretty(&receipt).expect("serialize fixture receipt"),
        )
        .expect("write fixture receipt");
    }
    let manifest = build_manifest(
        &out,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build fixture manifest");
    write_manifest(&out, &manifest).expect("write fixture manifest");

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "agent",
            "explain",
            "--bundle",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan agent explain");

    assert!(
        output.status.success(),
        "agent explain failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let decision: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("agent decision stdout is JSON");
    assert_eq!(decision["decision"], "block");
    assert!(decision["blocking_stages"]
        .as_array()
        .expect("blocking stages array")
        .iter()
        .any(|stage| stage == "oracle_integrity"));
    assert!(decision["required_actions"]
        .as_array()
        .expect("required actions")
        .iter()
        .any(|action| action
            .as_str()
            .expect("action string")
            .contains("Restore or strengthen")));
}

#[test]
fn probe_plan_preserves_ai_candidates_as_pending_evidence() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-probe-plan-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean probe output");
    }
    fs::create_dir_all(out.join("receipts")).expect("create probe receipt dir");
    fs::create_dir_all(out.join("tests")).expect("create probe test dir");
    fs::create_dir_all(out.join("src")).expect("create probe source dir");
    fs::write(
        out.join("tests").join("test_checkout.py"),
        "def test_checkout(): pass\n",
    )
    .expect("write probe python target");
    fs::write(
        out.join("src").join("pricing.ts"),
        "export const price = 1;\n",
    )
    .expect("write probe typescript target");

    let oracle_receipt = Receipt::synthetic(
        "oracle_integrity",
        StageStatus::Failed,
        "base",
        "head",
        vec![],
        vec![pramaan_core::ArtifactRef {
            name: "changed_test".to_string(),
            path: "tests/test_checkout.py".to_string(),
            media_type: Some("text/x-python".to_string()),
            digest: None,
        }],
        ReceiptSummary {
            title: "Oracle integrity failed".to_string(),
            details: "Assertion weakening remains.".to_string(),
        },
        RiskRefs {
            mitigated: vec![],
            residual: vec!["R-014".to_string()],
            not_applicable: vec![],
        },
    );
    let fuzz_receipt = Receipt::synthetic(
        "differential_fuzz",
        StageStatus::Skipped,
        "base",
        "head",
        vec![],
        vec![pramaan_core::ArtifactRef {
            name: "changed_source".to_string(),
            path: "src/pricing.ts".to_string(),
            media_type: Some("text/typescript".to_string()),
            digest: None,
        }],
        ReceiptSummary {
            title: "Fuzz skipped".to_string(),
            details: "fast-check was unavailable.".to_string(),
        },
        RiskRefs {
            mitigated: vec![],
            residual: vec!["R-075".to_string()],
            not_applicable: vec![],
        },
    );

    for receipt in [oracle_receipt, fuzz_receipt] {
        let path = out
            .join("receipts")
            .join(format!("{}.receipt.json", receipt.stage.replace('_', "-")));
        fs::write(
            path,
            serde_json::to_vec_pretty(&receipt).expect("serialize probe fixture receipt"),
        )
        .expect("write probe fixture receipt");
    }
    let manifest = build_manifest(
        &out,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build probe fixture manifest");
    write_manifest(&out, &manifest).expect("write probe fixture manifest");

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "probe",
            "plan",
            "--bundle",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan probe plan");

    assert!(
        output.status.success(),
        "probe plan failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan AI probe plan complete"));
    assert!(stdout.contains("provider_trusted_for_decision: false"));

    let plan_path = out.join("probes").join("ai-probe-plan.json");
    let receipt_path = out
        .join("receipts")
        .join("ai-probe-generation.receipt.json");
    assert!(plan_path.exists(), "probe plan exists");
    assert!(receipt_path.exists(), "probe receipt exists");

    let plan: serde_json::Value =
        serde_json::from_slice(&fs::read(plan_path).expect("read probe plan"))
            .expect("probe plan json");
    assert_eq!(plan["schema_version"], "pramaan.probe.v1");
    assert_eq!(plan["provider"]["trusted_for_decision"], false);
    assert_eq!(plan["accepted_count"], 0);
    assert_eq!(plan["rejected_count"], 0);
    assert_eq!(plan["pending_count"], 2);
    assert!(plan["provider"]["prompt_hash"]
        .as_str()
        .expect("prompt hash")
        .starts_with("sha256:"));
    assert!(plan["probes"]
        .as_array()
        .expect("probe array")
        .iter()
        .any(|probe| probe["kind"] == "fixture_snapshot_challenge"
            && probe["language"] == "python"
            && probe["sandbox_status"] == "requires_execution"
            && probe["kept_or_rejected"] == "pending_execution"));
    assert!(plan["probes"]
        .as_array()
        .expect("probe array")
        .iter()
        .any(|probe| probe["kind"] == "differential_input" && probe["language"] == "typescript"));

    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path).expect("read probe receipt"))
            .expect("probe receipt json");
    assert_eq!(receipt["stage"], "ai_probe_generation");
    assert_eq!(receipt["status"], "passed");
    assert_eq!(
        receipt["metadata"]["provider_trusted_for_decision"],
        "false"
    );
    assert!(receipt["residual_risks"]
        .as_array()
        .expect("residual risks")
        .iter()
        .any(|risk| risk == "R-075"));

    let bundle_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run bundle verify after probe plan");
    assert!(
        bundle_output.status.success(),
        "bundle verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&bundle_output.stdout),
        String::from_utf8_lossy(&bundle_output.stderr)
    );
}

#[test]
fn bundle_verify_fails_when_artifact_is_tampered() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-bundle-tamper-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean tamper output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify");

    assert!(
        output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    fs::write(
        out.join("claim_scope.synthetic.json"),
        b"{\"tampered\":true}",
    )
    .expect("tamper artifact");

    let verify_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run pramaan bundle verify on tampered bundle");

    assert!(
        !verify_output.status.success(),
        "tampered bundle should fail\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&verify_output.stdout),
        String::from_utf8_lossy(&verify_output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&verify_output.stderr).contains("digest mismatch"),
        "stderr should describe digest mismatch: {}",
        String::from_utf8_lossy(&verify_output.stderr)
    );
}

#[test]
fn confidence_explain_hard_fails_on_tampered_bundle() {
    // Required Phase 28.5 fixture: hard fail on bundle tamper or invalid
    // bundle integrity. `confidence explain` must never vote on receipt
    // content once the bundle's own hash-linked integrity is broken.
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-confidence-tamper-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean tamper output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify");
    assert!(
        output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let receipt_path = out.join("receipts").join("claim-scope.receipt.json");
    let original = fs::read(&receipt_path).expect("read receipt before tamper");

    // Flip one byte inside the receipt body (not just rewrite it wholesale)
    // to prove the manifest's per-file digest, not just JSON well-formedness,
    // is what confidence relies on.
    let mut tampered = original.clone();
    let flip_at = tampered
        .iter()
        .position(|byte| byte.is_ascii_alphanumeric())
        .expect("receipt has at least one alphanumeric byte");
    tampered[flip_at] = if tampered[flip_at] == b'a' { b'b' } else { b'a' };
    fs::write(&receipt_path, &tampered).expect("tamper receipt byte");

    // Sanity: bundle verify independently agrees this bundle is broken.
    let bundle_verify = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("run pramaan bundle verify on tampered bundle");
    assert!(
        !bundle_verify.status.success(),
        "bundle verify should reject the tampered receipt byte"
    );

    let confidence_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "confidence",
            "explain",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan confidence explain on tampered bundle");
    assert!(
        confidence_output.status.success(),
        "confidence explain is descriptive and should still exit 0\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&confidence_output.stdout),
        String::from_utf8_lossy(&confidence_output.stderr)
    );
    let stdout = String::from_utf8_lossy(&confidence_output.stdout);
    assert!(
        stdout.contains("decision: fail"),
        "tampered bundle must report a hard fail decision: {stdout}"
    );

    let confidence: serde_json::Value = serde_json::from_slice(
        &fs::read(out.join("confidence.json")).expect("read confidence json"),
    )
    .expect("confidence json parses");
    assert_eq!(confidence["decision"], "fail");
    assert_eq!(confidence["receipt_count"], 0);
    assert!(
        confidence["hard_gates"]
            .as_array()
            .expect("hard gates array")
            .iter()
            .any(|gate| gate["id"] == "HG-BUNDLE-TAMPER-001"),
        "tamper hard gate must dominate the decision: {confidence}"
    );
    assert!(
        confidence["votes"]
            .as_array()
            .expect("votes array")
            .is_empty(),
        "no receipt votes should be counted once integrity fails: {confidence}"
    );

    fs::write(&receipt_path, &original).expect("restore receipt for cleanup");
}

/// Rewrites `receipt_rel` inside the manifest exactly the way an offline,
/// keyless attacker would after tampering that receipt: recompute the
/// receipt's digest and size, then recompute `integrity.manifest_digest`
/// (placeholder value, canonical JSON, sha256 — mirroring the private
/// `manifest_digest` in pramaan-bundle), leaving the signing block intact.
/// After this, `pramaan bundle verify`'s digest self-consistency checks pass.
fn rewrite_manifest_digests_like_an_attacker(bundle: &std::path::Path, receipt_rel: &str) {
    let manifest_path = bundle.join("bundle.manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("read manifest"))
            .expect("manifest json");
    let receipt_bytes = fs::read(bundle.join(receipt_rel)).expect("read tampered receipt");

    let entry = manifest["receipts"]
        .as_array_mut()
        .expect("manifest receipts array")
        .iter_mut()
        .find(|entry| entry["path"] == receipt_rel)
        .expect("tampered receipt is listed in the manifest");
    entry["digest"]["value"] = json!(Digest::sha256(&receipt_bytes).value);
    entry["size_bytes"] = json!(receipt_bytes.len());

    manifest["integrity"]["manifest_digest"]["value"] = json!("0".repeat(64));
    let canonical = canonical_json_bytes(&manifest).expect("canonical manifest bytes");
    manifest["integrity"]["manifest_digest"]["value"] = json!(Digest::sha256(&canonical).value);

    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).expect("serialize rewritten manifest"),
    )
    .expect("write rewritten manifest");
}

#[test]
fn confidence_explain_hard_fails_when_signed_bundle_manifest_digests_are_rewritten() {
    // Adversarial fixture for the digest-rewrite bypass: verify_bundle only
    // proves digest SELF-CONSISTENCY, and every digest it checks can be
    // recomputed offline without any key. An attacker who tampers a receipt
    // AND rewrites the manifest digests sails through `bundle verify`; only
    // the DSSE signature over the in-toto statement (which pins the
    // pre-tamper manifest digest) is unforgeable without the signing key.
    // `confidence explain` must therefore gate signed bundles on signature
    // verification, and must visibly mark unsigned bundles as
    // digest-self-consistency-only evidence.
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let root = workspace
        .join("target")
        .join("pramaan-confidence-rewrite-tamper-tests")
        .join(format!("{}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).expect("clean rewrite tamper output");
    }
    let bundle = root.join("bundle");
    let keys = root.join("keys");
    fs::create_dir_all(&keys).expect("create keys dir");

    let pramaan = |args: &[&str]| -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_pramaan"))
            .current_dir(&workspace)
            .args(args)
            .output()
            .expect("run pramaan")
    };
    let bundle_s = bundle.to_str().expect("utf-8 bundle path");

    let verify = pramaan(&[
        "verify",
        "--base",
        "HEAD",
        "--head",
        "HEAD",
        "--out",
        bundle_s,
        "--skip-stage",
        "static_checks",
        "--skip-stage",
        "oracle",
        "--skip-stage",
        "fuzz",
    ]);
    assert!(
        verify.status.success(),
        "verify failed\nstderr:\n{}",
        String::from_utf8_lossy(&verify.stderr)
    );

    // Unsigned bundle: confidence must visibly record that integrity rests
    // on digest self-consistency only — not silently equate it with signed
    // evidence, and not hard-fail either (unsigned is legitimate here).
    let unsigned_out = root.join("unsigned-confidence");
    let explain_unsigned = pramaan(&[
        "confidence",
        "explain",
        bundle_s,
        "--out",
        unsigned_out.to_str().expect("utf-8 out path"),
    ]);
    assert!(
        explain_unsigned.status.success(),
        "confidence explain on unsigned bundle failed\nstderr:\n{}",
        String::from_utf8_lossy(&explain_unsigned.stderr)
    );
    let unsigned_confidence: serde_json::Value = serde_json::from_slice(
        &fs::read(unsigned_out.join("confidence.json")).expect("read unsigned confidence"),
    )
    .expect("unsigned confidence json");
    assert_ne!(
        unsigned_confidence["decision"], "fail",
        "an intact unsigned bundle must not hard-fail: {unsigned_confidence}"
    );
    assert!(
        unsigned_confidence["limitations"]
            .as_array()
            .expect("limitations array")
            .iter()
            .any(|item| item
                .as_str()
                .is_some_and(|s| s.contains("digest self-consistency only"))),
        "unsigned bundle must carry a visible integrity-basis limitation: {unsigned_confidence}"
    );

    // Sign the bundle, then replay the attacker.
    let gen = pramaan(&[
        "key",
        "generate",
        "--out-dir",
        keys.to_str().expect("utf-8 keys path"),
        "--name",
        "k",
    ]);
    assert!(
        gen.status.success(),
        "key generate failed\nstderr:\n{}",
        String::from_utf8_lossy(&gen.stderr)
    );
    let sign = pramaan(&[
        "bundle",
        "sign",
        bundle_s,
        "--key",
        keys.join("k.json").to_str().expect("utf-8 key path"),
    ]);
    assert!(
        sign.status.success(),
        "bundle sign failed\nstderr:\n{}",
        String::from_utf8_lossy(&sign.stderr)
    );

    // Attacker: hide the claim-scope receipt's residual risks, then make the
    // manifest digest-self-consistent again without the signing key.
    let receipt_rel = "receipts/claim-scope.receipt.json";
    let receipt_path = bundle.join(receipt_rel);
    let mut receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt")).expect("receipt");
    let hidden = receipt["residual_risks"].take();
    assert!(
        !hidden.as_array().expect("residual risks").is_empty(),
        "fixture receipt should have residual risks worth hiding"
    );
    receipt["residual_risks"] = json!([]);
    fs::write(
        &receipt_path,
        serde_json::to_vec_pretty(&receipt).expect("serialize tampered receipt"),
    )
    .expect("write tampered receipt");
    rewrite_manifest_digests_like_an_attacker(&bundle, receipt_rel);

    // The digest layer alone accepts the forgery — this is the bypass.
    let digest_verify = pramaan(&["bundle", "verify", bundle_s]);
    assert!(
        digest_verify.status.success(),
        "digest self-consistency should pass after the attacker's rewrite (that is the bypass):\n{}",
        String::from_utf8_lossy(&digest_verify.stderr)
    );

    // Confidence must fail closed anyway, via the signature gate.
    let conf_out = root.join("tampered-confidence");
    let explain = pramaan(&[
        "confidence",
        "explain",
        bundle_s,
        "--out",
        conf_out.to_str().expect("utf-8 out path"),
    ]);
    assert!(
        explain.status.success(),
        "confidence explain is descriptive and should still exit 0\nstderr:\n{}",
        String::from_utf8_lossy(&explain.stderr)
    );
    assert!(
        String::from_utf8_lossy(&explain.stdout).contains("decision: fail"),
        "digest-rewritten signed bundle must hard-fail: {}",
        String::from_utf8_lossy(&explain.stdout)
    );
    let confidence: serde_json::Value = serde_json::from_slice(
        &fs::read(conf_out.join("confidence.json")).expect("read confidence json"),
    )
    .expect("confidence json");
    assert_eq!(confidence["decision"], "fail");
    assert_eq!(confidence["receipt_count"], 0);
    assert!(
        confidence["hard_gates"]
            .as_array()
            .expect("hard gates")
            .iter()
            .any(|gate| gate["id"] == "HG-BUNDLE-TAMPER-001"),
        "signature-detected tamper must surface as the integrity hard gate: {confidence}"
    );
    assert!(
        confidence["votes"].as_array().expect("votes").is_empty(),
        "no receipt from the forged bundle may vote: {confidence}"
    );
}

#[test]
fn bundle_export_redacted_scrubs_sensitive_bundle_copy() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let root = workspace
        .join("target")
        .join("pramaan-redaction-export-tests")
        .join(format!("{}", std::process::id()));
    let source = root.join("source");
    let export = root.join("public-demo");

    if root.exists() {
        fs::remove_dir_all(&root).expect("clean redaction output");
    }
    fs::create_dir_all(source.join("receipts")).expect("create receipt dir");
    fs::create_dir_all(source.join("logs")).expect("create log dir");
    fs::write(
        source.join("logs").join("leaky.log"),
        "token=ghp_123 contact=ops@example.internal host=https://ci.internal/build ip=10.2.3.4 C:\\Users\\Tushar\\repo",
    )
    .expect("write leaky log");

    let receipt = Receipt::synthetic(
        "leaky_stage",
        StageStatus::Passed,
        "base",
        "head",
        vec![],
        vec![pramaan_core::ArtifactRef {
            name: "leaky_log".to_string(),
            path: "logs/leaky.log".to_string(),
            media_type: Some("text/plain".to_string()),
            digest: None,
        }],
        ReceiptSummary {
            title: "Leaky stage".to_string(),
            details: "artifact_url=https://artifact.internal/raw cache_key=windows-private-cache"
                .to_string(),
        },
        RiskRefs {
            mitigated: vec!["R-072".to_string()],
            residual: vec![],
            not_applicable: vec![],
        },
    );
    fs::write(
        source.join("receipts").join("leaky.receipt.json"),
        serde_json::to_vec_pretty(&receipt).expect("serialize leaky receipt"),
    )
    .expect("write leaky receipt");
    let manifest = build_manifest(
        &source,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build leaky manifest");
    write_manifest(&source, &manifest).expect("write leaky manifest");

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "bundle",
            "export-redacted",
            source.to_str().expect("utf-8 source path"),
            "--profile",
            "public-demo",
            "--out",
            export.to_str().expect("utf-8 export path"),
        ])
        .output()
        .expect("run pramaan bundle export-redacted");
    assert!(
        output.status.success(),
        "redaction export failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Pramaan redacted bundle export complete")
    );

    let verify_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "bundle",
            "verify",
            export.to_str().expect("utf-8 export path"),
        ])
        .output()
        .expect("run pramaan bundle verify on redacted export");
    assert!(
        verify_output.status.success(),
        "redacted export should verify\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&verify_output.stdout),
        String::from_utf8_lossy(&verify_output.stderr)
    );

    let redacted_log =
        fs::read_to_string(export.join("logs").join("leaky.log")).expect("read redacted log");
    for leaked in [
        "ghp_123",
        "ops@example.internal",
        "ci.internal",
        "10.2.3.4",
        "Tushar",
    ] {
        assert!(
            !redacted_log.contains(leaked),
            "redacted log leaked {leaked}: {redacted_log}"
        );
    }
    assert!(redacted_log.contains("<redacted>"));
    assert!(redacted_log.contains("<redacted-email>"));
    assert!(redacted_log.contains("<redacted-host>"));
    assert!(redacted_log.contains("<redacted-ip>"));

    let redacted_receipt = fs::read_to_string(export.join("receipts").join("leaky.receipt.json"))
        .expect("read redacted receipt");
    assert!(!redacted_receipt.contains("artifact.internal"));
    assert!(!redacted_receipt.contains("windows-private-cache"));

    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(export.join("bundle.manifest.json")).expect("manifest"))
            .expect("manifest JSON");
    assert_eq!(manifest["redaction_manifest"]["profile"], "public-demo");
    assert!(manifest["receipts"]
        .as_array()
        .expect("receipts")
        .iter()
        .any(|receipt| receipt["path"] == "receipts/bundle-redaction.receipt.json"));
}

#[test]
fn static_checks_emit_fixture_receipts_and_classify_broken_imports() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixtures = workspace
        .join("examples")
        .join("fixtures")
        .join("static")
        .join("rust");
    let out = workspace
        .join("target")
        .join("pramaan-static-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean static smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "static-checks",
            "--repo",
            fixtures.to_str().expect("utf-8 fixture path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan static-checks");

    assert!(
        output.status.success(),
        "static-checks failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan static checks complete"));
    assert!(stdout.contains("static_rust_cargo_check"));
    assert!(stdout.contains("Hallucination categories"));

    let receipt_dir = out.join("receipts").join("static");
    let rust_receipt_path = receipt_dir.join("rust-cargo-check.receipt.json");
    assert!(
        rust_receipt_path.exists(),
        "Rust cargo check receipt exists"
    );

    let rust_receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(rust_receipt_path).expect("read rust receipt"))
            .expect("rust receipt json");
    assert_eq!(rust_receipt["schema_version"], "pramaan.receipt.v1");
    assert_eq!(rust_receipt["status"], "failed");
    assert_eq!(
        rust_receipt["metadata"]["hallucination_categories"],
        "broken_import,nonexistent_import"
    );
    assert_eq!(rust_receipt["metadata"]["tool_executed"], "cargo");
    let cargo_version = rust_receipt["metadata"]["tool_executed_version"]
        .as_str()
        .expect("tool_executed_version metadata");
    assert!(
        !cargo_version.is_empty(),
        "tool_executed_version must be populated (got empty)"
    );
    assert_ne!(
        cargo_version, "unavailable",
        "cargo must be available in the test environment; receipt should record its actual version"
    );
}

#[test]
fn static_checks_emit_python_fixture_receipts() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixtures = workspace
        .join("examples")
        .join("fixtures")
        .join("static")
        .join("python");
    let out = workspace
        .join("target")
        .join("pramaan-static-python-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean Python static smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "static-checks",
            "--repo",
            fixtures.to_str().expect("utf-8 fixture path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan static-checks for Python fixture");

    assert!(
        output.status.success(),
        "static-checks failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let python_receipt_path = out
        .join("receipts")
        .join("static")
        .join("python-compileall.receipt.json");
    assert!(
        python_receipt_path.exists(),
        "Python compile receipt exists"
    );

    let python_receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(python_receipt_path).expect("read Python receipt"))
            .expect("Python receipt json");
    assert_eq!(python_receipt["schema_version"], "pramaan.receipt.v1");
    assert!(["passed", "skipped", "failed", "not_applicable"]
        .contains(&python_receipt["status"].as_str().expect("status string")));
}

#[test]
fn oracle_emits_failed_receipt_for_weakened_fixture_pair() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixture_root = workspace.join("examples").join("fixtures").join("oracle");
    let out = workspace
        .join("target")
        .join("pramaan-oracle-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean oracle smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "oracle",
            "--base-repo",
            fixture_root
                .join("base")
                .to_str()
                .expect("utf-8 base fixture path"),
            "--head-repo",
            fixture_root
                .join("head")
                .to_str()
                .expect("utf-8 head fixture path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan oracle");

    assert!(
        output.status.success(),
        "oracle command failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan oracle integrity complete"));
    assert!(stdout.contains("deleted_test"));
    assert!(stdout.contains("renamed_test"));
    assert!(stdout.contains("removed_error_path"));
    assert!(stdout.contains("removed_boundary_case"));
    assert!(stdout.contains("weakened_assertion"));
    assert!(stdout.contains("sensitive_artifact_changed"));
    assert!(stdout.contains("Assertion signal weakened"));
    assert!(stdout.contains("fnv64:"));

    let diff_path = out.join("oracle-diff.json");
    let receipt_path = out.join("receipts").join("oracle-integrity.receipt.json");
    let manifest_path = out.join("bundle.manifest.json");
    assert!(diff_path.exists(), "oracle diff exists");
    assert!(receipt_path.exists(), "oracle receipt exists");
    assert!(
        manifest_path.exists(),
        "oracle command should write a verifiable bundle manifest"
    );

    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path).expect("read oracle receipt"))
            .expect("oracle receipt json");
    assert_eq!(receipt["schema_version"], "pramaan.receipt.v1");
    assert_eq!(receipt["stage"], "oracle_integrity");
    assert_eq!(receipt["status"], "failed");
    assert!(receipt["mitigated_risks"]
        .as_array()
        .expect("mitigated risks")
        .iter()
        .any(|risk| risk == "R-020"));
    assert!(receipt["residual_risks"]
        .as_array()
        .expect("residual risks")
        .iter()
        .any(|risk| risk == "R-087"));

    let bundle_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args(["bundle", "verify", out.to_str().expect("utf-8 output path")])
        .output()
        .expect("verify oracle bundle");
    assert!(
        bundle_output.status.success(),
        "oracle bundle verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&bundle_output.stdout),
        String::from_utf8_lossy(&bundle_output.stderr)
    );
}

#[test]
fn fuzz_emits_replayable_divergence_receipt_for_python_fixture_pair() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixture_root = workspace.join("examples").join("fixtures").join("fuzz");
    let out = workspace
        .join("target")
        .join("pramaan-fuzz-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean fuzz smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "fuzz",
            "--base-repo",
            fixture_root
                .join("base")
                .to_str()
                .expect("utf-8 base fixture path"),
            "--head-repo",
            fixture_root
                .join("head")
                .to_str()
                .expect("utf-8 head fixture path"),
            "--claim-scope",
            fixture_root
                .join("claim_scope.json")
                .to_str()
                .expect("utf-8 claim scope path"),
            "--seed",
            "4242",
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan fuzz");

    assert!(
        output.status.success(),
        "fuzz failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan differential fuzz complete"));
    assert!(stdout.contains("expected"));
    assert!(stdout.contains("unexpected"));
    assert!(stdout.contains("replay:"));

    let evidence_path = out.join("differential-fuzz.json");
    let receipt_path = out.join("receipts").join("differential-fuzz.receipt.json");
    assert!(evidence_path.exists(), "fuzz evidence exists");
    assert!(receipt_path.exists(), "fuzz receipt exists");

    let evidence: serde_json::Value =
        serde_json::from_slice(&fs::read(evidence_path).expect("read fuzz evidence"))
            .expect("fuzz evidence json");
    assert_eq!(evidence["seed"], 4242);
    assert_eq!(evidence["adapter_availability"]["tool_backed"], false);
    assert!(evidence["adapter_availability"]["reason"]
        .as_str()
        .unwrap()
        .contains("deterministic replay evidence"));
    assert!(evidence["corpus_hash"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(evidence["replay_path"]
        .as_str()
        .unwrap()
        .contains("fuzz-replay"));
    assert!(evidence["divergences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["classification"] == "expected"));
    assert!(evidence["divergences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["classification"] == "unexpected"));
    let first_divergence = evidence["divergences"]
        .as_array()
        .unwrap()
        .first()
        .expect("at least one divergence");
    let case_id = format!(
        "{}#{}",
        first_divergence["stable_id"].as_str().expect("stable id"),
        first_divergence["input"]["index"]
            .as_u64()
            .expect("input index")
    );

    let replay_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "replay",
            out.to_str().expect("utf-8 output path"),
            "--case",
            &case_id,
        ])
        .output()
        .expect("run pramaan replay");
    assert!(
        replay_output.status.success(),
        "replay failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&replay_output.stdout),
        String::from_utf8_lossy(&replay_output.stderr)
    );
    let replay_stdout = String::from_utf8_lossy(&replay_output.stdout);
    assert!(replay_stdout.contains("Pramaan replay case"));
    assert!(replay_stdout.contains(&case_id));
    assert!(replay_stdout.contains("mode: metadata_replay"));

    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path).expect("read fuzz receipt"))
            .expect("fuzz receipt json");
    assert_eq!(receipt["schema_version"], "pramaan.receipt.v1");
    assert_eq!(receipt["stage"], "differential_fuzz");
    assert_eq!(receipt["status"], "failed");
    assert_eq!(receipt["metadata"]["seed"], "4242");
    assert_eq!(receipt["metadata"]["tool_backed"], "false");
    assert!(receipt["residual_risks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|risk| risk == "R-075"));
}

#[test]
fn fuzz_marks_unsafe_discovery_not_applicable() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let unsafe_fixture = workspace
        .join("examples")
        .join("fixtures")
        .join("fuzz")
        .join("unsafe");
    let out = workspace
        .join("target")
        .join("pramaan-fuzz-na-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean fuzz not-applicable output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "fuzz",
            "--base-repo",
            unsafe_fixture.to_str().expect("utf-8 unsafe fixture path"),
            "--head-repo",
            unsafe_fixture.to_str().expect("utf-8 unsafe fixture path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan fuzz not applicable");

    assert!(
        output.status.success(),
        "fuzz not-applicable failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("not_applicable"));

    let receipt_path = out.join("receipts").join("differential-fuzz.receipt.json");
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(receipt_path).expect("read fuzz receipt"))
            .expect("fuzz receipt json");
    assert_eq!(receipt["status"], "not_applicable");
    assert!(receipt["not_applicable_risks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|risk| risk == "R-073"));
}

#[test]
fn fuzz_emits_typescript_fast_check_compatible_fields() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixture_root = workspace.join("examples").join("fixtures").join("fuzz");
    let out = workspace
        .join("target")
        .join("pramaan-fuzz-ts-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean TypeScript fuzz output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "fuzz",
            "--base-repo",
            fixture_root
                .join("base-ts")
                .to_str()
                .expect("utf-8 base TypeScript fixture path"),
            "--head-repo",
            fixture_root
                .join("head-ts")
                .to_str()
                .expect("utf-8 head TypeScript fixture path"),
            "--claim-scope",
            fixture_root
                .join("claim_scope_ts.json")
                .to_str()
                .expect("utf-8 claim scope path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan fuzz for TypeScript");

    assert!(
        output.status.success(),
        "typescript fuzz failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let evidence_path = out.join("differential-fuzz.json");
    let evidence: serde_json::Value =
        serde_json::from_slice(&fs::read(evidence_path).expect("read TypeScript fuzz evidence"))
            .expect("TypeScript fuzz evidence json");
    assert_eq!(evidence["adapter"], "deterministic_simulated");
    assert_eq!(
        evidence["adapter_availability"]["selected_mode"],
        "deterministic_simulated"
    );
    assert_eq!(evidence["adapter_availability"]["tool_backed"], false);
    assert!(evidence["example_database_path"]
        .as_str()
        .unwrap()
        .contains("hypothesis-example-db-or-fast-check-path"));
    assert!(evidence["divergences"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["classification"] == "expected"));
}

#[test]
fn mutation_emits_diff_scoped_receipts_with_budget_metadata() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let fixtures = workspace.join("examples").join("fixtures").join("mutation");
    let out = workspace
        .join("target")
        .join("pramaan-mutation-smoke-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean mutation smoke output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "mutation",
            "--repo",
            fixtures.to_str().expect("utf-8 fixture path"),
            "--changed-file",
            "python/checkout.py",
            "--changed-file",
            "typescript/src/checkout.ts",
            "--changed-file",
            "rust/src/lib.rs",
            "--timeout-ms",
            "1000",
            "--out",
            out.to_str().expect("utf-8 output path"),
        ])
        .output()
        .expect("run pramaan mutation");

    assert!(
        output.status.success(),
        "mutation failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan mutation checks complete"));
    assert!(stdout.contains("mutation_python_mutmut"));
    assert!(stdout.contains("mutation_typescript_stryker"));
    assert!(stdout.contains("mutation_rust_cargo_mutants"));
    assert!(stdout.contains("R-068"));
    assert!(stdout.contains("R-072"));

    for file_name in [
        "python-mutmut.receipt.json",
        "typescript-stryker.receipt.json",
        "rust-cargo-mutants.receipt.json",
    ] {
        let receipt_path = out.join("receipts").join("mutation").join(file_name);
        assert!(receipt_path.exists(), "{file_name} should exist");
        let receipt: serde_json::Value =
            serde_json::from_slice(&fs::read(receipt_path).expect("read mutation receipt"))
                .expect("mutation receipt json");
        assert_eq!(receipt["schema_version"], "pramaan.receipt.v1");
        assert!(receipt["stage"]
            .as_str()
            .expect("stage")
            .starts_with("mutation_"));
        assert!(receipt["metadata"]["mutants_total"].is_string());
        assert!(receipt["metadata"]["mutants_killed"].is_string());
        assert!(receipt["metadata"]["mutants_survived"].is_string());
        assert!(receipt["metadata"]["mutants_timed_out"].is_string());
        assert!(receipt["metadata"]["mutants_unviable"].is_string());
        assert!(receipt["metadata"]["mutants_skipped"].is_string());
        assert!(receipt["metadata"]["timeout_ms"].is_string());
        assert!(receipt["metadata"]["filter_mode"].is_string());
        assert!(receipt["metadata"]["cache_mode"].is_string());
        assert!(receipt["metadata"]["evidence_mode"].is_string());
        assert!(receipt["metadata"]["risk_ids"]
            .as_str()
            .expect("risk ids metadata")
            .contains("R-068"));
        if ["skipped", "not_applicable"].contains(&receipt["status"].as_str().unwrap()) {
            assert!(
                receipt["mitigated_risks"].as_array().unwrap().is_empty(),
                "skipped mutation tools must not count as mitigated evidence"
            );
            assert!(receipt["not_applicable_risks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|risk| risk == "R-068"));
        }
        for risk_id in ["R-068", "R-069", "R-070", "R-071", "R-072"] {
            let risk_is_present = ["mitigated_risks", "residual_risks", "not_applicable_risks"]
                .iter()
                .any(|bucket| {
                    receipt[*bucket]
                        .as_array()
                        .expect("risk bucket")
                        .iter()
                        .any(|risk| risk == risk_id)
                });
            assert!(
                risk_is_present,
                "{risk_id} should be present in a receipt risk bucket"
            );
        }
    }
}

#[test]
fn verify_runs_real_stages_when_none_skipped() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-verify-orchestration-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean orchestration output");
    }

    // Skip only static_checks (expensive: would run cargo check on a worktree
    // checkout, taking minutes) and mutation (opt-in). Oracle and fuzz are
    // fast against the head worktree.
    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
        ])
        .output()
        .expect("run pramaan verify with real stages");

    assert!(
        output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("stages_run: oracle, fuzz"),
        "stages_run should list oracle and fuzz; got stdout:\n{stdout}"
    );
    assert!(
        !stdout.contains("synthetic_verification"),
        "synthetic_verification fallback must not be emitted when real stages ran; got stdout:\n{stdout}"
    );

    let oracle_receipt = out.join("receipts").join("oracle-integrity.receipt.json");
    assert!(
        oracle_receipt.exists(),
        "oracle stage should have written a receipt"
    );
    let fuzz_receipt = out.join("receipts").join("differential-fuzz.receipt.json");
    assert!(
        fuzz_receipt.exists(),
        "fuzz stage should have written a receipt"
    );

    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("bundle.manifest.json")).expect("read manifest"))
            .expect("manifest json");
    let stage_ids: Vec<&str> = manifest["stages"]
        .as_array()
        .expect("stages array")
        .iter()
        .filter_map(|stage| stage["id"].as_str())
        .collect();
    assert!(
        stage_ids.contains(&"oracle_integrity"),
        "manifest should reference oracle_integrity stage; got {stage_ids:?}"
    );
    assert!(
        stage_ids.contains(&"differential_fuzz"),
        "manifest should reference differential_fuzz stage; got {stage_ids:?}"
    );
}

#[test]
fn agent_attribution_flows_through_when_env_vars_are_set() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-agent-attribution-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean attribution output");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .env("PRAMAAN_AGENT_PRODUCT", "ExampleAgent")
        .env("PRAMAAN_AGENT_MODEL_FAMILY", "example-model")
        .env("PRAMAAN_AGENT_MODEL_VERSION", "1.2.3")
        .env("PRAMAAN_AGENT_EXECUTION_MODE", "ci_pull_request")
        .env("PRAMAAN_AGENT_SOURCE", "github_actions")
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            // Attribution flows through claim_scope, which runs before any
            // real stage. Skip real stages to keep this test fast.
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify with agent env");

    assert!(
        output.status.success(),
        "verify with agent env failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let claim_receipt_path = out.join("receipts").join("claim-scope.receipt.json");
    let claim_receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&claim_receipt_path).expect("read claim receipt"))
            .expect("claim receipt json");
    let agent = claim_receipt
        .get("agent_author")
        .expect("agent_author must be present when PRAMAAN_AGENT_PRODUCT is set");
    assert_eq!(agent["product"], "ExampleAgent");
    assert_eq!(agent["model_family"], "example-model");
    assert_eq!(agent["model_version"], "1.2.3");
    assert_eq!(agent["execution_mode"], "ci_pull_request");
    assert_eq!(agent["source"], "github_actions");
    assert_ne!(
        agent["product"], "Codex",
        "must not silently revert to hardcoded vendor"
    );
}

#[test]
fn probe_execute_keeps_only_sandbox_executed_candidates() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-probe-execute-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean probe execute output");
    }

    let verify_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify for probe bundle");
    assert!(
        verify_output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&verify_output.stdout),
        String::from_utf8_lossy(&verify_output.stderr)
    );

    let plan_path = out.join("probe-plan-fixture.json");
    let plan = json!({
        "schema_version": "pramaan.probe.v1",
        "generator_version": "test",
        "source_bundle": out.to_string_lossy(),
        "generated_at": "2026-05-21T00:00:00Z",
        "provider": {
            "name": "fixture",
            "mode": "test",
            "model": null,
            "prompt_hash": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            "trusted_for_decision": false
        },
        "probes": [
            {
                "probe_id": "probe-accepted-rust",
                "risk_ids": ["R-014"],
                "kind": "regression_assertion",
                "language": "rust",
                "target_files": ["tests/test_checkout.rs"],
                "prompt_hash": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
                "candidate_code": "// pramaan-accepted-probe\n// pramaan-bind R-014 test_checkout.rs\npub fn pramaan_probe() { assert!(true); }\n",
                "sandbox_status": "requires_execution",
                "execution_result": "not_executed",
                "kept_or_rejected": "pending_execution",
                "rejection_reason": null
            },
            {
                "probe_id": "probe-compile-fail",
                "risk_ids": ["R-014"],
                "kind": "regression_assertion",
                "language": "rust",
                "target_files": ["tests/test_checkout.rs"],
                "prompt_hash": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
                "candidate_code": "// pramaan-accepted-probe\n// pramaan-bind R-014 test_checkout.rs\npub fn broken( { assert!(true); }\n",
                "sandbox_status": "requires_execution",
                "execution_result": "not_executed",
                "kept_or_rejected": "pending_execution",
                "rejection_reason": null
            },
            {
                "probe_id": "probe-skeleton",
                "risk_ids": ["R-014"],
                "kind": "regression_assertion",
                "language": "python",
                "target_files": ["tests/test_checkout.py"],
                "prompt_hash": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
                "candidate_code": "# Generate an isolated test for the changed behavior.",
                "sandbox_status": "requires_execution",
                "execution_result": "not_executed",
                "kept_or_rejected": "pending_execution",
                "rejection_reason": null
            }
        ],
        "accepted_count": 0,
        "rejected_count": 0,
        "pending_count": 3,
        "limitations": [
            "fixture"
        ]
    });
    fs::write(
        &plan_path,
        serde_json::to_vec_pretty(&plan).expect("serialize plan fixture"),
    )
    .expect("write plan fixture");

    let execute_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "probe",
            "execute",
            "--plan",
            plan_path.to_str().expect("utf-8 plan path"),
            "--bundle",
            out.to_str().expect("utf-8 bundle path"),
            "--timeout-ms",
            "5000",
        ])
        .output()
        .expect("run pramaan probe execute");
    assert!(
        execute_output.status.success(),
        "probe execute failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&execute_output.stdout),
        String::from_utf8_lossy(&execute_output.stderr)
    );
    let stdout = String::from_utf8_lossy(&execute_output.stdout);
    assert!(stdout.contains("accepted: 1"), "stdout was {stdout}");
    assert!(stdout.contains("rejected: 2"), "stdout was {stdout}");
    assert!(
        stdout.contains("pending_execution: 0"),
        "stdout was {stdout}"
    );

    let executed_plan_path = out
        .join("probes")
        .join("executed")
        .join("ai-probe-plan.executed.json");
    let executed_plan: serde_json::Value =
        serde_json::from_slice(&fs::read(&executed_plan_path).expect("read executed probe plan"))
            .expect("executed probe plan json");
    assert_eq!(executed_plan["accepted_count"], 1);
    assert_eq!(executed_plan["rejected_count"], 2);
    assert_eq!(executed_plan["pending_count"], 0);
    assert!(executed_plan["probes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|probe| {
            probe["kept_or_rejected"] == "kept" && probe["sandbox_status"] == "executed_passed"
        }));
    assert!(executed_plan["probes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|probe| {
            probe["kept_or_rejected"] == "rejected" && probe["sandbox_status"] == "executed_failed"
        }));
    assert!(executed_plan["probes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|probe| {
            probe["kept_or_rejected"] == "rejected" && probe["sandbox_status"] == "rejected_static"
        }));

    let receipt: serde_json::Value = serde_json::from_slice(
        &fs::read(
            out.join("receipts")
                .join("ai-probe-generation.receipt.json"),
        )
        .expect("read probe receipt"),
    )
    .expect("probe receipt json");
    assert_eq!(receipt["metadata"]["accepted_count"], "1");
    assert_eq!(receipt["metadata"]["rejected_count"], "2");
    assert_eq!(receipt["metadata"]["pending_count"], "0");
    assert!(receipt["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|artifact| {
            artifact["name"] == "ai_probe_execution_json" && artifact["digest"].as_str().is_some()
        }));
}

#[test]
fn report_commands_render_reviewer_sections() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-report-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean report output");
    }

    let verify_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify for report bundle");
    assert!(
        verify_output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&verify_output.stdout),
        String::from_utf8_lossy(&verify_output.stderr)
    );

    let markdown_path = out.join("reviewer-report.md");
    let markdown_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "report",
            "markdown",
            "--bundle",
            out.to_str().expect("utf-8 bundle path"),
            "--out",
            markdown_path.to_str().expect("utf-8 markdown path"),
        ])
        .output()
        .expect("run pramaan report markdown");
    assert!(
        markdown_output.status.success(),
        "report markdown failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&markdown_output.stdout),
        String::from_utf8_lossy(&markdown_output.stderr)
    );
    let markdown = fs::read_to_string(&markdown_path).expect("read markdown report");
    for section in [
        "## Blockers",
        "## Warnings",
        "## What Ran",
        "## What Skipped",
        "## What Changed In Tests",
        "## Replay Commands",
        "## Human Override",
    ] {
        assert!(
            markdown.contains(section),
            "missing report section {section}"
        );
    }
    assert!(markdown.contains("This report is reviewer evidence"));

    let html_path = out.join("reviewer-report.html");
    let html_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "report",
            "html",
            "--bundle",
            out.to_str().expect("utf-8 bundle path"),
            "--out",
            html_path.to_str().expect("utf-8 html path"),
        ])
        .output()
        .expect("run pramaan report html");
    assert!(
        html_output.status.success(),
        "report html failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&html_output.stdout),
        String::from_utf8_lossy(&html_output.stderr)
    );
    let html = fs::read_to_string(&html_path).expect("read html report");
    assert!(html.contains("<!doctype html>"));
    assert!(html.contains("Pramaan Reviewer Report"));
    assert!(html.contains("## Blockers"));
}

#[test]
fn doctor_reports_config_and_tool_availability() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-doctor-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean doctor output");
    }
    fs::create_dir_all(&out).expect("create doctor output");

    let config_path = out.join(".pramaan.toml");
    fs::write(
        &config_path,
        r#"
[policy]
profile = "private-preview"

[redaction]
profile = "reviewer-redacted"

[mutation]
enabled = true

[fuzz]
seed = 4242

[stages]
skip = ["oracle"]
"#,
    )
    .expect("write config");

    let report_path = out.join("doctor.json");
    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "doctor",
            "--repo",
            workspace.to_str().expect("utf-8 workspace path"),
            "--config",
            config_path.to_str().expect("utf-8 config path"),
            "--out",
            report_path.to_str().expect("utf-8 report path"),
        ])
        .output()
        .expect("run pramaan doctor");

    assert!(
        output.status.success(),
        "doctor failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Pramaan doctor report written"));

    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(report_path).expect("read doctor report"))
            .expect("doctor report json");
    assert_eq!(report["schema_version"], "pramaan.doctor.v1");
    assert_eq!(report["config_present"], true);
    assert_eq!(report["config"]["policy_profile"], "private-preview");
    assert_eq!(report["config"]["redaction_profile"], "reviewer-redacted");
    assert_eq!(report["config"]["mutation_enabled"], true);
    assert_eq!(report["config"]["fuzz_seed"], 4242);
    assert!(report["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| { tool["name"] == "git" && tool["available"].as_bool().unwrap_or(false) }));
}

#[test]
fn verify_loads_config_for_skips_seed_and_reports() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-config-verify-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean config verify output");
    }
    fs::create_dir_all(&out).expect("create config verify output");

    let markdown_path = out.join("configured-report.md");
    let html_path = out.join("configured-report.html");
    let config_path = out.join(".pramaan.toml");
    fs::write(
        &config_path,
        format!(
            r#"
[mutation]
enabled = false

[fuzz]
seed = 4242

[stages]
skip = ["static_checks", "oracle", "fuzz"]

[reports]
markdown = "{}"
html = "{}"
"#,
            markdown_path.display().to_string().replace('\\', "\\\\"),
            html_path.display().to_string().replace('\\', "\\\\")
        ),
    )
    .expect("write verify config");

    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--config",
            config_path.to_str().expect("utf-8 config path"),
        ])
        .output()
        .expect("run pramaan verify with config");

    assert!(
        output.status.success(),
        "verify with config failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("stages_skipped: static_checks, oracle, fuzz"),
        "stdout was {stdout}"
    );
    assert!(
        stdout.contains("config_report_markdown:"),
        "stdout was {stdout}"
    );
    assert!(markdown_path.exists(), "configured markdown report exists");
    assert!(html_path.exists(), "configured HTML report exists");
}

#[test]
fn bundle_cosign_plan_records_readiness_without_claiming_identity_proof() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-cosign-plan-tests")
        .join(format!("{}", std::process::id()));

    if out.exists() {
        fs::remove_dir_all(&out).expect("clean cosign plan output");
    }

    let verify_output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "verify",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--skip-stage",
            "static_checks",
            "--skip-stage",
            "oracle",
            "--skip-stage",
            "fuzz",
        ])
        .output()
        .expect("run pramaan verify for cosign plan");
    assert!(
        verify_output.status.success(),
        "verify failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&verify_output.stdout),
        String::from_utf8_lossy(&verify_output.stderr)
    );

    let plan_path = out.join("attestations").join("cosign-plan.json");
    let output = Command::new(env!("CARGO_BIN_EXE_pramaan"))
        .current_dir(&workspace)
        .args([
            "bundle",
            "cosign-plan",
            out.to_str().expect("utf-8 output path"),
            "--out",
            plan_path.to_str().expect("utf-8 plan path"),
        ])
        .output()
        .expect("run pramaan bundle cosign-plan");

    assert!(
        output.status.success(),
        "cosign plan failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Pramaan cosign signing plan emitted"));
    assert!(stdout.contains("not production identity proof"));

    let plan: serde_json::Value =
        serde_json::from_slice(&fs::read(plan_path).expect("read cosign plan"))
            .expect("cosign plan json");
    assert_eq!(plan["schema_version"], "pramaan.cosign_plan.v1");
    assert!(plan["manifest_digest"]
        .as_str()
        .expect("manifest digest")
        .starts_with("sha256:"));
    assert!(plan["cosign_available"].is_boolean());
    assert!(plan["residual_risks"]
        .as_array()
        .expect("residual risks")
        .iter()
        .any(|risk| risk.as_str().unwrap_or_default().contains("OIDC identity")));
}

#[test]
fn native_ed25519_dsse_signing_end_to_end() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf();
    let out = workspace
        .join("target")
        .join("pramaan-signing-e2e-tests")
        .join(format!("{}", std::process::id()));
    if out.exists() {
        fs::remove_dir_all(&out).expect("clean signing e2e output");
    }
    let bundle = out.join("bundle");
    let keys = out.join("keys");
    fs::create_dir_all(bundle.join("receipts")).expect("create receipt dir");
    fs::create_dir_all(&keys).expect("create keys dir");

    // A weakened-oracle bundle: the killer workflow Pramaan exists to catch.
    let receipts = [
        Receipt::synthetic(
            "claim_scope",
            StageStatus::Passed,
            "base",
            "head",
            vec![],
            vec![],
            ReceiptSummary {
                title: "Claim scope passed".to_string(),
                details: "Signing fixture claim scope.".to_string(),
            },
            RiskRefs {
                mitigated: vec!["R-003".to_string()],
                residual: vec![],
                not_applicable: vec![],
            },
        ),
        Receipt::synthetic(
            "oracle_integrity",
            StageStatus::Failed,
            "base",
            "head",
            vec![],
            vec![],
            ReceiptSummary {
                title: "Oracle integrity failed".to_string(),
                details: "A failing test was weakened.".to_string(),
            },
            RiskRefs {
                mitigated: vec![],
                residual: vec!["R-011".to_string()],
                not_applicable: vec![],
            },
        ),
    ];
    for receipt in receipts {
        let path = bundle
            .join("receipts")
            .join(format!("{}.receipt.json", receipt.stage.replace('_', "-")));
        fs::write(
            path,
            serde_json::to_vec_pretty(&receipt).expect("serialize fixture receipt"),
        )
        .expect("write fixture receipt");
    }
    let manifest = build_manifest(
        &bundle,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build fixture manifest");
    write_manifest(&bundle, &manifest).expect("write fixture manifest");

    let pramaan = |args: &[&str]| -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_pramaan"))
            .current_dir(&workspace)
            .args(args)
            .output()
            .expect("run pramaan")
    };
    let bundle_s = bundle.to_str().expect("utf-8 bundle path");
    let priv_json = keys.join("k.json");
    let pub_json = keys.join("k.pub.json");
    let pub_pem = keys.join("k.pub.pem");
    let priv_json_s = priv_json.to_str().unwrap();
    let pub_json_s = pub_json.to_str().unwrap();
    let pub_pem_s = pub_pem.to_str().unwrap();

    // key generate
    let gen = pramaan(&[
        "key",
        "generate",
        "--out-dir",
        keys.to_str().unwrap(),
        "--name",
        "k",
    ]);
    assert!(
        gen.status.success(),
        "key generate failed\n{}",
        String::from_utf8_lossy(&gen.stderr)
    );
    assert!(priv_json.exists() && pub_json.exists() && pub_pem.exists());
    assert!(String::from_utf8_lossy(&gen.stdout).contains("key_id: sha256:"));

    // sign
    let sign = pramaan(&["bundle", "sign", bundle_s, "--key", priv_json_s]);
    assert!(
        sign.status.success(),
        "sign failed\n{}",
        String::from_utf8_lossy(&sign.stderr)
    );
    assert!(bundle
        .join("attestations")
        .join("bundle.in-toto.dsse.json")
        .exists());
    // Manifest advertises the signature.
    let signed_manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(bundle.join("bundle.manifest.json")).expect("read signed manifest"),
    )
    .expect("signed manifest json");
    assert_eq!(signed_manifest["integrity"]["signing"]["status"], "signed");
    assert_eq!(
        signed_manifest["integrity"]["signing"]["mode"],
        "native_ed25519_offline"
    );

    // This fixture is a weakened-oracle (failing) bundle, so an authoritative
    // result needs --allow-nonpassing on top of key pinning.
    // Pinned + allow-nonpassing (JSON key) -> authoritative, PINNED.
    let pinned = pramaan(&[
        "bundle",
        "verify-signature",
        bundle_s,
        "--public-key",
        pub_json_s,
        "--allow-nonpassing",
    ]);
    assert!(
        pinned.status.success(),
        "pinned verify failed\n{}",
        String::from_utf8_lossy(&pinned.stderr)
    );
    assert!(String::from_utf8_lossy(&pinned.stdout).contains("PINNED"));
    // The word "VERIFIED" as a headline appears only on the authoritative path.
    assert!(String::from_utf8_lossy(&pinned.stdout).contains("VERIFIED"));

    // Pinned via SPKI PEM public key -> also works (cosign-shaped key).
    let pinned_pem = pramaan(&[
        "bundle",
        "verify-signature",
        bundle_s,
        "--public-key",
        pub_pem_s,
        "--allow-nonpassing",
    ]);
    assert!(
        pinned_pem.status.success(),
        "pinned PEM verify failed\n{}",
        String::from_utf8_lossy(&pinned_pem.stderr)
    );

    // F1: unpinned is NOT authoritative by default -> must exit non-zero.
    let unpinned_default = pramaan(&["bundle", "verify-signature", bundle_s, "--allow-nonpassing"]);
    assert!(
        !unpinned_default.status.success(),
        "SECURITY: unpinned signature must not be an authoritative (exit 0) result"
    );

    // Opting in explicitly -> self-asserted, non-fatal.
    let self_asserted = pramaan(&[
        "bundle",
        "verify-signature",
        bundle_s,
        "--allow-unpinned",
        "--allow-nonpassing",
    ]);
    assert!(self_asserted.status.success(), "self-asserted verify failed");
    assert!(String::from_utf8_lossy(&self_asserted.stdout).contains("SELF-ASSERTED"));

    // F2: a signed non-PASSED bundle must not exit 0 without --allow-nonpassing.
    let json_out = pramaan(&[
        "bundle",
        "verify-signature",
        bundle_s,
        "--public-key",
        pub_json_s,
        "--allow-nonpassing",
        "--json",
    ]);
    let report: serde_json::Value =
        serde_json::from_slice(&json_out.stdout).expect("verify-signature json");
    if report["verification_result"] != "PASSED" {
        let nonpassing = pramaan(&[
            "bundle",
            "verify-signature",
            bundle_s,
            "--public-key",
            pub_json_s,
        ]);
        assert!(
            !nonpassing.status.success(),
            "SECURITY: signed non-PASSED bundle must not be greenlit without --allow-nonpassing"
        );
    }

    // Attacker pins their own key -> must be rejected (key confusion defeated).
    let attacker_keys = out.join("attacker");
    fs::create_dir_all(&attacker_keys).expect("attacker keys dir");
    let agen = pramaan(&[
        "key",
        "generate",
        "--out-dir",
        attacker_keys.to_str().unwrap(),
        "--name",
        "evil",
    ]);
    assert!(agen.status.success());
    let attacker_pub = attacker_keys.join("evil.pub.json");
    let attacker = pramaan(&[
        "bundle",
        "verify-signature",
        bundle_s,
        "--public-key",
        attacker_pub.to_str().unwrap(),
    ]);
    assert!(
        !attacker.status.success(),
        "SECURITY: attacker key must not verify"
    );

    // Tampering the signed in-toto statement must break verification. Flip the
    // recorded verdict — the classic "make a failing bundle look passing" attack.
    let statement_path = bundle.join("attestations").join("bundle.in-toto.json");
    let mut statement: serde_json::Value =
        serde_json::from_slice(&fs::read(&statement_path).expect("read statement"))
            .expect("statement json");
    let current = statement["predicate"]["verification_result"]
        .as_str()
        .expect("verification_result present")
        .to_string();
    let flipped = if current == "PASSED" { "FAILED" } else { "PASSED" };
    statement["predicate"]["verification_result"] = serde_json::Value::String(flipped.to_string());
    fs::write(
        &statement_path,
        serde_json::to_vec_pretty(&statement).expect("serialize tampered statement"),
    )
    .expect("write tampered statement");
    let after_tamper = pramaan(&["bundle", "verify-signature", bundle_s, "--public-key", pub_json_s]);
    assert!(
        !after_tamper.status.success(),
        "SECURITY: tampered statement must not verify"
    );

    // An unsigned bundle must not report a verified signature.
    let unsigned = out.join("unsigned");
    fs::create_dir_all(unsigned.join("receipts")).expect("unsigned receipts dir");
    let receipt = Receipt::synthetic(
        "claim_scope",
        StageStatus::Passed,
        "base",
        "head",
        vec![],
        vec![],
        ReceiptSummary {
            title: "Claim scope".to_string(),
            details: "Unsigned fixture.".to_string(),
        },
        RiskRefs {
            mitigated: vec!["R-003".to_string()],
            residual: vec![],
            not_applicable: vec![],
        },
    );
    fs::write(
        unsigned.join("receipts").join("claim-scope.receipt.json"),
        serde_json::to_vec_pretty(&receipt).expect("serialize receipt"),
    )
    .expect("write unsigned receipt");
    let unsigned_manifest = build_manifest(
        &unsigned,
        BundleBuildOptions::synthetic("base".to_string(), "head".to_string()),
    )
    .expect("build unsigned manifest");
    write_manifest(&unsigned, &unsigned_manifest).expect("write unsigned manifest");
    let unsigned_verify = pramaan(&[
        "bundle",
        "verify-signature",
        unsigned.to_str().unwrap(),
    ]);
    assert!(
        !unsigned_verify.status.success(),
        "SECURITY: unsigned bundle must not verify as signed"
    );

    fs::remove_dir_all(&out).ok();
}
