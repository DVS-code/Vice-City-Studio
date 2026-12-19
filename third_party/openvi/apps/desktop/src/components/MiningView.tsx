import { save } from '@tauri-apps/plugin-dialog';
import { FileDown, Pickaxe } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';

import type { Outcome } from '../lib/actions';
import { type CatalogProgress, onCatalogProgress, saveExport, type Vehicle, vehicleList } from '../lib/catalog';
import { formatSize } from '../lib/format';
import type { Entry } from '../lib/fs';
import {
  type ArchiveStats,
  type Change,
  compareIndex,
  type Comparison,
  miningOverview,
  type Overview,
  unplacedModels,
} from '../lib/mining';
import { SavedNote } from './copy';
import { ErrorPanel } from './ErrorPanel';
import { LoadingPanel, StepProgress } from './LoadingPanel';
import { useSection } from './useSection';

type Tool = 'statistics' | 'unplaced' | 'vehicles' | 'changes';

const tools: { id: Tool; label: string; hint: string }[] = [
  { id: 'statistics', label: 'Archives', hint: 'What each archive holds, by type' },
  { id: 'unplaced', label: 'Never placed', hint: 'Models of the map archive that nothing on the map places' },
  { id: 'vehicles', label: 'Never configured', hint: 'Vehicles without a spawn configuration' },
  { id: 'changes', label: 'Changes', hint: 'What an update added, removed or resized' },
];

/** Most rows shown at once: the filter narrows, the export has them all. */
const SHOWN = 1000;

const count = (value: number) => value.toLocaleString('en-US');

/** Data mining: what archives hold, what nothing places, what changed between two versions. */
export function MiningView({
  root,
  filter,
  onOpen,
  onSearch,
}: {
  root: string;
  filter: string;
  /** Opens a resource where it is. */
  onOpen: (entry: Entry) => void;
  /** Searches the index. */
  onSearch: (query: string) => void;
}) {
  const { loaded, progress, retry } = useSection(root, () => miningOverview(root));
  const [tool, setTool] = useState<Tool>('statistics');

  if (loaded.state === 'loading') {
    return <LoadingPanel icon={Pickaxe} title="Reading the index" note="It answers at once." step={progress} />;
  }
  if (loaded.state === 'failed') {
    return <ErrorPanel title="The index cannot be read" error={loaded.error} onRetry={retry} />;
  }
  return (
    <div className="flex min-w-0 flex-1 text-xs">
      <aside aria-label="Tools" className="w-56 shrink-0 border-r border-border bg-card py-1">
        {tools.map(({ id, label, hint }) => (
          <button
            key={id}
            type="button"
            aria-pressed={tool === id}
            title={hint}
            onClick={() => setTool(id)}
            className={`block h-6 w-full px-3 text-left ${tool === id ? 'row-selected' : 'hover:bg-secondary'}`}
          >
            {label}
          </button>
        ))}
        <p className="mt-3 px-3 text-muted-foreground">
          {loaded.value.version ? `Game version ${loaded.value.version}` : 'This folder does not say its version.'}
        </p>
        <button type="button" onClick={retry} className="mt-2 ml-2 h-6 rounded-sm px-1 hover:bg-muted">
          Read again
        </button>
      </aside>
      {tool === 'statistics' && <Statistics archives={loaded.value.archives} filter={filter} onSearch={onSearch} />}
      {tool === 'unplaced' && <Unplaced root={root} filter={filter} onOpen={onOpen} />}
      {tool === 'vehicles' && <Unconfigured root={root} filter={filter} onSearch={onSearch} />}
      {tool === 'changes' && <Changes root={root} overview={loaded.value} filter={filter} onSearch={onSearch} />}
    </div>
  );
}

function Header({ title, children }: { title: string; children?: React.ReactNode }) {
  return (
    <div className="flex h-8 shrink-0 items-center gap-3 border-b border-border bg-card px-3 text-muted-foreground">
      <span className="font-title text-foreground">{title}</span>
      {children}
    </div>
  );
}

function Statistics({
  archives,
  filter,
  onSearch,
}: {
  archives: ArchiveStats[];
  filter: string;
  onSearch: (query: string) => void;
}) {
  const needle = filter.trim().toLowerCase();
  const shown = archives.filter((archive) => archive.archive.toLowerCase().includes(needle));
  const total = archives.flatMap((archive) => archive.types).reduce((sum, type) => sum + type.count, 0);
  return (
    <main aria-label="Archives" className="flex min-w-0 flex-1 flex-col">
      <Header title="Archives">
        <span className="font-mono">
          {count(archives.length)} indexed · {count(total)} resources
        </span>
      </Header>
      <div className="flex-1 overflow-auto p-3">
        {archives.length === 0 && (
          <p className="py-6 text-center text-muted-foreground">
            Nothing is indexed yet: Index scans every archive, or open them one by one.
          </p>
        )}
        {shown.map((archive) => {
          const biggest = Math.max(...archive.types.map((type) => type.size), 1);
          return (
            <section key={archive.archive} className="mb-4">
              <h3 className="flex items-baseline gap-3 border-b border-border pb-1">
                <span className="font-title text-accent-solid">{archive.archive}</span>
                <span className="font-mono text-muted-foreground">
                  {formatSize(archive.size)} · {(archive.coverage * 100).toFixed(1)}% read
                </span>
              </h3>
              {archive.types.length === 0 && (
                <p className="py-1 text-muted-foreground">No compressed resource: what it holds is stored otherwise.</p>
              )}
              {archive.types.map((type) => (
                <button
                  key={type.typeName}
                  type="button"
                  title="Search these"
                  onClick={() =>
                    onSearch(`type:${type.typeName.toLowerCase().replaceAll(' ', '_')} in:${archive.archive}`)
                  }
                  className="grid h-6 w-full grid-cols-[11rem_7rem_7rem_6rem_1fr] items-center gap-3 text-left hover:bg-secondary"
                >
                  <span className="truncate">{type.typeName}</span>
                  <span className="text-right font-mono tabular-nums">{count(type.count)}</span>
                  <span className="text-right font-mono text-muted-foreground tabular-nums">
                    {type.named === 0 ? 'unnamed' : `${Math.round((type.named * 100) / type.count)}% named`}
                  </span>
                  <span className="text-right font-mono text-muted-foreground tabular-nums">
                    {formatSize(type.size)}
                  </span>
                  <span
                    className="h-1.5 rounded-full bg-highlight/60"
                    style={{ width: `${(type.size / biggest) * 100}%` }}
                  />
                </button>
              ))}
            </section>
          );
        })}
      </div>
    </main>
  );
}

/** Something read on demand, with its progress; read again when `key` changes. */
function useLoad<T>(key: string, load: (() => Promise<T>) | null) {
  const [state, setState] = useState<{ value: T | null; error: string | null; busy: boolean }>({
    value: null,
    error: null,
    busy: load !== null,
  });
  const [progress, setProgress] = useState<CatalogProgress | null>(null);
  useEffect(() => {
    if (!load) {
      setState({ value: null, error: null, busy: false });
      return;
    }
    let current = true;
    const stop = onCatalogProgress((step) => current && setProgress(step));
    setState({ value: null, error: null, busy: true });
    load().then(
      (value) => current && setState({ value, error: null, busy: false }),
      (error: unknown) => current && setState({ value: null, error: String(error), busy: false }),
    );
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
    // `load` is made anew at every render: `key` says when to read again.
  }, [key]);
  return { ...state, progress };
}

async function exportRows(name: string, header: string[], rows: (string | number | null)[][]): Promise<Outcome | null> {
  const path = await save({
    title: 'Export',
    defaultPath: `${name}.csv`,
    filters: [{ name: 'CSV', extensions: ['csv'] }],
  });
  if (!path) return null;
  const cell = (value: string | number | null) => {
    const text = String(value ?? '');
    return /[",\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
  };
  const contents = `${[header, ...rows].map((row) => row.map(cell).join(',')).join('\n')}\n`;
  return saveExport(path, contents).then(
    () => ({ path }),
    (error: unknown) => ({ error: String(error) }),
  );
}

function ExportButton({ name, header, rows }: { name: string; header: string[]; rows: (string | number | null)[][] }) {
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  return (
    <span className="ml-auto flex min-w-0 items-center gap-2">
      <SavedNote outcome={outcome} />
      <button
        type="button"
        disabled={rows.length === 0}
        onClick={() => void exportRows(name, header, rows).then((result) => result && setOutcome(result))}
        className="inline-flex h-6 shrink-0 items-center gap-1 rounded-sm px-1.5 text-foreground hover:bg-muted disabled:opacity-35"
      >
        <FileDown className="size-3.5" />
        CSV
      </button>
    </span>
  );
}

function Waiting({ progress, idle }: { progress: CatalogProgress | null; idle: string }) {
  return (
    <div className="grid flex-1 place-items-center">
      <div className="w-[30rem] max-w-full">
        <StepProgress step={progress} idle={idle} />
      </div>
    </div>
  );
}

function Unplaced({ root, filter, onOpen }: { root: string; filter: string; onOpen: (entry: Entry) => void }) {
  const { value, error, busy, progress } = useLoad(root, () => unplacedModels(root));
  const rows = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return (value ?? []).filter((entry) => entry.name.toLowerCase().includes(needle));
  }, [value, filter]);
  return (
    <main aria-label="Never placed" className="flex min-w-0 flex-1 flex-col">
      <Header title="Never placed">
        {value && (
          <span className="truncate">
            <span className="font-mono">{count(rows.length)}</span> named models of levels.rpf that no map file,
            interior or batch places
            {rows.length > SHOWN && ` · first ${count(SHOWN)} shown`}
          </span>
        )}
        <ExportButton
          name="never-placed"
          header={['name', 'type', 'size', 'offset']}
          rows={rows.map((entry) => [entry.name, entry.typeName ?? '', entry.size, entry.offset ?? null])}
        />
      </Header>
      {busy && <Waiting progress={progress} idle="Reading the map (minutes the first time)…" />}
      {error && <ErrorPanel title="The map cannot be read" error={error} />}
      {value && (
        <div className="flex-1 overflow-auto">
          {value.length > 0 && (
            <p className="border-b border-border px-3 py-2 text-muted-foreground">
              Scripts can place models too, and their code is not read: a model here may still appear in the game.
            </p>
          )}
          {rows.slice(0, SHOWN).map((entry) => (
            <button
              key={entry.path}
              type="button"
              title="Open it where it is"
              onClick={() => onOpen(entry)}
              className="grid h-6 w-full grid-cols-[minmax(0,1fr)_9rem_7rem] items-center gap-3 px-3 text-left hover:bg-secondary"
            >
              <span className="truncate font-mono">{entry.name}</span>
              <span className="text-muted-foreground">{entry.typeName}</span>
              <span className="text-right font-mono text-muted-foreground">{formatSize(entry.size)}</span>
            </button>
          ))}
        </div>
      )}
    </main>
  );
}

function Unconfigured({ root, filter, onSearch }: { root: string; filter: string; onSearch: (query: string) => void }) {
  const { value, error, busy, progress } = useLoad(root, () => vehicleList(root));
  const rows: Vehicle[] = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return (value?.vehicles ?? []).filter(
      (vehicle) =>
        vehicle.configurations === 0 &&
        [vehicle.displayName, vehicle.model, vehicle.modelHash].some((text) => text?.toLowerCase().includes(needle)),
    );
  }, [value, filter]);
  return (
    <main aria-label="Never configured" className="flex min-w-0 flex-1 flex-col">
      <Header title="Never configured">
        {value && (
          <span>
            <span className="font-mono">{count(rows.length)}</span> vehicles with data but no spawn configuration
          </span>
        )}
        <ExportButton
          name="vehicles-without-configuration"
          header={['model', 'hash', 'name', 'handling']}
          rows={rows.map((vehicle) => [
            vehicle.model,
            vehicle.modelHash,
            vehicle.displayName,
            vehicle.handlingName ?? vehicle.handlingId,
          ])}
        />
      </Header>
      {busy && <Waiting progress={progress} idle="Reading the vehicle tables…" />}
      {error && <ErrorPanel title="The vehicle tables cannot be read" error={error} />}
      {value && (
        <div className="flex-1 overflow-auto">
          {rows.length === 0 && (
            <p className="px-3 py-6 text-center text-muted-foreground">Every vehicle has a configuration.</p>
          )}
          {rows.map((vehicle) => (
            <button
              key={vehicle.modelHash}
              type="button"
              title="Search its model"
              onClick={() => vehicle.model && onSearch(vehicle.model)}
              className="grid h-6 w-full grid-cols-[minmax(0,1fr)_6rem_minmax(0,1fr)_minmax(0,1fr)] items-center gap-3 px-3 text-left hover:bg-secondary"
            >
              <span className="truncate font-mono">{vehicle.model ?? ''}</span>
              <span className="font-mono text-muted-foreground">{vehicle.modelHash}</span>
              <span className="truncate">{vehicle.displayName}</span>
              <span className="truncate text-muted-foreground">{vehicle.handlingName ?? vehicle.handlingId}</span>
            </button>
          ))}
        </div>
      )}
    </main>
  );
}

const changeLabel: Record<Change, string> = { added: 'Added', removed: 'Removed', resized: 'Resized' };
const changeColour: Record<Change, string> = {
  added: 'text-highlight',
  removed: 'text-destructive',
  resized: 'text-warning',
};

function Changes({
  root,
  overview,
  filter,
  onSearch,
}: {
  root: string;
  overview: Overview;
  filter: string;
  onSearch: (query: string) => void;
}) {
  const [other, setOther] = useState(
    () => overview.others.find((item) => item.previous)?.id ?? overview.others[0]?.id ?? null,
  );
  const [kind, setKind] = useState<Change | 'all'>('all');
  const { value, error, busy, progress } = useLoad<Comparison>(
    `${root}:${other ?? ''}`,
    other ? () => compareIndex(root, other) : null,
  );
  const rows = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return (value?.changes ?? []).filter(
      (change) =>
        (kind === 'all' || change.change === kind) &&
        (change.name.toLowerCase().includes(needle) || change.archive.toLowerCase().includes(needle)),
    );
  }, [value, filter, kind]);
  return (
    <main aria-label="Changes" className="flex min-w-0 flex-1 flex-col">
      <Header title="Changes">
        {overview.others.length > 0 && (
          <select
            aria-label="Compare with"
            value={other ?? ''}
            onChange={(event) => setOther(event.target.value)}
            className="h-6 max-w-80 rounded-sm border border-border bg-background px-1 text-foreground"
          >
            {overview.others.map((item) => (
              <option key={item.id} value={item.id}>
                since {item.previous ? 'the previous version' : item.folder}
                {item.version ? ` (${item.version})` : ''} · {item.archives} archives
              </option>
            ))}
          </select>
        )}
        {value && (
          <select
            aria-label="Kind of change"
            value={kind}
            onChange={(event) => {
              const next = event.target.value;
              setKind(next === 'added' || next === 'removed' || next === 'resized' ? next : 'all');
            }}
            className="h-6 rounded-sm border border-border bg-background px-1 text-foreground"
          >
            <option value="all">All changes</option>
            <option value="added">Added ({count(value.added)})</option>
            <option value="removed">Removed ({count(value.removed)})</option>
            <option value="resized">Resized ({count(value.resized)})</option>
          </select>
        )}
        <ExportButton
          name="changes"
          header={['change', 'archive', 'name', 'type', 'before', 'after']}
          rows={rows.map((row) => [row.change, row.archive, row.name, row.typeName, row.before, row.after])}
        />
      </Header>
      {overview.others.length === 0 && (
        <p className="m-auto max-w-[34rem] p-6 text-center text-muted-foreground">
          There is nothing to compare with yet. When this folder is updated and indexed again, OpenVI keeps the index of
          the version before; the index of another copy of the game, opened and indexed once, shows here too.
        </p>
      )}
      {busy && <Waiting progress={progress} idle="Comparing…" />}
      {error && <ErrorPanel title="The two indexes cannot be compared" error={error} />}
      {value && (
        <div className="flex-1 overflow-auto">
          <p className="border-b border-border px-3 py-2 text-muted-foreground">
            Named resources of the archives indexed on both sides. A resource of the same size whose content changed is
            not seen.
          </p>
          {value.archives.map((archive) => (
            <p key={archive.archive} className="px-3 py-0.5 text-muted-foreground">
              <span className="text-foreground">{archive.archive}</span>: {count(archive.before)} →{' '}
              {count(archive.after)} resources
            </p>
          ))}
          {rows.length === 0 && <p className="px-3 py-6 text-center text-muted-foreground">No change.</p>}
          {rows.slice(0, SHOWN).map((row) => (
            <button
              key={`${row.change}:${row.archive}:${row.typeName}:${row.name}`}
              type="button"
              disabled={row.change === 'removed'}
              title={row.change === 'removed' ? 'No longer there' : 'Search it'}
              onClick={() => onSearch(row.name)}
              className="grid h-6 w-full grid-cols-[4.5rem_minmax(0,1fr)_9rem_10rem_11rem] items-center gap-3 px-3 text-left hover:bg-secondary"
            >
              <span className={changeColour[row.change]}>{changeLabel[row.change]}</span>
              <span className="truncate font-mono">{row.name}</span>
              <span className="truncate text-muted-foreground">{row.typeName}</span>
              <span className="truncate text-muted-foreground">{row.archive}</span>
              <span className="text-right font-mono text-muted-foreground">
                {row.before === null ? '' : formatSize(row.before)}
                {row.change === 'resized' ? ' → ' : ''}
                {row.after === null ? '' : formatSize(row.after)}
              </span>
            </button>
          ))}
        </div>
      )}
    </main>
  );
}
