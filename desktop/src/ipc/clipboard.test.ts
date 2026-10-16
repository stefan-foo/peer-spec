// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

import { copyFrameText } from "../features/reader/frameCopy";
import { writeClipboardText } from "./clipboard";

const host = vi.hoisted(() => ({
  platform: "macos",
  available: true,
  call: vi.fn<(command: string, args: Record<string, unknown>) => Promise<void>>(),
}));
vi.mock("../theme/platform", () => ({
  get currentPlatform() {
    return host.platform;
  },
}));
vi.mock("./host", () => ({
  hasHost: () => host.available,
  call: host.call,
  describeFailure: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));
const browserWrite = vi.fn<(text: string) => Promise<void>>();
beforeEach(() => {
  host.platform = "macos";
  host.available = true;
  host.call.mockReset().mockResolvedValue(undefined);
  browserWrite.mockReset().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: browserWrite } });
});

describe("clipboard writes", () => {
  it.each(["code", "message"] as const)(
    "copies asynchronously loaded %s on macOS even when WebKit refuses writes",
    async (kind) => {
      browserWrite.mockRejectedValue(
        Object.assign(new Error("No user gesture"), { name: "NotAllowedError" }),
      );
      const text = "let answer = 42;\n\t// Živeli 🦀\n";
      let loaded: ((text: string) => void) | undefined;
      const source = new Promise<string>((resolve) => {
        loaded = resolve;
      });
      const outcome = copyFrameText(kind, source);
      expect(host.call).not.toHaveBeenCalled();
      loaded?.(text);
      expect(await outcome).toBeNull();
      expect(host.call).toHaveBeenCalledExactlyOnceWith("write_clipboard_text", { text });
      expect(browserWrite).not.toHaveBeenCalled();
    },
  );

  it("reports a failed native write instead of claiming success or retrying WebKit", async () => {
    host.call.mockRejectedValue(new Error("The pasteboard is unavailable"));
    expect(await copyFrameText("message", Promise.resolve("retained text"))).toBe(
      "The message could not be copied: The pasteboard is unavailable",
    );
    expect(browserWrite).not.toHaveBeenCalled();
  });

  it.each(["windows", "linux"] as const)("keeps browser clipboard writes on %s", async (platform) => {
    host.platform = platform;
    await writeClipboardText("exact text\n");
    expect(browserWrite).toHaveBeenCalledExactlyOnceWith("exact text\n");
    expect(host.call).not.toHaveBeenCalled();
  });

  it("uses the browser clipboard in browser development on macOS", async () => {
    host.available = false;
    await writeClipboardText("browser text");
    expect(browserWrite).toHaveBeenCalledExactlyOnceWith("browser text");
    expect(host.call).not.toHaveBeenCalled();
  });
});
