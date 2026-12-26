import crypto from "crypto";

export const SIGNATURE_HEADER = "X-Pulsar-Signature";

/** Generate a new per-merchant signing secret (64 hex characters). */
export function generateSecret(): string {
  return crypto.randomBytes(32).toString("hex");
}

/** Build the `sha256=<hex>` HMAC-SHA256 signature of the exact body bytes. */
export function signPayload(secret: string, body: string | Buffer): string {
  return "sha256=" + crypto.createHmac("sha256", secret).update(body).digest("hex");
}

/** Constant-time check of a received signature header, as a merchant would do. */
export function verifySignature(
  secret: string,
  body: string | Buffer,
  header: string | undefined,
): boolean {
  const expected = Buffer.from(signPayload(secret, body));
  const received = Buffer.from(header ?? "");
  return expected.length === received.length && crypto.timingSafeEqual(expected, received);
}
