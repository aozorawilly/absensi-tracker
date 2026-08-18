/**
 * Payload dikirim ke server saat URL berubah.
 */
export interface UrlPayload {
  url: string;
  title: string;
  timestamp: number; // Unix timestamp ms
  token: string;     // Pairing token dari chrome.storage.local
}

/**
 * Response dari POST /pair.
 */
export interface PairingResponse {
  token: string;
}

/**
 * Response dari GET /status.
 */
export interface ServerStatus {
  paired: boolean;
  last_url: string | null;
  last_seen_secs_ago: number | null;
}

/**
 * Status koneksi yang disimpan di chrome.storage.local.
 */
export type ConnectionStatus = "connected" | "disconnected" | "pairing";
