import { useEffect, useRef, useState } from 'react';

import { type CatalogProgress, onCatalogProgress } from '../lib/catalog';

/** What a section is made of: on its way, there, or why it is not. */
export type SectionLoad<T> = { state: 'loading' } | { state: 'ready'; value: T } | { state: 'failed'; error: string };

/**
 * Loads a section's data once per game folder, with the steps of the operation behind it; `retry` starts over after a
 * failure. A section shown again (its effects run anew) keeps what it has.
 */
export function useSection<T>(
  root: string,
  load: () => Promise<T>,
): { loaded: SectionLoad<T>; progress: CatalogProgress | null; retry: () => void } {
  const [loaded, setLoaded] = useState<SectionLoad<T>>({ state: 'loading' });
  const [progress, setProgress] = useState<CatalogProgress | null>(null);
  const [attempt, setAttempt] = useState(0);
  const latest = useRef(load);
  latest.current = load;
  /** The folder and attempt `loaded` answers for. */
  const settled = useRef<string | null>(null);

  useEffect(() => {
    const request = `${attempt}:${root}`;
    let current = true;
    const stop = onCatalogProgress((step) => current && setProgress(step));
    if (settled.current !== request) {
      setLoaded({ state: 'loading' });
      setProgress(null);
      latest.current().then(
        (value) => {
          if (!current) return;
          settled.current = request;
          setLoaded({ state: 'ready', value });
        },
        (error: unknown) => {
          if (!current) return;
          settled.current = request;
          setLoaded({ state: 'failed', error: String(error) });
        },
      );
    }
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [root, attempt]);

  return { loaded, progress, retry: () => setAttempt((count) => count + 1) };
}
