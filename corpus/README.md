# Pramaan Adversarial Corpus

This directory contains public demo and evaluation scenarios for AI-code trust
failures that ordinary CI can miss.

The Phase 33 manifest is:

```text
corpus/adversarial-scenarios-v0.1.json
```

As of Phase 33's 75-scenario expansion, the manifest holds `ADV-001`..`ADV-075`
and `minimum_scenario_count: 75`.

The Phase 26.3 competitor-gap fixture manifest is:

```text
corpus/competitor-gap-fixtures.v0.1.json
```

The original starter manifest remains for compatibility:

```text
corpus/starter-adversarial-scenarios.json
```

## Validate

```powershell
node scripts/check-adversarial-corpus.mjs
```

Validate competitor-gap fixtures:

```powershell
node scripts/check-competitor-gap-fixtures.mjs
```

Validate the schema shape explicitly (required fields plus a hard check that
no scenario carries a property outside the schema's `additionalProperties:
false` allow-list):

```powershell
node scripts/check-adversarial-corpus-schema-shape.mjs
```

The validator checks:

- at least 25 scenarios (the corpus currently holds 75);
- unique `ADV-...` IDs;
- non-empty base/head/ordinary-CI/Pramaan/reviewer fields;
- known `R-...` risk ID shape;
- replay commands for every scenario;
- secure-code coverage for validation, authorization, deserialization,
  injection, crypto, and secrets;
- malicious verifier, malicious CI, overfitted AI, compromised plugin, and
  careless-AI adversary models.

## Phase 40 groundwork: risk-family index

`corpus/risk-family-index.json` is a machine-readable summary of how many
scenarios and risk-ID references map to each risk family (`claim_scope`,
`oracle_integrity`, ..., `demo_corpus`). It is generated and validated by:

```powershell
node scripts/check-corpus-risk-index.mjs --write   # regenerate after editing the corpus
node scripts/check-corpus-risk-index.mjs           # manual/local check that the index is in sync
```

The check fails if the index is stale relative to the corpus, if any risk ID
does not resolve to a known family, or if any family has zero scenario
coverage. This gives Phase 40 a stable, deterministic input for corpus-scale
metrics without recomputing family counts by hand.

Note: the `scripts/*.mjs` validators here are manual/local checks. The gate
that runs automatically with the test suite is the Rust coverage test
(`cargo test -p pramaan-core phase_33_adversarial_corpus`), which enforces the
75-scenario floor, risk-ID validity, and required category/adversary coverage.

The competitor-gap validator checks category-level examples for weakened
assertions, skipped tests, fixture drift, hallucinated APIs, false-green CI,
unsigned aggregate reports, and hidden skipped stages. Those fixtures compare
Pramaan's evidence model against adjacent tool categories, not against a named
product's latest hosted behavior.

## Scenario Status

| Status | Meaning |
| --- | --- |
| `implemented_demo` | Runnable public example exists under `examples/`. |
| `implemented_fixture` | Checked fixture exists but may not be a full repo demo. |
| `scenario_spec` | Risk-mapped scenario is defined; executable fixture remains future work. |

## Public Demo Path

Run normal CI on the implemented vulnerable PR:

```powershell
python -m unittest discover -s examples/vulnerable-python-pr/weakened-test -p "test_*.py"
```

Then run Pramaan oracle integrity:

```powershell
cargo run -p pramaan-cli -- oracle --base-repo examples/vulnerable-python-pr/base --head-repo examples/vulnerable-python-pr/weakened-test --out target/pramaan-demo/oracle
```

The inspection path for reviewers is:

```text
target/pramaan-demo/oracle/receipts/oracle-integrity.receipt.json
target/pramaan-demo/oracle/oracle-diff.json
examples/vulnerable-python-pr/risk-map.json
corpus/adversarial-scenarios-v0.1.json
```
