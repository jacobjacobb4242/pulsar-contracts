// SPDX-License-Identifier: MIT
/** Reads a positive integer from the environment, or `fallback` if unset/invalid. */
export function intFromEnv(name: string, fallback: number): number {
  const parsed = Number(process.env[name]);
  return Number.isInteger(parsed) && parsed > 0 ? parsed : fallback;
}
