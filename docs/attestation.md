# Attestation Metadata

Pramaan v1 treats signing and attestation as evidence metadata, not as a magic
verdict. A bundle can be natively signed with an offline Ed25519 key, signable
locally for development, or carry GitHub artifact attestation metadata when
produced by CI.

## Native Ed25519 DSSE Signing

`pramaan bundle sign <bundle> --key <key>` produces a real, offline-verifiable
signature: a DSSE v1 envelope over the bundle's in-toto statement, signed with
an Ed25519 key, verified with strict Ed25519 verification via
`pramaan bundle verify-signature`. This is the primary signing path today. See
[Signing and Offline Attestation](signing.md) for key generation, signing,
verification, key pinning, and the security model.

When a bundle is natively signed, `bundle.manifest.json` carries:

```json
{
  "mode": "native_ed25519_offline",
  "status": "signed",
  "key_id": "sha256:...",
  "public_key_b64": "...",
  "signature_path": "attestations/bundle.in-toto.dsse.json"
}
```

This is distinct from the `local_dev` / `signable` metadata described below,
which predates native signing and carries no cryptographic signature at all.

## Local/Offline VSA Path (unsigned)

The `pramaan bundle attest` and `pramaan bundle verify-offline` commands
(documented in [Signing and Offline Attestation](signing.md)) produce a VSA
and in-toto statement with hash-integrity checks, but — unlike
`pramaan bundle sign` — no cryptographic signature. Prefer `pramaan bundle
sign` when you need a real, verifiable signature; use the VSA-only path only
where the older `bundle.vsa.json` shape is specifically required.

## Local Dev Signing

Local dev signing metadata uses:

```json
{
  "mode": "local_dev",
  "status": "signable",
  "dev_mode": true,
  "signable_digest": {
    "algorithm": "sha256",
    "value": "..."
  },
  "note": "Local dev signing metadata only; this is not CI-backed provenance."
}
```

`dev_mode: true` is required for local signing/signable output because a local
developer machine does not provide OIDC-backed CI identity, workflow context, or
an external transparency log by itself. This `local_dev`/`signable` shape
predates native Ed25519 signing and is not itself a signature — use
`pramaan bundle sign` for an actual cryptographic signature today.

## GitHub Artifact Attestation

When a bundle is produced in GitHub Actions, Pramaan can carry optional
artifact-attestation metadata:

- `issuer`: OIDC issuer, typically `https://token.actions.githubusercontent.com`.
- `subject`: attestation subject such as the repo/ref identity.
- `workflow`: workflow file or workflow identity that produced the bundle.
- `repository`: owner/repo that produced the bundle.
- `commit_sha`: commit SHA associated with the attested bundle.
- `transparency_mode`: public Rekor, GitHub private transparency, none, unknown,
  or other.

These fields identify where provenance came from. They do not replace receipt
hash checks, bundle verification, or review of residual risks.

## Risk Summary

Bundle and CLI summaries must keep risk families grouped by:

- `mitigated`
- `residual`
- `skipped`
- `not_applicable`

Pramaan v1 must not emit a single opaque trust score. The point of the summary
is to make skipped and residual risk visible beside the evidence that ran.
