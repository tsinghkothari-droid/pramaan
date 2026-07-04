# Policy and SARIF Export

Pramaan keeps its default policy in Rust for v0.1, but Phase 32 adds portable
exports so security teams can inspect the same evidence in familiar systems.
Phase 32.5 adds named built-in policy packs; see
[Policy Packs](policy-packs.md) for adoption guidance.

## SARIF

Export bundle findings to SARIF:

```powershell
cargo run -p pramaan-cli -- export sarif target/pramaan --out target/pramaan/pramaan.sarif.json
```

The SARIF file maps residual and skipped/not-applicable risk IDs to rules and
results. Locations point to the stage receipt that produced the evidence. This
is designed for GitHub code scanning ingestion, but it remains an evidence
surface: a SARIF warning is not a proof that the code is wrong, and a clean
SARIF file is not a proof that the code is correct.

## Rego

Export a starter Rego policy:

```powershell
cargo run -p pramaan-cli -- export rego --out target/pramaan/pramaan-default.rego
```

The Rego policy mirrors the Rust default (private-preview) policy gate for
gate: hard-fail failed/errored/timed-out stages, missing required stages,
skipped or not-applicable *required* stages, and exhausted stage budgets;
warn on residual risks, not-applicable risks, skipped optional stages, and
partial budget evidence. Its decision vocabulary matches the Rust policy
outcome exactly (`passed | warning | failed`).

Parity is enforced by tests, not by convention:
`crates/pramaan-cli/tests/policy_parity.rs` parses the exported gate sets and
rule shapes and requires the exported decision to match the Rust decision for
the five Phase 32.5 fixture bundles (pass/warn/fail/waiver/security
escalation) plus skipped/missing-stage fail-closed variants. The same file
checks every `policy/*.json` profile fixture for exact equality with its Rust
built-in. These are structural text checks — no OPA runtime runs in CI — so
they prove the exported artifact encodes the same gates, not that a
particular OPA deployment evaluates them. Run:

```sh
cargo test -p pramaan-cli --test policy_parity
```

## Agentic Workflow Injection

Pramaan also scans untrusted PR title/body and issue text for agentic workflow
injection patterns, including:

- requests to ignore governing instructions;
- shell/network execution snippets such as `curl ... | sh`;
- references to CI tokens or GitHub environment mutation;
- privileged workflow terms such as `pull_request_target`.

Those signals map to risk `R-093` and are recorded as claim-scope limitations.
They are warnings for human review, not an LLM judge.

## Verifier-Abuse Surface Changes

Phase 32.75 adds a path-based detector for changes that touch Pramaan's own
gate surface:

- `.github/workflows/*`
- `action.yml` / `action.yaml`
- verifier scripts under `scripts/`
- receipt/bundle schemas under `schemas/`
- checked fixtures and corpus examples under `examples/` and `corpus/`
- GSD readiness evidence under `.planning/`

These changes map to `R-094` or `R-095`. The private-preview policy treats them
as warnings because maintainers often legitimately update fixtures and docs.
The `security-sensitive` and `fintech-strict` profiles hard-fail these risks so
teams must explicitly review and override verifier-surface changes.
