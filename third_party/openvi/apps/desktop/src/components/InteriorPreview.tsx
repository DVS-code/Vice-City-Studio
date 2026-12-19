import { MapPin } from 'lucide-react';
import { useEffect, useState } from 'react';

import { type CatalogProgress, describeStep, onCatalogProgress } from '../lib/catalog';
import { type Interior, type InteriorScene, interiorScene } from '../lib/map';
import { ModelView, ModelViewSkeleton } from './ModelView';

/** An interior in 3D, in its own space, with the optional states (entity sets) one picks. */
export function InteriorPreview({
  root,
  interior,
  onShow,
}: {
  root: string;
  interior: Interior;
  onShow: (interior: Interior) => void;
}) {
  const [sets, setSets] = useState<number[]>([]);
  /** The last scene put together: it stays on screen while the next one is. */
  const [scene, setScene] = useState<InteriorScene | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<CatalogProgress | null>(null);
  const { definition, archetype } = interior;

  useEffect(() => {
    setSets([]);
    setScene(null);
  }, [definition, archetype]);

  useEffect(() => {
    if (definition === null) return;
    let current = true;
    const stop = onCatalogProgress((step) => current && setProgress(step));
    setBusy(true);
    setError(null);
    setProgress(null);
    interiorScene(root, definition, archetype, sets)
      .then(
        (value) => current && setScene(value),
        (failure: unknown) => current && setError(String(failure)),
      )
      .finally(() => current && setBusy(false));
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [root, definition, archetype, sets]);

  const waiting = progress ? describeStep(progress) : 'Putting the interior together…';
  const actions = (
    <button
      type="button"
      onClick={() => onShow(interior)}
      className="inline-flex h-6 items-center gap-1 rounded-sm px-1.5 text-foreground hover:bg-muted"
    >
      <MapPin className="size-3.5" />
      Show on the map
    </button>
  );
  if (definition === null) {
    return (
      <ModelViewSkeleton
        title={interior.name}
        label=""
        actions={actions}
        error="Its definition was not found in the map files read, so what it holds is not known."
      />
    );
  }

  return (
    <div className="flex min-w-0 flex-1">
      {scene ? (
        <ModelView
          path={scene.manifest}
          title={`${interior.name} · ${scene.entities.toLocaleString('en-US')} entities, ${scene.models} models`}
          actions={actions}
          busy={busy ? waiting : null}
          banner={error ?? (scene.missing > 0 ? `${scene.missing} entities left out (no model found).` : null)}
        />
      ) : (
        <ModelViewSkeleton title={interior.name} label={waiting} actions={actions} error={error} />
      )}
      <aside
        aria-label="Interior"
        className="flex w-72 shrink-0 flex-col overflow-auto border-l border-border bg-card text-xs"
      >
        <section className="border-b border-border px-3 py-2">
          <h3 className="mb-1 font-title text-accent-solid">Entity sets</h3>
          {scene?.sets.length === 0 && <p className="text-muted-foreground">None: it has one state.</p>}
          {scene?.sets.map((set, index) => (
            <label
              // oxlint-disable-next-line react/no-array-index-key -- a set is known by its place
              key={index}
              className="flex h-6 items-center gap-2"
              title={set.name}
            >
              <input
                type="checkbox"
                disabled={busy}
                checked={sets.includes(index)}
                onChange={(event) =>
                  setSets(event.target.checked ? [...sets, index] : sets.filter((other) => other !== index))
                }
                className="accent-primary"
              />
              <span className="truncate font-mono">{set.name}</span>
              <span className="ml-auto shrink-0 font-mono text-muted-foreground">{set.entities}</span>
            </label>
          ))}
        </section>
        <section className="px-3 py-2">
          <h3 className="mb-1 font-title text-accent-solid">Rooms</h3>
          {scene?.rooms.map((room, index) => (
            // oxlint-disable-next-line react/no-array-index-key -- rooms may share a name
            <p key={index} className="flex h-5 items-center gap-2" title={room.name}>
              <span className="truncate font-mono select-text">{room.name}</span>
              <span className="ml-auto shrink-0 font-mono text-muted-foreground">{room.entities}</span>
            </p>
          ))}
        </section>
      </aside>
    </div>
  );
}
