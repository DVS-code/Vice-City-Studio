/** A view of the world one keeps: where the camera is (RAGE space, metres) and where it looks (radians). */
export type SavedPlace = { name: string; x: number; y: number; z: number; yaw: number; pitch: number };

const key = (root: string) => `openvi.places.${root}`;

function isPlace(value: unknown): value is SavedPlace {
  if (typeof value !== 'object' || value === null) return false;
  const numbers = ['x', 'y', 'z', 'yaw', 'pitch'].every((field) => Number.isFinite(Reflect.get(value, field)));
  return numbers && typeof Reflect.get(value, 'name') === 'string';
}

/** The places kept for a game folder, by name. */
export function savedPlaces(root: string): SavedPlace[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(key(root)) ?? '[]');
    return Array.isArray(stored) ? stored.filter(isPlace) : [];
  } catch {
    return [];
  }
}

/** Keeps `place`, in place of the one of the same name. */
export function savePlace(root: string, place: SavedPlace): SavedPlace[] {
  const others = savedPlaces(root).filter((other) => other.name !== place.name);
  return store(root, [...others, place]);
}

export function forgetPlace(root: string, name: string): SavedPlace[] {
  return store(
    root,
    savedPlaces(root).filter((place) => place.name !== name),
  );
}

function store(root: string, places: SavedPlace[]): SavedPlace[] {
  const sorted = [...places].sort((a, b) => a.name.localeCompare(b.name));
  localStorage.setItem(key(root), JSON.stringify(sorted));
  return sorted;
}

/** A place as text to paste elsewhere, and back: `x, y, z, yaw, pitch`. */
export function placeText(place: Omit<SavedPlace, 'name'>): string {
  return (
    [place.x, place.y, place.z].map((value) => value.toFixed(1)).join(', ') +
    `, ${place.yaw.toFixed(3)}, ${place.pitch.toFixed(3)}`
  );
}

/** Reads `x, y`, `x, y, z` or a whole {@link placeText}; null when it is none of them. */
export function readPlace(text: string): { x: number; y: number; z?: number; yaw?: number; pitch?: number } | null {
  const numbers = text
    .trim()
    .split(/[\s,;]+/)
    .map(Number);
  const [x, y, z, yaw, pitch] = numbers;
  if (x === undefined || y === undefined || numbers.length > 5 || !numbers.every(Number.isFinite)) return null;
  return { x, y, z, yaw, pitch };
}
