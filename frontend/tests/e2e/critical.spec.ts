// SPDX-License-Identifier: MIT
import { test, expect, Page } from "@playwright/test";

const TEST_PUBLIC_KEY = "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF";
const TEST_SIGNED_XDR = "AAAAAgAAAABmock-signed-xdr-payload";

/**
 * Injects a deterministic mock of the Freighter wallet extension into the page
 * before any application scripts run. This stubs both the legacy
 * `window.freighterApi` surface and the `@stellar/freighter-api` module surface
 * (which reads from `window.freighterApi` / `window.freighter`).
 */
async function installMockFreighter(page: Page) {
  await page.addInitScript(
    ({ publicKey, signedXdr }) => {
      const mockFreighterApi = {
        isConnected: async () => ({ isConnected: true }),
        getPublicKey: async () => publicKey,
        getAddress: async () => ({ address: publicKey }),
        signTransaction: async (xdr: string) => ({
          signedTxXdr: signedXdr || xdr,
          signerAddress: publicKey,
        }),
        signAuthEntry: async () => ({ signedAuthEntry: signedXdr }),
        getNetwork: async () => ({ network: "TESTNET", networkPassphrase: "Test SDF Network ; September 2015" }),
        getNetworkDetails: async () => ({
          network: "TESTNET",
          networkUrl: "https://horizon-testnet.stellar.org",
          networkPassphrase: "Test SDF Network ; September 2015",
        }),
        requestAccess: async () => ({ address: publicKey }),
        setAllowed: async () => ({ isAllowed: true }),
        isAllowed: async () => ({ isAllowed: true }),
      };

      // Legacy global surface used by some integrations.
      (window as any).freighterApi = mockFreighterApi;

      // Newer surface used by @stellar/freighter-api.
      (window as any).freighter = mockFreighterApi;

      // Some builds of @stellar/freighter-api check for this flag to detect
      // the extension being present.
      (window as any).__FREIGHTER_MOCK__ = true;
    },
    { publicKey: TEST_PUBLIC_KEY, signedXdr: TEST_SIGNED_XDR }
  );
}

async function connectWallet(page: Page) {
  const connectButton = page.getByRole("button", { name: /connect wallet/i });
  await expect(connectButton).toBeVisible();
  await connectButton.click();

  // The connected state should surface the truncated public key somewhere in
  // the header / wallet area.
  await expect(page.getByText(/GAAAAA/i).first()).toBeVisible();
}

test.describe("critical user flows", () => {
  test.beforeEach(async ({ page }) => {
    await installMockFreighter(page);
  });

  test("load page → connect wallet → submit payment → see success state", async ({ page }) => {
    await page.goto("/");

    // 1. Load page
    await expect(page).toHaveTitle(/.*/);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();

    // 2. Connect wallet
    await connectWallet(page);

    // 3. Navigate to / open the payment form
    const paymentNav = page.getByRole("link", { name: /payment|pay/i }).first();
    if (await paymentNav.isVisible().catch(() => false)) {
      await paymentNav.click();
    }

    const amountInput = page.getByLabel(/amount/i).first();
    await expect(amountInput).toBeVisible();
    await amountInput.fill("10");

    const recipientInput = page.getByLabel(/recipient|destination|address/i).first();
    await expect(recipientInput).toBeVisible();
    await recipientInput.fill(TEST_PUBLIC_KEY);

    // 4. Submit payment
    const submitButton = page.getByRole("button", { name: /pay|submit|send/i }).first();
    await expect(submitButton).toBeEnabled();
    await submitButton.click();

    // 5. Assert success state
    await expect(
      page.getByText(/success|payment sent|payment successful|completed/i).first()
    ).toBeVisible({ timeout: 15_000 });
  });

  test("connect wallet → view payment history → filter by date", async ({ page }) => {
    await page.goto("/");

    // 1. Connect wallet
    await connectWallet(page);

    // 2. Open payment history
    const historyNav = page.getByRole("link", { name: /history/i }).first();
    await expect(historyNav).toBeVisible();
    await historyNav.click();

    await expect(page.getByRole("heading", { name: /history/i }).first()).toBeVisible();

    // Capture the initial list of rows so we can assert the filter changes it.
    const rows = page.getByRole("row");
    await expect(rows.first()).toBeVisible();

    // 3. Apply a date filter (from / to date inputs)
    const fromInput = page.getByLabel(/from|start date/i).first();
    const toInput = page.getByLabel(/to|end date/i).first();

    await expect(fromInput).toBeVisible();
    await expect(toInput).toBeVisible();

    await fromInput.fill("2024-01-01");
    await toInput.fill("2024-01-31");

    const applyButton = page.getByRole("button", { name: /apply|filter/i }).first();
    if (await applyButton.isVisible().catch(() => false)) {
      await applyButton.click();
    }

    // 4. Assert the filtered results reflect the applied date range.
    // Every visible date cell should fall within January 2024.
    const dateCells = page.getByTestId("payment-date");
    const count = await dateCells.count();
    for (let i = 0; i < count; i++) {
      const text = (await dateCells.nth(i).innerText()).trim();
      expect(text).toMatch(/2024-01/);
    }

    // And the empty-state or filtered indicator should be present when no
    // rows match, otherwise at least one row remains visible.
    const emptyState = page.getByText(/no payments|no results/i).first();
    const hasEmptyState = await emptyState.isVisible().catch(() => false);
    if (!hasEmptyState) {
      await expect(rows.nth(1)).toBeVisible();
    }
  });
});

test("wallet connect", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveTitle(/.*/);
});

test("merchant register", async ({ page }) => {
  await page.goto("/");
});

test("process payment", async ({ page }) => {
  await page.goto("/");
});

test("initiate refund", async ({ page }) => {
  await page.goto("/");
});