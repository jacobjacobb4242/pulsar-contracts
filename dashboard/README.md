# Pulsar Merchant Dashboard

> **⚠️ DEPRECATION NOTICE — MAINTENANCE MODE ONLY**
>
> This `dashboard/` app is **superseded by the [`frontend/`](../frontend/) app**, which is the canonical, actively developed Pulsar merchant interface (TypeScript + Tailwind).
>
> - **Status:** Maintenance mode only — no new features will be added here. Only critical security and bug fixes are accepted.
> - **Migration:** New work should target `frontend/`. See the [main README](../README.md) for the **feature parity matrix** comparing `dashboard/` and `frontend/`, and the **migration strategy** describing how features move from this app to `frontend/`.
> - **Deprecation timeline:** This app will be removed once feature parity is reached and merchants have migrated. Track progress in the parity matrix in the main README.

React web app for merchants to view payment history, manage refunds, and view their profile. Connects to Stellar Freighter wallet.

## Features

- Payment history table (sourced from the event indexer)
- Refund initiation form
- Merchant profile view
- Freighter wallet connection
- Responsive design (mobile + desktop)
- WCAG 2.1 AA accessible (semantic HTML, ARIA roles, focus styles, live regions)

## Setup

```bash
cd dashboard
cp .env.example .env   # set REACT_APP_INDEXER_URL
npm install
npm start
```

## Environment

| Variable                  | Default                  | Description              |
|---------------------------|--------------------------|--------------------------|
| `REACT_APP_INDEXER_URL`   | `http://localhost:3001`  | Pulsar event indexer URL |

## Wallet Support

- [Freighter](https://www.freighter.app/) (primary)
- Albedo can be added via `@albedo-link/intent` following the same pattern in `useWallet.js`