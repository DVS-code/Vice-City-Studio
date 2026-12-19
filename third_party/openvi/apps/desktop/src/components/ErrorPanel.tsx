import { RotateCw, TriangleAlert } from 'lucide-react';

import { explain } from '../lib/problem';
import { CopyButton } from './copy';

/** A failure in place of what it stopped: what it means, the message as it came, and a way to try again. */
export function ErrorPanel({ title, error, onRetry }: { title: string; error: string; onRetry?: () => void }) {
  const cause = explain(error);
  return (
    <main className="grid min-h-0 min-w-0 flex-1 place-items-center overflow-auto p-10">
      <div role="alert" className="flex w-[28rem] max-w-full flex-col items-start">
        <TriangleAlert className="mb-2 size-6 text-destructive" />
        <h2 className="font-title text-foreground">{title}</h2>
        {cause && <p className="mt-1 text-foreground">{cause}</p>}
        <div className="mt-3 flex w-full items-start gap-1 rounded-sm border border-border bg-background p-2">
          <p className="max-h-32 min-w-0 flex-1 overflow-auto font-mono text-xs break-words text-muted-foreground select-text">
            {error}
          </p>
          <CopyButton text={error} label="Copy the message" />
        </div>
        {onRetry && (
          <button
            type="button"
            onClick={onRetry}
            className="mt-3 inline-flex h-7 items-center gap-1.5 rounded-sm border border-border px-2.5 text-xs text-foreground hover:bg-muted"
          >
            <RotateCw className="size-3.5" />
            Try again
          </button>
        )}
      </div>
    </main>
  );
}
