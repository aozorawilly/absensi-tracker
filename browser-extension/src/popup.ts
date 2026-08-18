import browser from "webextension-polyfill";
import { ConnectionStatus, ServerStatus } from "./shared/types";

const SERVER_BASE = "http://127.0.0.1:5055";

const statusDot = document.getElementById("statusDot") as HTMLDivElement;
const statusLabel = document.getElementById("statusLabel") as HTMLDivElement;
const statusSub = document.getElementById("statusSub") as HTMLDivElement;
const lastUrlSection = document.getElementById("lastUrlSection") as HTMLDivElement;
const lastUrlValue = document.getElementById("lastUrlValue") as HTMLDivElement;

async function refreshStatus(): Promise<void> {
  // 1. Baca connection_status dari storage lokal extension
  const stored = await browser.storage.local.get(["connection_status", "pairing_token"]);
  const localStatus = (stored.connection_status as ConnectionStatus) ?? "disconnected";
  const hasToken = !!stored.pairing_token;

  // 2. Coba cek status server langsung
  let serverStatus: ServerStatus | null = null;
  try {
    const resp = await fetch(`${SERVER_BASE}/status`, {
      signal: AbortSignal.timeout(2000),
    });
    if (resp.ok) {
      serverStatus = await resp.json();
    }
  } catch {
    // Server tidak reachable
  }

  // 3. Render status
  if (serverStatus?.paired && hasToken) {
    setStatus("connected", "✅ Terhubung ke Absensi Tracker", "Data URL dikirim secara real-time");
    if (serverStatus.last_url) {
      showLastUrl(serverStatus.last_url);
    }
  } else if (serverStatus !== null && !serverStatus.paired) {
    // Server jalan tapi belum paired
    setStatus("pairing", "⏳ Menghubungkan...", "Proses pairing sedang berjalan");
  } else if (localStatus === "pairing") {
    setStatus("pairing", "⏳ Menghubungkan...", "Menunggu aplikasi desktop aktif");
  } else {
    setStatus(
      "disconnected",
      "⚠️ Tidak terhubung",
      "Pastikan aplikasi Absensi Tracker sedang berjalan"
    );
  }
}

function setStatus(
  type: ConnectionStatus,
  label: string,
  sub: string
): void {
  statusDot.className = `status-dot ${type}`;
  statusLabel.textContent = label;
  statusSub.textContent = sub;
}

function showLastUrl(url: string): void {
  lastUrlSection.style.display = "block";
  // Tampilkan versi pendek URL (hapus protokol + query params)
  try {
    const parsed = new URL(url);
    lastUrlValue.textContent = parsed.hostname + parsed.pathname.slice(0, 40);
    lastUrlValue.title = url;
  } catch {
    lastUrlValue.textContent = url.slice(0, 50);
    lastUrlValue.title = url;
  }
}

// Jalankan saat popup dibuka
void refreshStatus();
