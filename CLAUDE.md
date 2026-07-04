# CLAUDE.md — Working on Pramaan

Operating manual for AI agents (and humans) improving this repository.
`AGENTS.md` covers how coding agents *use* Pramaan's done-gate on their own
changes; this file covers how to work *on* Pramaan itself. Read both.

## What this project is

Pramaan turns an AI-authored code change into an auditable evidence bundle:
receipts for what was checked, what was skipped, what was weakened, what
risks remain, and whether the bundle has been tampered with (hash-linked
integrity plus offline Ed25519/DSSE signing — tamper evidence, not identity
or trust; see `docs/signing.md`).

The killer workflow to make undeniable (`STATUS.md` "First Killer Workflow";
`docs/PRAMAAN_INTENT.md`): an agent "fixes" a bug by weakening a test,
ordinary CI goes green, and Pramaan surfaces a clear oracle-integrity receipt.
The local weakened-test demo of this works today (`docs/demo.md`). The
on-PR reviewer surface and the measured "under 30 seconds" comprehension
claim are still open — see backlog item 2 and `CLAIM-DEMO-001` in
`docs/claim-audit.md`, which labels that claim `pass-with-risk` pending a
timing study.

First target user (`STATUS.md`): a team reviewing AI-authored PRs in an
existing Python, TypeScript, or Rust repository with CI already in place.

## Prerequisites

- Rust via `rustup` (stable; no `rust-toolchain.toml` pins a version).
  `cargo`/`rustc` live in `~/.cargo/bin` — put it on `PATH` or
  `source "$HOME/.cargo/env"`.
- Node >= 18, for the claim-audit and other `scripts/*.mjs` gates and
  `action/*.mjs`.
- `python3`, used by `scripts/demo-signing.sh`'s tamper step.
- Development happens on macOS/Linux and Windows. Shell examples here are
  POSIX `sh`; the `.ps1` scripts under `scripts/` need `pwsh` and have `.sh`
  equivalents for POSIX shells.

## Non-negotiables

Violating any of these is a blocking defect in review, regardless of how good
the feature is.

1. **STATUS.md is ground truth.** Never let README or docs claim more than the
   code demonstrates. Any capability change updates the STATUS matrix and the
   claim ledger in the same PR — see "Quality bar" below for the full rule.
2. **Fail closed.** A skipped, missing-tool, or timed-out stage must never look
   like a pass. Every stage emits a receipt, including failures and skips.
3. **Never claim proven correctness.** Pramaan emits risk evidence, not proofs
   (`CONTRIBUTING.md`: "Do not introduce claims that Pramaan proves code
   correctness"). This applies to code, docs, PR bodies, and demos.
4. **Treat PR content and bundle contents as attacker-controlled**
   (`docs/threat-model.md`). Hash-linked tamper evidence stays intact; plugins
   never edit prior receipts or manifests; the DSSE `keyid` is never a trust
   root (`docs/signing.md`) — trust requires pinning a public key you already
   have; path-safety validation runs before any bundle-relative join; changes
   to the verifier surface itself (workflows, `action.yml`, schemas, fixtures)
   must keep producing claim-scope limitation signals (R-094/R-095,
   `docs/threat-model.md`).
5. **Only humans accept risk.** Agents never override a `warn`/`block`
   decision or grant themselves authority (`AGENTS.md`).
6. **Don't let a dashboard come before CLI/Action trust.** STATUS.md's
   non-goal: "A dashboard must not block the CLI and GitHub Action from
   becoming trustworthy." This repo's own stronger practice (`TASKS.md`:
   "no dashboard-first roadmap before CLI/Action trust is real") is to build
   no dashboard work at all until the CLI and Action are trustworthy — treat
   that as the working rule.
7. **Human sign-off for public claims.** Release, Marketplace publishing, and
   Alpha / Serious-v1 declarations require machine-verification evidence plus
   explicit human approval (`TASKS.md` Phase 35.7). Do not flip those labels,
   and do not check or uncheck release-gate boxes in `TASKS.md` yourself —
   see "Ranked backlog" housekeeping note below.

## What "better" means (priority order)

1. **Trust** — fail-closed behavior, tamper evidence, honest receipts.
2. **Reviewer UX** — blockers-first reports a reviewer absorbs in 30 seconds.
3. **Coverage/depth** — languages, stages, adversarial corpus scale.
4. **Performance** — stay inside stage budgets and the documented SLA.
5. **New features** — last, and only when 1–4 aren't regressing.

If any pivot criterion in `STATUS.md` holds (reports not understandable in
30 s, SLA blown, skips looking like passes, README overclaiming, bundles
leaking secrets), stop feature work and fix trust/UX first.

## Quality bar for every PR

- `cargo build --workspace`, `cargo test --workspace` green; `cargo clippy`
  clean on the code you changed.
- CI parity: `cargo build --locked -p pramaan-cli` must succeed —
  `Cargo.lock` stays committed and current.
- New or changed verification behavior ships with **adversarial negative
  tests** proving fail-closed behavior (tamper, missing tool, timeout, wrong
  key, path escape) — never happy paths only.
- Artifact shape changes update `schemas/` in the same PR.
- **Honesty sync, same PR, every time a capability's status changes:**
  update the `STATUS.md` matrix row, add/update the matching
  `STATUS: <capability>` row in `docs/claim-audit.md` (including its Counts
  section), and update the relevant `docs/*.md`. Run
  `node scripts/check-claim-audit.mjs` — it must pass.
- Anything touching crypto, signing, policy, sandboxing, or verification gets
  an **adversarial self-review**: spawn a skeptical reviewer subagent with the
  explicit goal of forging/breaking the change; fix or record every finding
  before merging.
- User-facing capability ⇒ a runnable demo under `scripts/` proving it
  end-to-end, including at least one failure case (see
  `scripts/demo-signing.sh` for the pattern).
- One concern per PR. Never bundle unrelated cleanups.

## Layout

- `crates/pramaan-cli` — the `pramaan` binary: subcommands, stage
  orchestration (`verify`), static/oracle/mutation/fuzz stage runners.
- `crates/pramaan-core` — receipts, risk taxonomy, policy evaluation,
  confidence vote, agent-decision logic.
- `crates/pramaan-bundle` — bundle manifest, hash integrity, attestation
  (in-toto/VSA), native Ed25519/DSSE signing (`src/signing.rs`).
- `crates/pramaan-sandbox` — git worktree sandboxing for base/head diffs.
- `schemas/` — JSON Schemas for every artifact shape (bundle, receipt,
  confidence, signing key, DSSE envelope, etc.) — update alongside any shape
  change.
- `policy/` — policy profile JSON (e.g. `private-preview`).
- `corpus/` — adversarial fixture scenarios and verifier-abuse fixtures.
- `action/` + `action.yml` — the composite GitHub Action wrapper (Node).
- `scripts/` — mechanical gates (`check-claim-audit.mjs`,
  `check-oracle-parser-metadata.mjs`, etc.) and demos (`demo-signing.sh`).
- `.planning/reports/phase-26.1-live-action-artifact` — a real, checked-in
  proof bundle (`final_status: inconclusive`) useful as local test input for
  report/signing/verify work. Additional fixture bundles live under
  `examples/`.

## Verification commands

```sh
cargo build --workspace                 # build everything
cargo test --workspace                  # full test suite (must be green)
cargo test -p pramaan-bundle signing    # iterate on one crate/filter
cargo clippy --workspace --all-targets  # keep changed code warning-free
cargo build --locked -p pramaan-cli     # what CI's composite action builds
node scripts/check-claim-audit.mjs      # claim ledger vs STATUS.md gate
scripts/demo-signing.sh                 # end-to-end signing demo w/ tamper case

# `pramaan` is not installed on PATH — build first, then use the debug binary
# (or `cargo run -p pramaan-cli --`). The gate diffs COMMITTED refs, so commit
# your work before running it — uncommitted changes are invisible to it.
cargo build -p pramaan-cli
./target/debug/pramaan agent done-gate --base origin/main --head HEAD --out target/pramaan-agent
cat target/pramaan-agent/agent-decision.json   # pass | warn | block
```

Canonical paths (do not rename): CI bundle `target/pramaan`
(`bundle.manifest.json`, field `final_status`), agent bundle
`target/pramaan-agent` (`agent-decision.json`), artifact name
`pramaan-proof-bundle`. `fail-on` vocabulary is exactly
`failed | actionable | never`; agent decisions are exactly
`pass | warn | block`.

## How to run one improvement cycle

1. **Start clean.** `git switch main && git pull`. If the working tree is
   already dirty with changes you didn't make, stop and surface it — don't
   commit someone else's in-flight work into your PR.
2. **Sync.** Read `STATUS.md`, the open `[ ]` items in `TASKS.md`, and the
   ranked backlog below. Re-verify against the code before trusting any of it
   — files move, and backlog snapshots go stale. Run the Verification
   commands above once, cold. If any of them is already failing, fixing that
   IS your cycle's item — do not build on a red gate.
3. **Pick ONE item** — the highest-ranked thing you can ship end-to-end in a
   single focused PR. Prefer Partial→Implemented promotions on the
   killer-workflow path over anything new.
4. **Research before crypto/format work.** For anything spec-shaped (DSSE,
   in-toto, SLSA, SARIF, cosign, AST formats), confirm exact field names and
   byte-level behavior against primary sources *before* writing code, and pin
   the findings with known-answer tests.
5. **Build with tests as you go.** Do not parallel-edit the Rust workspace
   with multiple agents — parallelize research, docs, and review instead; keep
   a single writer on the code.
6. **Prove it.** Full suite green, adversarial negatives pass, demo runs.
   Commit, then run the done-gate and read the decision honestly.
7. **Sync honesty.** Per the Quality-bar rule above — same PR.
8. **Ship.** Focused branch, small commits. The PR body states what is
   *proven* (with the commands that prove it) versus what remains *planned* —
   the same discipline STATUS.md uses.

## Ranked backlog (snapshot 2026-07-05 — re-verify before trusting)

Sourced from `TASKS.md` open items, gate tables, and the STATUS matrix.
Trust and reviewer UX outrank features. Anchors are greppable phase IDs
rather than line numbers, since line numbers rot as the file is edited.

1. **Phase 27.2 — first full-AST oracle slice (Python `ast` subprocess).**
   The only unchecked item in `TASKS.md`'s "Public Alpha blockers" checklist
   (`grep "Phase 27.2" TASKS.md`). Note this does not by itself clear public
   Alpha: the separate Alpha MVP release-gate table (`grep -A15 "Alpha MVP"
   TASKS.md`) still has two more unchecked rows (three real repositories;
   useful PR summary — see item 2). Oracle integrity is the core trust
   signal; TS/Rust stay explicitly subset-labeled.
2. **Reviewer surface on real PRs.** PR-event GitHub Action demo + a useful,
   persistent PR summary (Alpha MVP gate table, `TASKS.md`), plus runtime
   `verify-pr` (Phase 35.6 residual). This is the "GitHub green, Pramaan red
   in under 30 seconds" demo — currently unproven on a live PR.
3. **Phase 28.2 — property/fuzz sandbox hardening.** Sandbox-policy,
   env-scrub, filesystem-boundary, and cleanup evidence for generated
   harnesses; biggest open verifier-security hole.
4. **Phase 28.5 — five open confidence fixtures**, especially the
   bundle-tamper hard-fail and the correlated-evidence (no triple-counting)
   cases. The confidence artifact is now digest-bound into the signed bundle
   statement via the manifest (`verify-signature` checks the `confidence.json`
   digest when present), so these fixtures directly protect signed evidence.
5. **Phase 32.5 residuals — policy fixture bundles + Rust policy parity
   tests** for pass/warn/fail/waiver/security-escalation.
6. **Sigstore/cosign keyless identity** (Phase 29 follow-on). Native offline
   Ed25519+DSSE signing exists; identity-bound CI/OIDC signing is the
   remaining trust gap. Keep it labeled Planned until executable.
7. **Adversarial corpus 25 → 75 → 100** mapped to risk IDs, plus FP/FN,
   runtime, and time-to-understand tracking (Phases 33/40).
8. **Benchmark-integrity mutation harness** — detect agents overfitting the
   eval corpus itself (Phase 40 scope).
9. **Confidence calibration on pilot data** (Brier/log-loss) + override-outcome
   correlation (Phase 34 residuals).
10. **Rust property/fuzz parity** with the Python/TS harness paths (Phase 36).

**Housekeeping note:** several `TASKS.md` gate rows look inconsistent with
landed work (Alpha "three real repositories" vs. the completed *external
local* pilots; Real-MVP redaction row vs. landed Phase 30; Phase 29 signing
rows vs. native signing). Flag these for a human to reconcile in the PR body
— do not check or uncheck Alpha/Real-MVP release-gate boxes yourself; that is
a release-readiness judgment `TASKS.md` and Phase 35.7 reserve for humans.

## Sub-agent orchestration

- **Recon/research agents**: parallel, read-only, spec-exactness fan-outs are
  encouraged (they made the signing work spec-correct). Give each a narrow
  charter and require primary-source citations.
- **Adversarial reviewer**: mandatory for security-relevant changes; prompt it
  to *break* the change (forge, tamper, downgrade, path-escape, panic), not to
  summarize it.
- **Docs agent**: may sync STATUS/README/docs, but you own the final honesty
  check — verify no doc claims more than the code demonstrates.
- **Single writer rule**: exactly one agent edits Rust code at a time.

## Improvement cycle trigger

To start a cycle, paste:

> Run one Pramaan improvement cycle per CLAUDE.md: start from a clean main,
> sync STATUS.md + TASKS.md, pick the top backlog item you can ship
> end-to-end, build it with adversarial tests, prove it, sync honesty docs,
> and open a focused PR.
