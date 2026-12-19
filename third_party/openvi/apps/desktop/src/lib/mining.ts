import { invoke } from '@tauri-apps/api/core';

import type { Entry } from './fs';

export type TypeStats = { typeName: string; count: number; named: number; size: number };

export type ArchiveStats = {
  archive: string;
  /** Bytes on disk. */
  size: number;
  /** Share of those bytes the scan found resources in, from 0 to 1. */
  coverage: number;
  /** The most bytes first. */
  types: TypeStats[];
};

/** An index to compare with: this folder before an update, or another folder. */
export type OtherIndex = {
  id: string;
  folder: string;
  version: string | null;
  archives: number;
  /** Seconds since 1970. */
  modified: number;
  previous: boolean;
};

export type Overview = { version: string | null; archives: ArchiveStats[]; others: OtherIndex[] };

export type Change = 'added' | 'removed' | 'resized';

export type Changed = {
  change: Change;
  archive: string;
  name: string;
  typeName: string;
  before: number | null;
  after: number | null;
};

export type Comparison = {
  added: number;
  removed: number;
  resized: number;
  /** Each kind is cut at a limit: the counts say how many there are. */
  changes: Changed[];
  archives: { archive: string; before: number; after: number }[];
};

/** What the index holds, archive by archive, and what it can be compared with. */
export function miningOverview(root: string): Promise<Overview> {
  return invoke<Overview>('mining_overview', { root });
}

/** What changed from index `id` to this folder's. */
export function compareIndex(root: string, id: string): Promise<Comparison> {
  return invoke<Comparison>('compare_index', { root, id });
}

/** Models of the map's archive that nothing on the map places. */
export function unplacedModels(root: string): Promise<Entry[]> {
  return invoke<Entry[]>('unplaced_models', { root });
}
