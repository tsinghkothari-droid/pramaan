# Phase 28.2 Machine Verification

Status: process-level sandbox policy implemented for both spawn sites (fuzz
harness runner and AI probe executor).

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo build --locked -p pramaan-cli
node scripts/check-claim-audit.mjs
node scripts/check-fuzz-harness-evidence.mjs <differential-fuzz.json>
node scripts/check-ai-probe-execution.mjs <executed-plan.json> [ai-probe-execution.json]
```

Adversarial tests (fail-closed proof, not happy paths):

- `pramaan-sandbox::tests::secret_env_var_is_provably_absent_from_sandboxed_child_and_count_is_correct`
- `pramaan-sandbox::tests::escape_attempt_outside_sandbox_root_is_not_silently_claimed_as_contained`
- `pramaan-sandbox::tests::cleanup_failure_is_surfaced_not_swallowed`
- `pramaan-cli::fuzz::tests::run_harness_sandboxed_scrubs_secrets_and_cleans_up_after_the_real_call_site`
- `pramaan-cli::fuzz::tests::run_harness_sandboxed_fails_closed_when_scratch_root_cannot_be_created`
- `pramaan-cli::tests::smoke::probe_execute_keeps_only_sandbox_executed_candidates` (extended with sandbox_policy assertions against a real spawned `rustc` probe, including a fake secret injected into the test process's environment)

Residual/out of scope: OS-level container or seccomp isolation (Phase 21). A
harness or probe writing to an absolute path outside its sandbox root is not
blocked at the OS level — this is disclosed in `sandbox_policy.limitations`,
proven by the escape-attempt test above, not silently claimed as contained.
