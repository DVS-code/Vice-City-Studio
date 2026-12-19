import { Blend } from 'lucide-react';
import { useMemo, useState } from 'react';

import { formatSize } from '../lib/format';
import { type Declared, type Effect, shaderEffect, shaderList } from '../lib/shaders';
import { CopyButton } from './copy';
import { ErrorPanel } from './ErrorPanel';
import { LoadingPanel } from './LoadingPanel';
import { listKeys, useSettled } from './preview';
import { SkeletonLines } from './skeleton';
import { useSection } from './useSection';

const grid = { gridTemplateColumns: 'minmax(10rem,1fr) 5rem 4.5rem 4.5rem 4.5rem 4.5rem' };

/** The game's material shaders: what each takes from a material, its techniques and passes, its programs. */
export function ShadersView({ root, filter }: { root: string; filter: string }) {
  const { loaded, progress, retry } = useSection(root, () => shaderList(root));
  const [selected, setSelected] = useState<Effect | null>(null);

  const rows = useMemo(() => {
    if (loaded.state !== 'ready') return [];
    const needle = filter.trim().toLowerCase();
    return loaded.value.effects.filter(
      (effect) => effect.name.toLowerCase().includes(needle) || effect.hash === needle,
    );
  }, [loaded, filter]);

  if (loaded.state === 'loading') {
    return (
      <LoadingPanel
        icon={Blend}
        title="Reading the shaders"
        note="The first time reads the names of this install, which takes a few minutes; then it opens in seconds."
        step={progress}
      />
    );
  }
  if (loaded.state === 'failed') {
    return <ErrorPanel title="Shaders are not available" error={loaded.error} onRetry={retry} />;
  }

  return (
    <div className="flex min-w-0 flex-1">
      <main aria-label="Shaders" className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-8 shrink-0 items-center gap-3 border-b border-border bg-card px-3 text-xs text-muted-foreground">
          <span className="font-title text-foreground">Shaders</span>
          <span className="truncate font-mono tabular-nums">
            {rows.length === loaded.value.effects.length ? '' : `${rows.length} of `}
            {loaded.value.effects.length} effects ·{' '}
            {loaded.value.programs
              .map(([stage, count]) => `${count.toLocaleString('en-US')} ${stage.toLowerCase()}`)
              .join(' · ')}
          </span>
        </div>
        <div
          className="grid h-7 shrink-0 items-center gap-3 border-b border-border bg-card px-3 text-xs text-muted-foreground"
          style={grid}
        >
          <span>Effect</span>
          <span>Hash</span>
          <span className="text-right">Textures</span>
          <span className="text-right">Constants</span>
          <span className="text-right">Techniques</span>
          <span className="text-right">Programs</span>
        </div>
        <div
          tabIndex={0}
          aria-label="Effects"
          onKeyDown={listKeys(rows, (row) => row.name, selected, setSelected, setSelected)}
          className="flex-1 overflow-auto focus-visible:-outline-offset-2"
        >
          {rows.length === 0 && <p className="px-3 py-6 text-center text-muted-foreground">No effect matches.</p>}
          {rows.map((effect) => (
            <div
              key={effect.name}
              role="row"
              data-row={effect.name}
              onClick={() => setSelected(effect)}
              className={`grid h-6 cursor-default items-center gap-3 px-3 ${
                selected?.name === effect.name ? 'row-selected' : 'hover:bg-secondary'
              }`}
              style={grid}
            >
              <span className="truncate font-mono text-xs">{effect.name}</span>
              <span className="font-mono text-xs text-muted-foreground">{effect.hash}</span>
              {[effect.textures, effect.constants, effect.techniques, effect.programs].map((count, column) => (
                // oxlint-disable-next-line react/no-array-index-key -- fixed columns
                <span key={column} className="text-right font-mono text-xs text-muted-foreground tabular-nums">
                  {count || ''}
                </span>
              ))}
            </div>
          ))}
        </div>
      </main>
      {selected && <EffectPane root={root} effect={selected} />}
    </div>
  );
}

function EffectPane({ root, effect }: { root: string; effect: Effect }) {
  const details = useSettled(effect.name, () => shaderEffect(root, effect.name), 150);
  const value = details.state === 'ready' ? details.value : null;
  const own = value?.resources.filter((resource) => resource.material) ?? [];
  return (
    <aside
      aria-label="Effect"
      className="flex w-[26rem] shrink-0 flex-col overflow-auto border-l border-border bg-card text-xs"
    >
      <header className="flex items-center gap-1 border-b border-border px-3 py-2">
        <h2 className="truncate font-title text-sm text-foreground select-text">{effect.name}</h2>
        <CopyButton text={effect.name} label="Copy the name" />
      </header>
      {details.state === 'failed' && <p className="px-3 py-2 text-destructive select-text">{details.error}</p>}
      {(details.state === 'loading' || details.state === 'idle') && <SkeletonLines count={12} className="p-3" />}
      {value && (
        <>
          <Block title="Set by materials" count={own.length}>
            <Resources list={own} />
          </Block>
          <Block title="Techniques" count={value.techniques.length}>
            {value.techniques.map((technique) => (
              <div key={technique.name} className="mb-1.5">
                <p className="font-mono text-foreground select-text">{technique.name}</p>
                {technique.passes.map((pass, index) => (
                  <p
                    // oxlint-disable-next-line react/no-array-index-key -- passes run in order and may share a name
                    key={index}
                    className="truncate pl-3 font-mono text-muted-foreground select-text"
                    title={pass.programs.map(([stage, name]) => `${stage}: ${name}`).join('\n')}
                  >
                    {pass.name} · {pass.programs.map(([, name]) => name).join(', ') || 'no program'}
                  </p>
                ))}
              </div>
            ))}
          </Block>
          <Block title="Programs" count={value.programs.length}>
            {value.programs.map((program) => (
              <details key={`${program.stage}:${program.name}`} className="mb-1">
                <summary className="cursor-default truncate font-mono text-foreground">
                  {program.name}{' '}
                  <span className="text-muted-foreground">
                    {program.stage.toLowerCase()} · {formatSize(program.code)}
                  </span>
                </summary>
                <div className="pl-3">
                  <Resources list={program.resources} />
                </div>
              </details>
            ))}
          </Block>
          <Block title="Set by the engine" count={value.resources.length - own.length}>
            <Resources list={value.resources.filter((resource) => !resource.material)} />
          </Block>
        </>
      )}
    </aside>
  );
}

function Block({ title, count, children }: { title: string; count: number; children: React.ReactNode }) {
  if (count === 0) return null;
  return (
    <details open={title !== 'Set by the engine'} className="border-b border-border px-3 py-2">
      <summary className="mb-1.5 cursor-default font-title text-accent-solid">
        {title} <span className="text-muted-foreground">({count})</span>
      </summary>
      {children}
    </details>
  );
}

function Resources({ list }: { list: Declared[] }) {
  return list.map((resource, index) => (
    // oxlint-disable-next-line react/no-array-index-key -- declared in order; hashes repeat
    <div key={index} className="mb-0.5">
      <p className="flex gap-2">
        <span className="min-w-0 flex-1 truncate font-mono text-foreground select-text" title={resource.hash}>
          {resource.name}
        </span>
        <span className="shrink-0 text-muted-foreground">
          {resource.kind}
          {resource.size === null ? '' : ` · ${resource.size} bytes`}
        </span>
      </p>
      {resource.constants.map((constant) => (
        <p key={`${constant.hash}:${constant.offset}`} className="flex gap-2 pl-3 text-muted-foreground">
          <span className="min-w-0 flex-1 truncate font-mono select-text" title={constant.hash}>
            {constant.parameter ?? constant.name}
          </span>
          <span className="shrink-0 font-mono">
            {constant.kind} @{constant.offset}
          </span>
        </p>
      ))}
    </div>
  ));
}
