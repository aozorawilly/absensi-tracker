import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";

// Extension not yet published to store.
// Enable buttons and fill in real URLs once the extension is approved and live.
const CHROME_STORE_URL: string | null = null;   // e.g. "https://chrome.google.com/webstore/detail/absensi-tracker/XXXXX"
const FIREFOX_STORE_URL: string | null = null;  // e.g. "https://addons.mozilla.org/en-US/firefox/addon/absensi-tracker/"

interface ExtensionStatus {
  paired: boolean;
  last_url: string | null;
  last_seen_secs_ago: number | null;
}

interface ExtensionOnboardingModalProps {
  onClose: () => void;
}

export const ExtensionOnboardingModal: React.FC<ExtensionOnboardingModalProps> = ({ onClose }) => {
  const [status, setStatus] = useState<ExtensionStatus | null>(null);
  const [neverShow, setNeverShow] = useState(false);

  const fetchStatus = useCallback(async () => {
    try {
      const s = await invoke<ExtensionStatus>("check_extension_status");
      setStatus(s);
    } catch {
      setStatus({ paired: false, last_url: null, last_seen_secs_ago: null });
    }
  }, []);

  // Poll every 3 seconds while modal is open
  useEffect(() => {
    void fetchStatus();
    const interval = setInterval(() => void fetchStatus(), 3000);
    return () => clearInterval(interval);
  }, [fetchStatus]);

  // Auto-close once paired
  useEffect(() => {
    if (status?.paired) {
      setTimeout(() => onClose(), 2000);
    }
  }, [status?.paired, onClose]);

  const isPaired = status?.paired === true;
  const chromeAvailable = CHROME_STORE_URL !== null;
  const firefoxAvailable = FIREFOX_STORE_URL !== null;

  const handleInstallChrome = async () => {
    if (!CHROME_STORE_URL) return;
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(CHROME_STORE_URL);
  };

  const handleInstallFirefox = async () => {
    if (!FIREFOX_STORE_URL) return;
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(FIREFOX_STORE_URL);
  };

  const handleClose = () => {
    if (neverShow) {
      localStorage.setItem("never_show_extension_onboarding", "true");
    }
    onClose();
  };

  return (
    <div style={{
      position: "fixed", top: 0, left: 0, right: 0, bottom: 0,
      background: "rgba(0,0,0,0.6)", display: "flex", alignItems: "center",
      justifyContent: "center", zIndex: 1100
    }}>
      <div style={{
        background: "white", padding: "30px", borderRadius: "12px", width: "500px",
        boxShadow: "0 8px 30px rgba(0,0,0,0.2)", maxHeight: "90vh", overflowY: "auto"
      }}>
        {/* Header */}
        <div style={{ textAlign: "center", marginBottom: "20px" }}>
          <div style={{ fontSize: "40px", marginBottom: "8px" }}>🔌</div>
          <h2 style={{ color: "#1a1a1a", margin: 0, fontSize: "20px", fontWeight: "bold" }}>
            Install Browser Extension
          </h2>
          <p style={{ color: "#666", fontSize: "14px", marginTop: "6px", lineHeight: 1.5 }}>
            This extension sends your active browser URL to Absensi Tracker in real-time,
            complementing the automatic activity detection already running.
          </p>
        </div>

        {/* Status badge */}
        <div style={{
          display: "flex", alignItems: "center", gap: "10px",
          padding: "12px 16px", borderRadius: "8px", marginBottom: "20px",
          background: isPaired ? "#f0fdf4" : "#fefce8",
          border: `1px solid ${isPaired ? "#86efac" : "#fde68a"}`,
        }}>
          <span style={{ fontSize: "20px" }}>{isPaired ? "✅" : "⏳"}</span>
          <div>
            <div style={{ fontWeight: 600, fontSize: "14px", color: isPaired ? "#166534" : "#92400e" }}>
              {isPaired
                ? "Extension connected!"
                : status === null
                  ? "Checking status..."
                  : "Waiting for extension to be installed"}
            </div>
            <div style={{ fontSize: "12px", color: "#888", marginTop: "2px" }}>
              {isPaired
                ? "Closing automatically in a moment..."
                : "Once installed, the extension will connect automatically"}
            </div>
          </div>
        </div>

        {!isPaired && (
          <>
            {/* Install buttons — Coming Soon if not published yet */}
            <div style={{ display: "flex", gap: "10px", marginBottom: "20px" }}>
              {/* Chrome / Edge / Brave */}
              <div
                style={{
                  flex: 1, padding: "12px", borderRadius: "8px",
                  border: "1px solid #e2e8f0",
                  background: chromeAvailable ? "#fff" : "#f8fafc",
                  display: "flex", flexDirection: "column",
                  alignItems: "center", gap: "6px",
                  opacity: chromeAvailable ? 1 : 0.65,
                  cursor: chromeAvailable ? "pointer" : "not-allowed",
                  transition: "all 0.2s",
                }}
                onClick={chromeAvailable ? handleInstallChrome : undefined}
                onMouseEnter={chromeAvailable ? (e) => ((e.currentTarget as HTMLDivElement).style.background = "#f0f4ff") : undefined}
                onMouseLeave={chromeAvailable ? (e) => ((e.currentTarget as HTMLDivElement).style.background = "#fff") : undefined}
                title={chromeAvailable ? "Open Chrome Web Store" : "Extension not yet available on Chrome Web Store"}
                role="button"
                id="btn-install-chrome"
                aria-disabled={!chromeAvailable}
              >
                <span style={{ fontSize: "24px" }}>🌐</span>
                <span style={{ fontWeight: 600, fontSize: "13px", color: "#1a1a1a" }}>
                  Chrome / Edge / Brave
                </span>
                {chromeAvailable ? (
                  <span style={{ fontSize: "11px", color: "#007bff" }}>Open Chrome Web Store →</span>
                ) : (
                  <span style={{
                    fontSize: "11px", color: "#fff", background: "#6c757d",
                    padding: "2px 8px", borderRadius: "10px", fontWeight: 600
                  }}>
                    Coming Soon
                  </span>
                )}
              </div>

              {/* Firefox */}
              <div
                style={{
                  flex: 1, padding: "12px", borderRadius: "8px",
                  border: "1px solid #e2e8f0",
                  background: firefoxAvailable ? "#fff" : "#f8fafc",
                  display: "flex", flexDirection: "column",
                  alignItems: "center", gap: "6px",
                  opacity: firefoxAvailable ? 1 : 0.65,
                  cursor: firefoxAvailable ? "pointer" : "not-allowed",
                  transition: "all 0.2s",
                }}
                onClick={firefoxAvailable ? handleInstallFirefox : undefined}
                onMouseEnter={firefoxAvailable ? (e) => ((e.currentTarget as HTMLDivElement).style.background = "#fff4f0") : undefined}
                onMouseLeave={firefoxAvailable ? (e) => ((e.currentTarget as HTMLDivElement).style.background = "#fff") : undefined}
                title={firefoxAvailable ? "Open Firefox Add-ons" : "Extension not yet available on Firefox Add-ons"}
                role="button"
                id="btn-install-firefox"
                aria-disabled={!firefoxAvailable}
              >
                <span style={{ fontSize: "24px" }}>🦊</span>
                <span style={{ fontWeight: 600, fontSize: "13px", color: "#1a1a1a" }}>Firefox</span>
                {firefoxAvailable ? (
                  <span style={{ fontSize: "11px", color: "#e07b39" }}>Open Firefox Add-ons →</span>
                ) : (
                  <span style={{
                    fontSize: "11px", color: "#fff", background: "#6c757d",
                    padding: "2px 8px", borderRadius: "10px", fontWeight: 600
                  }}>
                    Coming Soon
                  </span>
                )}
              </div>
            </div>

            {/* Info box */}
            <div style={{
              background: "#f8f9fa", padding: "12px 16px", borderRadius: "8px",
              marginBottom: "20px", fontSize: "13px", color: "#555", lineHeight: 1.6
            }}>
              {!chromeAvailable && !firefoxAvailable ? (
                <>
                  <strong>📢 Extension is pending store review.</strong> Once available, the buttons above
                  will activate automatically. Time tracking, screenshots, and app activity continue
                  to work normally without the extension.
                </>
              ) : (
                <><strong>After installing:</strong> The extension will connect to this app automatically.
                No manual configuration required.</>
              )}
            </div>
          </>
        )}

        {/* Footer */}
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
            <input
              type="checkbox"
              id="neverShowExt"
              checked={neverShow}
              onChange={e => setNeverShow(e.target.checked)}
              style={{ cursor: "pointer" }}
            />
            <label htmlFor="neverShowExt" style={{ fontSize: "12px", color: "#888", cursor: "pointer" }}>
              Don't show again
            </label>
          </div>
          <button
            id="btn-close-ext-onboarding"
            onClick={handleClose}
            style={{
              padding: "8px 20px", background: "#007bff", color: "white",
              border: "none", borderRadius: "6px", cursor: "pointer", fontWeight: 500, fontSize: "13px"
            }}
          >
            {isPaired ? "Done" : "Skip"}
          </button>
        </div>
      </div>
    </div>
  );
};
