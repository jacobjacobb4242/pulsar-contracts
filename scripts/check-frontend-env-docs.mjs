#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Fails if the VITE_* variables in frontend/.env.example, the frontend README
// table, and the frontend source are not the same set.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const frontend = fileURLToPath(new URL("../frontend/", import.meta.url));
const read = (path) => readFileSync(join(frontend, path), "utf8");
const names = (text, pattern) => new Set([...text.matchAll(pattern)].map((m) => m[1]));

const source = readdirSync(join(frontend, "src"), { recursive: true })
  .filter((file) => /\.[jt]sx?$/.test(file) && !/\.test\./.test(file))
  .map((file) => read(join("src", file)))
  .join("\n");

const sets = {
  ".env.example": names(read(".env.example"), /^#?\s*(VITE_\w+)=/gm),
  "README.md": names(read("README.md"), /^\|\s*`(VITE_\w+)`/gm),
  "src/": names(source, /import\.meta\.env\??\.(VITE_\w+)/g),
};

let failed = false;
for (const name of new Set(Object.values(sets).flatMap((set) => [...set]))) {
  for (const [place, set] of Object.entries(sets)) {
    if (!set.has(name)) {
      console.error(`${name} is missing from frontend/${place}`);
      failed = true;
    }
  }
}
if (failed) process.exit(1);
console.log(`Frontend env docs in sync (${sets["README.md"].size} variables).`);
