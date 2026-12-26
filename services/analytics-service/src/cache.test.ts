// SPDX-License-Identifier: MIT
import { describe, it, mock } from "node:test";
import assert from "node:assert/strict";
import { AnalyticsCache } from "./cache";

describe("AnalyticsCache TTL expiry", () => {
  it("evicts expired entries and calls the loader again", async (t) => {
    let now = 0;
    t.mock.method(Date, "now", () => now);
    const cache = new AnalyticsCache(1);
    const loader = mock.fn(async () => "value");

    assert.equal(await cache.getOrCompute("key", loader), "value");
    assert.equal(await cache.getOrCompute("key", loader), "value");
    assert.equal(loader.mock.callCount(), 1);

    now = 1100;
    assert.equal(await cache.getOrCompute("key", loader), "value");
    assert.equal(loader.mock.callCount(), 2);
    assert.equal(cache.size, 1);
  });
});
