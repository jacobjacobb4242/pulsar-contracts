# Webhook Signature Verification

Addresses: [BE-013] — Webhook service has no signature verification on outbound payloads.

## Overview

Every webhook payload delivered to a merchant endpoint is signed with an
HMAC-SHA256 using a per-merchant secret key. The signature is included in the
`X-Pulsar-Signature` HTTP header so merchants can verify that the payload
originated from Pulsar and has not been tampered with in transit.

## Header format

```
X-Pulsar-Signature: sha256=<lowercase-hex-encoded-HMAC-SHA256>
```

Example:

```
X-Pulsar-Signature: sha256=3ecb4b2e1a3f7c6d...
```

## How to verify (merchant side)

### Python

```python
import hmac
import hashlib

def verify_pulsar_signature(body: bytes, secret: bytes, header: str) -> bool:
    """Returns True if the payload is authentic."""
    expected = "sha256=" + hmac.new(secret, body, hashlib.sha256).hexdigest()
    # Use compare_digest to prevent timing attacks
    return hmac.compare_digest(expected, header)
```

### Node.js

```js
const crypto = require('crypto');

function verifyPulsarSignature(body, secret, header) {
  const sig = 'sha256=' + crypto
    .createHmac('sha256', secret)
    .update(body)
    .digest('hex');
  // Use timingSafeEqual to prevent timing attacks
  // (it throws on a length mismatch, so check that first)
  const expected = Buffer.from(sig);
  const received = Buffer.from(header || '');
  return expected.length === received.length &&
    crypto.timingSafeEqual(expected, received);
}
```

### Go

```go
import (
    "crypto/hmac"
    "crypto/sha256"
    "encoding/hex"
    "fmt"
)

func verifyPulsarSignature(body []byte, secret []byte, header string) bool {
    mac := hmac.New(sha256.New, secret)
    mac.Write(body)
    expected := "sha256=" + hex.EncodeToString(mac.Sum(nil))
    return hmac.Equal([]byte(expected), []byte(header))
}
```

## Implementation notes

- The HMAC is computed over the **raw request body bytes** before JSON parsing.
  Always read the raw body before deserialising to avoid subtle encoding discrepancies.
- The per-merchant secret is generated at registration, returned once by
  `POST /webhooks`, and stored encrypted (AES-256-GCM) in the webhook database.
- Signing is performed by `signPayload` in `services/webhook/src/signature.ts`.
  `contracts/payment-processing-contract/src/webhook.rs` (scaffold feature) is a
  reference implementation only and is not part of the deployed contract.
- Reject any delivery that arrives without the `X-Pulsar-Signature` header or
  where verification fails; do not process the payload.
