import { useMemo, type ReactElement } from "react";
import { qrcodegen } from "../../../../vendor/nayuki/qrcodegen.js";

interface PhonePairingQrProps {
  address: string;
  port: number;
  hostPin: string;
}

const QUIET_ZONE = 4;

function isPrivateIpv4(address: string): boolean {
  if (address.length > 15) return false;
  const parts = address.split(".");
  if (parts.length !== 4) return false;
  const octets = parts.map(Number);
  if (octets.some((n, i) => !Number.isInteger(n) || n < 0 || n > 255 || String(n) !== parts[i])) return false;
  const [first, second] = octets;
  return (
    first === 10 ||
    (first === 192 && second === 168) ||
    (first === 172 && second !== undefined && second >= 16 && second <= 31)
  );
}

/** Only the public coordinates of this PC go in the camera-readable nearby pairing invitation. */
function encodePairingQr({ address, port, hostPin }: PhonePairingQrProps) {
  if (!isPrivateIpv4(address) || port !== 37841 || hostPin.length !== 64 || /[^0-9a-f]/.test(hostPin))
    return null;
  const payload = `peerspec://nearby?host=${address}&port=${port}&pin=${hostPin}`;
  const matrix = qrcodegen.QrCode.encodeText(payload, qrcodegen.QrCode.Ecc.MEDIUM);
  const runs: string[] = [];
  for (let y = 0; y < matrix.size; y++) {
    let x = 0;
    while (x < matrix.size) {
      if (!matrix.getModule(x, y)) {
        x++;
        continue;
      }
      const start = x;
      do {
        x++;
      } while (x < matrix.size && matrix.getModule(x, y));
      const width = x - start;
      runs.push(`M${start} ${y}h${width}v1h-${width}z`);
    }
  }
  return { modules: matrix.size + 2 * QUIET_ZONE, path: runs.join("") };
}

export function PhonePairingQr({ address, port, hostPin }: PhonePairingQrProps): ReactElement {
  const qr = useMemo(() => encodePairingQr({ address, port, hostPin }), [address, port, hostPin]);
  if (!qr) return <span role="status">Pairing code unavailable</span>;
  const pixels = qr.modules * 4;
  return (
    <svg
      role="img"
      aria-label="Scan to pair"
      width={pixels}
      height={pixels}
      viewBox={`${-QUIET_ZONE} ${-QUIET_ZONE} ${qr.modules} ${qr.modules}`}
      shapeRendering="crispEdges"
      style={{ forcedColorAdjust: "none" }}
    >
      <rect x={-QUIET_ZONE} y={-QUIET_ZONE} width={qr.modules} height={qr.modules} fill="#fff" />
      <path d={qr.path} fill="#000" />
    </svg>
  );
}
