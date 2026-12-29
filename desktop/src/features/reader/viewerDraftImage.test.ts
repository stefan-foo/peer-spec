import { afterEach, describe, expect, it, vi } from "vitest";

import { decodeDraftImage } from "./viewerDraftImage";

// Small complete images, including the APP0 and table segments before JPEG's frame.
const jpeg =
  "/9j/4AAQSkZJRgABAQEAYABgAAD/2wBDAAMCAgMCAgMDAwMEAwMEBQgFBQQEBQoHBwYIDAoMDAsKCwsNDhIQDQ4RDgsLEBYQERMUFRUVDA8XGBYUGBIUFRT/2wBDAQMEBAUEBQkFBQkUDQsNFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBT/wAARCAACAAMDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwD86PjdaQWfjayEEMcAm8PaDdS+WgXzJpdItJJZGx1Z5Hd2Y8szMTkkmiiiuLA/7rS/wx/JCWyP/9k=";
const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

function bytes(encoded: string) {
  return Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
}

function decoder(width: number, height: number) {
  const result = { width, height, close: vi.fn() };
  const decode = vi.fn().mockResolvedValue(result);
  vi.stubGlobal("createImageBitmap", decode);
  return { decode, result };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("draft picture admission", () => {
  it("admits a complete PNG and real JPEG with metadata and allows EXIF rotation", async () => {
    const data = new Blob([bytes(jpeg)], { type: "image/jpeg" });
    for (const [width, height] of [
      [3, 2],
      [2, 3],
    ] as const) {
      const { result } = decoder(width, height);
      expect(await decodeDraftImage(data)).toBe(result);
      expect(result.close).not.toHaveBeenCalled();
    }
    const { result } = decoder(1, 1);
    expect(await decodeDraftImage(new Blob([bytes(png)], { type: "image/png" }))).toBe(result);
  });

  it("rejects forged types, missing markers and truncated segments before decoding", async () => {
    const { decode } = decoder(1, 1);
    const corrupt = bytes(png);
    corrupt[11] = 2;
    const noFrame = new Uint8Array([0xff, 0xd8, 0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0, 0xff, 0xd9]);
    const badLength = new Uint8Array([0xff, 0xd8, 0xff, 0xe1, 0, 1, 0xff, 0xff]);
    for (const image of [
      new Blob(["picture"], { type: "image/jpeg" }),
      new Blob([bytes(png)], { type: "image/jpeg" }),
      new Blob([bytes(jpeg)], { type: "image/png" }),
      new Blob([bytes(png)], { type: "image/gif" }),
      new Blob([bytes(png).slice(0, 32)], { type: "image/png" }),
      new Blob([corrupt], { type: "image/png" }),
      new Blob([noFrame], { type: "image/jpeg" }),
      new Blob([badLength], { type: "image/jpeg" }),
      new Blob([bytes(jpeg).slice(0, 19)], { type: "image/jpeg" }),
      new Blob([bytes(jpeg).slice(0, 167)], { type: "image/jpeg" }),
      new Blob([bytes(jpeg), new Uint8Array(2 * 1024 * 1024)], { type: "image/jpeg" }),
    ])
      await expect(decodeDraftImage(image)).rejects.toThrow();
    expect(decode).not.toHaveBeenCalled();
  });

  it("checks both dimensions and area before allocating pixels", async () => {
    const { decode } = decoder(1, 1);
    for (const [w, h] of [
      [0, 100],
      [4097, 1],
      [1, 65535],
      [4096, 4096],
    ] as const) {
      const data = bytes(png);
      const header = new DataView(data.buffer);
      header.setUint32(16, w);
      header.setUint32(20, h);
      const photo = bytes(jpeg);
      const marker = photo.findIndex((b, i) => b === 0xff && photo[i + 1] === 0xc0);
      expect(marker).toBeGreaterThan(0);
      const frame = new DataView(photo.buffer);
      frame.setUint16(marker + 5, h);
      frame.setUint16(marker + 7, w);
      await expect(decodeDraftImage(new Blob([data], { type: "image/png" }))).rejects.toThrow("smaller");
      await expect(decodeDraftImage(new Blob([photo], { type: "image/jpeg" }))).rejects.toThrow("smaller");
    }
    expect(decode).not.toHaveBeenCalled();
  });

  it("closes a bitmap whose decoded dimensions disagree with its header", async () => {
    for (const [w, h] of [
      [2, 2],
      [5000, 1],
    ] as const) {
      const { result } = decoder(w, h);
      await expect(decodeDraftImage(new Blob([bytes(png)], { type: "image/png" }))).rejects.toThrow("size");
      expect(result.close).toHaveBeenCalledOnce();
    }
  });
});
