import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const evidencePath = process.argv[2]
  ? path.resolve(root, process.argv[2])
  : path.join(root, "target", "pramaan-fuzz", "differential-fuzz.json");

const evidence = JSON.parse(fs.readFileSync(evidencePath, "utf8"));
const errors = [];

function fail(message) {
  errors.push(message);
}

if (evidence.schema_version !== "pramaan.differential_fuzz.v1") {
  fail("unexpected differential fuzz schema_version");
}

if (!evidence.adapter_availability) {
  fail("missing adapter_availability");
} else {
  const availability = evidence.adapter_availability;
  if (typeof availability.tool_backed !== "boolean") {
    fail("adapter_availability.tool_backed must be boolean");
  }
  if (typeof availability.reason !== "string" || availability.reason.trim() === "") {
    fail("adapter_availability.reason must explain tool-backed or fallback mode");
  }
  if (availability.tool_backed) {
    for (const token of [
      "safe generated harness executed",
      "raw_output_digest=sha256:",
      "harness_path=",
      "raw_output_path=",
    ]) {
      if (!availability.reason.includes(token)) {
        fail(`tool-backed evidence reason missing ${token}`);
      }
    }
    if (!["hypothesis", "fast_check"].includes(evidence.adapter)) {
      fail(`tool-backed adapter must be hypothesis or fast_check, got ${evidence.adapter}`);
    }
    if (typeof availability.tool_version !== "string" || availability.tool_version.length === 0) {
      fail("tool-backed evidence must include structured tool_version");
    }
    if (typeof availability.tool_generated_case_count !== "number" || availability.tool_generated_case_count <= 0) {
      fail("tool-backed evidence must include positive tool_generated_case_count");
    }
    if (availability.execution_status !== "passed") {
      fail(`tool-backed evidence must have passed execution_status, got ${availability.execution_status}`);
    }
  } else {
    const status = availability.execution_status || "not_attempted";
    if (
      !availability.reason.includes("deterministic replay evidence was selected") &&
      !["failed", "timeout", "error"].includes(status)
    ) {
      fail("fallback evidence must explicitly say deterministic replay was selected or carry failed/timeout/error status");
    }
    if (evidence.adapter !== "deterministic_simulated" && !["hypothesis", "fast_check"].includes(evidence.adapter)) {
      fail(`fallback adapter should be deterministic_simulated or a failed tool adapter, got ${evidence.adapter}`);
    }
  }
}

if (evidence.adapter_availability && evidence.adapter_availability.execution_status &&
    evidence.adapter_availability.execution_status !== "not_attempted") {
  // A harness child process was actually spawned (passed, failed, or timed
  // out) — sandbox-policy evidence must be present and honest, never silently
  // missing and never claiming a boundary that was not enforced.
  const policy = evidence.sandbox_policy;
  if (!policy) {
    fail("a harness child process ran but sandbox_policy evidence is missing");
  } else {
    if (policy.schema_version !== "pramaan.sandbox_policy_evidence.v1") {
      fail("sandbox_policy.schema_version is missing or unexpected");
    }
    if (typeof policy.env_scrubbed !== "boolean") {
      fail("sandbox_policy.env_scrubbed must be boolean");
    }
    if (typeof policy.vars_removed_count !== "number" || policy.vars_removed_count < 0) {
      fail("sandbox_policy.vars_removed_count must be a non-negative number");
    }
    if (typeof policy.sandbox_root !== "string" || policy.sandbox_root.trim() === "") {
      fail("sandbox_policy.sandbox_root must be a non-empty string");
    }
    if (!["success", "failed", "not_attempted"].includes(policy.cleanup_status)) {
      fail(`sandbox_policy.cleanup_status is invalid: ${policy.cleanup_status}`);
    }
    if (typeof policy.enforced !== "boolean") {
      fail("sandbox_policy.enforced must be boolean");
    }
    if (policy.enforced === false && (!Array.isArray(policy.limitations) || policy.limitations.length === 0)) {
      fail("sandbox_policy.enforced=false must carry a visible limitation explaining why (fail closed)");
    }
    if (policy.cleanup_status === "failed" && !policy.cleanup_error) {
      fail("sandbox_policy.cleanup_status=failed must record cleanup_error (never swallow a cleanup failure)");
    }
    if (policy.env_scrubbed === true && !Array.isArray(policy.allowlisted_vars)) {
      fail("sandbox_policy.allowlisted_vars must be an array when env_scrubbed is true");
    }
    // Cross-field consistency: `enforced: true` is a claim that the full
    // boundary was applied and held. It is a lie unless the environment was
    // actually scrubbed AND cleanup actually succeeded.
    if (policy.enforced === true && policy.env_scrubbed !== true) {
      fail("sandbox_policy.enforced=true requires env_scrubbed=true (cannot claim an enforced boundary without a scrubbed environment)");
    }
    if (policy.enforced === true && policy.cleanup_status !== "success") {
      fail(`sandbox_policy.enforced=true requires cleanup_status=success, got ${policy.cleanup_status}`);
    }
  }
}

if (typeof evidence.generated_input_count !== "number" || evidence.generated_input_count <= 0) {
  fail("generated_input_count must be positive");
}
if (typeof evidence.deterministic_input_count !== "number" || evidence.deterministic_input_count <= 0) {
  fail("deterministic_input_count must be positive");
}
if (typeof evidence.tool_generated_case_count !== "number") {
  fail("tool_generated_case_count must be numeric");
}
if (typeof evidence.corpus_hash !== "string" || !evidence.corpus_hash.startsWith("sha256:")) {
  fail("corpus_hash must be sha256-prefixed");
}
if (!Array.isArray(evidence.limitations) || evidence.limitations.length === 0) {
  fail("limitations must remain visible");
}

if (errors.length > 0) {
  console.error("Fuzz harness evidence validation failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}

console.log("Fuzz harness evidence ok");
console.log(`adapter: ${evidence.adapter}`);
console.log(`tool_backed: ${evidence.adapter_availability.tool_backed}`);
console.log(`generated_input_count: ${evidence.generated_input_count}`);
if (evidence.sandbox_policy) {
  console.log(
    `sandbox_policy: env_scrubbed=${evidence.sandbox_policy.env_scrubbed}, vars_removed_count=${evidence.sandbox_policy.vars_removed_count}, sandbox_root=${evidence.sandbox_policy.sandbox_root}, cleanup_status=${evidence.sandbox_policy.cleanup_status}, enforced=${evidence.sandbox_policy.enforced}`,
  );
} else {
  console.log("sandbox_policy: not_attempted (no harness child process was spawned)");
}
