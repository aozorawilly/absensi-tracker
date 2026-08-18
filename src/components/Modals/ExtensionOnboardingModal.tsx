import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

interface ExtensionStatus {
  paired: boolean;
  last_url: string | null;
  last_seen_secs_ago: number | null;
}

interface ExtensionOnboardingModalProps {
  onClose: () => void;
}

const CHROME_STORE_URL = "https://chrome.google.com/webstore"; // Diupdate setelah submit
const FIREFOX_STORE_URL = "https://addons.mozilla.org";         // Diupdate setelah submit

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

  // Poll status tiap 3 detik saat modal terbuka
  useEffect(() => {
    void fetchStatus();
    const interval = setInterval(() => void fetchStatus(), 3000);
    return () => clearInterval(interval);
  }, [fetchStatus]);

  // Tutup otomatis kalau sudah paired
  useEffect(() => {
    if (status?.paired) {
      setTimeout(() => onClose(), 2000); // Beri waktu user lihat status hijau
    }
  }, [status?.paired, onClose]);

  const isPaired = status?.paired === true;

  const handleInstallChrome = async () => {
    await openUrl(CHROME_STORE_URL);
  };

  const handleInstallFirefox = async () => {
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
            Extension ini mengirim URL browser aktif ke Absensi Tracker secara real-time,
            melengkapi deteksi otomatis yang sudah berjalan.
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
                ? "Extension terhubung!"
                : status === null
                  ? "Memeriksa status..."
                  : "Menunggu extension terinstall"}
            </div>
            <div style={{ fontSize: "12px", color: "#888", marginTop: "2px" }}>
              {isPaired
                ? "Menutup otomatis dalam beberapa detik..."
                : "Setelah install, extension akan terhubung otomatis"}
            </div>
          </div>
        </div>

        {!isPaired && (
          <>
            {/* Tombol install */}
            <div style={{ display: "flex", gap: "10px", marginBottom: "20px" }}>
              <button
                id="btn-install-chrome"
                onClick={handleInstallChrome}
                style={{
                  flex: 1, padding: "12px", borderRadius: "8px", border: "1px solid #e2e8f0",
                  background: "#fff", cursor: "pointer", display: "flex", flexDirection: "column",
                  alignItems: "center", gap: "6px", transition: "all 0.2s"
                }}
                onMouseEnter={e => (e.currentTarget.style.background = "#f8fafc")}
                onMouseLeave={e => (e.currentTarget.style.background = "#fff")}
              >
                <span style={{ fontSize: "24px" }}>🌐</span>
                <span style={{ fontWeight: 600, fontSize: "13px", color: "#1a1a1a" }}>
                  Chrome / Edge / Brave
                </span>
                <span style={{ fontSize: "11px", color: "#007bff" }}>Buka Chrome Web Store →</span>
              </button>

              <button
                id="btn-install-firefox"
                onClick={handleInstallFirefox}
                style={{
                  flex: 1, padding: "12px", borderRadius: "8px", border: "1px solid #e2e8f0",
                  background: "#fff", cursor: "pointer", display: "flex", flexDirection: "column",
                  alignItems: "center", gap: "6px", transition: "all 0.2s"
                }}
                onMouseEnter={e => (e.currentTarget.style.background = "#f8fafc")}
                onMouseLeave={e => (e.currentTarget.style.background = "#fff")}
              >
                <span style={{ fontSize: "24px" }}>🦊</span>
                <span style={{ fontWeight: 600, fontSize: "13px", color: "#1a1a1a" }}>Firefox</span>
                <span style={{ fontSize: "11px", color: "#e07b39" }}>Buka Firefox Add-ons →</span>
              </button>
            </div>

            {/* Info box */}
            <div style={{
              background: "#f8f9fa", padding: "12px 16px", borderRadius: "8px",
              marginBottom: "20px", fontSize: "13px", color: "#555", lineHeight: 1.6
            }}>
              <strong>Setelah install:</strong> Extension akan otomatis terhubung ke app ini.
              Tidak ada konfigurasi manual yang diperlukan.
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
              Jangan tampilkan lagi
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
            {isPaired ? "Selesai" : "Lewati"}
          </button>
        </div>
      </div>
    </div>
  );
};
