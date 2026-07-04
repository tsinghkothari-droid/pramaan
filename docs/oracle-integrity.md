# Oracle Integrity

Oracle integrity is Pramaan's clearest first use case: a pull request can make
ordinary CI green by weakening the test oracle instead of fixing the behavior.

## Current Extractor Contract

Phase 27 hardens the deterministic parser subset for Python, TypeScript, and
Rust test files. Phase 27.1 adds parser metadata so unsupported full-AST cases
remain visible instead of being implied away. Phase 27.2 adds the first real
full-AST extraction path -- Python only -- while TypeScript and Rust stay on
the parser-backed subset:

| Language | Engine label | Mode | Covered |
| --- | --- | --- | --- |
| Python | `python_ast_v1` | full-AST (when `python3` is available and the subprocess succeeds) | `test_` functions (module-level and unittest-style class methods), bare `assert`, unittest `.assert*`/`.fail*` calls, `pytest.raises`/`self.assertRaises`, skip/xfail/parametrize decorators, and assertions inside a helper function the test calls -- the subset parser cannot see the last one at all. |
| Python | `python_indent_parser_v2` | parser-backed subset (fallback only) | Same subset contract as before: `test_` functions, decorators, skip/xfail markers, `assert`, `pytest.raises`, unittest-style `.assert*`, multiline assertions. |
| TypeScript | `typescript_balanced_call_parser_v2` | parser-backed subset | `test`/`it`/`each`/`skip`/`todo` blocks, `expect`, `assert`, chained multiline matchers, snapshot-sensitive signals. |
| Rust | `rust_attribute_brace_parser_v2` | parser-backed subset | `#[test]`, async test attributes, `#[ignore]`, `#[should_panic]`, assertion macros, multiline macro assertions. |

### Python full-AST mode (Phase 27.2)

For `.py` test files, Pramaan first tries a full-AST extraction path: it runs
`python3` as a subprocess over a small, self-contained, **stdlib-only** script
(`crates/pramaan-core/resources/oracle_ast_extractor.py`, embedded into the
binary via `include_str!`) that parses the file with Python's built-in `ast`
module and emits JSON describing every test function's assertions, skip/xfail/
parametrize decorators, `raises` blocks, and any assertions reachable through
a helper function the test calls. No pip dependency is introduced -- stdlib-only
*is* the dependency pinning decision from `docs/oracle-parser-decision.md`.

This closes a concrete gap in the subset parser: the subset extractor only
scans the lexical block from a test's `def` line to the next test's `def`
line, so it never sees an assertion that lives in a separately defined helper
function the test calls. Full-AST mode resolves the call and walks the
helper's body, and marks those assertions with the `assertion_via_helper`
signal token so the delta is visible in evidence, not just in code.

**Scope-correct attribution.** Assertions are attributed only to the scope
they belong to: an `assert` inside a nested `def` or `class` within a test is
never folded into the test's own assertion list (it may never execute).
Helper-call resolution follows Python scoping -- a helper defined in the
test's own body shadows a module-level one of the same name -- and a helper
name defined more than once in the winning scope is refused, not guessed:
the refusal is recorded in `unresolved_helper_calls` and surfaced as the
`unresolved_helper_call` signal token.

**Fail-closed fallback.** When `python3` is not on `PATH`, the subprocess
exits non-zero, its stdout is not valid JSON, it does not finish within the
fixed subprocess timeout, or the source file exceeds the 5 MiB size cap
(refused before spawning anything), Python falls back to the deterministic
subset parser -- the same one TypeScript and Rust always use -- and the
concrete failure reason (e.g. `python3_unavailable: ...`,
`malformed_json_from_python3: ...`, `subprocess_timeout_after_5000ms`,
`source_exceeds_size_cap_5242880_bytes: ...`) is recorded in that test's
`extractor.fallback_reason`. The fallback is never silent and never looks like
success: `evidence_label` reverts to `parser_backed_subset_not_full_python_ast`
and `engine` reverts to `python_indent_parser_v2` for every test in that file.

The extractor strips comments and string literal contents before detecting skip
markers and assertions in subset mode. This reduces false positives such as:

```text
"expect(value).toEqual(...)" inside a string
// it.skip("not a real skip")
```

Negative fixtures live under:

```text
examples/oracle-integrity/parser-negative-fixtures/
```

Parser metadata fixtures live under:

```text
examples/oracle-integrity/full-parser-metadata-fixtures/
```

Full-AST golden fixtures (AST-vs-subset delta, weakened/skipped/deleted
assertions) live under:

```text
examples/oracle-integrity/full-ast-fixtures/python/
```

Every extracted test records:

- `parser_version` (`cpython-<version>` in full-AST mode; `pramaan-*-parser-subset-v2` in subset mode);
- `fallback_reason` (`None` in full-AST mode; a concrete reason string in subset/fallback mode);
- `unsupported_syntax`;
- `disagreement_count`.

Validate metadata from an oracle run with:

```powershell
node scripts/check-oracle-parser-metadata.mjs target/pramaan-minimum-lovable/oracle-diff.json
```

## Honest Limit

TypeScript and Rust extraction is parser-backed subset evidence, not a full
compiler AST proof -- unchanged by Phase 27.2. Python extraction is full-AST
evidence *only* when the `python3` subprocess succeeds; every fallback case is
recorded, not hidden. Even in full-AST mode, Python coverage has explicit
residual risk: metaclass-generated unittest methods and test functions
assembled dynamically via `exec`/`eval` are not discovered (see
`extractor.unsupported_syntax`). Full-AST extraction for TypeScript and Rust
remains planned (Phase 27.2/36 candidates in `docs/oracle-parser-decision.md`).

Receipts should keep the wording precise:

- say "parser-backed subset" for TypeScript, Rust, and Python-in-fallback;
- say "full-AST" only for Python tests whose `extractor.engine ==
  "python_ast_v1"`;
- keep "full compiler AST-backed oracle extractors" marked planned/partial at
  the STATUS.md level -- Python is one language, not the whole claim;
- cite `docs/oracle-parser-decision.md` when explaining why TypeScript/Rust
  full-AST integration has not landed yet;
- preserve `R-011`, `R-014`, `R-020`, and `R-087` when weakened or changed
  oracle evidence remains for review.
