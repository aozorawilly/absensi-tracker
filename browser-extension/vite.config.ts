import { defineConfig } from "vite";
import { resolve } from "path";

/**
 * Vite config untuk browser extension.
 *
 * Strategi build per entrypoint:
 * - build.mjs memanggil vite build 3x per target:
 *   1. background (entry: background.ts)
 *   2. popup (entry: popup.ts)
 *
 * Entrypoint ditentukan via env var: ENTRY_NAME + ENTRY_FILE
 * Format ditentukan via env var: OUTPUT_FORMAT (es | iife)
 */
export default defineConfig(({ mode }) => {
  const target = process.env.BUILD_TARGET ?? "chrome";
  const entryName = process.env.ENTRY_NAME ?? "background";
  const entryFile = process.env.ENTRY_FILE ?? "src/background.ts";
  const outputFormat = (process.env.OUTPUT_FORMAT ?? "es") as "es" | "iife";
  const outDir = `dist/${target}`;

  return {
    build: {
      outDir,
      emptyOutDir: false,
      target: "es2020",
      minify: mode === "production",
      sourcemap: false,
      rollupOptions: {
        input: resolve(__dirname, entryFile),
        output: {
          entryFileNames: `${entryName}.js`,
          chunkFileNames: `${entryName}-chunk.js`,
          assetFileNames: "[name].[ext]",
          format: outputFormat,
          // IIFE butuh name untuk Firefox event page
          name: outputFormat === "iife" ? "AbsensiTrackerExt" : undefined,
          // Inlining semua dynamic imports (tidak ada code splitting)
          inlineDynamicImports: outputFormat === "iife",
        },
      },
    },
    resolve: {
      alias: {
        "@": resolve(__dirname, "src"),
      },
    },
    logLevel: "warn",
  };
});
