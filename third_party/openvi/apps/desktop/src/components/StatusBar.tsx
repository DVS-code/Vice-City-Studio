import { X } from 'lucide-react';

import { UpdateButton } from './UpdateButton';

/** Something to say at the bottom of the window. */
export type Notice = { text: string; tone: 'info' | 'error' };

type StatusBarProps = {
  /** What is on show: how many items, of how many. */
  shown: string | null;
  /** Exports what is on show; null when it cannot be. */
  onExport: (() => void) | null;
  notice: Notice | null;
  onDismiss: () => void;
  /** What the index holds, or how an indexing pass is going. */
  index: string | null;
};

export function StatusBar({ shown, onExport, notice, onDismiss, index }: StatusBarProps) {
  return (
    <footer className="flex h-6 shrink-0 items-center gap-3 border-t border-border bg-card px-3 text-xs text-muted-foreground">
      {shown && <span className="shrink-0">{shown}</span>}
      {onExport && (
        <button
          type="button"
          onClick={onExport}
          className="shrink-0 rounded-sm px-1 hover:bg-muted hover:text-foreground"
        >
          Export…
        </button>
      )}
      <output
        aria-live="polite"
        className={`flex min-w-0 items-center gap-1 ${notice?.tone === 'error' ? 'text-destructive' : 'text-warning'}`}
      >
        {notice && (
          <>
            <span className="truncate select-text" title={notice.text}>
              {notice.text}
            </span>
            <button
              type="button"
              aria-label="Dismiss"
              title="Dismiss"
              onClick={onDismiss}
              className="grid size-4 shrink-0 place-items-center rounded-sm hover:bg-muted"
            >
              <X className="size-3" />
            </button>
          </>
        )}
      </output>
      <span className="ml-auto flex min-w-0 shrink-0 items-center gap-3">
        {index && <span className="truncate">{index}</span>}
        <UpdateButton />
      </span>
    </footer>
  );
}
