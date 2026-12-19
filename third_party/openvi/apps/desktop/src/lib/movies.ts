import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';

/** The explorer's type of a video stored in an archive. */
export const MOVIE_TYPE = 'Bink Video';

export type Movie = {
  offset: number;
  size: number;
  /** `KB2` (Bink 2) or `BIK`, and the revision letter. */
  signature: string;
  width: number;
  height: number;
  frames: number;
  fps: number;
  seconds: number;
  keyframes: number;
  audio: { id: number; sampleRate: number; stereo: boolean }[];
  /** The frame table is whole. */
  intact: boolean;
};

/** What the header of the video at `path` (a file, or `<archive>#<offset>`) says. */
export function movieInfo(root: string, path: string): Promise<Movie> {
  return invoke<Movie>('movie_info', { root, path });
}

/** Asks where to copy the video at `path`, as it is stored. */
export async function saveMovie(root: string, path: string, name: string): Promise<string | null> {
  const dest = await save({
    title: 'Save video',
    defaultPath: name.toLowerCase().endsWith('.bk2') ? name : `${name}.bk2`,
    filters: [{ name: 'Bink video', extensions: ['bk2'] }],
  });
  if (!dest) return null;
  await invoke('save_movie', { root, path, dest });
  return dest;
}
