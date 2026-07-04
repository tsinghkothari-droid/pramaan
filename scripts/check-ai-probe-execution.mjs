#!/usr/bin/env node
import fs from 'node:fs';

const [planPath, executionReportPath] = process.argv.slice(2);

if (!planPath) {
  console.error(
    'usage: node scripts/check-ai-probe-execution.mjs <executed-ai-probe-plan.json> [ai-probe-execution.json]',
  );
  console.error(
    'note: the first argument is the ProbePlanArtifact (ai-probe-plan.executed.json); the optional',
  );
  console.error(
    'second argument is the ProbeExecutionReport (ai-probe-execution.json) that carries sandbox_policy evidence.',
  );
  process.exit(2);
}

const plan = JSON.parse(fs.readFileSync(planPath, 'utf8'));
const probes = Array.isArray(plan.probes) ? plan.probes : [];
const accepted = probes.filter((probe) => probe.kept_or_rejected === 'kept');
const rejected = probes.filter((probe) => probe.kept_or_rejected === 'rejected');
const pending = probes.filter((probe) => probe.kept_or_rejected === 'pending_execution');

const failures = [];

if (plan.schema_version !== 'pramaan.probe.v1') {
  failures.push(`unexpected schema_version: ${plan.schema_version}`);
}
if (plan.accepted_count !== accepted.length) {
  failures.push(`accepted_count=${plan.accepted_count} but found ${accepted.length}`);
}
if (plan.rejected_count !== rejected.length) {
  failures.push(`rejected_count=${plan.rejected_count} but found ${rejected.length}`);
}
if (plan.pending_count !== pending.length) {
  failures.push(`pending_count=${plan.pending_count} but found ${pending.length}`);
}
if (pending.length > 0) {
  failures.push(`executed plans must not leave pending probes: ${pending.map((p) => p.probe_id).join(', ')}`);
}
for (const probe of accepted) {
  if (probe.sandbox_status !== 'executed_passed') {
    failures.push(`${probe.probe_id} is kept without executed_passed`);
  }
  if (!String(probe.execution_result || '').includes('executed_passed')) {
    failures.push(`${probe.probe_id} lacks executed_passed result text`);
  }
}
for (const probe of rejected) {
  if (!probe.rejection_reason) {
    failures.push(`${probe.probe_id} is rejected without rejection_reason`);
  }
  if (!['executed_failed', 'rejected_static'].includes(probe.sandbox_status)) {
    failures.push(`${probe.probe_id} rejected with invalid sandbox_status ${probe.sandbox_status}`);
  }
}

let sandboxRunsChecked = 0;
let rejectedRecordsChecked = 0;
if (executionReportPath) {
  const report = JSON.parse(fs.readFileSync(executionReportPath, 'utf8'));
  const executions = Array.isArray(report.executions) ? report.executions : [];
  if (typeof report.sandbox_root !== 'string' || report.sandbox_root.trim() === '') {
    failures.push('execution report sandbox_root must be a non-empty string');
  }
  for (const execution of executions) {
    const spawned = execution.sandbox_status !== 'rejected_static';
    const policy = execution.sandbox_policy;
    if (!policy) {
      // Every execution record must carry sandbox evidence — spawned runs
      // prove the applied boundary; statically rejected probes prove that
      // NO boundary was applied (enforced=false), so a lying enforced=true
      // cannot hide among them.
      failures.push(
        spawned
          ? `${execution.probe_id} spawned a command but has no sandbox_policy evidence`
          : `${execution.probe_id} was statically rejected but has no sandbox_policy evidence`,
      );
      continue;
    }
    if (spawned) {
      sandboxRunsChecked += 1;
    } else {
      rejectedRecordsChecked += 1;
    }
    if (policy.schema_version !== 'pramaan.sandbox_policy_evidence.v1') {
      failures.push(`${execution.probe_id} sandbox_policy.schema_version is missing or unexpected`);
    }
    if (typeof policy.env_scrubbed !== 'boolean') {
      failures.push(`${execution.probe_id} sandbox_policy.env_scrubbed must be boolean`);
    }
    if (typeof policy.vars_removed_count !== 'number' || policy.vars_removed_count < 0) {
      failures.push(`${execution.probe_id} sandbox_policy.vars_removed_count must be a non-negative number`);
    }
    if (typeof policy.sandbox_root !== 'string' || policy.sandbox_root.trim() === '') {
      failures.push(`${execution.probe_id} sandbox_policy.sandbox_root must be a non-empty string`);
    }
    if (!['success', 'failed', 'not_attempted'].includes(policy.cleanup_status)) {
      failures.push(`${execution.probe_id} sandbox_policy.cleanup_status is invalid: ${policy.cleanup_status}`);
    }
    if (policy.cleanup_status === 'failed' && !policy.cleanup_error) {
      failures.push(`${execution.probe_id} sandbox_policy.cleanup_status=failed must record cleanup_error`);
    }
    if (policy.enforced === false && (!Array.isArray(policy.limitations) || policy.limitations.length === 0)) {
      failures.push(`${execution.probe_id} sandbox_policy.enforced=false must carry a visible limitation`);
    }
    // Cross-field consistency: `enforced: true` is a claim that the full
    // boundary was applied and held — a lie unless the environment was
    // actually scrubbed AND cleanup actually succeeded.
    if (policy.enforced === true && policy.env_scrubbed !== true) {
      failures.push(
        `${execution.probe_id} sandbox_policy.enforced=true requires env_scrubbed=true (cannot claim an enforced boundary without a scrubbed environment)`,
      );
    }
    if (policy.enforced === true && policy.cleanup_status !== 'success') {
      failures.push(
        `${execution.probe_id} sandbox_policy.enforced=true requires cleanup_status=success, got ${policy.cleanup_status}`,
      );
    }
    if (!spawned && policy.enforced !== false) {
      failures.push(
        `${execution.probe_id} was statically rejected (no command spawned, no boundary applied) but claims enforced=${policy.enforced}`,
      );
    }
  }
}

if (failures.length) {
  console.error('AI probe execution validation failed:');
  for (const failure of failures) {
    console.error(`- ${failure}`);
  }
  process.exit(1);
}

console.log(
  `AI probe execution validation ok: accepted=${accepted.length}, rejected=${rejected.length}, pending=${pending.length}`,
);
if (executionReportPath) {
  console.log(
    `sandbox_policy checked for ${sandboxRunsChecked} spawned probe run(s) and ${rejectedRecordsChecked} statically rejected record(s)`,
  );
} else {
  console.log('sandbox_policy not checked: no execution report path was provided');
}
