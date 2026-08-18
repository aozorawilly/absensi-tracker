import browser from "webextension-polyfill";
import { getPairingToken, ensurePaired } from "./pairing";
import { UrlPayload } from "./types";

const SERVER_URL = "http://127.0.0.1:5055/url";

/** Debounce timer handle */
let debounceTimer: ReturnType<typeof setTimeout> | null = null;
const DEBOUNCE_MS = 300;

/** Retry backoff state */
let retryDelay = 5000;
const MAX_RETRY_DELAY = 60000;
let retryTimer: ReturnType<typeof setTimeout> | null = null;

/**
 * Kirim URL ke server desktop dengan debounce 300ms.
 * Kalau URL masih berubah-ubah dalam window 300ms (misal redirect chain),
 * hanya request terakhir yang dikirim.
 */
export function sendUrlDebounced(url: string, title: string): void {
  if (debounceTimer !== null) {
    clearTimeout(debounceTimer);
  }
  debounceTimer = setTimeout(() => {
    debounceTimer = null;
    void sendUrlImmediate(url, title);
  }, DEBOUNCE_MS);
}

/**
 * Kirim payload URL langsung (setelah debounce expired).
 */
async function sendUrlImmediate(url: string, title: string): Promise<void> {
  // Skip URL internal browser
  if (
    url.startsWith("chrome://") ||
    url.startsWith("chrome-extension://") ||
    url.startsWith("moz-extension://") ||
    url.startsWith("about:") ||
    url.startsWith("edge://") ||
    url.startsWith("brave://") ||
    url === ""
  ) {
    return;
  }

  const token = await getPairingToken();
  if (!token) {
    // Belum paired, jangan spam — pairing.ts sudah handle retry
    return;
  }

  const payload: UrlPayload = {
    url,
    title,
    timestamp: Date.now(),
    token,
  };

  await sendWithRetry(payload);
}

/**
 * Kirim payload ke server. Kalau gagal, retry dengan exponential backoff.
 * Kalau sudah ada timer retry yang berjalan, batalkan dulu (hindari concurrent retry).
 */
async function sendWithRetry(payload: UrlPayload): Promise<void> {
  if (retryTimer !== null) {
    clearTimeout(retryTimer);
    retryTimer = null;
  }

  try {
    const resp = await fetch(SERVER_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Pairing-Token": payload.token,
      },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(5000),
    });

    if (resp.ok) {
      // Sukses — reset backoff dan update status
      retryDelay = 5000;
      await browser.storage.local.set({ connection_status: "connected" });
      return;
    }

    if (resp.status === 401) {
      // Token ditolak — hapus token lama, trigger re-pairing
      console.warn("[sendUrl] 401 Unauthorized — token rejected. Re-pairing...");
      await browser.storage.local.remove("pairing_token");
      await browser.storage.local.set({ connection_status: "pairing" });
      await ensurePaired();
      return;
    }

    // Error lain — schedule retry
    scheduleRetry(payload);
  } catch (_err) {
    // Network error (app tidak jalan, dll)
    await browser.storage.local.set({ connection_status: "disconnected" });
    scheduleRetry(payload);
  }
}

function scheduleRetry(payload: UrlPayload): void {
  if (import.meta.env.DEV) {
    console.log(`[sendUrl] App unreachable. Retry in ${retryDelay / 1000}s`);
  }
  retryTimer = setTimeout(async () => {
    retryTimer = null;
    await sendWithRetry(payload);
  }, retryDelay);
  retryDelay = Math.min(retryDelay * 2, MAX_RETRY_DELAY);
}
