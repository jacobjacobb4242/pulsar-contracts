import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * Shared Freighter wallet hook.
 *
 * Consolidates the wallet logic previously duplicated between
 * `frontend/src/useWallet.ts` and `dashboard/src/hooks/useWallet.js`.
 *
 * The hook is framework-agnostic: it only depends on React and talks to the
 * Freighter browser extension through the global `window.freighterApi` object
 * (or an injected `freighter` instance for testing).
 */

export type WalletStatus =
  | 'idle'
  | 'checking'
  | 'connecting'
  | 'connected'
  | 'disconnected'
  | 'error';

export interface WalletError {
  code: string;
  message: string;
}

export interface FreighterApi {
  isConnected?: () => Promise<{ isConnected: boolean; error?: string }>;
  getPublicKey?: () => Promise<string>;
  getAddress?: () => Promise<{ address: string; error?: string }>;
  signTransaction?: (
    xdr: string,
    opts?: { network?: string; networkPassphrase?: string; address?: string }
  ) => Promise<{ signedTxXdr: string; error?: string } | string>;
  getNetwork?: () => Promise<{ network: string; networkPassphrase?: string }>;
  requestAccess?: () => Promise<{ address: string; error?: string }>;
}

export interface UseWalletOptions {
  /** Polling interval (ms) used to detect session expiry. Set to 0 to disable. */
  pollInterval?: number;
  /** Automatically attempt to reconnect on mount. */
  autoReconnect?: boolean;
  /** Network passphrase forwarded to Freighter when signing. */
  networkPassphrase?: string;
  /** Network name forwarded to Freighter when signing. */
  network?: string;
  /** Optional injected Freighter API (useful for tests / SSR). */
  freighter?: FreighterApi;
  /** Called whenever the wallet connects. */
  onConnect?: (publicKey: string) => void;
  /** Called whenever the wallet disconnects or the session expires. */
  onDisconnect?: () => void;
  /** Called when an error occurs. */
  onError?: (error: WalletError) => void;
}

export interface UseWalletReturn {
  /** Current connection status. */
  status: WalletStatus;
  /** Connected public key, or null when disconnected. */
  publicKey: string | null;
  /** Whether a wallet is currently connected. */
  isConnected: boolean;
  /** Whether a connection attempt is in progress. */
  isConnecting: boolean;
  /** Last error, if any. */
  error: WalletError | null;
  /** True when the session expired and the user should be prompted to reconnect. */
  needsReconnect: boolean;
  /** Connect to Freighter. */
  connect: () => Promise<string | null>;
  /** Disconnect the current wallet session. */
  disconnect: () => void;
  /** Dismiss the reconnect prompt without reconnecting. */
  dismissReconnect: () => void;
  /** Clear the current error. */
  clearError: () => void;
  /** Sign a transaction XDR with Freighter. */
  signTransaction: (xdr: string) => Promise<string>;
  /** Check whether Freighter is installed/available. */
  isFreighterAvailable: () => Promise<boolean>;
}

const DEFAULT_POLL_INTERVAL = 5000;

function getFreighterApi(injected?: FreighterApi): FreighterApi | null {
  if (injected) return injected;
  if (typeof window === 'undefined') return null;
  const w = window as unknown as {
    freighterApi?: FreighterApi;
    freighter?: FreighterApi;
  };
  return w.freighterApi ?? w.freighter ?? null;
}

function toWalletError(err: unknown, fallbackCode = 'UNKNOWN_ERROR'): WalletError {
  if (err && typeof err === 'object') {
    const maybe = err as { code?: unknown; message?: unknown };
    const message =
      typeof maybe.message === 'string' && maybe.message.length > 0
        ? maybe.message
        : String(err);
    const code =
      typeof maybe.code === 'string' && maybe.code.length > 0
        ? maybe.code
        : fallbackCode;
    return { code, message };
  }
  return { code: fallbackCode, message: String(err ?? 'Unknown wallet error') };
}

/**
 * Normalise the various shapes returned by Freighter's signTransaction.
 */
function extractSignedXdr(
  result: { signedTxXdr: string; error?: string } | string
): string {
  if (typeof result === 'string') return result;
  if (result && typeof result.signedTxXdr === 'string') return result.signedTxXdr;
  throw new Error('Freighter did not return a signed transaction');
}

export function useWallet(options: UseWalletOptions = {}): UseWalletReturn {
  const {
    pollInterval = DEFAULT_POLL_INTERVAL,
    autoReconnect = true,
    networkPassphrase,
    network,
    freighter: injectedFreighter,
    onConnect,
    onDisconnect,
    onError,
  } = options;

  const [status, setStatus] = useState<WalletStatus>('idle');
  const [publicKey, setPublicKey] = useState<string | null>(null);
  const [error, setError] = useState<WalletError | null>(null);
  const [needsReconnect, setNeedsReconnect] = useState(false);

  const mountedRef = useRef(true);
  const publicKeyRef = useRef<string | null>(null);
  const callbacksRef = useRef({ onConnect, onDisconnect, onError });

  callbacksRef.current = { onConnect, onDisconnect, onError };

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const reportError = useCallback((err: unknown, fallbackCode?: string) => {
    const walletError = toWalletError(err, fallbackCode);
    if (mountedRef.current) {
      setError(walletError);
      setStatus('error');
    }
    callbacksRef.current.onError?.(walletError);
    return walletError;
  }, []);

  const clearError = useCallback(() => {
    setError(null);
    setStatus((prev) => (prev === 'error' ? 'idle' : prev));
  }, []);

  const isFreighterAvailable = useCallback(async (): Promise<boolean> => {
    const api = getFreighterApi(injectedFreighter);
    if (!api) return false;
    try {
      if (typeof api.isConnected === 'function') {
        const res = await api.isConnected();
        return Boolean(res?.isConnected);
      }
      return true;
    } catch {
      return false;
    }
  }, [injectedFreighter]);

  const fetchPublicKey = useCallback(async (): Promise<string | null> => {
    const api = getFreighterApi(injectedFreighter);
    if (!api) return null;

    if (typeof api.getAddress === 'function') {
      const res = await api.getAddress();
      if (res?.error) throw new Error(res.error);
      return res?.address ?? null;
    }
    if (typeof api.getPublicKey === 'function') {
      const key = await api.getPublicKey();
      return key ?? null;
    }
    return null;
  }, [injectedFreighter]);

  const connect = useCallback(async (): Promise<string | null> => {
    const api = getFreighterApi(injectedFreighter);
    if (!api) {
      reportError(
        { code: 'FREIGHTER_NOT_FOUND', message: 'Freighter wallet extension not found' },
        'FREIGHTER_NOT_FOUND'
      );
      return null;
    }

    if (mountedRef.current) {
      setStatus('connecting');
      setError(null);
    }

    try {
      let key: string | null = null;

      if (typeof api.requestAccess === 'function') {
        const res = await api.requestAccess();
        if (res?.error) throw new Error(res.error);
        key = res?.address ?? null;
      }

      if (!key) {
        key = await fetchPublicKey();
      }

      if (!key) {
        throw new Error('Unable to retrieve public key from Freighter');
      }

      publicKeyRef.current = key;
      if (mountedRef.current) {
        setPublicKey(key);
        setStatus('connected');
        setNeedsReconnect(false);
        setError(null);
      }
      callbacksRef.current.onConnect?.(key);
      return key;
    } catch (err) {
      reportError(err, 'CONNECT_FAILED');
      return null;
    }
  }, [injectedFreighter, fetchPublicKey, reportError]);

  const disconnect = useCallback(() => {
    publicKeyRef.current = null;
    if (mountedRef.current) {
      setPublicKey(null);
      setStatus('disconnected');
      setNeedsReconnect(false);
      setError(null);
    }
    callbacksRef.current.onDisconnect?.();
  }, []);

  const dismissReconnect = useCallback(() => {
    setNeedsReconnect(false);
  }, []);

  const signTransaction = useCallback(
    async (xdr: string): Promise<string> => {
      const api = getFreighterApi(injectedFreighter);
      if (!api || typeof api.signTransaction !== 'function') {
        throw new Error('Freighter signTransaction is not available');
      }

      try {
        const result = await api.signTransaction(xdr, {
          network,
          networkPassphrase,
          address: publicKeyRef.current ?? undefined,
        });

        if (result && typeof result === 'object' && 'error' in result && result.error) {
          throw new Error(result.error);
        }

        return extractSignedXdr(result);
      } catch (err) {
        reportError(err, 'SIGN_FAILED');
        throw err;
      }
    },
    [injectedFreighter, network, networkPassphrase, reportError]
  );

  // Auto-reconnect on mount.
  useEffect(() => {
    if (!autoReconnect) return;
    let cancelled = false;

    const attempt = async () => {
      if (mountedRef.current) setStatus('checking');
      try {
        const available = await isFreighterAvailable();
        if (cancelled || !available) {
          if (mountedRef.current) setStatus('idle');
          return;
        }
        const key = await fetchPublicKey();
        if (cancelled) return;
        if (key) {
          publicKeyRef.current = key;
          if (mountedRef.current) {
            setPublicKey(key);
            setStatus('connected');
            setNeedsReconnect(false);
          }
          callbacksRef.current.onConnect?.(key);
        } else if (mountedRef.current) {
          setStatus('idle');
        }
      } catch {
        if (mountedRef.current) setStatus('idle');
      }
    };

    void attempt();
    return () => {
      cancelled = true;
    };
  }, [autoReconnect, isFreighterAvailable, fetchPublicKey]);

  // Poll for session expiry while connected.
  useEffect(() => {
    if (!pollInterval || pollInterval <= 0) return;
    if (status !== 'connected') return;

    const interval = setInterval(async () => {
      try {
        const available = await isFreighterAvailable();
        if (!available) {
          publicKeyRef.current = null;
          if (mountedRef.current) {
            setPublicKey(null);
            setStatus('disconnected');
            setNeedsReconnect(true);
          }
          callbacksRef.current.onDisconnect?.();
          return;
        }

        const key = await fetchPublicKey();
        if (key && key !== publicKeyRef.current) {
          publicKeyRef.current = key;
          if (mountedRef.current) setPublicKey(key);
        } else if (!key) {
          publicKeyRef.current = null;
          if (mountedRef.current) {
            setPublicKey(null);
            setStatus('disconnected');
            setNeedsReconnect(true);
          }
          callbacksRef.current.onDisconnect?.();
        }
      } catch {
        // Ignore transient polling errors; keep current state.
      }
    }, pollInterval);

    return () => clearInterval(interval);
  }, [pollInterval, status, isFreighterAvailable, fetchPublicKey]);

  return {
    status,
    publicKey,
    isConnected: status === 'connected' && publicKey !== null,
    isConnecting: status === 'connecting' || status === 'checking',
    error,
    needsReconnect,
    connect,
    disconnect,
    dismissReconnect,
    clearError,
    signTransaction,
    isFreighterAvailable,
  };
}

export default useWallet;