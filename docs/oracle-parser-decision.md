# Oracle Parser Dependency Decision

Last updated: 2026-07-05

Phase 27.1 evaluated full compiler/parser AST extraction for the first three
languages. The decision for v0.1 was conservative:

| Language | Full-parser option | Decision | Reason |
| --- | --- | --- | --- |
| Python | CPython `ast` through subprocess helper | Shipped in Phase 27.2 | Good fit: `ast` is stdlib, so no pip dependency is introduced. Subprocess protocol, version capture, and fail-closed fallback are implemented; see below. |
| TypeScript | TypeScript compiler API through Node subprocess | Defer as Phase 36 candidate | Correct option, but adds a Node/toolchain dependency and must handle project `tsconfig` safely. Not started. |
| Rust | `syn`, `ra_ap_syntax`, or rust-analyzer subprocess | Defer as Phase 36 candidate | `syn` misses full macro expansion; rust-analyzer is heavier but closer to compiler behavior. Macro-generated tests must remain explicit residual risk. Not started. |

## What Shipped in Phase 27.2 (Python only)

`.py` test files are now extracted with a full-AST subprocess path first:
`crates/pramaan-core/src/lib.rs` (`run_python_ast_extractor`,
`discover_python_tests_with_full_ast_attempt`) spawns `python3` running the
embedded, stdlib-only script `crates/pramaan-core/resources/oracle_ast_extractor.py`
over the file's source and parses its JSON stdout. The script imports only
`ast` and `json` from the Python standard library -- **stdlib-only is the
dependency pinning decision**, no pip package is introduced.

Fail-closed conditions, each recorded as a distinct `extractor.fallback_reason`
and each reverting `engine`/`evidence_label` to the parser-backed subset
contract for that file:

- `python3` missing from `PATH` (subprocess spawn error) -> `python3_unavailable: ...`
- non-zero exit from the script -> `python3_exit_<code>: ...`
- stdout that does not deserialize into the expected JSON shape -> `malformed_json_from_python3: ...`
- the subprocess exceeding a fixed timeout (5s) -> `subprocess_timeout_after_5000ms`
- source file larger than 5 MiB, refused before any subprocess is spawned -> `source_exceeds_size_cap_5242880_bytes: ...`

None of these produce a silent pass: every test in a file that fell back still
carries a `fallback_reason` string naming the concrete cause, per the
fail-closed non-negotiable in `CLAUDE.md`.

Attribution rules inside full-AST mode (evidence-integrity hardening after
adversarial review of the first slice):

- assertions inside a nested `def`/`async def`/`class` are NOT folded into
  the enclosing test -- they belong to the nested scope and may never
  execute;
- helper-call resolution follows Python scoping: a helper defined in the
  test's own scope shadows a module-level one of the same name, and
  module-level resolution considers only true module-level definitions
  (never a nested def from some other test's body);
- a helper name defined more than once in the winning scope is refused, not
  guessed: it is recorded in the test's `unresolved_helper_calls` and
  surfaced as the `unresolved_helper_call` signal token instead of silently
  attributing assertions the test may never run.

Pramaan's oracle evidence records parser metadata on every extracted test,
Python (either mode), TypeScript, or Rust:

- `parser_version` (`cpython-<version>` in full-AST mode)
- `fallback_reason` (`null` only in full-AST mode; always a string otherwise)
- `unsupported_syntax`
- `disagreement_count`

This makes the residual risk visible in receipts and `oracle-diff.json` instead
of hiding it behind an overbroad "parser-backed" label.

Validate metadata after an oracle run:

```powershell
node scripts/check-oracle-parser-metadata.mjs target/pramaan-minimum-lovable/oracle-diff.json
```

The checker enforces both contracts: Python tests with `engine ==
"python_ast_v1"` must carry the full-AST evidence label and no
`fallback_reason`; every other test (TypeScript, Rust, and Python-in-fallback)
must keep the parser-backed subset evidence label and a non-empty
`fallback_reason`.

## Claim Boundary

Pramaan may say:

- Python oracle extraction attempts full compiler AST parsing (`ast` module)
  via a stdlib-only `python3` subprocess, and records which mode actually ran
  on each test;
- TypeScript and Rust oracle extraction is deterministic and parser-backed
  for the supported subset;
- parser metadata and unsupported syntax are recorded in oracle evidence for
  every language and mode;
- full compiler AST extraction for TypeScript and Rust remains a planned
  hardening path (Phase 36).

Pramaan must not say:

- TypeScript or Rust oracle extraction is full compiler AST backed;
- Python oracle extraction is full-AST backed unconditionally -- it is
  conditional on `python3` being available and the subprocess succeeding;
  fallback cases stay parser-backed subset;
- macro-generated, dynamically generated, or custom-wrapper tests are fully
  covered, in any language or mode;
- parser metadata is equivalent to proof of complete test discovery.
