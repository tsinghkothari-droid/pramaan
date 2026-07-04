# Plugin And Adapter Evidence

Pramaan v0.1 keeps plugins intentionally boring: subprocess adapters may emit
receipts and artifacts, but skipped or missing adapters must remain visible.

## Mutation Adapters

The current mutation adapters are orchestrator wrappers around existing tools:

| Language | Tool | Evidence mode |
| --- | --- | --- |
| Python | `mutmut` | `tool_executed`, `missing_tool`, or `not_applicable` |
| TypeScript/JavaScript | StrykerJS | `tool_executed`, `missing_tool`, or `not_applicable` |
| Rust | `cargo-mutants` | `tool_executed`, `missing_tool`, or `not_applicable` |

When a tool is missing, Pramaan writes a skipped receipt with the command it
would have run, the changed-file filter, the timeout, and the still-open risk
IDs. It does not place mutation risk IDs in `mitigated_risks`.

## Property And Differential Fuzz Adapters

The differential fuzz stage discovers conservative pure-function candidates and
compares base/head behavior on a deterministic generated corpus. The evidence
records seeds, corpus hash, replay path, generated input count, and divergence
classification.

The receipt also records adapter availability:

- `hypothesis_available`
- `fast_check_available`
- `tool_backed`
- `adapter`
- `execution_status`
- `tool_version`
- `deterministic_input_count`
- `tool_generated_case_count`
- `raw_output_digest`

`tool_backed=false` means Pramaan produced deterministic replay evidence, not a
real Hypothesis or fast-check campaign. That distinction is part of the product
surface: absence of a tool is evidence the reviewer needs, not a pass.

Phase 28.1 adds safe generated-harness execution when the tool is actually
available and a conservative pure-function candidate exists:

- Python uses a generated Hypothesis harness with bounded examples, deadline,
  deterministic settings, and a recorded raw-output digest.
- TypeScript uses a generated fast-check harness with bounded runs, seed, and
  a recorded raw-output digest. The generated JavaScript harness uses a small
  arithmetic evaluator rather than dynamic `Function(...)` evaluation.
- Harness-discovered failures are promoted into canonical divergences and
  replay/counterexample artifacts.
- Harness nonzero exits and timeouts are represented as structured evidence;
  they do not disappear as a green pass.
- If either tool is missing, the receipt remains deterministic replay evidence
  and `adapter_availability.reason` explains why.

### Phase 28.2: process-level sandbox hardening

Whenever a Hypothesis or fast-check harness is actually spawned (`tool_backed`
harnesses only — the deterministic fallback path spawns no child process), the
child runs under a `pramaan_sandbox::SandboxPolicy`, the same primitive used by
the AI probe executor (see `docs/ai-probe-generator.md`):

- **Scrubbed environment.** `Command::env_clear()` runs first; only `PATH`,
  `HOME`, `LANG`, the enumerated POSIX `LC_` set (`LC_ALL`, `LC_CTYPE`, `LC_COLLATE`, `LC_MESSAGES`, `LC_MONETARY`, `LC_NUMERIC`, `LC_TIME` — not a `LC_` prefix match), and `TMPDIR`/`TEMP`/`TMP` survive. Every other parent
  variable (tokens, `GITHUB_*`, `AWS_*`, etc.) does not reach the child. The
  fast-check harness additionally receives a synthesized `NODE_PATH` pointing
  at the repo's `node_modules`, since its cwd moves into the sandbox scratch
  root and can no longer resolve `fast-check` via Node's normal upward
  `node_modules` walk.
- **Isolated working directory.** Each harness run gets its own scratch
  directory under `<fuzz-out>/sandbox/`; the child's cwd is pinned there. The
  harness source file itself is still written to `<fuzz-out>/tool-harness/`
  (not inside the sandbox) since that is what the child reads and executes —
  the sandbox boundary applies to the child's environment and cwd, not to
  read access to the harness script Pramaan generated for it.
- **Post-run cleanup with evidence.** The scratch directory is removed after
  the harness finishes; success or failure is recorded honestly.

`differential-fuzz.json`'s `sandbox_policy` field (present whenever a harness
child process was spawned, absent otherwise) carries the same shape as the
probe executor's evidence:

```json
{
  "schema_version": "pramaan.sandbox_policy_evidence.v1",
  "env_scrubbed": true,
  "vars_removed_count": 47,
  "allowlisted_vars": ["HOME", "PATH", "TMPDIR"],
  "sandbox_root": "target/pramaan-fuzz/sandbox/sandbox-hypothesis-...",
  "cleanup_status": "success",
  "enforced": true,
  "limitations": ["Process-level sandbox only: ... not an OS container or seccomp boundary (Phase 21 scope)."]
}
```

This is **process-level isolation only** (env allowlist + scratch-directory
cwd), not an OS container or seccomp boundary; OS-level sandboxing remains
Phase 21. Fail-closed: if the sandbox scratch root cannot be created, the
harness is never spawned and the evidence honestly records `env_scrubbed:
false`, `enforced: false`, with the reason in `limitations`. If cleanup fails,
`cleanup_status: "failed"` carries a non-empty `cleanup_error` and `enforced`
flips to `false` — never silently swallowed.

`scripts/check-fuzz-harness-evidence.mjs` validates this shape whenever a
harness actually ran, including cross-field consistency: `enforced: true` is
rejected unless `env_scrubbed` is true AND `cleanup_status` is `success`. `cargo test -p pramaan-sandbox` and
`cargo test -p pramaan-cli fuzz` include adversarial tests proving a fake
secret env var never reaches the child, a fail-closed setup failure never
claims a scrubbed environment, and a forced cleanup failure is surfaced
rather than swallowed.

Validate a generated fuzz evidence file with:

```powershell
node scripts/check-fuzz-harness-evidence.mjs target/pramaan-fuzz/differential-fuzz.json
```

Recorded divergences can be inspected with:

```powershell
pramaan replay target/pramaan/fuzz --case "<stable-id>#<input-index>"
```

This is metadata replay of the recorded case. When Hypothesis or fast-check ran,
the bundle also records harness and raw-output paths in adapter availability
metadata so the execution can be audited without treating the generated harness
as a proof of correctness.

## Trust Rules

- Plugins run as subprocess JSON adapters for v0.1. A plugin receives a JSON
  request on stdin and emits JSON receipts/artifacts on stdout or into its
  assigned output directory.
- Plugin receipts must include `plugin_identity` and `plugin_permissions`.
- Plugins may emit receipts and artifacts, but they must not modify prior
  receipts or bundle manifests.
- Plugin output paths must be relative bundle paths; parent traversal,
  backslashes, and absolute paths are rejected.
- Third-party plugins should use `subprocess`, `container`, or future `wasm`
  isolation. `in_process` is reserved for workspace-owned internal code.
- Adapter output should be hash-linked when it is used for a policy decision.

The protocol shape is captured in `schemas/plugin_protocol.schema.json`.
Bundle construction now rejects plugin receipts with high/critical trust
findings such as missing identity, dangerous write permissions, untrusted
unsigned provenance, no sandbox boundary, or path escape attempts.

Allowed v0.1 permissions:

```json
{
  "may_emit_receipts": true,
  "may_emit_artifacts": true,
  "may_read_previous_receipts": false,
  "may_modify_previous_receipts": false,
  "may_modify_manifest": false
}
```

Any plugin that needs broader permissions is out of scope until there is a
separate signed plugin registry and review process.

## Agent Harness Boundary

Agent harnesses are consumers of Pramaan evidence, not privileged plugins. A
Claude Code/Codex/Cursor-style wrapper may call:

```powershell
pramaan agent done-gate --base <base-ref> --head <head-ref> --out target/pramaan-agent
```

or:

```powershell
pramaan agent explain --bundle target/pramaan-agent
```

The returned `agent_decision` JSON is derived from receipts and policy results.
Harnesses must not rewrite receipts, manifests, plugin identity, or policy
outcomes. If the decision is `block`, the agent should stop and repair the
blocking stage or ask a human for explicit override.
