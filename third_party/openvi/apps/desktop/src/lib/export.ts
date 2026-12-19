import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';

import type { Entry } from './fs';

/** Asks where to save the resource at `path` (`<archive>#<offset>`) and writes it there, inflated. */
export async function saveResource(root: string, path: string, suggestedName: string): Promise<string | null> {
  const dest = await save({ title: 'Save resource', defaultPath: suggestedName });
  if (!dest) return null;
  await invoke('save_resource', { root, path, dest });
  return dest;
}

/** Asks where to save texture `texture` of the resource at `path`: a full-size PNG, or a DDS with its mips. */
export async function saveTexture(root: string, path: string, texture: number, name: string): Promise<string | null> {
  const dest = await save({
    title: 'Save texture',
    defaultPath: `${name || `texture_${texture}`}.png`,
    filters: [
      { name: 'PNG', extensions: ['png'] },
      { name: 'DDS', extensions: ['dds'] },
    ],
  });
  if (!dest) return null;
  await invoke('save_texture', { root, path, texture, dest });
  return dest;
}

/** Asks for a folder and writes every texture of the resource at `path` into it; returns the folder. */
export async function saveTextures(root: string, path: string, format: 'png' | 'dds'): Promise<string | null> {
  const folder = await open({ title: 'Save every texture to folder', directory: true });
  if (typeof folder !== 'string') return null;
  const [written, failed] = await invoke<[number, string[]]>('save_textures', { root, path, format, folder });
  if (failed.length > 0) throw new Error(`${written} written, ${failed.length} failed: ${failed.join('; ')}`);
  return folder;
}

/** Asks for a folder and copies the model export (GLB and textures) `glb` into it; returns where it went. */
export async function saveModel(glb: string): Promise<string | null> {
  const dest = await open({ title: 'Export model to folder', directory: true });
  if (typeof dest !== 'string') return null;
  return invoke<string>('save_model', { glb, dest });
}

/** The form a batch gives each resource. */
export type BatchFormat = 'raw' | 'png' | 'dds' | 'glb' | 'text';

export type BatchReport = {
  written: number;
  /** Resources that have nothing in the form asked. */
  skipped: number;
  failed: string[];
  stopped: boolean;
};

/** Writes every resource of `entries` into `folder` (each one reported as `catalog-progress`). */
export function exportBatch(root: string, entries: Entry[], format: BatchFormat, folder: string): Promise<BatchReport> {
  const items = entries.map((entry) => ({ path: entry.path, name: entry.name }));
  return invoke<BatchReport>('export_batch', { root, items, format, folder });
}

/** Stops the batch under way after the resource it is on. */
export function stopBatch(): Promise<void> {
  return invoke('stop_batch');
}
