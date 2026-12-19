/** The game's 32-bit name hash (Jenkins one-at-a-time, "joaat"); names are hashed in lower case unless `exact`. */
export function joaat(name: string, exact = false): number {
  // ASCII letters only: the game leaves other characters as they are.
  const text = exact ? name : name.replaceAll(/[A-Z]/g, (letter) => letter.toLowerCase());
  let hash = 0;
  for (const byte of new TextEncoder().encode(text)) {
    hash = (hash + byte) >>> 0;
    hash = (hash + (hash << 10)) >>> 0;
    hash = (hash ^ (hash >>> 6)) >>> 0;
  }
  hash = (hash + (hash << 3)) >>> 0;
  hash = (hash ^ (hash >>> 11)) >>> 0;
  return (hash + (hash << 15)) >>> 0;
}

/** A hash as the rest of the app writes it: eight hex digits. */
export function formatHash(hash: number): string {
  return (hash >>> 0).toString(16).padStart(8, '0');
}

/** Reads a 32-bit hash typed in hex (`0x9a3f12bc`, `9a3f12bc`) or in decimal, signed or not; null for anything else. */
export function parseHash(text: string): number | null {
  const value = text.trim().toLowerCase();
  if (/^0x[0-9a-f]{1,8}$/.test(value)) return Number.parseInt(value.slice(2), 16);
  if (/^[0-9a-f]{8}$/.test(value)) return Number.parseInt(value, 16);
  if (!/^-?\d{1,10}$/.test(value)) return null;
  const number = Number(value);
  return number >= -0x80000000 && number <= 0xffffffff ? number >>> 0 : null;
}
