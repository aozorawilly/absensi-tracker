import { useState, useEffect } from "react";

type ConnectionState = "offline" | "server-unreachable" | "online";

// Endpoint ringan untuk health-check koneksi ke server.
// Ganti dengan URL health check backend yang sebenarnya jika tersedia.
// Saat ini menggunakan favicon Supabase sebagai proxy deteksi.
const HEALTH_CHECK_URL = "https://supabase-absensi.ubig.web.id/auth/v1/health";
const HEALTH_CHECK_TIMEOUT_MS = 5000;
const HEALTH_CHECK_INTERVAL_MS = 30_000; // cek tiap 30 detik saat online

async function checkServerReachable(): Promise<boolean> {
  try {
    const controller = new AbortController();
    const timeoutId = setTimeout(() => controller.abort(), HEALTH_CHECK_TIMEOUT_MS);
    const res = await fetch(HEALTH_CHECK_URL, {
      method: "HEAD",
      mode: "no-cors",
      cache: "no-store",
      signal: controller.signal,
    });
    clearTimeout(timeoutId);
    // no-cors → opaque response, tapi jika tidak throw maka server reachable
    return res.type === "opaque" || res.ok;
  } catch {
    return false;
  }
}

export const OfflineIndicator: React.FC = () => {
  const [connState, setConnState] = useState<ConnectionState>(
    navigator.onLine ? "online" : "offline"
  );

  useEffect(() => {
    let healthCheckTimer: ReturnType<typeof setInterval> | null = null;

    const updateState = async () => {
      if (!navigator.onLine) {
        setConnState("offline");
        if (healthCheckTimer) {
          clearInterval(healthCheckTimer);
          healthCheckTimer = null;
        }
        return;
      }

      // Browser bilang online — cek apakah server benar-benar bisa dijangkau
      const reachable = await checkServerReachable();
      setConnState(reachable ? "online" : "server-unreachable");
    };

    const handleOnline = () => void updateState();
    const handleOffline = () => {
      setConnState("offline");
      if (healthCheckTimer) {
        clearInterval(healthCheckTimer);
        healthCheckTimer = null;
      }
    };

    window.addEventListener("online", handleOnline);
    window.addEventListener("offline", handleOffline);

    // Cek berkala saat browser mengklaim online (untuk deteksi firewall/proxy)
    if (navigator.onLine) {
      void updateState();
      healthCheckTimer = setInterval(() => void updateState(), HEALTH_CHECK_INTERVAL_MS);
    }

    return () => {
      window.removeEventListener("online", handleOnline);
      window.removeEventListener("offline", handleOffline);
      if (healthCheckTimer) clearInterval(healthCheckTimer);
    };
  }, []);

  if (connState === "online") return null;

  const isOffline = connState === "offline";

  return (
    <div style={{
      position: "fixed",
      bottom: 16,
      right: 16,
      background: isOffline ? "#dc3545" : "#e67e22",
      color: "white",
      padding: "8px 16px",
      borderRadius: "20px",
      boxShadow: "0 2px 8px rgba(0,0,0,0.2)",
      fontSize: "12px",
      fontWeight: "bold",
      zIndex: 9999,
      display: "flex",
      alignItems: "center",
      gap: "8px",
      maxWidth: "280px",
    }}>
      <style>{`
        @keyframes offline-pulse {
          0% { opacity: 0.4; }
          50% { opacity: 1; }
          100% { opacity: 0.4; }
        }
      `}</style>
      <span style={{
        width: 8,
        height: 8,
        borderRadius: "50%",
        background: "#fff",
        display: "inline-block",
        flexShrink: 0,
        animation: "offline-pulse 1.5s infinite"
      }} />
      <span>
        {isOffline
          ? "Offline"
          : "Server unreachable — data is saved locally"}
      </span>
    </div>
  );
};
