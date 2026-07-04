import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const diffPath = process.argv[2]
  ? path.resolve(root, process.argv[2])
  : path.join(root, "target", "pramaan-minimum-lovable", "oracle-diff.json");

const diff = JSON.parse(fs.readFileSync(diffPath, "utf8"));
const tests = [...(diff.base?.tests ?? []), ...(diff.head?.tests ?? [])];
const errors = [];

if (tests.length === 0) {
  errors.push("oracle diff contains no tests");
}

// Phase 27.2 introduced a second honest contract alongside the
// parser-backed subset one: Python may report full-AST evidence
// (`engine: "python_ast_v1"`) when the `python3` stdlib-`ast` subprocess
// extractor ran successfully. TypeScript and Rust extraction -- and Python
// whenever the AST subprocess failed closed -- must keep reporting the
// original parser-backed subset contract with a non-empty fallback reason.
// Either way, metadata must never be silent about which mode produced it.
const FULL_AST_ENGINES = new Set(["python_ast_v1"]);

for (const test of tests) {
  const extractor = test.extractor ?? {};
  if (typeof extractor.engine !== "string" || extractor.engine.trim() === "") {
    errors.push(`${test.stable_id}: missing extractor.engine`);
  }
  if (typeof extractor.parser_version !== "string" || extractor.parser_version.trim() === "") {
    errors.push(`${test.stable_id}: missing parser_version`);
  }
  if (extractor.parser_available !== true) {
    errors.push(`${test.stable_id}: parser_available must be true for current extractors`);
  }
  if (!Array.isArray(extractor.unsupported_syntax) || extractor.unsupported_syntax.length === 0) {
    errors.push(`${test.stable_id}: unsupported_syntax must be non-empty`);
  }
  if (typeof extractor.disagreement_count !== "number") {
    errors.push(`${test.stable_id}: disagreement_count must be numeric`);
  }

  const isFullAst = FULL_AST_ENGINES.has(extractor.engine);
  if (isFullAst) {
    if (extractor.evidence_label !== "full_ast_python_cpython_ast_module") {
      errors.push(`${test.stable_id}: full-AST engine must use the full_ast_python_cpython_ast_module evidence label`);
    }
    if (extractor.fallback_reason !== null && extractor.fallback_reason !== undefined) {
      errors.push(`${test.stable_id}: full-AST evidence must not carry a subset fallback_reason`);
    }
  } else {
    if (
      typeof extractor.evidence_label !== "string" ||
      !extractor.evidence_label.includes("parser_backed_subset")
    ) {
      errors.push(`${test.stable_id}: missing parser-backed subset evidence label`);
    }
    if (
      typeof extractor.fallback_reason !== "string" ||
      !extractor.fallback_reason.includes("Full compiler AST integration is not enabled")
    ) {
      errors.push(`${test.stable_id}: fallback_reason must keep full-AST residual risk visible`);
    }
  }
}

if (errors.length > 0) {
  console.error("Oracle parser metadata validation failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}

console.log("Oracle parser metadata ok");
console.log(`tests_checked: ${tests.length}`);
