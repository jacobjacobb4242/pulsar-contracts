// SPDX-License-Identifier: MIT
import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * Minimal shape of the Freighter API we rely on. The real package
 * (`@stellar/freighter-api`) exposes these functions; we keep the surface
 * small and defensive so the hook degrades gracefully when the API (or a
 * particular event) is unavailable.
 */
interface FreighterApi {
  isConnected?: () => Promise<boolean> | boolean;
  getPublicKey?: () => Promise<string> | string;
  // Event subscription helpers (may or may not exist depending on version).
  onAccountChanged?: (cb: (publicKey: string | null) => void) => (() => void) | void;
  onNetworkChanged?: (cb: (network: string | null) => void) => (() => void) | void;
  // Some versions expose a generic event emitter style API.
  addEventListener?: (event: string, cb: (...args: unknown[]) => void) => void;
  removeEventListener?: (event: string, cb: (...args: unknown[]) => void) => void;
}

const POLL_INTERVAL_MS = 60_000;
const EXPIRY_WARNING_WINDOW_MS = 5 * 60_000;
const EXPIRY_WARNING_MESSAGE =
  'Your wallet session will expire soon. Reconnect to continue.';

/**
 * Attempt to load the Freighter API. Returns `null` when the package is not
 * installed or cannot be resolved, so callers can fall back to polling or
 * simply treat the wallet as disconnected.
 */
function loadFreighter(): FreighterApi | null {
  try {
    // eslint-disable-next-line @typescript-eslint/no-var-requires, global-require
    const mod = require('@stellar/freighter-api');
    return (mod?.default ?? mod) as FreighterApi;
  } catch {
    return null;
  }
}

async function safeIsConnected(api: FreighterApi | null): Promise<boolean> {
  if (!api?.isConnected) return false;
  try {
    const result = await api.isConnected();
    return Boolean(result);
  } catch {
    return false;
  }
}

export interface UseWalletSessionResult {
  /** True when a previously-connected wallet is detected as disconnected. */
  disconnected: boolean;
  /** True when the session is within 5 minutes of expiring. */
  showExpiryWarning: boolean;
  /** Warning message to display alongside the expiry warning. */
  expiryWarningMessage: string;
  /** Attempt to reconnect; resolves to true on success. */
  reconnect: () => Promise<boolean>;
  /** Manually mark the session as disconnected (e.g. after a failed call). */
  markDisconnected: () => void;
}

/**
 * Detects Freighter wallet disconnects / session expiry and exposes a
 * reconnect helper. Subscribes to `accountChanged` / `networkChanged` events
 * when available and falls back to polling `isConnected()` every 60 s while a
 * wallet is connected.
 */
export function useWalletSession(): UseWalletSessionResult {
  const [disconnected, setDisconnected] = useState(false);
  const [showExpiryWarning, setShowExpiryWarning] = useState(false);

  const apiRef = useRef<FreighterApi | null>(null);
  const wasConnectedRef = useRef(false);
  const pollTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const mountedRef = useRef(true);
  const expiryAtRef = useRef<number | null>(null);
  const warningTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearWarningTimer = useCallback(() => {
    if (warningTimerRef.current !== null) {
      clearTimeout(warningTimerRef.current);
      warningTimerRef.current = null;
    }
  }, []);

  const clearExpiryWarning = useCallback(() => {
    clearWarningTimer();
    expiryAtRef.current = null;
    if (mountedRef.current) setShowExpiryWarning(false);
  }, [clearWarningTimer]);

  /**
   * Schedule the expiry warning based on the tracked expiry timestamp, and
   * surface it immediately when the session is already within the warning
   * window.
   */
  const scheduleExpiryWarning = useCallback(() => {
    clearWarningTimer();
    const expiryAt = expiryAtRef.current;
    if (expiryAt === null) return;

    const remaining = expiryAt - Date.now();
    if (remaining <= EXPIRY_WARNING_WINDOW_MS) {
      if (mountedRef.current) setShowExpiryWarning(true);
      return;
    }

    warningTimerRef.current = setTimeout(() => {
      if (!mountedRef.current) return;
      setShowExpiryWarning(true);
    }, remaining - EXPIRY_WARNING_WINDOW_MS);
  }, [clearWarningTimer]);

  const clearPoll = useCallback(() => {
    if (pollTimerRef.current !== null) {
      clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  }, []);

  const handleDisconnect = useCallback(() => {
    if (!mountedRef.current) return;
    wasConnectedRef.current = false;
    clearExpiryWarning();
    setDisconnected(true);
    clearPoll();
  }, [clearExpiryWarning, clearPoll]);

  const startPolling = useCallback(() => {
    clearPoll();
    pollTimerRef.current = setInterval(async () => {
      const api = apiRef.current;
      const connected = await safeIsConnected(api);
      if (!mountedRef.current) return;
      if (!connected && wasConnectedRef.current) {
        handleDisconnect();
      } else if (connected) {
        wasConnectedRef.current = true;
        // Polling detected a live session; re-evaluate the expiry warning.
        scheduleExpiryWarning();
      }
    }, POLL_INTERVAL_MS);
  }, [clearPoll, handleDisconnect, scheduleExpiryWarning]);

  const reconnect = useCallback(async (): Promise<boolean> => {
    const api = apiRef.current ?? loadFreighter();
    apiRef.current = api;

    if (!api) {
      if (mountedRef.current) setDisconnected(true);
      return false;
    }

    let connected = await safeIsConnected(api);

    // If isConnected is unavailable, fall back to checking for a public key.
    if (!connected && !api.isConnected && api.getPublicKey) {
      try {
        const key = await api.getPublicKey();
        connected = Boolean(key);
      } catch {
        connected = false;
      }
    }

    if (!mountedRef.current) return connected;

    if (connected) {
      wasConnectedRef.current = true;
      setDisconnected(false);
      // Reconnecting dismisses any pending expiry warning.
      clearExpiryWarning();
      startPolling();
    } else {
      wasConnectedRef.current = false;
      clearExpiryWarning();
      setDisconnected(true);
      clearPoll();
    }

    return connected;
  }, [clearExpiryWarning, clearPoll, startPolling]);

  const markDisconnected = useCallback(() => {
    handleDisconnect();
  }, [handleDisconnect]);

  // Initialise: detect current connection state and wire up event listeners.
  useEffect(() => {
    mountedRef.current = true;

    const api = loadFreighter();
    apiRef.current = api;

    const cleanups: Array<() => void> = [];

    // Subscribe to account changes (disconnect => null/empty key).
    if (api?.onAccountChanged) {
      const unsubscribe = api.onAccountChanged((publicKey) => {
        if (!mountedRef.current) return;
        if (!publicKey) {
          handleDisconnect();
        } else {
          wasConnectedRef.current = true;
          setDisconnected(false);
          clearExpiryWarning();
          startPolling();
        }
      });
      if (typeof unsubscribe === 'function') cleanups.push(unsubscribe);
    } else if (api?.addEventListener && api?.removeEventListener) {
      const onAccountChanged = (publicKey: unknown) => {
        if (!mountedRef.current) return;
        if (!publicKey) {
          handleDisconnect();
        } else {
          wasConnectedRef.current = true;
          setDisconnected(false);
          clearExpiryWarning();
          startPolling();
        }
      };
      api.addEventListener('accountChanged', onAccountChanged);
      cleanups.push(() => api.removeEventListener?.('accountChanged', onAccountChanged));
    }

    // Subscribe to network changes; a network switch invalidates the session.
    if (api?.onNetworkChanged) {
      const unsubscribe = api.onNetworkChanged(() => {
        if (!mountedRef.current) return;
        // A network change means the user must re-approve / reconnect.
        handleDisconnect();
      });
      if (typeof unsubscribe === 'function') cleanups.push(unsubscribe);
    } else if (api?.addEventListener && api?.removeEventListener) {
      const onNetworkChanged = () => {
        if (!mountedRef.current) return;
        handleDisconnect();
      };
      api.addEventListener('networkChanged', onNetworkChanged);
      cleanups.push(() => api.removeEventListener?.('networkChanged', onNetworkChanged));
    }

    // Establish initial state and start polling if already connected.
    (async () => {
      const connected = await safeIsConnected(api);
      if (!mountedRef.current) return;
      if (connected) {
        wasConnectedRef.current = true;
        setDisconnected(false);
        // Track the session expiry timestamp (60 min default session) and
        // schedule the 5-minute pre-expiry warning.
        expiryAtRef.current = Date.now() + 60 * 60_000;
        scheduleExpiryWarning();
        startPolling();
      } else {
        wasConnectedRef.current = false;
        // Only surface the prompt if we previously believed we were connected.
        setDisconnected(false);
      }
    })();

    return () => {
      mountedRef.current = false;
      clearPoll();
      clearWarningTimer();
      cleanups.forEach((fn) => {
        try {
          fn();
        } catch {
          // ignore cleanup errors
        }
      });
    };
  }, [clearPoll, clearWarningTimer, handleDisconnect, scheduleExpiryWarning, startPolling]);

  return {
    disconnected,
    showExpiryWarning,
    expiryWarningMessage: EXPIRY_WARNING_MESSAGE,
    reconnect,
    markDisconnected,
  };
}

export default useWalletSession;