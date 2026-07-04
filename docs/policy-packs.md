# Policy Packs

Pramaan policy packs are deterministic gate profiles. They are not LLM judges,
and they cannot override hard evidence such as weakened tests or bundle tamper.

## Built-In Profiles

| Profile | Use |
| --- | --- |
| `startup-fast` | Fast feedback for small teams. Failed/error stages block; timeouts are easier to treat as follow-up. |
| `open-source-maintainer` | Public OSS review where skipped tools must be visible but not every missing local tool should block. |
| `security-sensitive` | Auth, crypto, secrets, workflow, parser, oracle-sensitive, and verifier-surface changes. Escalates security-sensitive, agentic workflow-injection, and verifier-abuse risks. |
| `fintech-strict` | Regulated/high-risk code paths. Requires deeper fuzz/mutation evidence and hard-fails skipped/not-applicable stages. |
| `private-preview` | Honest early-pilot mode. This is the default because Pramaan is still pre-Alpha. |

List profiles:

```powershell
cargo run -p pramaan-cli -- policy list
```

Explain a bundle with a specific profile:

```powershell
cargo run -p pramaan-cli -- policy explain target/pramaan --profile security-sensitive
```

## GitHub Action

```yaml
- uses: pramaan/pramaan@v0
  with:
    policy-profile: security-sensitive
```

The profile currently affects policy explanation and exported decision
artifacts. The action's `fail-on` setting still controls job failure behavior
from the bundle `final_status`.

## Fixture Bundles and Parity Tests

Five deterministic fixture bundles cover the Phase 32.5 outcomes — pass,
warn, fail, waiver (a recorded `reviewer_override` that must never upgrade
the decision), and security-sensitive escalation (R-039/R-093 warning under
`private-preview`, hard-failing under `security-sensitive`). They are built
at test time with the same `Receipt::synthetic` + `build_manifest` helpers
the smoke tests use:

- `crates/pramaan-cli/tests/policy_support/mod.rs` — the fixture builders.
- `crates/pramaan-cli/tests/policy_fixtures.rs` — drives each fixture through
  `evaluate_policy` and `pramaan policy explain`, asserting exact decisions
  and gate/risk IDs, plus fail-closed negatives (skipped or missing stages
  never pass).
- `crates/pramaan-cli/tests/policy_parity.rs` — parity between the Rust
  built-ins and the exported artifacts: every `policy/*.json` must equal its
  Rust constructor exactly, and the `pramaan export rego` output must encode
  the same gate sets and produce the same decision as the Rust **default
  (private-preview) profile** for all five fixtures — checked both
  structurally and by evaluating the artifact in a real Rego interpreter
  (regorus). The exported Rego encodes the default profile ONLY: it has no
  `hard_gate_risk_ids`, so it does NOT reproduce `security-sensitive` or
  `fintech-strict` escalation (the security fixture that hard-fails under
  `security-sensitive` in Rust evaluates to `warning` under the exported
  Rego). Do not wire the export into a downstream OPA/Conftest gate as a
  substitute for a non-default profile; per-profile export is future work.

Run them with:

```sh
cargo test -p pramaan-cli --test policy_fixtures --test policy_parity
```
