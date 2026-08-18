/**
 * background.ts — Main background script untuk extension Absensi Tracker.
 *
 * Berjalan sebagai:
 * - Chrome: Service Worker (MV3)
 * - Firefox: Event Page via background.scripts (MV3)
 *
 * Menggunakan webextension-polyfill agar API browser.* konsisten di kedua target.
 */

import browser from "webextension-polyfill";
import { ensurePaired } from "./shared/pairing";
import { sendUrlDebounced } from "./shared/sendUrl";

// ---------------------------------------------------------------------------
// Inisialisasi — Pairing
// ---------------------------------------------------------------------------

/**
 * Saat extension pertama kali diinstall atau diupdate, lakukan pairing.
 * ensurePaired() akan retry otomatis kalau app desktop belum jalan.
 */
browser.runtime.onInstalled.addListener(async (details) => {
  if (details.reason === "install" || details.reason === "update") {
    if (import.meta.env.DEV) {
      console.log("[background] Extension installed/updated. Initiating pairing...");
    }
    await ensurePaired();
  }
});

/**
 * Saat Service Worker / Event Page aktif kembali setelah idle (Chrome MV3),
 * pastikan token masih valid. Kalau tidak, re-pair.
 */
browser.runtime.onStartup.addListener(async () => {
  if (import.meta.env.DEV) {
    console.log("[background] Browser started. Checking pairing status...");
  }
  await ensurePaired();
});

// ---------------------------------------------------------------------------
// URL Tracking — Event-Driven (tidak pakai polling)
// ---------------------------------------------------------------------------

/**
 * Listener untuk perubahan URL di tab yang sedang aktif.
 * Filter: hanya trigger kalau changeInfo.url ada (berarti navigasi nyata).
 */
browser.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  // Hanya proses kalau URL benar-benar berubah DAN tab sudah selesai load
  if (!changeInfo.url) return;

  const url = tab.url ?? changeInfo.url ?? "";
  const title = tab.title ?? "";

  // Hanya proses kalau tab yang diupdate adalah tab aktif di window focused
  void browser.tabs.query({ active: true, currentWindow: true }).then((activeTabs) => {
    if (activeTabs[0]?.id === tabId) {
      sendUrlDebounced(url, title);
    }
  });
});

/**
 * Listener saat user pindah tab (tab switch).
 * Ambil detail tab baru dan kirim URL-nya.
 */
browser.tabs.onActivated.addListener(async (activeInfo) => {
  try {
    const tab = await browser.tabs.get(activeInfo.tabId);
    const url = tab.url ?? "";
    const title = tab.title ?? "";
    sendUrlDebounced(url, title);
  } catch (err) {
    console.warn("[background] onActivated error:", err);
  }
});

/**
 * Listener saat window focus berpindah (misal user kembali ke browser
 * dari aplikasi lain). Ambil tab aktif di window yang baru difocus.
 */
browser.windows.onFocusChanged.addListener(async (windowId) => {
  if (windowId === browser.windows.WINDOW_ID_NONE) return; // Tidak ada window aktif

  try {
    const tabs = await browser.tabs.query({ active: true, windowId });
    if (tabs[0]) {
      const url = tabs[0].url ?? "";
      const title = tabs[0].title ?? "";
      sendUrlDebounced(url, title);
    }
  } catch (err) {
    console.warn("[background] onFocusChanged error:", err);
  }
});

if (import.meta.env.DEV) {
  console.log("[background] Absensi Tracker extension loaded.");
}

