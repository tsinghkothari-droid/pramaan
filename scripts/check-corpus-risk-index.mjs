import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const corpusPath = path.join(root, "corpus", "adversarial-scenarios-v0.1.json");
const indexPath = path.join(root, "corpus", "risk-family-index.json");
const write = process.argv.includes("--write");

const corpus = JSON.parse(fs.readFileSync(corpusPath, "utf8"));

const FAMILY_RANGES = [
  ["claim_scope", 1, 10],
  ["oracle_integrity", 11, 20],
  ["sandbox_reproducibility", 21, 30],
  ["static_hallucination", 31, 40],
  ["public_api_compatibility", 41, 50],
  ["runtime_behavior", 51, 60],
  ["mutation_quality", 61, 70],
  ["property_fuzz", 71, 80],
  ["bundle_integrity", 81, 90],
  ["ci_supply_chain", 91, 95],
  ["demo_corpus", 96, 100],
];

function riskFamily(riskId) {
  const match = /^R-(\d{3})$/.exec(riskId);
  if (!match) return "unknown";
  const num = Number(match[1]);
  for (const [family, low, high] of FAMILY_RANGES) {
    if (num >= low && num <= high) return family;
  }
  return "unknown";
}

const scenarios = Array.isArray(corpus.scenarios) ? corpus.scenarios : [];

const familyScenarioCounts = {};
const familyRiskIdCounts = {};
const riskIdScenarioCounts = {};

for (const [family] of FAMILY_RANGES) {
  familyScenarioCounts[family] = 0;
  familyRiskIdCounts[family] = 0;
}
familyScenarioCounts.unknown = 0;
familyRiskIdCounts.unknown = 0;

for (const scenario of scenarios) {
  const riskIds = Array.isArray(scenario.risk_ids) ? scenario.risk_ids : [];
  const familiesTouchedByThisScenario = new Set();
  for (const riskId of riskIds) {
    const family = riskFamily(riskId);
    familyRiskIdCounts[family] = (familyRiskIdCounts[family] ?? 0) + 1;
    familiesTouchedByThisScenario.add(family);
    riskIdScenarioCounts[riskId] = (riskIdScenarioCounts[riskId] ?? 0) + 1;
  }
  for (const family of familiesTouchedByThisScenario) {
    familyScenarioCounts[family] = (familyScenarioCounts[family] ?? 0) + 1;
  }
}

const generatedIndex = {
  schema_version: "pramaan.corpus_risk_family_index/v1",
  source_corpus: "corpus/adversarial-scenarios-v0.1.json",
  total_scenarios: scenarios.length,
  families: FAMILY_RANGES.map(([family, low, high]) => ({
    family,
    risk_id_range: `R-${String(low).padStart(3, "0")}..R-${String(high).padStart(3, "0")}`,
    scenario_count: familyScenarioCounts[family] ?? 0,
    risk_id_reference_count: familyRiskIdCounts[family] ?? 0,
  })),
  risk_id_scenario_counts: Object.fromEntries(
    Object.entries(riskIdScenarioCounts).sort(([a], [b]) => a.localeCompare(b)),
  ),
};

const errors = [];

if (scenarios.length === 0) {
  errors.push("corpus has no scenarios; cannot build a meaningful index");
}

for (const { family, scenario_count } of generatedIndex.families) {
  if (family === "unknown") continue;
}

if (familyScenarioCounts.unknown > 0 || familyRiskIdCounts.unknown > 0) {
  errors.push(
    `${familyRiskIdCounts.unknown} risk id reference(s) did not map to a known family (unrecognized R-xxx values)`,
  );
}

const uncoveredFamilies = generatedIndex.families
  .filter((entry) => entry.scenario_count === 0)
  .map((entry) => entry.family);
if (uncoveredFamilies.length > 0) {
  errors.push(`families with zero scenario coverage: ${uncoveredFamilies.join(", ")}`);
}

if (write) {
  fs.writeFileSync(indexPath, `${JSON.stringify(generatedIndex, null, 2)}\n`);
  console.log(`Wrote ${indexPath}`);
} else {
  if (!fs.existsSync(indexPath)) {
    errors.push(`${indexPath} does not exist; run with --write to generate it`);
  } else {
    const onDisk = fs.readFileSync(indexPath, "utf8");
    const expected = `${JSON.stringify(generatedIndex, null, 2)}\n`;
    if (onDisk !== expected) {
      errors.push(
        `${indexPath} is out of sync with the corpus; run 'node scripts/check-corpus-risk-index.mjs --write' and commit the result`,
      );
    }
  }
}

if (errors.length > 0) {
  console.error("Corpus risk-family index check failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}

console.log("Corpus risk-family index ok");
console.log(`scenarios: ${generatedIndex.total_scenarios}`);
for (const entry of generatedIndex.families) {
  console.log(`${entry.family} (${entry.risk_id_range}): ${entry.scenario_count} scenarios`);
}
