# AI Evidence-Seeking Probe Generator

Pramaan can use AI as a search assistant for missing evidence, but never as the
judge. The boundary is:

```text
bundle receipts -> probe plan -> sandbox execution -> receipt evidence
```

Phase 28.25 adds the provider-neutral planning step:

```powershell
pramaan probe plan --bundle target/pramaan
```

The command reads the bundle manifest and receipts, groups residual and skipped
risk IDs, and writes `probes/ai-probe-plan.json` plus an
`ai_probe_generation` receipt. The plan records:

- `prompt_hash` over the evidence used to ask for probes;
- provider metadata with `trusted_for_decision=false`;
- probe kind, language, risk IDs, target files, and candidate skeleton;
- `sandbox_status=requires_execution`;
- `kept_or_rejected=pending_execution`.

Phase 28.26 adds a bounded execution step:

```powershell
pramaan probe execute --plan target/pramaan/probes/ai-probe-plan.json --bundle target/pramaan
```

The command materializes each candidate under `probes/executed/sandbox/`, runs a
language-native command with a timeout, captures stdout/stderr digests, and
writes:

- `probes/executed/ai-probe-plan.executed.json`
- `probes/executed/ai-probe-execution.json`
- an updated `ai_probe_generation` receipt

### Phase 28.2: process-level sandbox hardening

Every spawned probe command runs under a `pramaan-sandbox::SandboxPolicy`
(shared with the fuzz harness runner in `crates/pramaan-cli/src/fuzz.rs`):

- **Scrubbed environment.** The child's environment is cleared
  (`Command::env_clear`) and only an allowlist survives: `PATH`, `HOME`,
  `LANG`, the enumerated POSIX `LC_` set (`LC_ALL`, `LC_CTYPE`, `LC_COLLATE`, `LC_MESSAGES`, `LC_MONETARY`, `LC_NUMERIC`, `LC_TIME` — not a `LC_` prefix match), and `TMPDIR`/`TEMP`/`TMP`. Every other parent variable
  (tokens, `GITHUB_*`, `AWS_*`, etc.) does not reach the child.
- **Isolated working directory.** Each probe gets its own scratch directory
  under `probes/executed/sandbox/<probe-id>/`; the child's cwd is pinned
  there.
- **Post-run cleanup with evidence.** The scratch directory is removed after
  the probe finishes; success or failure is recorded honestly, never
  swallowed.

This is **process-level isolation only** (env allowlist + scratch-directory
cwd) — it is not an OS container or seccomp boundary. A probe that writes to
an absolute path outside the sandbox root is not blocked at the OS level;
`sandbox_policy.limitations` says so explicitly rather than implying
filesystem containment that does not exist. OS-level sandboxing is tracked
separately as Phase 21.

Every `ProbeExecutionRecord` carries a `sandbox_policy` object. For spawned
commands (`sandbox_status != rejected_static`) it proves the applied boundary:

```json
{
  "schema_version": "pramaan.sandbox_policy_evidence.v1",
  "env_scrubbed": true,
  "vars_removed_count": 44,
  "allowlisted_vars": ["HOME", "PATH", "PRAMAAN_PROBE_NETWORK", "TMPDIR"],
  "sandbox_root": "probes/executed/sandbox/probe-001-r-014",
  "cleanup_status": "success",
  "enforced": true,
  "limitations": ["Process-level sandbox only: ... not an OS container or seccomp boundary (Phase 21 scope)."]
}
```

For statically rejected probes no command is ever spawned and no boundary is
applied, so their evidence honestly records `enforced: false` and
`env_scrubbed: false` with a limitation saying nothing was spawned — never a
fabricated enforced boundary, which would inflate the receipt's enforcement
counts. The receipt's aggregate `sandbox_*` metadata counts spawned runs only.

Fail-closed: if the scratch directory cannot be created at all, the command is
never spawned and the evidence honestly records `env_scrubbed: false`,
`enforced: false`, with the reason in `limitations` — never a fabricated
`env_scrubbed: true`. If cleanup fails, `cleanup_status: "failed"` carries a
non-empty `cleanup_error` and `enforced` flips to `false`. `enforced: true`
is only ever recorded when the environment was scrubbed AND cleanup
succeeded.

`scripts/check-ai-probe-execution.mjs` accepts an optional second argument
(`ai-probe-execution.json`) and validates this shape for every execution
record — spawned runs must be consistent (`enforced: true` requires
`env_scrubbed: true` and `cleanup_status: "success"`), and statically
rejected records must record `enforced: false`. `cargo test -p pramaan-sandbox` and `cargo test -p pramaan-cli fuzz`
include adversarial tests proving a fake secret env var never reaches the
child, a fail-closed setup failure never claims a scrubbed environment, and a
forced cleanup failure is surfaced rather than swallowed.

Accepted probes must pass all of these checks:

- contain the `pramaan-accepted-probe` marker;
- avoid blocked network/process/filesystem tokens;
- bind to changed behavior through a risk ID, target basename, or
  `pramaan-bind`;
- compile or run successfully under the language command.

Rejected probes stay in the artifact with `rejection_reason`. This is
intentional: a rejected generated probe is useful reviewer evidence about what
Pramaan refused to trust.

## Probe Kinds

- `regression_assertion`
- `property_invariant`
- `differential_input`
- `security_sink_source_check`
- `mutation_targeted_test`
- `fixture_snapshot_challenge`

## Honest Limits

- Phase 28.25 does not call a hosted model.
- Phase 28.26 executes only safe-marker bounded probes; arbitrary generated code
  is rejected rather than run.
- Rust probes are compile-checked first; deeper test-harness integration remains
  future language-depth work.
- A probe with `requires_execution` is residual risk, not mitigation.
- A rejected probe is evidence, not failure of the whole bundle.
- Provider output must remain reproducible enough to audit through prompt hash,
  model/provider metadata, and recorded candidate code.
