import assert from "node:assert/strict";
import http from "node:http";
import { AddressInfo } from "node:net";
import { after, before, describe, it } from "node:test";
import express from "express";
import type { Pool } from "pg";
import { createRouter } from "./api";
import { deliver } from "./deliver";
import { decryptSecret, encryptSecret } from "./secrets";
import { signPayload, verifySignature } from "./signature";
import { allWebhooks, setPool } from "./store";

const MERCHANT = "GMERCHANT";

describe("signature", () => {
  it("matches the RFC 4231 HMAC-SHA256 test vector", () => {
    assert.equal(
      signPayload("Jefe", "what do ya want for nothing?"),
      "sha256=5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
    );
  });

  it("rejects a tampered body, wrong secret, or missing header", () => {
    const header = signPayload("secret", "body");
    assert.equal(verifySignature("secret", "body", header), true);
    assert.equal(verifySignature("secret", "tampered", header), false);
    assert.equal(verifySignature("other", "body", header), false);
    assert.equal(verifySignature("secret", "body", undefined), false);
  });
});

describe("signed delivery", () => {
  let encrypted: string | null = null;
  let received: { headers: http.IncomingHttpHeaders; body: Buffer }[] = [];
  let target: http.Server;
  let api: http.Server;
  const urlOf = (s: http.Server) => `http://127.0.0.1:${(s.address() as AddressInfo).port}`;
  const listen = (s: http.Server) =>
    new Promise<void>((resolve) => s.listen(0, "127.0.0.1", () => resolve()));

  before(async () => {
    process.env.WEBHOOK_SECRET_ENCRYPTION_KEY = "ab".repeat(32);
    process.env.ALLOW_INSECURE_WEBHOOKS = "true";
    setPool({
      query: async (sql: string, params: string[]) => {
        if (sql.startsWith("INSERT INTO webhooks")) encrypted = params[3];
        return { rows: [{ secret_encrypted: encrypted }], rowCount: 1 };
      },
    } as unknown as Pool);
    target = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on("data", (c) => chunks.push(c));
      req.on("end", () => {
        received.push({ headers: req.headers, body: Buffer.concat(chunks) });
        res.end("ok");
      });
    });
    api = http.createServer(express().use(createRouter("http://127.0.0.1", "CTEST")));
    await Promise.all([listen(target), listen(api)]);
  });

  after(() => {
    target.close();
    api.close();
    setPool(null);
  });

  const postJson = (path: string, body: object) =>
    fetch(urlOf(api) + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });

  it("signs deliveries with the secret issued at registration", async () => {
    const res = await postJson("/webhooks", { merchantAddress: MERCHANT, url: urlOf(target) });
    assert.equal(res.status, 201);
    const { secret } = (await res.json()) as { secret: string };
    assert.match(secret, /^[0-9a-f]{64}$/);

    // Neither the cache, the read endpoint nor the database holds the plaintext.
    assert.ok(!JSON.stringify(allWebhooks()).includes(secret));
    const read = await fetch(`${urlOf(api)}/webhooks/${MERCHANT}`);
    assert.ok(!(await read.text()).includes(secret));
    assert.ok(encrypted && !encrypted.includes(secret));

    received = [];
    await deliver(MERCHANT, urlOf(target), {
      event: "payment_processed",
      contractId: "CTEST",
      ledger: 1,
      timestamp: 1,
      data: { id: "1", internal: "stripped" },
    });
    assert.equal((await postJson("/webhooks/test", { merchantAddress: MERCHANT })).status, 200);

    assert.equal(received.length, 2);
    for (const { headers, body } of received) {
      const header = headers["x-pulsar-signature"] as string;
      assert.match(header, /^sha256=[0-9a-f]{64}$/);
      assert.equal(verifySignature(secret, body, header), true);
    }
  });

  it("never sends an unsigned request when the merchant has no secret", async () => {
    encrypted = null;
    received = [];
    assert.equal((await postJson("/webhooks/test", { merchantAddress: MERCHANT })).status, 502);
    assert.equal(received.length, 0);
  });

  it("binds an encrypted secret to its merchant", () => {
    const value = encryptSecret("secret", "A");
    assert.equal(decryptSecret(value, "A"), "secret");
    assert.throws(() => decryptSecret(value, "B"));
  });
});
