import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';

import { saveExport } from './catalog';
import type { Candidate, Hair, Outfit, Piece, Preset, Wardrobe } from './outfitState';

/** A tint palette and the colour each of its rows gives (`#rrggbb`). */
export type Palette = { hash: string; name: string; rows: string[] };

/** A hair colour of the game and its two colours as shown. */
export type HairColour = { hash: string; name: string; colours: [string, string] };

/** A hair style (beard, brows, lashes) one can wear, and how sure its strands are its own. */
export type HairStyle = { name: string; part: string; label: string; confidence: number };

/** Under this, which strands a style is made of is a guess. */
export const SURE = 0.5;

/** An outfit as a model: what the 3D view loads, and the GLBs an export copies. */
export type OutfitModel = { model: string; glb: string; hair: string[]; missing: string[] };

export type OutfitTools = {
  palettes: Palette[];
  hairColours: HairColour[];
  /** Sliders of the body, and whether each goes below zero. */
  body: [string, boolean][];
  note: string | null;
};

/** What the game dresses `name` in (the very first call reads the whole wardrobe: minutes). */
export function outfitWardrobe(root: string, name: string): Promise<Wardrobe> {
  return invoke<Wardrobe>('outfit_wardrobe', { root, name });
}

const candidateLists = new Map<string, Promise<Candidate[]>>();

/** Everything that hangs on the body `fit` (kept for the session). */
export function outfitCandidates(root: string, fit: string): Promise<Candidate[]> {
  const key = `${root}:${fit}`;
  let pending = candidateLists.get(key);
  if (!pending) {
    pending = invoke<Candidate[]>('outfit_candidates', { root, fit });
    pending.catch(() => candidateLists.delete(key));
    candidateLists.set(key, pending);
  }
  return pending;
}

const toolLists = new Map<string, Promise<OutfitTools>>();

/** The palettes and the sliders of the body (kept for the session). */
export function outfitTools(root: string): Promise<OutfitTools> {
  let pending = toolLists.get(root);
  if (!pending) {
    pending = invoke<OutfitTools>('outfit_tools', { root });
    pending.catch(() => toolLists.delete(root));
    toolLists.set(root, pending);
  }
  return pending;
}

const styleLists = new Map<string, Promise<HairStyle[]>>();

/** Every style placed for the body `fit` (kept for the session). */
export function outfitHair(root: string, fit: string): Promise<HairStyle[]> {
  const key = `${root}:${fit}`;
  let pending = styleLists.get(key);
  if (!pending) {
    pending = invoke<HairStyle[]>('outfit_hair', { root, fit });
    pending.catch(() => styleLists.delete(key));
    styleLists.set(key, pending);
  }
  return pending;
}

/** `name` (of the body `fit`) in `outfit`, as a model on disk. */
export function outfitPreview(root: string, name: string, fit: string | null, outfit: Outfit): Promise<OutfitModel> {
  return invoke<OutfitModel>('outfit_preview', {
    root,
    name,
    pieces: Object.values(outfit.pieces).map(({ offset, finish }) => ({ offset, finish })),
    body: Object.entries(outfit.body),
    fit,
    hair: Object.values(outfit.hair).map(({ name: style, preset, colour }: Hair) => ({ name: style, preset, colour })),
  });
}

/** Asks for a folder and copies the look, its hair and its textures into it; the GLB written. */
export async function saveOutfit(model: OutfitModel, name: string): Promise<string | null> {
  const dest = await open({ title: 'Export the outfit to folder', directory: true });
  if (typeof dest !== 'string') return null;
  return invoke<string>('save_outfit', { glb: model.glb, hair: model.hair, dest, name });
}

/** Asks where to keep a preset. */
export async function savePreset(preset: Preset): Promise<string | null> {
  const path = await save({
    title: 'Save preset',
    defaultPath: `${preset.character}.outfit.json`,
    filters: [{ name: 'Outfit preset', extensions: ['json'] }],
  });
  if (!path) return null;
  await saveExport(path, `${JSON.stringify(preset, null, 2)}\n`);
  return path;
}

/** Asks for a preset; its text, or null when the user gave up. */
export async function openPreset(): Promise<string | null> {
  const path = await open({ title: 'Load preset', filters: [{ name: 'Outfit preset', extensions: ['json'] }] });
  if (typeof path !== 'string') return null;
  return invoke<string>('read_preset', { path });
}

/** A piece's path as the explorer and the previews know it. */
export function piecePath(root: string, piece: Pick<Piece, 'offset'>): string {
  const separator = root.includes('\\') ? '\\' : '/';
  return `${root.replace(/[\\/]$/, '')}${separator}packs.rpf#${piece.offset.toString(16)}`;
}
