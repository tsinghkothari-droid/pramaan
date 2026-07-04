# Replay

Phase 28 adds a first replay contract for property/fuzz evidence:

```powershell
pramaan replay target/pramaan/fuzz --case "<stable-id>#<input-index>"
```

The command reads `differential-fuzz.json`, finds the recorded divergence, and
prints the input, base output, head output, classification, and rationale.

Current replay mode is `metadata_replay`: Pramaan replays the recorded generated
case from the evidence bundle so a reviewer or agent can inspect the exact
failing input.

Phase 28.1 adds bounded Hypothesis/fast-check harness execution when the
property-testing tool is actually available and Pramaan found safe pure-function
candidates. The replay command still prints recorded cases; the harness output
is preserved as audit metadata and raw-output digests in
`differential-fuzz.json`.

## Phase 28.2: process-level sandbox hardening

When a Hypothesis or fast-check harness actually runs, the child process is
hardened by a shared `pramaan-sandbox::SandboxPolicy` (also used by the AI
probe executor; see `docs/ai-probe-generator.md`):

- **Scrubbed environment.** `Command::env_clear` plus an allowlist of `PATH`,
  `HOME`, `LANG`, the enumerated POSIX `LC_` set (`LC_ALL`, `LC_CTYPE`, `LC_COLLATE`, `LC_MESSAGES`, `LC_MONETARY`, `LC_NUMERIC`, `LC_TIME` — not a `LC_` prefix match), and `TMPDIR`/`TEMP`/`TMP`. The fast-check harness
  additionally gets a synthesized `NODE_PATH` pointing at the repo's
  `node_modules` (injected after scrubbing, since its child cwd is no longer
  the repo) so `require("fast-check")` still resolves without handing the
  child the whole repository as a working directory.
- **Isolated working directory.** A per-run scratch root under
  `<out>/sandbox/sandbox-<hypothesis|fast-check>-*/`.
- **Post-run cleanup with evidence.** The scratch root is removed after the
  harness finishes; success or failure is recorded, never swallowed.

This is process-level isolation only (env allowlist + scratch-directory cwd),
not an OS container or seccomp boundary — that remains separate future work
(Phase 21). `differential-fuzz.json`'s `sandbox_policy` field (present
whenever a harness child process was spawned) carries:
`env_scrubbed`, `vars_removed_count`, `allowlisted_vars`, `sandbox_root`,
`cleanup_status`, `cleanup_error` (when cleanup failed), `enforced`, and
`limitations`. `enforced: false` means some part of the boundary could not be
guaranteed (e.g. the scratch root could not be created) — the receipt and
`scripts/check-fuzz-harness-evidence.mjs` both treat this as a visible
limitation, never a silent pass. `cargo test -p pramaan-sandbox` and
`cargo test -p pramaan-cli fuzz` include adversarial tests for secret-env
absence, fail-closed setup failure, and surfaced cleanup failure.

## Case IDs

Case IDs are deterministic:

```text
<stable_id>#<input.index>
```

For convenience, `--case` also accepts the stable ID or function name when that
matches a unique recorded divergence.

## Honest Limits

- `tool_backed=false` remains deterministic differential evidence, not a real
  Hypothesis or fast-check campaign.
- `tool_backed=true` means a bounded generated harness ran; it still does not
  prove correctness.
- `mode: metadata_replay` means the bundle preserved the case; it does not mean
  the original repository was re-executed by `pramaan replay`.
- Missing property-testing tools must stay visible as skipped or residual risk,
  never as mitigation.
- `sandbox_policy` is process-level isolation (env scrub + scratch-directory
  cwd) only; it is not an OS container or seccomp boundary, and a harness that
  ignores its cwd and writes to an absolute path outside the sandbox root is
  not blocked at the OS level. `sandbox_policy.limitations` says so explicitly.
