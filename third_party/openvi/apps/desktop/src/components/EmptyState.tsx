import { FolderOpen } from 'lucide-react';

import { Logo } from '../Logo';

export function EmptyState({ error, onOpen }: { error: string | null; onOpen: () => void }) {
  return (
    <main className="flex flex-1 items-center justify-center p-10">
      <div className="flex max-w-sm flex-col items-center text-center">
        <Logo className="mb-5 size-14" />
        <h1 className="font-display text-3xl text-foreground">Open your game folder</h1>
        <p className="mt-1.5 text-muted-foreground">
          The folder that holds <span className="font-mono">common.rpf</span>,{' '}
          <span className="font-mono">levels.rpf</span> and <span className="font-mono">packs.rpf</span>. OpenVI reads
          it: nothing is decrypted, uploaded or modified.
        </p>
        <button
          type="button"
          onClick={onOpen}
          className="mt-5 inline-flex h-8 items-center gap-2 rounded-lg bg-accent-gradient px-3.5 font-semibold text-on-accent transition hover:brightness-110"
        >
          <FolderOpen className="size-4" />
          Open folder…
        </button>
        {error && (
          <p role="alert" className="mt-4 text-xs text-destructive select-text">
            {error}
          </p>
        )}
        <p className="mt-6 text-xs text-muted-foreground">
          Then browse its archives like folders, look at vehicles, characters, weapons and clothes in 3D, play sounds
          and scenes, search the game&apos;s text and fly over its map. What you look at can be exported.
        </p>
      </div>
    </main>
  );
}
