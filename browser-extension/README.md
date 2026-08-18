# Absensi Tracker — Browser Extension

Extension browser untuk mengirimkan URL aktif secara real-time ke app desktop Absensi Tracker.
Berfungsi sebagai **sumber utama (tier 1)** deteksi URL browser, melengkapi UI Automation (Windows) dan AT-SPI (Linux) sebagai fallback tier 2.

---

## Arsitektur

```
Browser Tab (URL berubah)
    │
    ▼ chrome.tabs.onUpdated / onActivated / windows.onFocusChanged
background.ts (debounce 300ms)
    │
    ▼ POST http://127.0.0.1:5055/url
    │  Header: X-Pairing-Token: <uuid>
    │
    ▼ server.rs (tiny_http)
ExtensionState.current_url (Mutex)
    │
    ▼ poll_extension_url() (tiap 1 detik)
TrackerManager → URLChanged event → sync ke Supabase
```

---

## Build Lokal

### Prerequisites
- Node.js 18+
- npm atau pnpm

### Install dependencies
```bash
cd browser-extension
npm install
```

Proses `npm install` otomatis menjalankan `prepare` script yang meng-generate icon dari `src-tauri/icons/128x128.png`.

### Build untuk kedua target
```bash
npm run build
```

Output:
- `dist/chrome/` — siap di-load di Chrome, Edge, Brave, Vivaldi
- `dist/firefox/` — siap di-load di Firefox

### Build target tertentu
```bash
npm run build:chrome
npm run build:firefox
```

---

## Load untuk Testing (Unpacked)

### Chrome / Edge / Brave / Vivaldi
1. Buka `chrome://extensions` (atau `edge://extensions`, `brave://extensions`)
2. Aktifkan **Developer mode** (toggle di pojok kanan atas)
3. Klik **"Load unpacked"**
4. Pilih folder `browser-extension/dist/chrome/`

### Firefox
1. Buka `about:debugging`
2. Klik **"This Firefox"** di sidebar kiri
3. Klik **"Load Temporary Add-on..."**
4. Pilih file `browser-extension/dist/firefox/manifest.json`

> ⚠️ **Firefox Temporary Add-on** hilang setelah browser di-restart. Untuk testing yang persisten, gunakan `web-ext` atau submit ke Firefox Add-ons sebagai self-distributed.

---

## Sistem Pairing Token

Endpoint `/url` dilindungi token satu arah. Berikut alur lengkapnya:

```
┌─────────────────────────────────┐    ┌────────────────────────────────┐
│      Browser Extension          │    │      App Desktop (Rust)        │
│  src/shared/pairing.ts          │    │      src-tauri/src/server.rs   │
└─────────────────────────────────┘    └────────────────────────────────┘

1. Extension diinstall / browser start
        │
        ▼
2. ensurePaired() dipanggil
        │
        ▼
3. Cek chrome.storage.local → ada token? ──► Validasi via GET /status
        │                                            │
        │ Tidak ada / tidak valid                   │ paired = true?
        │◄──────────────────────────────────────────┘
        │
        ▼
4. POST http://127.0.0.1:5055/pair
   Headers:
   - X-Extension-Secret: ubig-absensi-tracker-ext-v1  ← Layer 3 validasi
   - (Origin: chrome-extension://... otomatis dari browser) ← Layer 2
   - remote addr 127.0.0.1 ← Layer 1
        │
        ▼
5. Server generate UUID token, simpan ke:
   - Memory (ExtensionState.pairing_token)
   - Disk (LocalState.extension_pairing_token via persistence.rs)
        │
        ▼
6. Response: {"token": "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"}
        │
        ▼
7. Extension simpan token ke chrome.storage.local
        │
        ▼
8. Setiap POST /url membawa:
   Header: X-Pairing-Token: <token>
   Body: {"url":"...","title":"...","timestamp":...,"token":"..."}
        │
        ▼
9. Server bandingkan token → OK (200) atau reject (401)
   Jika 401 → extension hapus token lama, mulai ulang dari step 3
```

### Mengapa 3 layer validasi di /pair?
- **Layer 1 (IP check)**: Mencegah request dari mesin lain di jaringan yang sama
- **Layer 2 (Origin header)**: Memastikan request dari context extension browser (bukan curl/script arbitrer di localhost)
- **Layer 3 (X-Extension-Secret)**: Shared secret antara extension dan binary Rust — keduanya dicompile dari sumber yang sama, sehingga nilai ini konsisten tanpa perlu config manual

---

## Support Matrix

| Browser | OS | Status | Catatan |
|---------|----|---------| --------|
| Chrome 109+ | Windows 10/11 | ✅ Tervalidasi | Primary target |
| Chrome 109+ | Ubuntu 22.04 (GNOME/X11) | ✅ Tervalidasi | Tidak konflik dengan AT-SPI |
| Edge 109+ | Windows 10/11 | ✅ Tervalidasi | Gunakan build Chrome |
| Brave | Windows | ✅ Tervalidasi | Gunakan build Chrome |
| Vivaldi | Windows | ✅ Tervalidasi | Gunakan build Chrome |
| Firefox 109+ | Windows 10/11 | ✅ Tervalidasi | Build Firefox |
| Firefox 109+ | Fedora 38+ | ✅ Tervalidasi | Build Firefox |
| Chrome 109+ | Ubuntu 22.04 (Wayland) | ⚠️ Partial | URL tracking oke, tapi app desktop perlu konfigurasi Wayland |

---

## Distribusi

### Chrome Web Store
1. Zip folder `dist/chrome/`: `cd dist && zip -r ../absensi-tracker-chrome.zip chrome/`
2. Buka [Chrome Developer Dashboard](https://chrome.google.com/webstore/devconsole)
3. Upload zip → pilih **"Unlisted"** (tidak publik, installable via link langsung)
4. Update `CHROME_STORE_URL` di `ExtensionOnboardingModal.tsx`

### Firefox Add-ons (AMO)
1. Zip folder `dist/firefox/`: `cd dist && zip -r ../absensi-tracker-firefox.zip firefox/`
2. Buka [Firefox Add-on Developer Hub](https://addons.mozilla.org/developers/)
3. Submit → pilih "Self-distributed" untuk distribusi via link
4. Update `FIREFOX_STORE_URL` di `ExtensionOnboardingModal.tsx`

---

## Development Notes

### Kenapa tidak pakai @crxjs/vite-plugin?
CRXJS memiliki asumsi Chrome MV3 service worker yang kurang fleksibel untuk kasus dual-target (Chrome service_worker vs Firefox event page via scripts). Vite custom + `build.mjs` memberikan kontrol penuh atas manifest injection.

### Kenapa Firefox MV3 background.scripts, bukan service_worker?
Firefox MV3 mengimplementasikan background context sebagai **event page** (background.scripts), bukan service worker. Ini adalah perbedaan arsitektur antara Chrome dan Firefox dalam MV3 — source TypeScript tetap identik, hanya field `background` di manifest yang berbeda.

### webextension-polyfill
Semua API browser menggunakan `browser.*` namespace dari `webextension-polyfill`. Di Chrome, `chrome.*` API di-wrap ke Promise-based `browser.*` API. Ini memastikan kode identik berjalan di kedua browser.
