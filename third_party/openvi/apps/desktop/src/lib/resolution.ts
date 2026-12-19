/** How low the resolution goes, as a share of what the screen asks. */
const LOWEST = 0.55;

/**
 * The share of the full resolution to draw at next: lowered while moving and slow, brought back when quick again or
 * still. `fps` is the last second's.
 */
export function nextShare(share: number, fps: number, moving: boolean): number {
  if (moving && fps < 45) return Math.max(LOWEST, share - 0.15);
  if (!moving) return 1;
  if (fps > 80) return Math.min(1, share + 0.15);
  return share;
}
