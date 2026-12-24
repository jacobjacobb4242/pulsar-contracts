// SPDX-License-Identifier: MIT
import React, { createContext, useContext, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { PayerDashboard } from "./components/PayerDashboard";
import { MobileNav } from "./components/MobileNav";
import "./styles/theme.css";

const navItems = [
  { label: "Dashboard", href: "#dashboard" },
  { label: "Payers", href: "#payers" },
  { label: "Claims", href: "#claims" },
  { label: "Settings", href: "#settings" },
];

export interface NetworkStatus {
  isOffline: boolean;
}

const NetworkStatusContext = createContext<NetworkStatus>({ isOffline: false });

export function useNetworkStatus(): NetworkStatus {
  return useContext(NetworkStatusContext);
}

export function useOfflineDetection(): NetworkStatus {
  const [isOffline, setIsOffline] = useState<boolean>(
    typeof navigator !== "undefined" ? !navigator.onLine : false
  );

  useEffect(() => {
    const handleOffline = () => {
      console.warn("[network] Connection lost — app is now offline");
      setIsOffline(true);
    };

    const handleOnline = () => {
      console.info("[network] Connection restored — app is back online");
      setIsOffline(false);
    };

    window.addEventListener("offline", handleOffline);
    window.addEventListener("online", handleOnline);

    return () => {
      window.removeEventListener("offline", handleOffline);
      window.removeEventListener("online", handleOnline);
    };
  }, []);

  return { isOffline };
}

export function OfflineBanner({ isOffline }: { isOffline?: boolean }) {
  const context = useNetworkStatus();
  const offline = isOffline ?? context.isOffline;

  if (!offline) {
    return null;
  }

  return (
    <div
      role="status"
      aria-live="polite"
      data-testid="offline-banner"
      style={{
        position: "fixed",
        top: 0,
        left: 0,
        right: 0,
        zIndex: 1000,
        padding: "0.5rem 1rem",
        textAlign: "center",
        backgroundColor: "#b45309",
        color: "#ffffff",
        fontSize: "0.875rem",
        fontWeight: 600,
      }}
    >
      You're offline — some features are unavailable
    </div>
  );
}

function App() {
  const networkStatus = useOfflineDetection();

  return (
    <NetworkStatusContext.Provider value={networkStatus}>
      <OfflineBanner />
      <ErrorBoundary>
        <MobileNav items={navItems} />
        <PayerDashboard />
      </ErrorBoundary>
    </NetworkStatusContext.Provider>
  );
}

createRoot(document.getElementById("root")!).render(<App />);