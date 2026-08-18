/**
 * build.mjs — Custom build script untuk browser extension Absensi Tracker.
 *
 * Menangani:
 * 1. Resize icon dari src-tauri/icons/ ke browser-extension/icons/
 * 2. Build setiap entrypoint via Vite (background + popup), satu per panggilan
 * 3. Copy manifest + popup.html + icons ke dist/{target}/
 *
 * Strategy per-entrypoint:
 * - Chrome: format ES module (service_worker mendukung ES modules)
 * - Firefox background: format IIFE (event page via background.scripts, non-module)
 * - Firefox popup: format ES module
 *
 * Penggunaan:
 *   node build.mjs               → build chrome + firefox
 *   node build.mjs --target chrome
 *   node build.mjs --target firefox
 *   node build.mjs --icons-only
 */

import { createRequire } from "module";
import { fileURLToPath } from "url";
import { dirname, resolve, join } from "path";
import { copyFileSync, mkdirSync, existsSync, rmSync } from "fs";
import { execSync } from "child_process";

const require = createRequire(import.meta.url);
const __dirname = dirname(fileURLToPath(import.meta.url));

// ---------------------------------------------------------------------------
// Argumen CLI
// ---------------------------------------------------------------------------
const args = process.argv.slice(2);
const targetArg = args.find((a) => a.startsWith("--target="))?.split("=")[1]
  ?? (args.includes("--target") ? args[args.indexOf("--target") + 1] : null);
const iconsOnly = args.includes("--icons-only");
const targets = targetArg ? [targetArg] : ["chrome", "firefox"];

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------
const ROOT = resolve(__dirname, "..");
const ICONS_SRC_128 = join(ROOT, "src-tauri", "icons", "128x128.png");
const ICONS_SRC_32 = join(ROOT, "src-tauri", "icons", "32x32.png");
const ICONS_OUT_DIR = join(__dirname, "icons");

// ---------------------------------------------------------------------------
// Step 1: Generate icons via sharp
// ---------------------------------------------------------------------------
async function generateIcons() {
  let sharp;
  try {
    sharp = require("sharp");
  } catch {
    console.error("❌ 'sharp' not found. Run: npm install");
    process.exit(1);
  }

  mkdirSync(ICONS_OUT_DIR, { recursive: true });

  const src = existsSync(ICONS_SRC_128) ? ICONS_SRC_128 : ICONS_SRC_32;
  if (!existsSync(src)) {
    console.error("❌ Icon source not found:", src);
    process.exit(1);
  }

  for (const size of [16, 48, 128]) {
    const out = join(ICONS_OUT_DIR, `icon${size}.png`);
    await sharp(src).resize(size, size, { fit: "cover", kernel: "lanczos3" }).png().toFile(out);
    console.log(`✅ icon${size}.png → ${out}`);
  }
}

// ---------------------------------------------------------------------------
// Step 2: Build satu entrypoint dengan Vite
// ---------------------------------------------------------------------------
function buildEntry({ target, entryName, entryFile, format }) {
  const env = {
    ...process.env,
    BUILD_TARGET: target,
    ENTRY_NAME: entryName,
    ENTRY_FILE: entryFile,
    OUTPUT_FORMAT: format,
  };

  execSync(`npx vite build --mode production`, {
    cwd: __dirname,
    stdio: "inherit",
    env,
  });
}

// ---------------------------------------------------------------------------
// Step 3: Build semua entrypoints untuk satu target
// ---------------------------------------------------------------------------
function buildTarget(target) {
  const outDir = join(__dirname, "dist", target);

  // Bersihkan output dir
  if (existsSync(outDir)) rmSync(outDir, { recursive: true });
  mkdirSync(outDir, { recursive: true });

  console.log(`\n🔨 Building for ${target.toUpperCase()}...`);

  if (target === "chrome") {
    // Chrome: ES modules untuk kedua entrypoint
    console.log("   [1/2] background.ts → background.js (ES module)");
    buildEntry({ target, entryName: "background", entryFile: "src/background.ts", format: "es" });

    console.log("   [2/2] popup.ts → popup.js (ES module)");
    buildEntry({ target, entryName: "popup", entryFile: "src/popup.ts", format: "es" });
  } else {
    // Firefox: background sebagai IIFE (event page, non-module), popup ES module
    console.log("   [1/2] background.ts → background.js (IIFE, event page)");
    buildEntry({ target, entryName: "background", entryFile: "src/background.ts", format: "iife" });

    console.log("   [2/2] popup.ts → popup.js (ES module)");
    buildEntry({ target, entryName: "popup", entryFile: "src/popup.ts", format: "es" });
  }
}

// ---------------------------------------------------------------------------
// Step 4: Copy assets
// ---------------------------------------------------------------------------
function copyAssets(target) {
  const outDir = join(__dirname, "dist", target);
  const iconsOut = join(outDir, "icons");
  mkdirSync(iconsOut, { recursive: true });

  // Manifest
  const manifestSrc = join(__dirname, "manifests", `manifest.${target}.json`);
  copyFileSync(manifestSrc, join(outDir, "manifest.json"));
  console.log(`📄 manifest.${target}.json → dist/${target}/manifest.json`);

  // popup.html
  copyFileSync(join(__dirname, "src", "popup.html"), join(outDir, "popup.html"));
  console.log(`📄 popup.html → dist/${target}/popup.html`);

  // Icons
  for (const size of [16, 48, 128]) {
    const iconSrc = join(ICONS_OUT_DIR, `icon${size}.png`);
    if (existsSync(iconSrc)) {
      copyFileSync(iconSrc, join(iconsOut, `icon${size}.png`));
    } else {
      console.warn(`⚠️  icon${size}.png not found — run npm install first`);
    }
  }
  console.log(`🖼️  Icons → dist/${target}/icons/`);
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------
(async () => {
  console.log("🚀 Absensi Tracker Extension — Build Script\n");

  console.log("🖼️  Generating icons...");
  await generateIcons();

  if (iconsOnly) {
    console.log("\n✅ Icons generated. Done.");
    return;
  }

  for (const target of targets) {
    buildTarget(target);
    copyAssets(target);
    console.log(`\n✅ dist/${target}/ ready.\n`);
  }

  console.log("🎉 Build complete!");
  for (const target of targets) {
    if (target === "chrome") {
      console.log("   Chrome/Edge/Brave: chrome://extensions → Load unpacked → dist/chrome/");
    } else {
      console.log("   Firefox: about:debugging → Load Temporary Add-on → dist/firefox/manifest.json");
    }
  }
})();
