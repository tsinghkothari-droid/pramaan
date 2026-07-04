# Phase 28.2 Summary - Property/Fuzz Sandbox Hardening

Status: `IMPLEMENTED_PROCESS_LEVEL`

Created on: 2026-05-21. Implemented on: 2026-07-05.

This phase was split from the Phase 28.1/28.15 residual. The current
Hypothesis/fast-check and AI-probe execution paths now run every spawned
generated-harness/probe child process under a shared `pramaan_sandbox::SandboxPolicy`
(`crates/pramaan-sandbox/src/lib.rs`):

- Scrubbed environment: `Command::env_clear()` plus an allowlist of
  `PATH`/`HOME`/`LANG`/enumerated-POSIX-`LC_`-set/`TMPDIR`-family vars (and a synthesized
  `NODE_PATH` for the fast-check harness only).
- Isolated scratch-directory cwd per run, under the stage's own output
  directory.
- Post-run cleanup with honestly recorded success/failure.
- `sandbox_policy` evidence embedded in `differential-fuzz.json`
  (`crates/pramaan-core::FuzzRunEvidence`) and in each spawned
  `ProbeExecutionRecord` in `ai-probe-execution.json`, surfaced into both
  receipts' `summary.details` and `metadata` so a reviewer sees the boundary
  without opening the raw artifact.

This is **process-level isolation only** (env allowlist + scratch-directory
cwd) — explicitly not OS container/seccomp isolation, which remains Phase 21
scope. A harness or probe that writes to an absolute path outside its sandbox
root is not blocked at the OS level; this is disclosed in
`sandbox_policy.limitations` rather than implied away.

No STATUS.md capability label changed (both affected rows stay `Partial`);
their evidence descriptions were updated to mention the sandbox-policy
boundary. See `docs/plugins.md` (fuzz) and `docs/ai-probe-generator.md`
(probes) for the full evidence shape and adversarial test coverage.
