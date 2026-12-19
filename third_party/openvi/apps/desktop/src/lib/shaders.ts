import { invoke } from '@tauri-apps/api/core';

/** An effect (a material's shader), as the list shows it. */
export type Effect = {
  name: string;
  /** The hash models call it by, 8 hex digits. */
  hash: string;
  techniques: number;
  programs: number;
  /** Textures and constants a material gives it. */
  textures: number;
  constants: number;
};

export type ShaderConstant = { name: string; hash: string; parameter: string | null; kind: string; offset: number };

export type Declared = {
  name: string;
  hash: string;
  kind: string;
  /** A material sets it (else the engine does). */
  material: boolean;
  register: number;
  /** Bytes of a buffer. */
  size: number | null;
  constants: ShaderConstant[];
};

export type EffectDetails = Effect & {
  resources: Declared[];
  techniques: { name: string; passes: { name: string; programs: [string, string][] }[] }[];
  programs: { name: string; stage: string; code: number; resources: Declared[] }[];
};

export type ShaderList = { effects: Effect[]; programs: [string, number][] };

/** Every effect of shaders.rpf. */
export function shaderList(root: string): Promise<ShaderList> {
  return invoke<ShaderList>('shaders', { root });
}

/** One effect in full. */
export function shaderEffect(root: string, name: string): Promise<EffectDetails> {
  return invoke<EffectDetails>('shader', { root, name });
}
