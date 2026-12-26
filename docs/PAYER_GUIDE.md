# Payer Dashboard Guide

This guide explains how to use the **Payer Dashboard** to review your payment history, connect your Freighter wallet, understand payment statuses, and request refunds.

> **Keeping this guide in sync:** The Payer Dashboard UI changes frequently. Whenever a pull request modifies the dashboard's layout, labels, filters, statuses, or refund flow, update this guide in the same PR. See the [PR checklist](#pr-checklist) at the end of this document.

---

## Table of Contents

1. [Overview](#overview)
2. [Connecting your Freighter wallet](#connecting-your-freighter-wallet)
3. [Viewing your payment history](#viewing-your-payment-history)
4. [Understanding payment statuses](#understanding-payment-statuses)
5. [Initiating a refund request](#initiating-a-refund-request)
6. [Annotated screenshots](#annotated-screenshots)
7. [Troubleshooting](#troubleshooting)
8. [PR checklist](#pr-checklist)

---

## Overview

The Payer Dashboard is the screen where you, as a payer, can see every payment you have made through the platform. It shows:

- A list of your payments, newest first by default
- The amount, asset, recipient, and date of each payment
- The current **status** of each payment (e.g. `Completed`, `PartiallyRefunded`, `FullyRefunded`)
- Controls to filter, sort, and page through your history
- A way to open a refund request for an eligible payment

The dashboard reads your payment history from the chain using the wallet address you connect. **No payment data is shown until a wallet is connected.**

---

## Connecting your Freighter wallet

The Payer Dashboard requires a connected [Freighter](https://www.freighter.app/) wallet so it knows which address to load payment history for.

### Prerequisites

- The **Freighter** browser extension is installed and unlocked.
- Your Freighter wallet is switched to the correct network (e.g. **Testnet** or **Mainnet**) for the environment you are using.
- You have at least one account in Freighter.

### Steps

1. Open the Payer Dashboard page.
2. Click the **Connect Wallet** button in the top-right corner of the dashboard header.
3. Freighter will open a popup asking you to approve the connection. Review the requested permissions and click **Connect**.
4. Once approved, the button changes to show your shortened wallet address (e.g. `GABC…XYZ1`). Your payment history loads automatically.

> **Tip:** If you have multiple accounts in Freighter, make sure the account you want to view is selected in the Freighter extension *before* clicking **Connect Wallet**.

### Disconnecting

Click your shortened wallet address in the header and choose **Disconnect**. The dashboard clears the loaded history and returns to the empty state.

---

## Viewing your payment history

Once connected, the dashboard displays a table of your payments.

### Columns

| Column | Description |
| --- | --- |
| **Date** | When the payment was submitted. |
| **Recipient** | The address (or resolved name, if available) that received the payment. |
| **Amount** | The amount and asset (e.g. `100 XLM`). |
| **Status** | The current payment status. See [Understanding payment statuses](#understanding-payment-statuses). |
| **Actions** | Contextual actions, such as **Request Refund** for eligible payments. |

### Filtering

Use the filter controls above the table to narrow down your history:

- **Status filter** — show only payments with a specific status (e.g. `Completed`, `PartiallyRefunded`, `FullyRefunded`).
- **Date range** — restrict results to a start and end date.
- **Search** — match by recipient address or transaction hash.

Filters combine with **AND** logic: a payment must match every active filter to appear.

### Sorting

Click any column header to sort by that column. Clicking again toggles between ascending and descending order. The active sort column is indicated by an arrow next to the header.

### Pagination

Payment history is paginated to keep the page fast:

- Use the **Previous** / **Next** buttons below the table to move between pages.
- The page size selector lets you choose how many payments to show per page.
- Changing a filter or sort resets you to the first page.

---

## Understanding payment statuses

Each payment has exactly one status at a time. The status reflects the **net** state of the payment after any refunds.

| Status | Meaning | What you can do |
| --- | --- | --- |
| **Completed** | The payment was successfully sent and no refund has been issued. | You may be able to [request a refund](#initiating-a-refund-request) if the payment is still within the refund window. |
| **PartiallyRefunded** | A refund has been issued for **part** of the original amount. The remaining amount is still held by the recipient. | You can request a refund for the remaining amount, subject to the same eligibility rules. |
| **FullyRefunded** | The entire original amount has been refunded to you. | No further action is possible; the payment is closed. |

> **Note:** Statuses are derived from on-chain data. If a refund transaction is still pending confirmation, the status may not update until the transaction is confirmed on the network. Refresh the page after a short delay if you expect a status change.

---

## Initiating a refund request

If a payment is eligible for a refund, the **Request Refund** action appears in the **Actions** column for that row.

### Eligibility

A payment is eligible for a refund when:

- Its status is `Completed` or `PartiallyRefunded`.
- The payment is within the refund window defined by the platform.
- The recipient has not already refunded the full amount.

If the action is not shown, the payment is not eligible. Hover over the disabled action (where present) to see the reason.

### Steps

1. Locate the payment in your history and click **Request Refund** in its row.
2. In the dialog that opens, enter the **amount** you want refunded. For a `PartiallyRefunded` payment, the maximum is the remaining unrefunded amount.
3. Optionally add a **reason** to help the recipient understand your request.
4. Review the summary and click **Submit Request**.
5. Approve the transaction in the Freighter popup.
6. The payment's status updates once the refund is processed. A `Completed` payment becomes `PartiallyRefunded` or `FullyRefunded` depending on the amount refunded.

> **Important:** A refund request is a transaction signed by your wallet. Make sure you are on the correct network in Freighter before approving.

---

## Annotated screenshots

The screenshots below show the Payer Dashboard with key areas labelled. Replace these placeholders with up-to-date captures whenever the UI changes.

### 1. Dashboard header and wallet connection

![Annotated screenshot: dashboard header with Connect Wallet button](images/payer-dashboard-header.png)

*Callouts: (1) **Connect Wallet** button, (2) connected wallet address, (3) network indicator.*

### 2. Payment history table

![Annotated screenshot: payment history table with filters and sorting](images/payer-dashboard-table.png)

*Callouts: (1) status filter, (2) date range picker, (3) search box, (4) sortable column headers, (5) pagination controls.*

### 3. Payment statuses

![Annotated screenshot: rows showing Completed, PartiallyRefunded, and FullyRefunded statuses](images/payer-dashboard-statuses.png)

*Callouts: (1) `Completed` badge, (2) `PartiallyRefunded` badge, (3) `FullyRefunded` badge.*

### 4. Refund request dialog

![Annotated screenshot: refund request dialog](images/payer-dashboard-refund-dialog.png)

*Callouts: (1) amount field, (2) reason field, (3) **Submit Request** button.*

---

## Troubleshooting

| Problem | Solution |
| --- | --- |
| **Connect Wallet** does nothing | Ensure the Freighter extension is installed, unlocked, and enabled for this site. Reload the page and try again. |
| Payment history is empty | Confirm the correct account is selected in Freighter and that you are on the right network. Newly submitted payments may take a moment to appear. |
| Status looks out of date | Refresh the page. Statuses update after on-chain confirmation. |
| **Request Refund** is missing or disabled | The payment is not eligible (outside the refund window, already fully refunded, or not yet confirmed). |
| Freighter shows the wrong network | Switch networks inside Freighter, then reconnect the wallet on the dashboard. |

---

## PR checklist

Use this checklist whenever a pull request changes the Payer Dashboard UI:

- [ ] If the dashboard layout, labels, filters, sorting, pagination, or statuses changed, update the relevant section of `docs/PAYER_GUIDE.md`.
- [ ] If the refund flow changed, update [Initiating a refund request](#initiating-a-refund-request).
- [ ] If any screenshot is now stale, replace the image in `docs/images/` and update its callouts.
- [ ] Confirm the guide is still linked from the main `README.md` and the dashboard landing page.
- [ ] Re-read the guide end-to-end to ensure it matches the shipped UI.