import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const schema = JSON.parse(
  fs.readFileSync(path.join(root, "schemas", "adversarial_corpus.schema.json"), "utf8"),
);
const corpus = JSON.parse(
  fs.readFileSync(path.join(root, "corpus", "adversarial-scenarios-v0.1.json"), "utf8"),
);

const topAllowed = new Set(Object.keys(schema.properties));
const itemSchema = schema.properties.scenarios.items;
const itemAllowed = new Set(Object.keys(itemSchema.properties));
const itemRequired = new Set(itemSchema.required);
const enums = {
  status: new Set(itemSchema.properties.status.enum),
  severity: new Set(itemSchema.properties.severity.enum),
  replay_kind: new Set(itemSchema.properties.replay_kind.enum),
};

let errors = [];

for (const key of Object.keys(corpus)) {
  if (!topAllowed.has(key)) errors.push(`top-level additionalProperties leak: ${key}`);
}
for (const key of schema.required) {
  if (!(key in corpus)) errors.push(`top-level missing required: ${key}`);
}

for (const scenario of corpus.scenarios) {
  const keys = Object.keys(scenario);
  for (const key of keys) {
    if (!itemAllowed.has(key)) errors.push(`${scenario.id}: additionalProperties leak: ${key}`);
  }
  for (const req of itemRequired) {
    if (!(req in scenario)) errors.push(`${scenario.id}: missing required field ${req}`);
  }
  if (!enums.status.has(scenario.status)) errors.push(`${scenario.id}: bad status enum ${scenario.status}`);
  if (!enums.severity.has(scenario.severity)) errors.push(`${scenario.id}: bad severity enum ${scenario.severity}`);
  if (!enums.replay_kind.has(scenario.replay_kind)) errors.push(`${scenario.id}: bad replay_kind enum ${scenario.replay_kind}`);
  if (!/^ADV-[0-9]{3}$/.test(scenario.id)) errors.push(`${scenario.id}: id fails pattern`);
  for (const risk of scenario.risk_ids ?? []) {
    if (!/^R-(00[1-9]|0[1-9][0-9]|100)$/.test(risk)) errors.push(`${scenario.id}: risk id fails range ${risk}`);
  }
}

if (errors.length > 0) {
  console.error("Schema shape validation failed:");
  for (const e of errors) console.error(`- ${e}`);
  process.exit(1);
}

console.log(`Schema shape ok: ${corpus.scenarios.length} scenarios, no additionalProperties leaks, all required fields present.`);
