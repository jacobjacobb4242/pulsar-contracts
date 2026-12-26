import { resolve } from "node:path";
import { resolveConfig } from "vite";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { validateEnv } from "./validateEnv";

describe("validateEnv", () => {
  it("accepts an environment with every required variable", () => {
    expect(() => validateEnv({ VITE_CONTRACT_ID: "CABC" })).not.toThrow();
  });

  it.each([undefined, "", "  ", "YOUR_CONTRACT_ID_HERE"])("rejects VITE_CONTRACT_ID=%j", (value) => {
    expect(() => validateEnv({ VITE_CONTRACT_ID: value })).toThrow(/VITE_CONTRACT_ID/);
  });
});

describe("vite startup", () => {
  const load = (command: "build" | "serve") =>
    // An unused mode keeps a developer's .env.<mode> files out of the test.
    resolveConfig({ configFile: resolve(__dirname, "../../vite.config.ts") }, command, "env-test");

  beforeEach(() => vi.stubEnv("VITEST", ""));
  afterEach(() => vi.unstubAllEnvs());

  it.each(["build", "serve"] as const)("fails %s when a required variable is missing", async (command) => {
    vi.stubEnv("VITE_CONTRACT_ID", "");
    await expect(load(command)).rejects.toThrow(/VITE_CONTRACT_ID/);
  });

  it("starts when the required variables are set", async () => {
    vi.stubEnv("VITE_CONTRACT_ID", "CABC");
    await expect(load("build")).resolves.toBeDefined();
  });
});
