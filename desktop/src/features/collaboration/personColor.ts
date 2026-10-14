import type { PersonRef } from "../../generated/bindings";

/**
 * One colour per person (SPEC-018 REQ-113.2). The palette is the eight `--person-0` to `--person-7`
 * tokens of `theme/tokens.css` (repeated for the renderer in `renderer/hosts/tauri.html`, which has no
 * access to the app's tokens), each defined for light and dark appearance.
 */
export const personColorCount = 8;

/**
 * The palette index (0 to 7) of a person's key pin. A pure function of the pin text (32-bit FNV-1a), so
 * every device computes the same colour for the same person.
 */
export function personColor(pin: string): number {
  let hash = 0x811c9dc5;
  for (let position = 0; position < pin.length; position += 1) {
    hash = Math.imul(hash ^ pin.charCodeAt(position), 0x01000193);
  }
  return (hash >>> 0) % personColorCount;
}

/**
 * The palette index of a message's person. `pins` maps a person's identifier to their key pin where the
 * interface can read it (the people of a joined specification). A person without a readable pin, such as
 * this device's own person and a guest seen from the host, is coloured from their identifier instead, so
 * their colour can differ from the one other devices show until the core reports the pin with the message.
 */
export function personColorOf(person: PersonRef, pins: ReadonlyMap<string, string>): number {
  return personColor(pins.get(person.id) ?? person.id);
}
