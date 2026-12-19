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
    // The reader imports the generated protocol and tests the shared renderer from disk.
    // Remote control imports the reviewed offline QR encoder.
    fs: { allow: [".", "../renderer", "../vendor/renderer/vendor", "../vendor/nayuki"] },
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
