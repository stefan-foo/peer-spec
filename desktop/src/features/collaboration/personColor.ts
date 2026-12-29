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

/** The palette index of a discussion's second agent: violet, or teal for a person who is violet. */
export function secondAgentColor(ownPin: string | null): number {
  return personColor(ownPin ?? "self") === 3 ? 2 : 3;
}

/**
 * The palette index of a message's person: their key pin (`PersonRef.pin`), or for this device's own
 * person `ownPin` (`own_key_pin`), so every device shows a person in the same colour (REQ-113.2). Only a
 * person without a readable pin (this device before it has a collaboration key) is coloured from their
 * identifier.
 */
export function personColorOf(person: PersonRef, ownPin: string | null): number {
  return personColor(person.pin ?? (person.is_self ? ownPin : null) ?? person.id);
}
