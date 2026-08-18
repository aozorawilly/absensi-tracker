import browser from "webextension-polyfill";
import { PairingResponse, ServerStatus } from "./types";

const SERVER_BASE = "http://127.0.0.1:5055";
const STORAGE_KEY_TOKEN = "pairing_token";

/**
 * Secret yang sama di-embed ke extension dan dikompilasi ke binary Rust.
 * Ini bukan kriptografi — hanya layer tambahan untuk memastikan request /pair
 * benar-benar datang dari extension yang sah (bukan skrip arbitrary di localhost).
 * Nilai ini harus selaras dengan konstanta EXTENSION_SECRET di server.rs.
 */
const EXTENSION_SECRET = "ubig-absensi-tracker-ext-v1";

/**
 * Ambil token dari storage lokal extension.
 */
export async function getPairingToken(): Promise<string | null> {
  const result = await browser.storage.local.get(STORAGE_KEY_TOKEN);
  return (result[STORAGE_KEY_TOKEN] as string) ?? null;
}

/**
 * Simpan token ke storage lokal extension.
 */
async function savePairingToken(token: string): Promise<void> {
  await browser.storage.local.set({ [STORAGE_KEY_TOKEN]: token });
}

/**
 * Hapus token (dipakai saat re-pairing diperlukan).
 */
export async function clearPairingToken(): Promise<void> {
  await browser.storage.local.remove(STORAGE_KEY_TOKEN);
}

/**
 * Cek apakah token yang sudah disimpan masih dianggap valid oleh server.
 * Caranya: panggil GET /status, cek field `paired`.
 * Kalau server belum punya token (app baru restart), kita perlu pairing ulang.
 */
async function isTokenStillValid(): Promise<boolean> {
  const token = await getPairingToken();
  if (!token) return false;

  try {
    const resp = await fetch(`${SERVER_BASE}/status`, {
      method: "GET",
      signal: AbortSignal.timeout(3000),
    });
    if (!resp.ok) return false;
    const status: ServerStatus = await resp.json();
    return status.paired === true;
  } catch {
    // Server sedang mati — anggap token masih mungkin valid, coba lagi nanti
    return false;
  }
}

/**
 * Lakukan request POST /pair ke server desktop.
 * Mengembalikan token baru kalau berhasil, null kalau gagal.
 */
async function requestPairing(): Promise<string | null> {
  try {
    const resp = await fetch(`${SERVER_BASE}/pair`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Extension-Secret": EXTENSION_SECRET,
      },
      body: JSON.stringify({}),
      signal: AbortSignal.timeout(5000),
    });

    if (!resp.ok) {
      console.warn("[pairing] /pair rejected:", resp.status);
      return null;
    }

    const data: PairingResponse = await resp.json();
    return data.token ?? null;
  } catch (err) {
    console.warn("[pairing] /pair error:", err);
    return null;
  }
}

/**
 * Pastikan extension sudah terpasang (paired) dengan app desktop.
 *
 * Flow:
 * 1. Cek token di storage — kalau ada, validasi ke server via /status
 * 2. Kalau valid → selesai
 * 3. Kalau tidak valid / belum ada → request /pair
 * 4. Kalau app desktop belum jalan → retry dengan exponential backoff
 *
 * Fungsi ini non-blocking: menjalankan loop retry di background.
 */
export async function ensurePaired(): Promise<void> {
  await browser.storage.local.set({ connection_status: "pairing" });

  // Cek apakah token lama masih valid
  const tokenValid = await isTokenStillValid();
  if (tokenValid) {
    if (import.meta.env.DEV) {
      console.log("[pairing] Existing token still valid.");
    }
    await browser.storage.local.set({ connection_status: "connected" });
    return;
  }

  // Token tidak valid atau belum ada — mulai retry loop
  let delay = 5000; // mulai 5s
  const MAX_DELAY = 60000; // max 60s

  const tryPair = async (): Promise<void> => {
    const token = await requestPairing();
    if (token) {
      await savePairingToken(token);
      await browser.storage.local.set({ connection_status: "connected" });
      if (import.meta.env.DEV) {
        console.log("[pairing] Paired successfully. Token stored.");
      }
      return;
    }

    // Gagal — jadwalkan ulang dengan backoff
    if (import.meta.env.DEV) {
      console.log(`[pairing] App not running. Retrying in ${delay / 1000}s...`);
    }
    setTimeout(async () => {
      await tryPair();
    }, delay);
    delay = Math.min(delay * 2, MAX_DELAY);
  };

  await tryPair();
}
