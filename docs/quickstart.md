# Quickstart: Minimum Lovable Verifier Loop

This is the shortest public-review path for Pramaan today.

It demonstrates the product wedge:

```text
ordinary CI green -> Pramaan oracle receipt red -> bundle verifies -> reviewer can explain the blocker
```

Pramaan still produces evidence, not correctness proof.

## One Command

From the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/run-minimum-lovable-loop.ps1
```

The script writes:

```text
target/pramaan-minimum-lovable/
  bundle.manifest.json
  oracle-diff.json
  confidence.json
  confidence.md
  policy-explain.txt
  minimum-lovable-report.md
  receipts/
```

## What You Should See

The script first runs ordinary Python unit tests against the AI-style branch of
the weakened-test demo. Those tests pass.

Then Pramaan compares the base and head test oracles. The expected result is a
failed `oracle_integrity` receipt because the test stopped checking the exact
discounted total.

The reviewer-facing file is:

```text
target/pramaan-minimum-lovable/minimum-lovable-report.md
```

Read the `Blockers First` section. A reviewer should be able to say:

> CI is green because the test was weakened. Pramaan failed the oracle receipt,
> so this PR still needs human repair or explicit override.

## Inspect The Bundle

```powershell
cargo run -p pramaan-cli -- bundle verify target/pramaan-minimum-lovable
cargo run -p pramaan-cli -- policy explain target/pramaan-minimum-lovable --profile private-preview
cargo run -p pramaan-cli -- confidence explain target/pramaan-minimum-lovable
```

## Sign And Verify The Bundle

Bundles can be signed offline with a native Ed25519 key and verified without
any network access. See [Signing and Offline Attestation](signing.md) for the
full guide.

```powershell
cargo run -p pramaan-cli -- key generate --out-dir . --name pramaan-signing-key
cargo run -p pramaan-cli -- bundle sign target/pramaan-minimum-lovable --key pramaan-signing-key.json
cargo run -p pramaan-cli -- bundle verify-signature target/pramaan-minimum-lovable --public-key pramaan-signing-key.pub.json
```

`verify-signature` checks bundle hash integrity, that the in-toto statement
binds to the manifest verdict, and a strict Ed25519 signature over the DSSE
payload.

It only reports the signature as **authoritative** (headline "Pramaan bundle
signature VERIFIED (authoritative)", exit 0) when **both** the signer is pinned
via `--public-key` **and** the bundle's `verification_result` is `PASSED`. An
unpinned signature, or a signed `FAILED`/`WARNING` bundle, is reported as
"CRYPTOGRAPHICALLY VALID but NOT AUTHORITATIVE", lists the blocker(s), and
exits non-zero — so a `verify-signature && deploy` CI step cannot mistake it
for a green result. You can waive either requirement explicitly with
`--allow-unpinned` or `--allow-nonpassing`. A signature that does not verify at
all (tamper, wrong pinned key, unsigned bundle) also errors and exits
non-zero. See [Signing and Offline Attestation](signing.md).

## Manual UAT

Ask a fresh reviewer to open only:

```text
target/pramaan-minimum-lovable/minimum-lovable-report.md
```

Pass condition:

- They can identify the blocker in under 30 seconds.
- They do not describe Pramaan as proving correctness.
- They notice that skipped or missing evidence is residual risk, not success.

## What This Does Not Claim

- It is not a production v1 release.
- It is not calibrated confidence.
- Native Ed25519 signing proves a specific offline key signed a specific
  bundle, not a CI-backed identity; it is not Sigstore/Fulcio keyless
  signing, and there is no Rekor transparency-log entry.
- It is not full compiler-AST oracle extraction.
- It is not proof that every review assistant misses this case.
