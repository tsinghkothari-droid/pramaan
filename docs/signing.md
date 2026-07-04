# Signing and Offline Attestation

Pramaan bundles can be signed and verified offline today with a native
Ed25519 key. This is real cryptography over the bundle's in-toto statement,
not a readiness plan or a "signable" placeholder: signing produces a
spec-pure [DSSE](https://github.com/secure-systems-lab/dsse/blob/master/protocol.md)
v1 envelope, and verification checks it with strict Ed25519 verification.

It does not claim to be Sigstore/Fulcio keyless signing, a Rekor transparency
log entry, or CI-backed provenance identity. It proves that whoever holds a
specific Ed25519 private key signed a specific bundle statement — nothing
about *who* that is beyond the key itself. See [Security model](#security-model)
and [What is still planned](#what-is-still-planned) below.

## Key generation

```bash
pramaan key generate --out-dir . --name pramaan-signing-key
```

Flags:

- `--out-dir DIR` (default `.`): directory to write the key files into.
- `--name NAME` (default `pramaan-signing-key`): base name for the emitted
  files.
- `--force`: overwrite existing key files instead of refusing.

This generates an Ed25519 key pair from the OS CSPRNG and writes four files:

| File | Contents | Permissions |
| --- | --- | --- |
| `NAME.json` | Private key, Pramaan JSON format (`private_key_b64`, `public_key_b64`, `key_id`) | created with `0600` |
| `NAME.pub.json` | Public key, Pramaan JSON format | default |
| `NAME.pem` | Private key, PKCS#8 PEM (`BEGIN PRIVATE KEY`) | created with `0600` |
| `NAME.pub.pem` | Public key, SPKI PEM (`BEGIN PUBLIC KEY`) | default |

The private-key files (`NAME.json` and `NAME.pem`) are created with `0600`
permissions atomically at creation time — the mode is applied as the file is
created, so there is no window in which the secret is world-readable.

The command prints a `key_id` of the form `sha256:<hex of raw public key
bytes>` and a warning that the private-key files are secrets: anyone who has
`NAME.json` or `NAME.pem` can forge Pramaan signatures. Do not commit or share
them.

You can sign or verify with either the JSON or the PEM form — `bundle sign`
and `bundle verify-signature` accept both.

## Signing a bundle

```bash
pramaan bundle sign target/pramaan --key pramaan-signing-key.json
```

`--key` accepts either the private-key JSON or the PKCS#8 PEM.

`bundle sign`:

1. Verifies the bundle's hash integrity first (refuses to sign a
   already-inconsistent bundle).
2. (Re)emits the offline in-toto attestation so its statement binds to the
   *current* `bundle.manifest.json` digest — including the signing metadata
   about to be added, so the signing block is itself covered by the manifest
   digest and is tamper-evident.
3. Signs the exact on-disk statement bytes (never a re-serialized copy) into a
   DSSE v1 envelope with payload type `application/vnd.in-toto+json`, written
   to `attestations/bundle.in-toto.dsse.json`.
4. Records signing metadata in `bundle.manifest.json` under
   `integrity.signing`: `mode: "native_ed25519_offline"`, `status: "signed"`,
   the signer's `key_id`, `public_key_b64`, and `signature_path`.
5. Self-verifies the result before returning — a signature Pramaan cannot
   verify is treated as worse than no signature at all.

Sample output:

```text
Pramaan bundle signed
bundle: target/pramaan
statement: target/pramaan/attestations/bundle.in-toto.json
dsse_envelope: target/pramaan/attestations/bundle.in-toto.dsse.json
payload_sha256: sha256:...
key_id: sha256:...
verify with: pramaan bundle verify-signature target/pramaan --public-key <public-key>
```

## Verifying a signature

```bash
pramaan bundle verify-signature target/pramaan --public-key pramaan-signing-key.pub.json
```

Flags:

- `--public-key <path>`: pin the public key you trust (public-key JSON or SPKI
  PEM). See [key pinning](#key-pinning) below.
- `--allow-unpinned`: waive the pinning requirement (default OFF).
- `--allow-nonpassing`: waive the requirement that the bundle's
  `verification_result` be `PASSED` (default OFF).
- `--json`: emit a JSON report instead of human-readable text.

Verification runs the following cryptographic checks, in order:

1. **Bundle hash integrity** — every receipt and artifact hash in
   `bundle.manifest.json` still matches the files on disk.
2. **Statement binds to the manifest verdict** — the in-toto statement's VSA
   subject digest matches the current manifest digest, so the statement that
   was signed is the statement for *this* bundle's result, not a stale or
   substituted one.
3. **Strict Ed25519 signature verification** — the DSSE envelope's signature
   is checked against the actual public key bytes using `verify_strict`,
   which rejects malleable signatures and small-order keys. The verified
   payload is compared byte-for-byte against the on-disk statement.

A signature that does **not** cryptographically verify — a tampered statement
or receipt, a tampered signature, a pinned key that does not match, or an
unsigned bundle — always errors and exits non-zero.

### Authoritative vs. cryptographically-valid-but-not-authoritative

Passing the cryptographic checks is necessary but not sufficient. A signature
is only reported as **authoritative** when **both** of the following hold:

- the signer is **pinned** via `--public-key` (or `--allow-unpinned` is passed
  to waive this); **and**
- the bundle's `verification_result` is **`PASSED`** (or `--allow-nonpassing`
  is passed to waive this).

When both hold, the command prints the authoritative headline and **exits 0**:

```text
Pramaan bundle signature VERIFIED (authoritative)
bundle: target/pramaan
dsse_envelope: target/pramaan/attestations/bundle.in-toto.dsse.json
key_id: sha256:...
manifest_digest: sha256:...
verification_result: PASSED
key_trust: PINNED (matched the public key you provided)
```

Otherwise — an unpinned signature, or a signed bundle whose result is `FAILED`
or `WARNING` — the signature is cryptographically valid but Pramaan refuses to
call it authoritative. It prints the non-authoritative headline, lists the
blocker(s), and **exits non-zero (exit 1)**:

```text
Pramaan bundle signature is CRYPTOGRAPHICALLY VALID but NOT AUTHORITATIVE
bundle: target/pramaan
dsse_envelope: target/pramaan/attestations/bundle.in-toto.dsse.json
key_id: sha256:...
manifest_digest: sha256:...
verification_result: WARNING
key_trust: SELF-ASSERTED (no --public-key given; the signature is cryptographically valid but the signer identity is not pinned)
blockers:
  - signer is not pinned (pass --public-key, or --allow-unpinned to waive)
  - bundle verification_result is WARNING, not PASSED (pass --allow-nonpassing to waive)
```

This non-zero exit is deliberate. An unpinned signature or a signed
`FAILED`/`WARNING` bundle must not be mistaken for a green result by a
skimming reviewer or a `verify-signature && deploy` CI step. If you genuinely
want to accept one of those cases, opt in explicitly with the matching
`--allow-*` flag; that waiver is then visible in the command line and in the
JSON report.

### JSON output

`--json` emits a machine-readable report including:

- `signature_valid` — whether the cryptographic checks passed;
- `authoritative` — whether both the pinning and `PASSED` requirements were met
  (after any `--allow-*` waivers);
- `key_trust` — `PINNED` or `SELF-ASSERTED`;
- `blockers` — the list of reasons authoritativeness was withheld (empty when
  `authoritative` is true);
- plus `bundle`, `dsse_envelope`, `key_id`, `verification_result`, and
  `manifest_digest`.

Note that `signature_valid: true` with `authoritative: false` still exits
non-zero. Gate on `authoritative` (or the exit code), never on
`signature_valid` alone.

## Key pinning

The DSSE `keyid` field is an unauthenticated hint, not a trust anchor. A
bundle's signing metadata also embeds the signer's `public_key_b64` — but
that value comes from the bundle itself, so trusting it by default would mean
trusting whatever key the bundle author chose to record.

- **With `--public-key`**: the bundle's recorded key must match the key you
  supplied, or verification fails outright. The report is marked
  `key_trust: PINNED`. This is the only mode that gives you an actual trust
  decision — it says "the party holding *this specific key I already have*
  signed this bundle." It also satisfies the pinning half of the
  [authoritative](#authoritative-vs-cryptographically-valid-but-not-authoritative)
  requirement.
- **Without `--public-key`**: verification still cryptographically checks the
  signature against the key embedded in the bundle, and that check is real —
  tampering the signature, the statement, or the embedded key all still fail
  verification. But the report is marked `key_trust: SELF-ASSERTED`, because
  nothing outside the bundle confirms that the embedded key belongs to anyone
  in particular. A valid signature by an unknown key proves only that
  *someone* signed it — so this case is not authoritative and exits non-zero
  unless you pass `--allow-unpinned`.

Pin a key you obtained out-of-band (e.g. checked into your own trust store,
or fetched from a release page) whenever you need an actual trust decision.

## Security model

- **DSSE v1 Pre-Authentication Encoding (PAE)** is used for the signed
  message: `PAE(payloadType, payload)`. This is the standard DSSE
  construction and prevents cross-protocol signature confusion.
- **Strict Ed25519 verification** (`verify_strict`) is used, which rejects
  non-canonical ("malleable") signatures and small-order public keys —
  stronger than the permissive Ed25519 verification some libraries default
  to.
- **The signing block is covered by the manifest digest.** Signing metadata
  is written into `bundle.manifest.json` before the statement is (re-)emitted
  and signed, so an attacker cannot swap in a different key or status without
  breaking the manifest digest that verification already checks.
- **The `keyid` is never used for trust.** See [Key pinning](#key-pinning)
  above. Trust requires a public key you already have, supplied via
  `--public-key`.
- **`verify-signature` fails closed.** A cryptographically valid signature is
  reported as authoritative (exit 0) only when the signer is pinned and the
  bundle result is `PASSED`; an unpinned signature or a signed
  `FAILED`/`WARNING` bundle is flagged non-authoritative and exits non-zero
  unless explicitly waived with `--allow-unpinned` / `--allow-nonpassing`. A
  signature that does not verify at all always errors.

This has been verified end-to-end, including the following negative cases
(all correctly rejected):

- tampering the in-toto statement after signing;
- tampering a receipt referenced by the bundle;
- tampering the DSSE signature bytes;
- pinning a different (attacker-controlled) public key;
- running `verify-signature` against a bundle that was never signed.

## What this does not prove

Native Ed25519 signing proves that a holder of a specific offline key signed
a specific bundle statement, and that the statement is bound to the bundle's
actual verdict. It does not prove:

- which CI system, workflow, or human produced the bundle;
- that the signing key itself was generated or stored securely;
- anything backed by a certificate authority or transparency log.

If you need those properties, pin a public key you obtained and verified
out-of-band, and treat the signature as evidence from that specific key, not
as an identity claim.

## File outputs

Signing writes or updates:

- `attestations/bundle.in-toto.json` — the in-toto statement (re-emitted so
  its subject digest matches the current manifest).
- `attestations/bundle.in-toto.dsse.json` — the DSSE v1 envelope
  (`payloadType: application/vnd.in-toto+json`) wrapping that statement.
- `bundle.manifest.json` — gains `integrity.signing` with `mode`, `status`,
  `key_id`, `public_key_b64`, and `signature_path`.

## Cosign interop

Public keys are emitted as SPKI PEM (`BEGIN PUBLIC KEY`) and private keys as
PKCS#8 PEM (`BEGIN PRIVATE KEY`) — the encodings `cosign` and OpenSSL expect.
A third party can verify the DSSE envelope offline without Pramaan installed:

```bash
cosign verify-blob-attestation \
  --key pramaan-signing-key.pub.pem \
  --signature attestations/bundle.in-toto.dsse.json \
  --type custom --check-claims=false \
  <artifact-or---digest>
```

Notes and version caveats:

- cosign has no built-in VSA predicate alias, so use `--type custom`.
- Ed25519 is supported by cosign but is not its default key type.
- newer cosign versions may prefer `--bundle` over separate `--signature`
  flags; check your installed cosign's help output.

This interop path is offline verification of Pramaan's own signature. It is
not Sigstore/Fulcio keyless signing — see below.

## What is still planned

The following are **not** implemented and remain roadmap items:

- Sigstore/Fulcio keyless (OIDC) signing.
- Rekor transparency-log entries.
- cosign-managed encrypted key format.
- CI-backed provenance identity (e.g. GitHub OIDC-backed attestation).

`pramaan bundle cosign-plan` remains readiness evidence only — it reports
whether `cosign` is available and suggests a signing command, but it does not
itself prove CI identity. See [Cosign Signing Readiness](cosign-signing.md).

## Legacy offline attestation commands

`pramaan bundle attest` and `pramaan bundle verify-offline` remain available
for the hash-integrity-only VSA/in-toto path that predates native signing.
They do not produce or check a cryptographic signature.

```bash
pramaan bundle attest target/pramaan
pramaan bundle verify-offline target/pramaan
```

This writes:

- `attestations/bundle.vsa.json`
- `attestations/bundle.in-toto.json`

`bundle verify-offline` checks that the in-toto statement wraps the same VSA
predicate, that the VSA subject digest matches the current
`bundle.manifest.json` digest, that the reported VSA result matches Pramaan's
deterministic local policy mapping, and that the referenced `confidence.json`
digest matches the manifest when a confidence artifact is present. For an
actual signature over this material, use `pramaan bundle sign` instead.

### VSA result mapping

The local VSA result is deterministic:

- `FAILED` when the bundle final status is `failed` or `error`.
- `PASSED` when all stages passed and no residual or skipped risks are present.
- `WARNING` when the bundle is internally consistent but still carries residual
  or skipped risk.

That mapping is review evidence. It is not a merge authorization.

## GitHub Artifact Attestation

GitHub artifact attestation integration remains planned. For public
repositories, GitHub can provide an OIDC-backed provenance trail. For private
repositories, teams need to account for private visibility, retention policy,
and whether their artifact store preserves attestation material beside the
bundle.

Pramaan's manifest already has fields for artifact-attestation metadata. See
[Attestation Metadata](attestation.md).
