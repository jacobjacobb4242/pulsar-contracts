# ADR-0008: Merchant Category Management

## Status

Accepted

## Context

Merchants need to be able to categorize their transactions and manage the categories available to them. Without a structured category system, transaction reporting, filtering, and analytics become difficult to maintain and inconsistent across the platform.

Previously, categories were either hardcoded or managed ad-hoc, leading to:

- Inconsistent category naming across merchants
- Inability for merchants to customize categories to their business needs
- Difficulty in generating meaningful reports and analytics
- No clear ownership or lifecycle for category data

## Decision

We will introduce a merchant category management system that allows merchants to create, update, and delete their own transaction categories. The system will:

1. **Provide default categories** — A set of sensible default categories will be seeded for new merchants, covering common business expense and revenue types.
2. **Allow merchant customization** — Merchants can create custom categories, rename existing ones, and archive categories they no longer use.
3. **Enforce referential integrity** — Categories that are in use by existing transactions cannot be hard-deleted; they must be archived instead.
4. **Scope categories per merchant** — Categories are owned by a merchant and are not shared across merchants, ensuring data isolation.
5. **Support hierarchical organization** — Categories may optionally have a parent category to support sub-categorization (e.g., "Travel" → "Flights", "Hotels").

### Data Model

- `categories` table with `id`, `merchant_id`, `name`, `parent_id` (nullable), `archived_at` (nullable), `created_at`, `updated_at`
- Unique constraint on `(merchant_id, name)` to prevent duplicate category names within a merchant
- Foreign key from `transactions.category_id` to `categories.id`

### API Surface

- `GET /categories` — list categories for the authenticated merchant
- `POST /categories` — create a new category
- `PATCH /categories/:id` — update a category's name or parent
- `DELETE /categories/:id` — archive a category (soft delete)

## Consequences

### Positive

- Merchants gain flexibility to organize transactions according to their own business logic
- Reports and analytics can be built on a consistent, merchant-owned taxonomy
- Archiving preserves historical transaction data integrity
- Hierarchical support enables richer reporting without schema changes

### Negative

- Additional complexity in transaction creation flows (category validation)
- Need to handle migration of any existing hardcoded categories
- Potential for category sprawl if merchants create too many categories (mitigated by UI guidance and default categories)

### Neutral

- Default categories are seeded on merchant onboarding and can be modified or archived like any other category
- Category management is scoped to the merchant, so cross-merchant analytics will need to normalize category names if required

## References

- Related ADRs: ADR-0004 (Expires-At No Expiry)
- Issue: #465 [DOC-027] ADR numbering inconsistency