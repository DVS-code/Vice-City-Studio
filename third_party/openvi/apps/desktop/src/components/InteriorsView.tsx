import { DoorOpen, MapPin } from 'lucide-react';
import { useMemo, useState } from 'react';

import { type Interior, mapInfo } from '../lib/map';
import { ErrorPanel } from './ErrorPanel';
import { LoadingPanel } from './LoadingPanel';
import { listKeys, PreviewPane, PreviewSection, Properties } from './preview';
import { useSection } from './useSection';

const grid = { gridTemplateColumns: 'minmax(12rem,1fr) 4rem 5rem 4rem 14rem' };

/** A row's id: its name and where it stands (the same interior is placed several times). */
const idOf = (interior: Interior) => `${interior.name}@${interior.position.join(',')}`;

/** Every interior the map places (shops, homes, garages…), filtered by name; one is shown on the map on demand. */
export function InteriorsView({
  root,
  filter,
  onOpen,
  onShow,
}: {
  root: string;
  filter: string;
  onOpen: (interior: Interior) => void;
  onShow: (interior: Interior) => void;
}) {
  const { loaded, progress, retry } = useSection(root, () => mapInfo(root).then((info) => info.interiors));
  const [selected, setSelected] = useState<Interior | null>(null);

  const rows = useMemo(() => {
    if (loaded.state !== 'ready') return [];
    const needle = filter.trim().toLowerCase();
    const shown = needle ? loaded.value.filter((interior) => interior.name.includes(needle)) : loaded.value;
    // Interiors without a known name go by a hash: after the named ones.
    const unnamed = (interior: Interior) => Number(/^[0-9a-f]{8}$/.test(interior.name));
    return [...shown].sort((a, b) => unnamed(a) - unnamed(b) || a.name.localeCompare(b.name));
  }, [loaded, filter]);

  if (loaded.state === 'loading') {
    return (
      <LoadingPanel
        icon={DoorOpen}
        title="Finding the interiors"
        note="The first time reads every map file of levels.rpf (a few minutes), with the Map; then it is cached."
        step={progress}
      />
    );
  }
  if (loaded.state === 'failed') {
    return <ErrorPanel title="Interiors are not available" error={loaded.error} onRetry={retry} />;
  }

  return (
    <div className="flex min-w-0 flex-1">
      <main aria-label="Interiors" className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-8 shrink-0 items-center gap-3 border-b border-border bg-card px-3 text-xs text-muted-foreground">
          <span className="font-title text-foreground">Interiors</span>
          <span className="font-mono tabular-nums">
            {rows.length === loaded.value.length
              ? loaded.value.length.toLocaleString('en-US')
              : `${rows.length.toLocaleString('en-US')} of ${loaded.value.length.toLocaleString('en-US')}`}{' '}
            placed
          </span>
        </div>
        <div
          className="grid h-7 shrink-0 items-center gap-3 border-b border-border bg-card px-3 text-xs text-muted-foreground"
          style={grid}
        >
          <span>Name</span>
          <span className="text-right">Rooms</span>
          <span className="text-right">Entities</span>
          <span className="text-right">Sets</span>
          <span className="text-right">Position</span>
        </div>
        <div
          tabIndex={0}
          aria-label="Interiors list"
          onKeyDown={listKeys(rows, idOf, selected, setSelected, onOpen)}
          className="flex-1 overflow-auto outline-none"
        >
          {rows.length === 0 && <p className="px-3 py-6 text-center text-muted-foreground">No interior matches.</p>}
          {rows.map((interior, index) => (
            <div
              // The same interior can be placed twice at one spot.
              key={`${idOf(interior)}#${index}`}
              role="row"
              data-row={idOf(interior)}
              title="Double-click to see it in 3D"
              onClick={() => setSelected(interior)}
              onDoubleClick={() => onOpen(interior)}
              className={`grid h-6 cursor-default items-center gap-3 px-3 ${
                selected && idOf(selected) === idOf(interior) ? 'row-selected' : 'hover:bg-secondary'
              }`}
              style={grid}
            >
              <span className="truncate font-mono text-xs">{interior.name}</span>
              <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
                {interior.defined ? interior.rooms : ''}
              </span>
              <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
                {interior.defined ? interior.entities : ''}
              </span>
              <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
                {interior.defined ? interior.sets : ''}
              </span>
              <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
                {interior.position.map((value) => value.toFixed(0)).join(', ')}
              </span>
            </div>
          ))}
        </div>
      </main>
      {selected && (
        <PreviewPane title={selected.name} subtitle="Interior" onOpen={() => onOpen(selected)}>
          <PreviewSection>
            <Properties
              rows={[
                ['Name', selected.name],
                ['Position', selected.position.map((value) => value.toFixed(1)).join(', ')],
                ['Rooms', selected.defined ? selected.rooms : '—'],
                ['Entities', selected.defined ? selected.entities : '—'],
                ['Entity sets', selected.defined ? selected.sets : '—'],
              ]}
            />
            {!selected.defined && (
              <p className="mt-2 text-muted-foreground">Its definition was not found in the map files read.</p>
            )}
            <button
              type="button"
              onClick={() => onShow(selected)}
              className="mt-2 inline-flex h-6 items-center gap-1 rounded-sm px-1.5 text-xs text-foreground hover:bg-muted"
            >
              <MapPin className="size-3.5" />
              Show on the map
            </button>
          </PreviewSection>
        </PreviewPane>
      )}
    </div>
  );
}
