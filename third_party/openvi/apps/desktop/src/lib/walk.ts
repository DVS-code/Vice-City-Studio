/** Walking: three.js space (Y up), the eye `EYE` above the feet, held to the ground and stopped by walls. */
export type Walker = { x: number; y: number; z: number; vy: number };

/** The first thing met from `from` along `direction` (unit), at most `far` away; its distance, else null. */
export type Cast = (from: [number, number, number], direction: [number, number, number], far: number) => number | null;

export const EYE = 1.7;
/** How high a step one goes up, how far from a wall one stops, how fast one falls. */
const STEP = 0.6;
const BODY = 0.35;
const GRAVITY = 9.8;
/** How far down the ground is looked for. */
const DROP = 60;

/**
 * Moves `walker` by `(dx, dz)` over `dt` seconds. Without ground below (the collision there is not read yet), one stays
 * at the height one is.
 */
export function walk(walker: Walker, dx: number, dz: number, dt: number, cast: Cast): Walker {
  const feet = walker.y - EYE;
  // At the waist: what is lower is stepped on, not stopped by.
  const waist = feet + 0.9;
  const free = (x: number, z: number) => {
    const length = Math.hypot(x, z);
    if (length === 0) return false;
    const hit = cast([walker.x, waist, walker.z], [x / length, 0, z / length], length + BODY);
    return hit === null || hit >= length + BODY;
  };
  // Straight, else along one axis: one slides along a wall.
  let [mx, mz] = [0, 0];
  if (free(dx, dz)) [mx, mz] = [dx, dz];
  else if (free(dx, 0)) mx = dx;
  else if (free(0, dz)) mz = dz;
  const x = walker.x + mx;
  const z = walker.z + mz;
  const from = feet + STEP;
  const below = cast([x, from, z], [0, -1, 0], DROP);
  if (below === null) return { x, y: walker.y, z, vy: 0 };
  const ground = from - below;
  // Down a step or on the level one follows the ground at once; farther, one falls.
  if (ground >= feet - STEP) return { x, y: ground + EYE, z, vy: 0 };
  const vy = walker.vy - GRAVITY * dt;
  return { x, y: Math.max(ground, feet + vy * dt) + EYE, z, vy: feet + vy * dt <= ground ? 0 : vy };
}
