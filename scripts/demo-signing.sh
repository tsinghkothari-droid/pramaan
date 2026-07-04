#!/usr/bin/env bash
#
# demo-signing.sh — end-to-end demo of native Ed25519 + DSSE bundle signing.
#
# Everything here runs offline: no network, no OIDC, no transparency log. It
# generates a key, signs a real proof bundle's in-toto statement into a DSSE
# envelope, verifies it, and proves that tampering is caught.
#
# Usage: scripts/demo-signing.sh
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

example_bundle="$repo_root/.planning/reports/phase-26.1-live-action-artifact"
if [ ! -f "$example_bundle/bundle.manifest.json" ]; then
  echo "example bundle not found at $example_bundle" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
echo "==> scratch workspace: $work"

echo "==> building pramaan"
cargo build -q
bin="$repo_root/target/debug/pramaan"

echo
echo "==> 1. generate an Ed25519 key pair (private files are created 0600)"
"$bin" key generate --out-dir "$work/keys" --name demo

echo
echo "==> 2. copy a real proof bundle and sign its in-toto statement"
cp -R "$example_bundle" "$work/bundle"
"$bin" bundle sign "$work/bundle" --key "$work/keys/demo.json"

echo
echo "==> 3. verify the signature, pinned to the public key we trust"
echo "    (this bundle's verdict is not PASSED, so we pass --allow-nonpassing)"
"$bin" bundle verify-signature "$work/bundle" \
  --public-key "$work/keys/demo.pub.json" --allow-nonpassing

echo
echo "==> 4. an UNPINNED check is deliberately NOT authoritative (exits non-zero)"
if "$bin" bundle verify-signature "$work/bundle" --allow-nonpassing >/dev/null 2>&1; then
  echo "    UNEXPECTED: unpinned verification was treated as authoritative" >&2
  exit 1
fi
echo "    OK: unpinned signature reported as non-authoritative"

echo
echo "==> 5. tamper the signed statement — verification must now fail"
python3 - "$work/bundle/attestations/bundle.in-toto.json" <<'PY'
import json, sys
path = sys.argv[1]
doc = json.load(open(path))
doc["predicate"]["verification_result"] = "PASSED"  # forge a passing verdict
json.dump(doc, open(path, "w"), indent=2)
PY
if "$bin" bundle verify-signature "$work/bundle" \
    --public-key "$work/keys/demo.pub.json" --allow-nonpassing >/dev/null 2>&1; then
  echo "    SECURITY FAILURE: tampered bundle verified" >&2
  exit 1
fi
echo "    OK: tampered bundle correctly rejected"

echo
echo "==> demo complete — the signature is real, offline-verifiable, and tamper-evident"
