/**
 * The size a design is shown at (SPEC-024 REQ-175.1, REQ-175.2): Fit width, a named device, or a
 * custom size, in CSS pixels. Pure presentation state; the core knows nothing of it. The device
 * list is D3's, re-checked in `.specs/SPEC-024-design-canvas/evidence/device-sizes.md`.
 */

/** Smallest and largest custom width or height. */
export const customSizeLimits = { minimum: 200, maximum: 3840 } as const;

/** A size: the available width (Fit width), or a fixed one, which may carry a device's name. */
export type DesignSize =
  | { kind: "fit" }
  | { kind: "fixed"; name: string | null; width: number; height: number };

/** The default size of every design. */
export const fitWidth: DesignSize = { kind: "fit" };

/** A named device in portrait. */
interface Device {
  name: string;
  width: number;
  height: number;
}

/** The named devices of one menu group, in the order the menu lists them. */
export interface DeviceGroup {
  label: string;
  devices: readonly Device[];
}

export const deviceGroups: readonly DeviceGroup[] = [
  {
    label: "Phones",
    devices: [
      { name: "iPhone SE", width: 375, height: 667 },
      { name: "iPhone 16", width: 393, height: 852 },
      { name: "iPhone 17 / 17 Pro / 16 Pro", width: 402, height: 874 },
      { name: "iPhone Air", width: 420, height: 912 },
      { name: "iPhone 17 Pro Max / 16 Pro Max", width: 440, height: 956 },
      { name: "Pixel 10", width: 412, height: 924 },
      { name: "Galaxy S26 / S25", width: 360, height: 780 },
      { name: "Galaxy S26 Ultra", width: 412, height: 891 },
    ],
  },
  {
    label: "Tablets",
    devices: [
      { name: "iPad mini", width: 744, height: 1133 },
      { name: "iPad 11″", width: 820, height: 1180 },
      { name: "iPad Pro 11″", width: 834, height: 1210 },
      { name: "iPad Pro 13″", width: 1032, height: 1376 },
    ],
  },
  {
    label: "Computers",
    devices: [
      { name: "Laptop", width: 1280, height: 800 },
      { name: "Desktop", width: 1440, height: 900 },
      { name: "Full HD", width: 1920, height: 1080 },
    ],
  },
];

/** The size of `device`, in portrait. */
export function deviceSize(device: Device): DesignSize {
  return { kind: "fixed", name: device.name, width: device.width, height: device.height };
}

/** Whether `size` is `device` in portrait or rotated. */
export function isDevice(size: DesignSize, device: Device): boolean {
  return (
    size.kind === "fixed" &&
    size.name === device.name &&
    ((size.width === device.width && size.height === device.height) ||
      (size.width === device.height && size.height === device.width))
  );
}

/**
 * The size a design that declares `width` in its viewport meta opens at (REQ-175.2): the device of
 * that width when the list has one, else the width as a custom size, as tall as a phone for a
 * narrow width and 16:10 landscape from 900 up. `null` when the width is outside the custom limits.
 */
export function declaredWidthSize(width: number): DesignSize | null {
  const device = deviceGroups.flatMap((group) => group.devices).find((candidate) => candidate.width === width);
  if (device !== undefined) return deviceSize(device);
  return customSize(width, width >= 900 ? Math.round(width * 0.625) : width * 2);
}

/** A custom size, or `null` when a side is not a whole number within the limits. */
export function customSize(width: number, height: number): DesignSize | null {
  const valid = (side: number) =>
    Number.isInteger(side) && side >= customSizeLimits.minimum && side <= customSizeLimits.maximum;
  return valid(width) && valid(height) ? { kind: "fixed", name: null, width, height } : null;
}

/** `size` with width and height swapped; Fit width has none to swap. */
export function rotated(size: DesignSize): DesignSize {
  return size.kind === "fit" ? size : { ...size, width: size.height, height: size.width };
}

/** The bar's text for `size`: "393 × 852" with the device's name, or "Fit width". */
export function sizeLabel(size: DesignSize): { dimensions: string | null; name: string } {
  if (size.kind === "fit") return { dimensions: null, name: "Fit width" };
  return { dimensions: `${String(size.width)} × ${String(size.height)}`, name: size.name ?? "Custom" };
}

/** The room a design is shown in, in CSS pixels. */
export interface Room {
  width: number;
  height: number;
}

/** How a design is laid out in a room: its CSS size in the frame and the scale it is shown at. */
export interface DesignLayout {
  width: number;
  height: number;
  scale: number;
}

/**
 * Fit width fills the room at scale 1. A fixed size is scaled down to fit the room, never cropped
 * and never enlarged (REQ-175.2).
 */
export function layoutIn(size: DesignSize, room: Room): DesignLayout {
  if (size.kind === "fit") return { width: room.width, height: room.height, scale: 1 };
  const scale = Math.min(1, room.width / size.width, room.height / size.height);
  return { width: size.width, height: size.height, scale: Math.max(scale, 0) };
}

/** The scale as the bar shows it, "47%"; absent at 100% and above. */
export function scaleLabel(scale: number): string | null {
  const percent = Math.floor(scale * 100);
  return percent >= 100 ? null : `${String(percent)}%`;
}
