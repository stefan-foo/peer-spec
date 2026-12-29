/** Shared raw IPC frame. The host reads a big-endian byte count, then the UTF-8 JSON
 * header and finally the binary body. Files never pass through JSON number arrays. */
export async function binaryFrame(header: unknown, payload: Blob): Promise<ArrayBuffer> {
  const json = new TextEncoder().encode(JSON.stringify(header));
  const length = new Uint8Array(4);
  new DataView(length.buffer).setUint32(0, json.byteLength);
  return new Blob([length, json, payload]).arrayBuffer();
}
