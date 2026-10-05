import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The Tauri host loads `dist/` as packaged assets in release builds. The development server is
// used only by debug builds (`devUrl` in crates/peer-spec-desktop/tauri.conf.json) and listens on
// the loopback interface only.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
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
