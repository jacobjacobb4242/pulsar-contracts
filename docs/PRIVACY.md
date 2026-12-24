# Privacy and Data Protection Considerations

This document describes how the Stellar payment contract handles personal data, with a focus on obligations under the EU General Data Protection Regulation (GDPR) and comparable data protection regimes. It is intended for maintainers, integrators, and operators deploying or using this contract.

> **Important:** This document is a technical privacy assessment, not legal advice. Whether and how GDPR (or another privacy law) applies depends on your jurisdiction, your role, and the specific deployment. Consult qualified legal counsel before relying on this document for compliance decisions.

---

## 1. Personal Data Stored On-Chain

Stellar public keys (account addresses) are pseudonymous identifiers. Under GDPR, pseudonymous data that can be linked to an identifiable natural person — directly or in combination with other data — is generally treated as personal data. The contract stores the following data on-chain:

| Data | Where stored | Notes |
| --- | --- | --- |
| **Payer public key** | Contract storage / transaction records | Stellar account address (`G...`) of the account initiating a payment. |
| **Merchant public key** | Contract storage (merchant registration) | Stellar account address (`G...`) of the registered merchant receiving payments. |
| **Payment records** | Contract storage / emitted events | Amount, asset, timestamp, and the payer/merchant addresses associated with each payment. |
| **Payer payment history** | Derived from on-chain payment records | The set of payments attributable to a given payer address, readable by anyone. |
| **Merchant registration data** | Contract storage | Merchant address and any registration metadata supplied at registration time. |

All of the above is **public by design**: Stellar is a public ledger, and contract storage and events are readable by any observer. There is no access control that can prevent a third party from reading this data.

### Data minimisation

The contract is designed to store only what is required to execute payments and track merchant registrations. It does **not** require names, email addresses, postal addresses, or other directly identifying information. Integrators must not add such information to on-chain metadata (see [Section 6](#6-recommendations-for-integrators)).

---

## 2. Data Controller and Processor Roles

Roles depend on who deploys and operates the contract and how it is used:

- **Contract deployer / operator** — The entity that deploys the contract and operates any associated frontend, backend, or indexer. This entity is typically the **data controller** for any personal data it processes (including off-chain data it collects, such as KYC information or user accounts).
- **Merchants** — A merchant that registers and receives payments is generally an independent **data controller** for the payer data it collects and processes in the course of its own business. The merchant is responsible for its own legal basis, notices, and data subject requests.
- **Integrators / service providers** — A party that processes payment data on behalf of a controller (for example, a hosted checkout provider or an indexer acting on instructions) is typically a **data processor** and should have an appropriate data processing agreement in place.
- **Stellar network validators** — Validators replicate the public ledger. They do not select or determine the purposes of processing and are not controllers or processors in respect of contract data; they are part of the public infrastructure on which the data is published.

Because the ledger is public, publishing data to it is effectively a disclosure to the world. Controllers should treat any on-chain write as an irreversible public disclosure.

---

## 3. Legal Basis for Processing

Where GDPR applies, a controller must identify a lawful basis for each processing activity. Typical bases for this contract are:

- **Performance of a contract (Art. 6(1)(b))** — Processing payer and merchant addresses and payment records is necessary to execute the payment the payer has requested and to credit the merchant.
- **Legitimate interests (Art. 6(1)(f))** — Maintaining an auditable, tamper-evident record of payments, preventing fraud and abuse, and operating the service. A legitimate interests assessment should be documented by the controller.
- **Consent (Art. 6(1)(a))** — Where required by applicable law or where the controller chooses to rely on consent (for example, for optional analytics or marketing built on top of payment data). Consent must be freely given, specific, informed, and withdrawable.
- **Legal obligation (Art. 6(1)(c))** — Where the controller is required by law (for example, anti-money-laundering or tax record-keeping rules) to retain payment records.

Note that withdrawal of consent does not remove data already written to the public ledger (see [Section 5](#5-immutability-and-the-right-to-erasure)).

---

## 4. Data Subject Rights

Subject to applicable law and the limitations described below, data subjects (payers and, where identifiable, merchants) have the right to:

- **Be informed** (Art. 13–14) — Integrators should provide a privacy notice explaining what is stored on-chain and why.
- **Access** (Art. 15) — A data subject may request confirmation of whether their data is processed and a copy of it. On-chain data is publicly readable, which simplifies access requests.
- **Rectification** (Art. 16) — Limited: on-chain data cannot be altered. Rectification can only apply to off-chain copies held by the controller.
- **Erasure** (Art. 17) — Limited: see [Section 5](#5-immutability-and-the-right-to-erasure).
- **Restriction of processing** (Art. 18) — Limited for on-chain data; controllers can restrict processing of off-chain copies.
- **Data portability** (Art. 20) — Payment records can be exported from the ledger.
- **Object** (Art. 21) — Applies to processing based on legitimate interests; controllers should be able to cease off-chain processing on objection.
- **Not be subject to automated decision-making** (Art. 22) — The contract itself does not make automated decisions with legal effect beyond executing the payment instruction.

Controllers should establish a process for handling data subject requests and respond within the statutory timeframe (generally one month under GDPR).

---

## 5. Immutability and the Right to Erasure

**On-chain data is immutable and cannot be deleted.** Once a payment or merchant registration is written to the Stellar ledger, it is replicated across the network and cannot be removed, altered, or redacted by the contract, its deployer, or any third party. This has direct consequences for GDPR:

- The **right to erasure (Art. 17)** cannot be fully satisfied for data that exists on-chain. Controllers should be transparent about this limitation in their privacy notices and should not promise deletion of on-chain data.
- The **right to rectification (Art. 16)** and **right to restriction (Art. 18)** are similarly limited for on-chain data.
- Controllers should rely on **data minimisation** and **pseudonymisation** at the point of collection to reduce the impact, since deletion after the fact is not possible.
- Where a controller holds **off-chain copies** (indexes, databases, logs, caches), those copies **can and should** be deleted or anonymised in response to an erasure request, subject to legal retention obligations.
- Controllers may be able to rely on the GDPR exemptions for erasure (for example, Art. 17(3)(b) compliance with a legal obligation, or Art. 17(3)(e) establishment/exercise/defence of legal claims) for records that must be retained.

Integrators should document this limitation clearly and design their systems so that any data that *can* be deleted (off-chain) is separable from data that cannot (on-chain).

---

## 6. Recommendations for Integrators

- **Do not store personally identifiable information (PII) in on-chain metadata.** Never write names, email addresses, phone numbers, postal addresses, national identifiers, or free-text notes to contract storage, transaction memos, or event fields. Treat every on-chain field as public and permanent.
- **Avoid linking addresses to natural persons off-chain.** Do not maintain mappings from Stellar addresses to real-world identities unless you have a lawful basis and have documented it. If you must (for example, for KYC), store that mapping in a controlled off-chain system with appropriate access controls, retention limits, and deletion capability.
- **Minimise what you collect.** Only collect and store the data you actually need. Prefer pseudonymous identifiers over directly identifying ones.
- **Provide a privacy notice.** Tell users what is written on-chain, that it is public and immutable, and what you store off-chain.
- **Separate on-chain and off-chain data.** Keep any deletable data in off-chain systems so that erasure requests can be honoured for the parts that can be erased.
- **Use fresh addresses where appropriate.** Where feasible, encourage or support the use of distinct addresses per user or per transaction to reduce linkability.
- **Document your role and legal basis.** Identify whether you are a controller or processor, document your lawful basis, and put data processing agreements in place with any processors you use.
- **Consider a Data Protection Impact Assessment (DPIA).** If your processing is likely to result in a high risk to data subjects (for example, large-scale payment tracking or profiling), a DPIA may be required under Art. 35.
- **Do not attempt to circumvent immutability.** Do not design systems that rely on being able to delete or alter on-chain data.

---

## 7. Summary

- The contract stores pseudonymous Stellar public keys and payment records on a public, immutable ledger.
- These may constitute personal data under GDPR depending on jurisdiction and linkability.
- Controllers must identify a lawful basis, provide a privacy notice, and handle data subject rights.
- On-chain data **cannot be deleted**, so the right to erasure is limited to off-chain copies.
- Integrators must avoid writing PII on-chain and avoid unnecessary off-chain linkage of addresses to natural persons.