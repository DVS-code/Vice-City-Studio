/** Where the world is looked at from (RAGE space, metres; radians). */
export type WorldStart = { x: number; y: number; z?: number; yaw?: number; pitch?: number };

/** A city by the sea: where one starts the first time. */
const FIRST: WorldStart = { x: 1960, y: 1500, z: 140, yaw: 0.5, pitch: -0.2 };

const keyOf = (root: string) => `openvi.worldView.${root}`;

/** Where the world of this game folder was last looked at from. */
export function lastView(root: string): WorldStart {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(keyOf(root)) ?? 'null');
    if (typeof value !== 'object' || value === null) return FIRST;
    const [x, y, z, yaw, pitch] = ['x', 'y', 'z', 'yaw', 'pitch'].map((name) => {
      const part: unknown = Reflect.get(value, name);
      return typeof part === 'number' && Number.isFinite(part) ? part : null;
    });
    if (x === null || y === null || x === undefined || y === undefined) return FIRST;
    return { x, y, z: z ?? undefined, yaw: yaw ?? undefined, pitch: pitch ?? undefined };
  } catch {
    return FIRST;
  }
}

export function keepLastView(root: string, view: WorldStart) {
  try {
    localStorage.setItem(keyOf(root), JSON.stringify(view));
  } catch {
    // Storage full or refused: the next visit starts at the beginning.
  }
}
