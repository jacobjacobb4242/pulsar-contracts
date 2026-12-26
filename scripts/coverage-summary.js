// SPDX-License-Identifier: MIT
// Prints a Markdown coverage table for one package (GitHub step summary).
// Usage: node scripts/coverage-summary.js <package-dir> [job-status]
const fs = require("node:fs");
const path = require("node:path");

const [pkg, status = "unknown"] = process.argv.slice(2);
const file = path.join(pkg, "coverage", "coverage-summary.json");

console.log(`## Node coverage: ${pkg}\n\nJob status: ${status}\n`);
if (!fs.existsSync(file)) {
  console.log("No coverage report was produced.");
} else {
  const { total } = JSON.parse(fs.readFileSync(file, "utf8"));
  console.log("| Metric | Coverage | Covered / Total |\n|---|---|---|");
  for (const metric of ["lines", "statements", "functions", "branches"]) {
    const { pct, covered, total: count } = total[metric];
    console.log(`| ${metric} | ${pct}% | ${covered} / ${count} |`);
  }
}
