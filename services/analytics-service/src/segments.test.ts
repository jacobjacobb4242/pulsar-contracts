// SPDX-License-Identifier: MIT
import { after, before, beforeEach, describe, it, mock } from "node:test";
import assert from "node:assert/strict";
import { AddressInfo } from "node:net";
import { Server } from "node:http";
import { Pool } from "pg";
import { createAnalyticsApp } from "./api";

describe("GET /analytics/segments thresholds", () => {
  let server: Server;
  const query = mock.fn(async (_sql: string, _params: unknown[]) => ({ rows: [] }));

  before(async () => {
    process.env.ANALYTICS_API_KEYS = "test-key";
    mock.method(console, "error", () => {});
    mock.method(Pool.prototype, "query", query as never);
    server = createAnalyticsApp("postgres://unused").listen(0);
    await new Promise((resolve) => server.once("listening", resolve));
  });
  beforeEach(() => query.mock.resetCalls());
  after(() => {
    server.close();
    mock.restoreAll();
  });

  const get = (qs: string) =>
    fetch(`http://127.0.0.1:${(server.address() as AddressInfo).port}/analytics/segments${qs}`, {
      headers: { authorization: "Bearer test-key" },
    });

  for (const [name, qs, expected] of [
    ["defaults", "", [100, 1000]],
    ["custom values", "?lowThreshold=5000&highThreshold=50000.5", [5000, 50000.5]],
    ["one custom value", "?lowThreshold=500", [500, 1000]],
  ] as const) {
    it(`passes ${name} to the query`, async () => {
      assert.equal((await get(qs)).status, 200);
      const [sql, params] = query.mock.calls[0].arguments;
      assert.deepEqual(params.slice(2), expected);
      assert.match(sql, /total_spend < \$3::numeric THEN 'low'/);
      assert.match(sql, /total_spend < \$4::numeric THEN 'medium'/);
    });
  }

  for (const qs of [
    "?lowThreshold=1000&highThreshold=100",
    "?lowThreshold=100&highThreshold=100",
    "?lowThreshold=2000",
    "?lowThreshold=abc",
    "?lowThreshold=",
    "?lowThreshold=-1",
    "?lowThreshold=1&lowThreshold=2",
  ]) {
    it(`rejects ${qs} with 400`, async () => {
      const res = await get(qs);
      assert.equal(res.status, 400);
      assert.equal((await res.json()).error.code, "INVALID_THRESHOLD");
      assert.equal(query.mock.callCount(), 0);
    });
  }
});
