import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The Tauri host loads `dist/` as packaged assets when built with `tauri/custom-protocol`. The
// development server is used only by builds without it
// (`devUrl` in crates/peer-spec-desktop/tauri.conf.json) and listens on
// the loopback interface only.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    // The content frame's envelope keys come from the generated renderer protocol, and the shared
    // renderer's behaviour tests (src/features/reader/sharedRenderer.test.ts) read its scripts and
    // vendored libraries as raw text, which Vite permits only for allowed directories. All of them
    // ship in the app anyway.
    fs: { allow: [".", "../renderer", "../vendor/renderer/vendor"] },
  },
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: true,
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
