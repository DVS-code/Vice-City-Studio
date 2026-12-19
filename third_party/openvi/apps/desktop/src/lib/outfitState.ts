/** A row of a palette for each of the three tints (255: none); only the first is drawn. */
export type Tint = { palette: string; rows: [number, number, number] };

/** How a piece is finished, over its drawable's own materials. */
export type Finish = {
  tint: Tint | null;
  /** Colours of its garment preset, per sub-material; they win over the tint. */
  colours: ([number, number, number] | null)[];
  skins: [string, string][];
  remap: [string, string][];
};

export type Piece = {
  slot: string;
  /** Offset of its drawable in packs.rpf. */
  offset: number;
  name: string;
  label: string;
  finish: Finish;
  /** The word of its colour, when the game gives one. */
  colour: string | null;
};

/** Hair, brows, lashes or a beard, worn: a style, in a colour of the game or of one's own (which wins). */
export type Hair = { slot: string; name: string; preset: string | null; colour: [number, number, number] | null };

export type Dressed = {
  id: string;
  label: string;
  bodyShape: string | null;
  pieces: Piece[];
  hair: { slot: string; name: string; preset: string | null; confidence: number }[];
  strands: number;
  unresolved: number;
};

export type Wardrobe = { fit: string | null; outfits: Dressed[]; note: string | null };

/** A drawable that fits the same body. */
export type Candidate = { slot: string; offset: number; name: string; label: string; owner: string | null };

/** Sliders of the body, -1 to 1; one left out is at rest. */
export type Body = Record<string, number>;

/** What is worn, by slot, and on which body. */
export type Outfit = { pieces: Record<string, Piece>; hair: Record<string, Hair>; body: Body };

export const plain: Finish = { tint: null, colours: [], skins: [], remap: [] };

/** An outfit of the game, as one edits it. */
export function outfitOf(dressed: Dressed): Outfit {
  return {
    pieces: Object.fromEntries(dressed.pieces.map((piece) => [piece.slot, piece])),
    hair: Object.fromEntries(
      dressed.hair.map(({ slot, name, preset }) => [slot, { slot, name, preset, colour: null }]),
    ),
    body: {},
  };
}

/** `top 2` is the second piece of the slot `top`. */
export function baseSlot(slot: string): string {
  return slot.replace(/ \d+$/, '');
}

/** Slots in the order of a body, head to feet; accessories after. */
const order = [
  'head',
  'eyes',
  'eyecaps',
  'teeth',
  'body upper',
  'body lower',
  'full',
  'outer',
  'top',
  'bottom',
  'feet',
];

export function bySlot(a: string, b: string): number {
  const rank = (slot: string) => {
    const at = order.indexOf(baseSlot(slot));
    return at === -1 ? order.length : at;
  };
  return rank(a) - rank(b) || a.localeCompare(b, 'en', { numeric: true });
}

/** Wears `candidate` in `slot`: in the finish the game gives it somewhere, else as the drawable is. */
export function swap(outfit: Outfit, slot: string, candidate: Candidate, wardrobe: Wardrobe): Outfit {
  const known = variantsOf(wardrobe, candidate.offset)[0];
  const piece: Piece = {
    slot,
    offset: candidate.offset,
    name: candidate.name,
    label: candidate.label,
    finish: known ?? plain,
    colour: null,
  };
  return { ...outfit, pieces: { ...outfit.pieces, [slot]: piece } };
}

export function takeOff(outfit: Outfit, slot: string): Outfit {
  return { ...outfit, pieces: Object.fromEntries(Object.entries(outfit.pieces).filter(([other]) => other !== slot)) };
}

/** Wears a style in a hair slot, in the colour of the one before; null takes it off. */
export function restyle(outfit: Outfit, slot: string, name: string | null): Outfit {
  const others = Object.fromEntries(Object.entries(outfit.hair).filter(([other]) => other !== slot));
  if (name === null) return { ...outfit, hair: others };
  const before = outfit.hair[slot] ?? Object.values(outfit.hair)[0];
  const hair: Hair = { slot, name, preset: before?.preset ?? null, colour: before?.colour ?? null };
  return { ...outfit, hair: { ...others, [slot]: hair } };
}

export function recolour(outfit: Outfit, slot: string, colour: Pick<Hair, 'preset' | 'colour'>): Outfit {
  const hair = outfit.hair[slot];
  return hair ? { ...outfit, hair: { ...outfit.hair, [slot]: { ...hair, ...colour } } } : outfit;
}

export function refinish(outfit: Outfit, slot: string, finish: Finish): Outfit {
  const piece = outfit.pieces[slot];
  return piece ? { ...outfit, pieces: { ...outfit.pieces, [slot]: { ...piece, finish } } } : outfit;
}

export function reshape(outfit: Outfit, control: string, value: number): Outfit {
  const body = Object.fromEntries(Object.entries(outfit.body).filter(([other]) => other !== control));
  return { ...outfit, body: value === 0 ? body : { ...body, [control]: value } };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The finishes the game gives a drawable in these outfits, each once, the commonest first. */
export function variantsOf(wardrobe: Wardrobe, offset: number): Finish[] {
  const found = new Map<string, { finish: Finish; count: number }>();
  for (const piece of wardrobe.outfits.flatMap((outfit) => outfit.pieces)) {
    if (piece.offset !== offset) continue;
    const key = JSON.stringify(piece.finish);
    const known = found.get(key);
    if (known) known.count++;
    else found.set(key, { finish: piece.finish, count: 1 });
  }
  return [...found.values()].sort((a, b) => b.count - a.count).map((item) => item.finish);
}

/** How many outfits of the wardrobe wear each drawable. */
export function wornCounts(wardrobe: Wardrobe): Map<number, number> {
  const counts = new Map<number, number>();
  for (const outfit of wardrobe.outfits) {
    for (const offset of new Set(outfit.pieces.map((piece) => piece.offset))) {
      counts.set(offset, (counts.get(offset) ?? 0) + 1);
    }
  }
  return counts;
}

export type SlotChange = 'same' | 'swapped' | 'refinished' | 'added' | 'removed';

/** What became of a slot since the outfit one started from. */
export function changeOf(slot: string, now: Outfit, start: Outfit): SlotChange {
  const [worn, was] = [now.pieces[slot], start.pieces[slot]];
  if (!worn) return was ? 'removed' : 'same';
  if (!was) return 'added';
  if (worn.offset !== was.offset) return 'swapped';
  return same(worn.finish, was.finish) ? 'same' : 'refinished';
}

/** Every slot of either outfit. */
export function slotsOf(now: Outfit, start: Outfit): string[] {
  return [...new Set([...Object.keys(start.pieces), ...Object.keys(now.pieces)])].sort(bySlot);
}

/** What became of a hair slot since the outfit one started from. */
export function hairChange(slot: string, now: Outfit, start: Outfit): SlotChange {
  const [worn, was] = [now.hair[slot], start.hair[slot]];
  if (!worn) return was ? 'removed' : 'same';
  if (!was) return 'added';
  if (worn.name !== was.name) return 'swapped';
  return same([worn.preset, worn.colour], [was.preset, was.colour]) ? 'same' : 'refinished';
}

/** Every hair slot of either outfit; the usual ones always, to put some on. */
export function hairSlots(now: Outfit, start: Outfit): string[] {
  return [...new Set(['hair', 'brows', 'lashes', 'beard', ...Object.keys(start.hair), ...Object.keys(now.hair)])];
}

/** How many changes there are, the body counted as one. */
export function changeCount(now: Outfit, start: Outfit): number {
  const slots = slotsOf(now, start).filter((slot) => changeOf(slot, now, start) !== 'same').length;
  const styles = hairSlots(now, start).filter((slot) => hairChange(slot, now, start) !== 'same').length;
  return slots + styles + (same(sorted(now.body), sorted(start.body)) ? 0 : 1);
}

const sorted = (body: Body) => Object.entries(body).sort(([a], [b]) => a.localeCompare(b));

/** Edits one can go back and forth through. */
export type Edits = { past: Outfit[]; now: Outfit; future: Outfit[] };

/** Most edits kept. */
const KEPT = 100;

export function begin(outfit: Outfit): Edits {
  return { past: [], now: outfit, future: [] };
}

/** `merge` folds a drag of one slider into one edit. */
export function edit(edits: Edits, next: Outfit, merge = false): Edits {
  if (same(next, edits.now)) return edits;
  if (merge) return { ...edits, now: next, future: [] };
  return { past: [...edits.past, edits.now].slice(-KEPT), now: next, future: [] };
}

export function undo(edits: Edits): Edits {
  const back = edits.past.at(-1);
  return back ? { past: edits.past.slice(0, -1), now: back, future: [edits.now, ...edits.future] } : edits;
}

export function redo(edits: Edits): Edits {
  const [next, ...future] = edits.future;
  return next ? { past: [...edits.past, edits.now], now: next, future } : edits;
}

/** An outfit kept in a file: pieces by name, which stay from one version of the game to the next (offsets do not). */
export type Preset = {
  kind: 'openvi.outfit';
  version: 1;
  character: string;
  fit: string | null;
  pieces: { slot: string; name: string; finish: Finish }[];
  hair: Hair[];
  body: Body;
};

export function presetOf(character: string, fit: string | null, outfit: Outfit): Preset {
  return {
    kind: 'openvi.outfit',
    version: 1,
    character,
    fit,
    pieces: Object.values(outfit.pieces).map(({ slot, name, finish }) => ({ slot, name, finish })),
    hair: Object.values(outfit.hair),
    body: outfit.body,
  };
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isByte = (value: unknown): value is number =>
  typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 255;

const isPair = (value: unknown): value is [string, string] =>
  Array.isArray(value) && value.length === 2 && value.every((item) => typeof item === 'string');

function readTint(value: unknown): Tint | null {
  if (!isObject(value)) return null;
  const { palette, rows } = value;
  if (typeof palette !== 'string' || !/^[0-9a-f]{8}$/.test(palette)) return null;
  if (!Array.isArray(rows) || rows.length !== 3 || !rows.every(isByte)) return null;
  const [a = 255, b = 255, c = 255] = rows;
  return { palette, rows: [a, b, c] };
}

function readHair(value: Record<string, unknown>): Hair[] {
  const { slot, name, preset, colour } = value;
  if (typeof slot !== 'string' || typeof name !== 'string') return [];
  const [r, g, b] = Array.isArray(colour) && colour.length === 3 && colour.every(isByte) ? colour : [];
  return [
    {
      slot,
      name,
      preset: typeof preset === 'string' && /^[0-9a-f]{8}$/.test(preset) ? preset : null,
      colour: r !== undefined && g !== undefined && b !== undefined ? [r, g, b] : null,
    },
  ];
}

function readFinish(value: unknown): Finish {
  if (!isObject(value)) return plain;
  const colours = Array.isArray(value['colours']) ? value['colours'] : [];
  const skins = Array.isArray(value['skins']) ? value['skins'] : [];
  const remap = Array.isArray(value['remap']) ? value['remap'] : [];
  return {
    tint: readTint(value['tint']),
    colours: colours.map((colour: unknown) => {
      if (!Array.isArray(colour) || colour.length !== 3 || !colour.every(isByte)) return null;
      const [r = 0, g = 0, b = 0] = colour;
      return [r, g, b];
    }),
    skins: skins.filter(isPair),
    remap: remap.filter(isPair),
  };
}

/** Reads a preset's text; throws what is wrong with it. */
export function readPreset(text: string): Preset {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    throw new Error('This file is not JSON.');
  }
  if (!isObject(value) || value['kind'] !== 'openvi.outfit') throw new Error('This file is not an outfit preset.');
  if (value['version'] !== 1) throw new Error('This preset is from a newer version of OpenVI.');
  const { character, fit, pieces, hair, body } = value;
  if (typeof character !== 'string' || !Array.isArray(pieces)) throw new Error('This preset is incomplete.');
  return {
    kind: 'openvi.outfit',
    version: 1,
    character,
    fit: typeof fit === 'string' ? fit : null,
    pieces: pieces.filter(isObject).flatMap((piece) => {
      const { slot, name, finish } = piece;
      return typeof slot === 'string' && typeof name === 'string' ? [{ slot, name, finish: readFinish(finish) }] : [];
    }),
    // Presets of before hair could be changed have none.
    hair: Array.isArray(hair) ? hair.filter(isObject).flatMap(readHair) : [],
    body: Object.fromEntries(
      Object.entries(isObject(body) ? body : {}).flatMap(([control, amount]) =>
        typeof amount === 'number' && Number.isFinite(amount)
          ? [[control, Math.min(Math.max(amount, -1), 1)] as const]
          : [],
      ),
    ),
  };
}

/** A preset worn: the outfit, and the names of its pieces this person cannot wear. */
export function wearPreset(
  preset: Preset,
  wardrobe: Wardrobe,
  candidates: Candidate[],
): { outfit: Outfit; missing: string[] } {
  const known = new Map<string, { offset: number; label: string }>();
  for (const candidate of candidates) known.set(candidate.name, candidate);
  for (const piece of wardrobe.outfits.flatMap((outfit) => outfit.pieces)) known.set(piece.name, piece);
  const missing: string[] = [];
  const pieces: Record<string, Piece> = {};
  for (const { slot, name, finish } of preset.pieces) {
    const found = known.get(name);
    if (found) pieces[slot] = { slot, offset: found.offset, name, label: found.label, finish, colour: null };
    else missing.push(name);
  }
  const hair = Object.fromEntries(preset.hair.map((style) => [style.slot, style]));
  return { outfit: { pieces, hair, body: preset.body }, missing };
}

/** A piece at random for each slot that has others, of the same slot and body. */
export function shuffle(outfit: Outfit, candidates: Candidate[], wardrobe: Wardrobe, random = Math.random): Outfit {
  const clothes = new Set(['full', 'outer', 'top', 'bottom', 'feet']);
  let next = outfit;
  for (const slot of Object.keys(outfit.pieces)) {
    if (!clothes.has(baseSlot(slot))) continue;
    const options = candidates.filter((candidate) => candidate.slot === baseSlot(slot));
    const pick = options[Math.floor(random() * options.length)];
    if (pick) next = swap(next, slot, pick, wardrobe);
  }
  return next;
}
