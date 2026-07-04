# Confidence Vote

Pramaan's confidence vote is a reviewer-facing summary of receipt evidence. It
does not prove that a pull request is correct. It answers a narrower question:
"given the receipts we have, which risks are still visible, which evidence is
missing, and should a reviewer fail, warn, or continue?"

## Artifact

`pramaan confidence explain <bundle>` writes:

- `confidence.json`: schema-versioned machine-readable evidence using
  `pramaan.confidence.v1`.
- `confidence.md`: the same decision in reviewer-readable form.
- `receipts/confidence-vote.receipt.json`: a receipt that links the two
  artifacts so the bundle manifest can hash and later sign them.

The command rebuilds `bundle.manifest.json` when writing into a bundle
directory, so Phase 29 can sign or attest the confidence artifact digests.

## Algorithm v0.1

The initial algorithm is `pramaan-confidence-v0.1-uncalibrated`. It uses
deterministic starter weights until Phase 34 has enough labeled outcomes for
calibration.

1. Convert every non-confidence receipt into a vote: `safe`, `risky`, or
   `abstain`.
2. Apply hard gates before score aggregation.
3. Group receipts into dependency clusters such as `test_quality`,
   `supply_chain`, `static_semantic`, and `scope`.
4. Discount later votes from the same cluster so oracle, mutation, and
   property/fuzz evidence do not get counted as independent proof.
5. Penalize skipped and not-applicable stages as uncertainty.
6. Add statistical notes where receipts expose enough metadata.

## De-Correlation Rule

Oracle, mutation, and property/fuzz receipts share fixtures and issue scope:
a single weakened or missing test can surface as an oracle-integrity failure,
a surviving mutant, and a failed generated counterexample all at once. Those
three receipts are one signal observed three ways, not three independent
pieces of evidence, so every part of a risky vote's score contribution — both
the weight term and the fixed floor — is scaled by the same
`dependency_discount_percent` used for that receipt's cluster and position.
The first receipt seen in a cluster (by stage-name sort order) keeps its full
weight; every subsequent receipt in the same cluster is discounted, and nets
out to a smaller marginal risk contribution than the first. This is exercised
directly by
`confidence_does_not_triple_count_correlated_test_quality_evidence` in
`crates/pramaan-core/src/lib.rs`, which pins the exact discounted marginal
values so a regression that re-introduces an undiscounted component fails
loudly instead of silently inflating risk for correlated evidence.

## Hard Gates

Hard gates dominate the final decision and cannot be averaged away. v0.1
detects:

- failed oracle-integrity receipts, including weakened/deleted/skipped tests
  and sensitive fixture churn;
- failed bundle-integrity or attestation-style receipts;
- required attestation/signature metadata that is explicitly invalid, failed,
  missing-required, or tied to an untrusted identity;
- unsupported or unexecuted critical evidence paths such as required
  property/fuzz execution for a high-risk diff;
- explicitly untrusted plugin provenance;
- stages that exhausted their maximum evidence budget;
- the bundle itself failing hash-linked integrity verification
  (`HG-BUNDLE-TAMPER-001`) — see "Bundle Integrity Comes Before Voting" below.

If a hard gate fires, the decision is `fail` even if other stages look clean.

## Bundle Integrity Comes Before Voting

`pramaan confidence explain` runs `pramaan-bundle`'s manifest/digest
verification (the same check `pramaan bundle verify` performs) before it
reads a single receipt. If that check fails — a tampered receipt byte, a
forged risk reference, a rewritten status, or any other digest mismatch —
confidence never reads or votes on receipt content from that bundle. It
instead emits a dedicated hard-fail artifact (`HG-BUNDLE-TAMPER-001`, zero
votes, `receipt_count: 0`) and does not rewrite the bundle manifest, so a
bundle that already failed integrity is never silently re-hashed into a
falsely "healed" one.

Digest verification alone proves **self-consistency only**: every digest it
checks — per-receipt digests and `integrity.manifest_digest` — can be
recomputed offline, without any key, by whoever rewrote the receipts. So for
a bundle whose manifest claims signing status `signed`, `confidence explain`
also runs full DSSE signature verification (the same chain as
`pramaan bundle verify-signature`, unpinned). The signed in-toto statement
pins the pre-tamper manifest digest, which a manifest-rewriting attacker
cannot regenerate without the signing key; any signature failure is treated
as the same `HG-BUNDLE-TAMPER-001` hard fail. Unpinned embedded-key
verification is tamper evidence, not identity proof (`docs/signing.md`) — a
key-pinned `pramaan bundle verify-signature --public-key <key>` remains the
authoritative identity check.

For an **unsigned** bundle (no signing metadata, or status other than
`signed`), digest self-consistency is the strongest check available, and
unsigned bundles are legitimate in the normal pipeline
(`verify` → `confidence explain` → `sign`, since signing is the final step
and rebuilding the manifest invalidates an existing signature). Confidence
does not hard-fail these; instead it appends a visible limitation to the
artifact stating that integrity rests on digest self-consistency only and a
tamper that also rewrites the manifest digests cannot be excluded.

### Exit-code contract

`pramaan confidence explain` is **descriptive**: it exits `0` for every
decision, including a tamper-induced `fail` — uniform with its behavior for
any other `fail` decision. Do not gate CI or scripts on its exit code. Gate
on `pramaan bundle verify` / `pramaan bundle verify-signature` exit codes,
or parse the `decision` field from the emitted `confidence.json`. The tamper
evidence is reported through the artifact's `decision` and hard gate, plus a
stderr line naming the integrity error.

## Statistical Notes

Mutation evidence records a Wilson 95 percent lower bound for kill rate when
`mutants_killed` and `mutants_total` metadata are present. This prevents a tiny
sample from looking stronger than it is.

Property/fuzz evidence records a rule-of-three residual-risk upper bound when a
zero-failure run includes `generated_input_count`. A clean fuzz run only bounds
the generated input distribution; it is not evidence that every input is safe.

## Calibration Status

All v0.1 confidence artifacts are marked `uncalibrated`. They are useful for
audit and review prioritization, but they are not merge authority. Phase 34 is
responsible for replacing or validating starter weights using reviewer
overrides, labeled outcomes, Brier score, log loss, and reliability diagrams.

## Reviewer Rule

Treat `pass` as "no hard gate and enough current receipt evidence to continue
normal review." Treat `warn` as "review the missing or weak evidence before
merging." Treat `fail` as "do not merge until the hard-gated evidence is fixed
or explicitly overridden with a recorded human reason."
