import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

// Builds native/reader-web (foliate-js + DOMPurify) into the Android app's
// assets, where EpubReaderScreen's WebView serves it from spectacles.local.
// Run from the repo root: pnpm exec vite build --config native/reader-web/vite.config.ts
export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  base: "./",
  publicDir: false,
  build: {
    outDir: fileURLToPath(new URL("../android/app/src/main/assets/reader", import.meta.url)),
    emptyOutDir: true,
    target: "es2020",
    sourcemap: false,
  },
});
