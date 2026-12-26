import crypto from "crypto";

// Signing secrets are encrypted at rest with AES-256-GCM. The merchant address
// is authenticated alongside, so a ciphertext cannot be moved to another row.
const IV_BYTES = 12;
const TAG_BYTES = 16;

/** Read and validate the encryption key; throws if missing or malformed. */
export function getEncryptionKey(): Buffer {
  const hex = process.env.WEBHOOK_SECRET_ENCRYPTION_KEY ?? "";
  if (!/^[0-9a-f]{64}$/i.test(hex)) {
    throw new Error("WEBHOOK_SECRET_ENCRYPTION_KEY must be set to 64 hex characters (32 bytes)");
  }
  return Buffer.from(hex, "hex");
}

export function encryptSecret(secret: string, merchantAddress: string): string {
  const iv = crypto.randomBytes(IV_BYTES);
  const cipher = crypto.createCipheriv("aes-256-gcm", getEncryptionKey(), iv);
  cipher.setAAD(Buffer.from(merchantAddress));
  const ciphertext = Buffer.concat([cipher.update(secret, "utf8"), cipher.final()]);
  return Buffer.concat([iv, cipher.getAuthTag(), ciphertext]).toString("base64");
}

export function decryptSecret(encrypted: string, merchantAddress: string): string {
  const raw = Buffer.from(encrypted, "base64");
  const decipher = crypto.createDecipheriv(
    "aes-256-gcm",
    getEncryptionKey(),
    raw.subarray(0, IV_BYTES),
    { authTagLength: TAG_BYTES },
  );
  decipher.setAAD(Buffer.from(merchantAddress));
  decipher.setAuthTag(raw.subarray(IV_BYTES, IV_BYTES + TAG_BYTES));
  return Buffer.concat([
    decipher.update(raw.subarray(IV_BYTES + TAG_BYTES)),
    decipher.final(),
  ]).toString("utf8");
}
