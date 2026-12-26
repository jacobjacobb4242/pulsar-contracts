// SPDX-License-Identifier: MIT
import React, { useEffect, useRef, useState } from "react";
import { useAdminAuth } from "../hooks/useAdminAuth";
import { useAuditLog } from "../hooks/useAuditLog";
import { useContractCall } from "../hooks/useContractCall";
import { Spinner, LoadingButton, ErrorMessage, SuccessBanner } from "./ContractCallStatus";
import { ErrorBoundary } from "./ErrorBoundary";

interface GlobalStats {
  totalPayments: number;
  totalVolume: number;
  totalRefunds: number;
}

interface Merchant {
  address: string;
  name: string;
  active: boolean;
}

interface DlqEntry {
  id: string;
  merchantUrl?: string;
  payload?: { event?: string };
  failedAt: string;
  attempts: number;
}

interface DlqResponse {
  depth: number;
  threshold?: number;
  thresholdExceeded?: boolean;
  entries: DlqEntry[];
}

interface AdminPanelProps {
  /**
   * Optional hint for the expected admin address. The actual admin is always
   * verified on-chain via the contract's `get_admin` read function.
   */
  adminAddress?: string;
  /** Async fn to fetch global stats from the contract. */
  fetchStats: () => Promise<GlobalStats>;
  /** Async fn to fetch merchant list. */
  fetchMerchants: () => Promise<Merchant[]>;
  /** Async fn to deactivate a merchant. Returns txHash. */
  deactivateMerchant: (address: string, caller: string) => Promise<string>;
  /** Async fn to trigger cleanup. Returns txHash. */
  triggerCleanup: (caller: string) => Promise<string>;
  /** Optional async fn to fetch DLQ entries from the admin API. */
  fetchDlq?: () => Promise<DlqResponse>;
  /** Optional async fn to replay a single DLQ entry. */
  replayDlqEntry?: (id: string) => Promise<void>;
  /** Optional async fn to dismiss a single DLQ entry. */
  dismissDlqEntry?: (id: string) => Promise<void>;
}

export function AdminPanel(props: AdminPanelProps) {
  return (
    <ErrorBoundary>
      <AdminPanelContent {...props} />
    </ErrorBoundary>
  );
}

function AdminPanelContent({
  adminAddress,
  fetchStats,
  fetchMerchants,
  deactivateMerchant,
  triggerCleanup,
  fetchDlq,
  replayDlqEntry,
  dismissDlqEntry,
}: AdminPanelProps) {
  const auth = useAdminAuth(adminAddress);
  const { log, record } = useAuditLog();
  const statsCall = useContractCall<GlobalStats>();
  const merchantsCall = useContractCall<Merchant[]>();
  const cleanupCall = useContractCall<null>();
  const deactivateCall = useContractCall<null>();
  const dlqCall = useContractCall<DlqResponse>();
  const dlqActionCall = useContractCall<null>();

  const [stats, setStats] = useState<GlobalStats | null>(null);
  const [merchants, setMerchants] = useState<Merchant[]>([]);
  const [dlq, setDlq] = useState<DlqResponse | null>(null);
  const [dlqDepth, setDlqDepth] = useState(0);
  const [tab, setTab] = useState<"stats" | "merchants" | "dlq" | "log">("stats");
  const [pendingDeactivation, setPendingDeactivation] = useState<Merchant | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLElement | null>(null);

  const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;

  async function loadDlq() {
    if (!fetchDlq) return;
    await dlqCall.execute(async () => {
      const data = await fetchDlq();
      setDlq(data);
      setDlqDepth(data.depth ?? data.entries.length);
      record("fetch_dlq", auth.address!);
      return { result: data, txHash: "" };
    });
  }

  useEffect(() => {
    if (!auth.isAdmin || !fetchDlq) return;
    let cancelled = false;
    const refresh = async () => {
      try {
        const data = await fetchDlq();
        if (!cancelled) {
          setDlq(data);
          setDlqDepth(data.depth ?? data.entries.length);
        }
      } catch {
        // Polling failures are surfaced when the user opens the DLQ tab.
      }
    };
    refresh();
    const interval = setInterval(refresh, 30000);
    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [auth.isAdmin, fetchDlq]);

  async function handleReplayDlqEntry(id: string) {
    if (!replayDlqEntry) return;
    await dlqActionCall.execute(async () => {
      await replayDlqEntry(id);
      record("replay_dlq_entry", auth.address!, id);
      return { result: null, txHash: "" };
    });
    await loadDlq();
  }

  async function handleDismissOldDlqEntries() {
    if (!dismissDlqEntry || !dlq) return;
    const cutoff = Date.now() - SEVEN_DAYS_MS;
    const stale = dlq.entries.filter(e => new Date(e.failedAt).getTime() < cutoff);
    if (stale.length === 0) return;
    await dlqActionCall.execute(async () => {
      for (const entry of stale) {
        await dismissDlqEntry(entry.id);
      }
      record("dismiss_dlq_entries", auth.address!, `${stale.length} entries`);
      return { result: null, txHash: "" };
    });
    await loadDlq();
  }

  useEffect(() => {
    if (!pendingDeactivation) return;

    const dialog = dialogRef.current;
    if (!dialog) return;

    // Remember the element that opened the dialog so focus can be restored.
    const previouslyFocused = document.activeElement as HTMLElement | null;
    triggerRef.current = previouslyFocused;

    const getFocusable = (): HTMLElement[] => {
      const selector =
        'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
      return Array.from(dialog.querySelectorAll<HTMLElement>(selector)).filter(
        el => el.offsetParent !== null || el === document.activeElement
      );
    };

    // Move focus to the first interactive element in the dialog.
    const focusable = getFocusable();
    (focusable[0] ?? dialog).focus();

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Tab") return;
      const items = getFocusable();
      if (items.length === 0) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement as HTMLElement | null;

      if (event.shiftKey) {
        if (active === first || !dialog.contains(active)) {
          event.preventDefault();
          last.focus();
        }
      } else if (active === last || !dialog.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", handleKeyDown);

    return () => {
      document.removeEventListener("keydown", handleKeyDown);
      const trigger = triggerRef.current;
      if (trigger && typeof trigger.focus === "function") {
        trigger.focus();
      }
      triggerRef.current = null;
    };
  }, [pendingDeactivation]);

  async function loadStats() {
    await statsCall.execute(async () => {
      const data = await fetchStats();
      setStats(data);
      record("fetch_stats", auth.address!);
      return { result: data, txHash: "" };
    });
  }

  async function loadMerchants() {
    await merchantsCall.execute(async () => {
      const list = await fetchMerchants();
      setMerchants(list);
      record("fetch_merchants", auth.address!);
      return { result: list, txHash: "" };
    });
  }

  async function handleDeactivate(merchantAddress: string) {
    await deactivateCall.execute(async () => {
      const txHash = await deactivateMerchant(merchantAddress, auth.address!);
      record("deactivate_merchant", auth.address!, merchantAddress);
      setMerchants(prev =>
        prev.map(m => (m.address === merchantAddress ? { ...m, active: false } : m))
      );
      return { result: null, txHash };
    });
  }

  async function handleCleanup() {
    await cleanupCall.execute(async () => {
      const txHash = await triggerCleanup(auth.address!);
      record("cleanup_expired_payments", auth.address!);
      return { result: null, txHash };
    });
  }

  if (!auth.address) {
    return (
      <div className="flex flex-col items-center justify-center min-h-[200px] gap-4">
        <p className="text-[var(--color-text-muted)] text-sm">Connect your admin wallet to continue.</p>
        <button
          onClick={auth.connect}
          className="rounded-lg bg-[var(--color-primary)] hover:bg-[var(--color-primary-hover)] text-white py-2 px-6 text-sm font-medium transition-colors"
        >
          Connect Wallet
        </button>
      </div>
    );
  }

  if (auth.isVerifying) {
    return (
      <div className="flex flex-col items-center justify-center min-h-[200px] gap-4">
        <Spinner label="Verifying admin access…" />
      </div>
    );
  }

  if (auth.error) {
    return (
      <div className="space-y-3">
        <ErrorMessage message={`Failed to verify admin access: ${auth.error}`} />
        <button onClick={auth.disconnect} className="underline text-sm text-[var(--color-text-muted)]">
          Disconnect
        </button>
      </div>
    );
  }

  if (!auth.isAdmin) {
    return (
      <div className="rounded-md bg-red-50 dark:bg-red-900/30 border border-red-300 dark:border-red-700 p-4 text-sm text-red-700 dark:text-red-300">
        Connected address is not the contract admin.{" "}
        <button onClick={auth.disconnect} className="underline">Disconnect</button>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {/* Header */}
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-semibold text-[var(--color-text)]">Admin Panel</h1>
        <div className="flex items-center gap-3 text-xs text-[var(--color-text-muted)]">
          <span className="font-mono truncate max-w-[160px]">{auth.address}</span>
          <button onClick={auth.disconnect} className="underline">Disconnect</button>
        </div>
      </div>

      {/* Tabs */}
      <div className="flex gap-2 border-b border-[var(--color-border)]">
        {(["stats", "merchants", "dlq", "log"] as const).map(t => (
          <button
            key={t}
            onClick={() => setTab(t)}
            className={`pb-2 px-3 text-sm font-medium uppercase transition-colors flex items-center gap-1.5 ${
              tab === t
                ? "border-b-2 border-[var(--color-primary)] text-[var(--color-primary)]"
                : "text-[var(--color-text-muted)] hover:text-[var(--color-text)]"
            }`}
          >
            {t}
            {t === "dlq" && dlqDepth > 0 && (
              <span
                className="rounded-full bg-red-500 text-white text-[10px] leading-none px-1.5 py-0.5 tabular-nums"
                aria-label={`${dlqDepth} dead-letter entries`}
              >
                {dlqDepth}
              </span>
            )}
          </button>
        ))}
      </div>

      {/* Stats tab */}
      {tab === "stats" && (
        <div className="space-y-3">
          <LoadingButton
            onClick={loadStats}
            loading={statsCall.state.status === "loading"}
            loadingLabel="Loading…"
            className="rounded-lg bg-[var(--color-primary)] hover:bg-[var(--color-primary-hover)] text-white py-1.5 px-4 text-sm font-medium transition-colors flex items-center gap-2"
          >
            Refresh Stats
          </LoadingButton>
          {statsCall.state.status === "error" && <ErrorMessage message={statsCall.state.message} />}
          {stats && (
            <dl className="grid grid-cols-3 gap-4">
              {[
                { label: "Total Payments", value: stats.totalPayments },
                { label: "Total Volume", value: stats.totalVolume },
                { label: "Total Refunds", value: stats.totalRefunds },
              ].map(({ label, value }) => (
                <div key={label} className="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-4">
                  <dt className="text-xs text-[var(--color-text-muted)]">{label}</dt>
                  <dd className="text-2xl font-bold text-[var(--color-text)] mt-1">{value}</dd>
                </div>
              ))}
            </dl>
          )}
          <div className="pt-2">
            <LoadingButton
              onClick={handleCleanup}
              loading={cleanupCall.state.status === "loading"}
              loadingLabel="Running…"
              className="rounded-lg border border-[var(--color-border)] hover:bg-[var(--color-surface)] text-[var(--color-text)] py-1.5 px-4 text-sm transition-colors flex items-center gap-2"
            >
              Trigger Cleanup
            </LoadingButton>
            {cleanupCall.state.status === "success" && <SuccessBanner txHash={cleanupCall.state.txHash} />}
            {cleanupCall.state.status === "error" && <ErrorMessage message={cleanupCall.state.message} />}
          </div>
        </div>
      )}

      {/* Merchants tab */}
      {tab === "merchants" && (
        <div className="space-y-3">
          <LoadingButton
            onClick={loadMerchants}
            loading={merchantsCall.state.status === "loading"}
            loadingLabel="Loading…"
            className="rounded-lg bg-[var(--color-primary)] hover:bg-[var(--color-primary-hover)] text-white py-1.5 px-4 text-sm font-medium transition-colors flex items-center gap-2"
          >
            Load Merchants
          </LoadingButton>
          {merchantsCall.state.status === "error" && <ErrorMessage message={merchantsCall.state.message} />}
          {merchantsCall.state.status === "loading" && merchants.length === 0 && (
            <div className="space-y-2" aria-hidden="true">
              {[0, 1, 2].map(i => (
                <div
                  key={i}
                  className="h-8 rounded bg-[var(--color-surface)] border border-[var(--color-border)] animate-pulse"
                />
              ))}
            </div>
          )}
          {deactivateCall.state.status === "success" && <SuccessBanner txHash={deactivateCall.state.txHash} />}
          {deactivateCall.state.status === "error" && <ErrorMessage message={deactivateCall.state.message} />}
          {merchants.length > 0 && (
            <table className="w-full text-sm border-collapse">
              <thead>
                <tr className="text-left text-[var(--color-text-muted)] border-b border-[var(--color-border)]">
                  <th className="py-2 pr-4">Address</th>
                  <th className="py-2 pr-4">Name</th>
                  <th className="py-2 pr-4">Status</th>
                  <th className="py-2">Action</th>
                </tr>
              </thead>
              <tbody>
                {merchants.map(m => (
                  <tr key={m.address} className="border-b border-[var(--color-border)] text-[var(--color-text)]">
                    <td className="py-2 pr-4 font-mono text-xs truncate max-w-[140px]">{m.address}</td>
                    <td className="py-2 pr-4">{m.name}</td>
                    <td className="py-2 pr-4">
                      <span className={`text-xs font-medium ${m.active ? "text-green-600 dark:text-green-400" : "text-red-500 dark:text-red-400"}`}>
                        {m.active ? "Active" : "Inactive"}
                      </span>
                    </td>
                    <td className="py-2">
                      {m.active && (
                        <button
                          onClick={() => setPendingDeactivation(m)}
                          disabled={deactivateCall.state.status === "loading"}
                          className="text-xs text-red-600 dark:text-red-400 underline disabled:opacity-50"
                        >
                          Deactivate
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {/* DLQ tab */}
      {tab === "dlq" && (
        <div className="space-y-3">
          <div className="flex items-center gap-3">
            <button
              onClick={loadDlq}
              disabled={!fetchDlq || dlqCall.state.status === "loading"}
              className="rounded-lg bg-[var(--color-primary)] hover:bg-[var(--color-primary-hover)] disabled:opacity-50 text-white py-1.5 px-4 text-sm font-medium transition-colors flex items-center gap-2"
            >
              {dlqCall.state.status === "loading" ? <Spinner label="Loading…" /> : "Refresh DLQ"}
            </button>
            <button
              onClick={handleDismissOldDlqEntries}
              disabled={!dismissDlqEntry || !dlq || dlqActionCall.state.status === "loading"}
              className="rounded-lg border border-[var(--color-border)] hover:bg-[var(--color-surface)] disabled:opacity-50 text-[var(--color-text)] py-1.5 px-4 text-sm transition-colors"
            >
              Dismiss entries older than 7 days
            </button>
          </div>
          {!fetchDlq && (
            <p className="text-sm text-[var(--color-text-muted)]">DLQ API is not configured.</p>
          )}
          {dlqCall.state.status === "error" && <ErrorMessage message={dlqCall.state.message} />}
          {dlqActionCall.state.status === "error" && <ErrorMessage message={dlqActionCall.state.message} />}
          {dlqActionCall.state.status === "success" && <SuccessBanner txHash={dlqActionCall.state.txHash} />}
          {dlq && dlq.entries.length === 0 && (
            <p className="text-sm text-[var(--color-text-muted)]">No dead-letter entries.</p>
          )}
          {dlq && dlq.entries.length > 0 && (
            <table className="w-full text-sm border-collapse">
              <thead>
                <tr className="text-left text-[var(--color-text-muted)] border-b border-[var(--color-border)]">
                  <th className="py-2 pr-4">Entry ID</th>
                  <th className="py-2 pr-4">Merchant URL</th>
                  <th className="py-2 pr-4">Event Type</th>
                  <th className="py-2 pr-4">Failed At</th>
                  <th className="py-2 pr-4">Attempts</th>
                  <th className="py-2">Action</th>
                </tr>
              </thead>
              <tbody>
                {dlq.entries.map(entry => (
                  <tr key={entry.id} className="border-b border-[var(--color-border)] text-[var(--color-text)]">
                    <td className="py-2 pr-4 font-mono text-xs truncate max-w-[120px]">{entry.id}</td>
                    <td className="py-2 pr-4 font-mono text-xs truncate max-w-[180px]">{entry.merchantUrl ?? "—"}</td>
                    <td className="py-2 pr-4">{entry.payload?.event ?? "—"}</td>
                    <td className="py-2 pr-4 text-xs tabular-nums">{new Date(entry.failedAt).toLocaleString()}</td>
                    <td className="py-2 pr-4 tabular-nums">{entry.attempts}</td>
                    <td className="py-2">
                      <button
                        onClick={() => handleReplayDlqEntry(entry.id)}
                        disabled={!replayDlqEntry || dlqActionCall.state.status === "loading"}
                        className="text-xs text-[var(--color-primary)] underline disabled:opacity-50"
                      >
                        Replay
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {/* Deactivation confirmation modal */}
      {pendingDeactivation && (
        <div className="admin-panel__modal-overlay">
          <div
            ref={dialogRef}
            className="admin-panel__modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="deactivate-modal-title"
            tabIndex={-1}
          >
            <h2 id="deactivate-modal-title" className="admin-panel__modal-title">
              Deactivate {pendingDeactivation.name}? This cannot be undone from this UI.
            </h2>
            <p className="admin-panel__modal-warning">
              ⚠️ This will immediately deactivate the merchant and cannot be reversed from this interface.
            </p>
            <div className="admin-panel__modal-actions">
              <button
                onClick={() => {
                  const address = pendingDeactivation.address;
                  setPendingDeactivation(null);
                  handleDeactivate(address);
                }}
                className="admin-panel__modal-confirm"
              >
                Confirm
              </button>
              <button
                onClick={() => setPendingDeactivation(null)}
                className="admin-panel__modal-cancel"
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Audit log tab */}
      {tab === "log" && (
        <div className="space-y-2">
          {log.length === 0 ? (
            <p className="text-sm text-[var(--color-text-muted)]">No actions recorded yet.</p>
          ) : (
            <ul className="space-y-1 text-sm">
              {log.map(entry => (
                <li key={entry.id} className="flex gap-3 text-[var(--color-text)]">
                  <span className="text-[var(--color-text-muted)] tabular-nums">
                    {new Date(entry.timestamp).toLocaleTimeString()}
                  </span>
                  <span className="font-mono text-xs bg-[var(--color-surface)] border border-[var(--color-border)] rounded px-1">
                    {entry.action}
                  </span>
                  {entry.detail && <span className="text-[var(--color-text-muted)] truncate">{entry.detail}</span>}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
