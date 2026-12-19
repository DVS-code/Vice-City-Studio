import { invoke } from '@tauri-apps/api/core';

/** A name a hash may stand for, and where it was read. */
export type HashName = { name: string; source: string };

/** How many bytes the file or resource at `path` holds (a resource is inflated). */
export function bytesSize(root: string, path: string): Promise<number> {
  return invoke<number>('bytes_size', { root, path });
}

/** `length` bytes (at most 1 MiB) from `offset`; fewer at the end. */
export async function bytesRead(root: string, path: string, offset: number, length: number): Promise<Uint8Array> {
  return new Uint8Array(await invoke<ArrayBuffer>('bytes_read', { root, path, offset, length }));
}

/** Where `needle` next stands, from `from`; null when it does not. */
export function bytesFind(root: string, path: string, needle: number[], from: number): Promise<number | null> {
  return invoke<number | null>('bytes_find', { root, path, needle, from });
}

/** Every name the install's own text gives `hash`, the likeliest first. */
export function hashNames(root: string, hash: number): Promise<HashName[]> {
  return invoke<HashName[]>('hash_names', { root, hash });
}
