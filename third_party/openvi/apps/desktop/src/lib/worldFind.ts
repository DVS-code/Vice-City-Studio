/** A model of the world and how many times it stands there. */
export type FoundModel = { index: number; name: string; count: number };

/** The models whose name contains every word of `query`, the shortest names first; `counts` by model. */
export function findModels(names: string[], counts: Uint32Array, query: string, limit: number): FoundModel[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const found: FoundModel[] = [];
  names.forEach((name, index) => {
    const count = counts[index] ?? 0;
    const lower = name.toLowerCase();
    if (count > 0 && words.every((word) => lower.includes(word))) found.push({ index, name, count });
  });
  return found
    .sort((a, b) => a.name.length - b.name.length || a.name.localeCompare(b.name, 'en'))
    .slice(0, Math.max(limit, 0));
}

/** How many times each model is placed. */
export function countModels(models: Uint32Array, size: number): Uint32Array {
  const counts = new Uint32Array(size);
  for (const model of models) if (model < size) counts[model] = (counts[model] ?? 0) + 1;
  return counts;
}

/** The ground height near RAGE `(x, y)`: the median height of what stands within 60 m, or 0. */
export function groundNear(positions: Float32Array, x: number, y: number): number {
  const heights: number[] = [];
  for (let start = 0; start + 2 < positions.length; start += 3) {
    const dx = (positions[start] ?? 0) - x;
    const dy = (positions[start + 1] ?? 0) - y;
    if (dx * dx + dy * dy < 3600) heights.push(positions[start + 2] ?? 0);
  }
  heights.sort((a, b) => a - b);
  return heights[Math.floor(heights.length / 2)] ?? 0;
}

/** Where `model` stands, the nearest to `from` first (`positions`: x, y, z each). */
export function placementsOf(
  positions: Float32Array,
  models: Uint32Array,
  model: number,
  from: { x: number; y: number },
): { x: number; y: number; z: number }[] {
  const found: { x: number; y: number; z: number; away: number }[] = [];
  models.forEach((other, index) => {
    if (other !== model) return;
    const x = positions[index * 3] ?? 0;
    const y = positions[index * 3 + 1] ?? 0;
    const z = positions[index * 3 + 2] ?? 0;
    found.push({ x, y, z, away: (x - from.x) ** 2 + (y - from.y) ** 2 });
  });
  return found.sort((a, b) => a.away - b.away).map(({ x, y, z }) => ({ x, y, z }));
}
