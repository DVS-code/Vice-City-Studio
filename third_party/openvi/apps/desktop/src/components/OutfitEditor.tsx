import { Dices, FileDown, FileUp, Redo2, RotateCcw, Trash2, Undo2 } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';

import { type Outcome, runExport } from '../lib/actions';
import { type CatalogProgress, describeStep, onCatalogProgress } from '../lib/catalog';
import type { Character } from '../lib/characters';
import {
  type HairStyle,
  openPreset,
  outfitCandidates,
  outfitHair,
  type OutfitModel,
  outfitPreview,
  type OutfitTools,
  outfitTools,
  outfitWardrobe,
  piecePath,
  saveOutfit,
  savePreset,
  SURE,
} from '../lib/outfits';
import {
  baseSlot,
  begin,
  type Candidate,
  changeCount,
  changeOf,
  edit,
  type Edits,
  type Finish,
  type Hair,
  hairChange,
  hairSlots,
  type Outfit,
  outfitOf,
  presetOf,
  readPreset,
  recolour,
  redo,
  refinish,
  reshape,
  restyle,
  shuffle,
  type SlotChange,
  slotsOf,
  swap,
  takeOff,
  undo,
  variantsOf,
  type Wardrobe,
  wearPreset,
  wornCounts,
} from '../lib/outfitState';
import { CharacterPreview } from './CharacterPreview';
import { CopyButton, SavedNote } from './copy';
import { ModelView, ModelViewSkeleton } from './ModelView';
import { Thumb } from './Thumb';

type Loaded<T> = { state: 'loading' } | { state: 'ready'; value: T } | { state: 'failed'; error: string };

/** How long edits settle before the look is assembled again. */
const SETTLE = 300;

/** Most pieces listed at once: the search narrows the rest. */
const SHOWN = 200;

const changeLabel: Record<SlotChange, string | null> = {
  same: null,
  swapped: 'swapped',
  refinished: 'recoloured',
  added: 'added',
  removed: 'taken off',
};

/** What the right panel edits: the body, a piece's slot, or hair's. */
type Selection = { kind: 'body' } | { kind: 'piece' | 'hair'; slot: string };

const body: Selection = { kind: 'body' };

/** `gcweightbelly` as `Belly`. */
function controlLabel(control: string): string {
  const word = control.replace(/^gc(weight|muscle)?/, '');
  return word.charAt(0).toUpperCase() + word.slice(1);
}

/**
 * A person dressed piece by piece: pieces swapped for any that fits the same body, their colours and variants, the
 * body itself; edits go back and forth, and the result is exported or kept as a preset.
 */
export function OutfitEditor({ root, character }: { root: string; character: Character }) {
  const [wardrobe, setWardrobe] = useState<Loaded<Wardrobe>>({ state: 'loading' });
  const [progress, setProgress] = useState<CatalogProgress | null>(null);
  useEffect(() => {
    let current = true;
    const stop = onCatalogProgress((step) => current && setProgress(step));
    setWardrobe({ state: 'loading' });
    outfitWardrobe(root, character.name).then(
      (value) => current && setWardrobe({ state: 'ready', value }),
      (error: unknown) => current && setWardrobe({ state: 'failed', error: String(error) }),
    );
    return () => {
      current = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [root, character.name]);

  if (wardrobe.state === 'loading') {
    return (
      <ModelViewSkeleton
        title={character.display ?? character.name}
        label={progress ? describeStep(progress) : 'Reading the outfits…'}
      />
    );
  }
  // Animals, and people no outfit names: their own parts, as they are.
  if (wardrobe.state === 'failed') return <CharacterPreview root={root} character={character} />;
  return <Editor key={character.name} root={root} character={character} wardrobe={wardrobe.value} />;
}

function Editor({ root, character, wardrobe }: { root: string; character: Character; wardrobe: Wardrobe }) {
  /** The outfit one started from (an index in the wardrobe), and the edits since. */
  const [base, setBase] = useState(0);
  const start = useMemo(() => {
    const dressed = wardrobe.outfits[base];
    return dressed ? outfitOf(dressed) : { pieces: {}, hair: {}, body: {} };
  }, [wardrobe, base]);
  const [edits, setEdits] = useState<Edits>(() => begin(start));
  const [selected, setSelected] = useState<Selection>(body);
  const [showStart, setShowStart] = useState(false);
  const [tools, setTools] = useState<OutfitTools | null>(null);
  const [candidates, setCandidates] = useState<Candidate[]>([]);
  const [model, setModel] = useState<Loaded<OutfitModel>>({ state: 'loading' });
  /** The last look assembled: it stays on screen while the next one is. */
  const [shown, setShown] = useState<string | null>(null);
  const [took, setTook] = useState<number | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const now = edits.now;
  const looking = showStart ? start : now;

  useEffect(() => {
    let current = true;
    outfitTools(root).then(
      (value) => current && setTools(value),
      (error: unknown) => current && setTools({ palettes: [], hairColours: [], body: [], note: String(error) }),
    );
    const { fit } = wardrobe;
    if (fit) {
      outfitCandidates(root, fit).then(
        (value) => current && setCandidates(value),
        (error: unknown) => current && setWarning(String(error)),
      );
    }
    return () => {
      current = false;
    };
  }, [root, wardrobe]);

  // The look follows the edits once they settle; looks already assembled answer at once.
  useEffect(() => {
    let current = true;
    const timer = window.setTimeout(() => {
      const began = performance.now();
      setModel({ state: 'loading' });
      outfitPreview(root, character.name, wardrobe.fit, looking).then(
        (value) => {
          if (!current) return;
          setModel({ state: 'ready', value });
          setShown(value.model);
          setTook((performance.now() - began) / 1000);
        },
        (error: unknown) => current && setModel({ state: 'failed', error: String(error) }),
      );
    }, SETTLE);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [root, character.name, wardrobe.fit, looking]);

  function change(next: Outfit, merge = false) {
    setShowStart(false);
    setEdits((previous) => edit(previous, next, merge));
  }

  function wear(index: number) {
    const dressed = wardrobe.outfits[index];
    if (!dressed) return;
    setBase(index);
    setEdits(begin(outfitOf(dressed)));
    setSelected(body);
    setShowStart(false);
    setWarning(null);
  }

  async function load() {
    try {
      const text = await openPreset();
      if (text === null) return;
      const preset = readPreset(text);
      if (preset.fit && wardrobe.fit && preset.fit !== wardrobe.fit) {
        setWarning(`This preset is for another body (${preset.fit}): ${character.name} is ${wardrobe.fit}.`);
        return;
      }
      const worn = wearPreset(preset, wardrobe, candidates);
      if (Object.keys(worn.outfit.pieces).length === 0) {
        setWarning('None of the pieces of this preset are in this install.');
        return;
      }
      change(worn.outfit);
      setWarning(worn.missing.length > 0 ? `Not in this install: ${worn.missing.join(', ')}` : null);
    } catch (error) {
      setWarning(error instanceof Error ? error.message : String(error));
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (!(event.ctrlKey || event.metaKey)) return;
    const key = event.key.toLowerCase();
    // A text being typed has its own undo.
    if (event.target instanceof HTMLInputElement && event.target.type === 'text') return;
    if (key === 'z' && !event.shiftKey) setEdits(undo);
    else if (key === 'y' || (key === 'z' && event.shiftKey)) setEdits(redo);
    else return;
    event.preventDefault();
  }

  const changes = changeCount(now, start);
  const title = character.display ? `${character.display} · ${character.name}` : character.name;
  const dressed = wardrobe.outfits[base];
  const busy = model.state === 'loading' ? 'Dressing…' : null;
  const failure = model.state === 'failed' ? model.error : null;
  const actions = (
    <>
      <span className="flex overflow-hidden rounded-sm border border-border" role="group" aria-label="Compare">
        {[false, true].map((original) => (
          <button
            key={String(original)}
            type="button"
            aria-pressed={showStart === original}
            disabled={changes === 0}
            title={original ? 'The outfit as the game has it' : 'The outfit with the edits'}
            onClick={() => setShowStart(original)}
            className={`h-6 px-2 disabled:opacity-35 ${showStart === original ? 'bg-muted text-foreground' : 'hover:bg-secondary'}`}
          >
            {original ? 'Original' : 'Edited'}
          </button>
        ))}
      </span>
      <button
        type="button"
        disabled={model.state !== 'ready'}
        title="Copy the GLB, its hair and its textures to a folder: Blender imports it as it is, rig and weights included"
        onClick={() =>
          model.state === 'ready' && runExport(() => saveOutfit(model.value, `${character.name}_outfit`), setOutcome)
        }
        className="inline-flex h-6 items-center rounded-sm bg-accent-gradient px-2 font-semibold text-on-accent hover:brightness-110 disabled:opacity-35"
      >
        Export outfit
      </button>
    </>
  );

  return (
    <div tabIndex={-1} onKeyDown={onKeyDown} className="flex min-w-0 flex-1 outline-none">
      <aside aria-label="Outfit" className="flex w-60 shrink-0 flex-col border-r border-border bg-card text-xs">
        <div className="flex flex-col gap-1.5 border-b border-border p-2">
          <select
            aria-label="Outfit"
            value={base}
            onChange={(event) => wear(Number(event.target.value))}
            className="h-7 w-full rounded-sm border border-border bg-background px-1 text-foreground"
          >
            {wardrobe.outfits.map((outfit, index) => (
              <option key={outfit.id + String(index)} value={index}>
                {index + 1}. {outfit.label}
              </option>
            ))}
          </select>
          <div className="flex items-center gap-0.5">
            <IconButton
              icon={<Undo2 className="size-3.5" />}
              label="Undo (Ctrl+Z)"
              disabled={edits.past.length === 0}
              onClick={() => setEdits(undo)}
            />
            <IconButton
              icon={<Redo2 className="size-3.5" />}
              label="Redo (Ctrl+Y)"
              disabled={edits.future.length === 0}
              onClick={() => setEdits(redo)}
            />
            <IconButton
              icon={<RotateCcw className="size-3.5" />}
              label="Back to the game's outfit"
              disabled={changes === 0}
              onClick={() => change(start)}
            />
            <IconButton
              icon={<Dices className="size-3.5" />}
              label="Other clothes at random"
              disabled={candidates.length === 0}
              onClick={() => change(shuffle(now, candidates, wardrobe))}
            />
            <span className="ml-auto" />
            <IconButton icon={<FileUp className="size-3.5" />} label="Load a preset" onClick={() => void load()} />
            <IconButton
              icon={<FileDown className="size-3.5" />}
              label="Save as a preset"
              onClick={() => runExport(() => savePreset(presetOf(character.name, wardrobe.fit, now)), setOutcome)}
            />
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-auto" role="listbox" aria-label="Slots">
          <button
            type="button"
            role="option"
            aria-selected={selected.kind === 'body'}
            onClick={() => setSelected(body)}
            className={`flex h-8 w-full items-center px-2 text-left ${selected.kind === 'body' ? 'row-selected' : 'hover:bg-secondary'}`}
          >
            Body
            {Object.keys(now.body).length > 0 && <span className="ml-auto text-highlight">changed</span>}
          </button>
          {hairSlots(now, start).map((id) => {
            const style = now.hair[id];
            const state = changeLabel[hairChange(id, now, start)];
            const chosen = selected.kind === 'hair' && selected.slot === id;
            return (
              <button
                key={id}
                type="button"
                role="option"
                aria-selected={chosen}
                title={style?.name ?? start.hair[id]?.name}
                onClick={() => setSelected({ kind: 'hair', slot: id })}
                className={`flex h-8 w-full items-center gap-2 px-2 text-left ${chosen ? 'row-selected' : 'hover:bg-secondary'}`}
              >
                <HairSwatch style={style} tools={tools} />
                <span className="min-w-0 flex-1 truncate text-foreground">{id}</span>
                {state && <span className="text-highlight">{state}</span>}
                {!style && !state && <span className="text-muted-foreground">none</span>}
              </button>
            );
          })}
          {slotsOf(now, start).map((id) => {
            const chosen = selected.kind === 'piece' && selected.slot === id;
            const piece = now.pieces[id];
            const shownPiece = piece ?? start.pieces[id];
            const state = changeLabel[changeOf(id, now, start)];
            return (
              <button
                key={id}
                type="button"
                role="option"
                aria-selected={chosen}
                title={shownPiece?.name}
                onClick={() => setSelected({ kind: 'piece', slot: id })}
                className={`flex h-12 w-full items-center gap-2 px-2 text-left ${chosen ? 'row-selected' : 'hover:bg-secondary'}`}
              >
                {shownPiece && (
                  <Thumb
                    root={root}
                    path={piecePath(root, shownPiece)}
                    className={`size-10 ${piece ? '' : 'opacity-35'}`}
                  />
                )}
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-foreground">{shownPiece?.label}</span>
                  <span className="flex gap-2 text-muted-foreground">
                    {id}
                    {state && <span className="text-highlight">{state}</span>}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        <footer className="border-t border-border p-2 text-muted-foreground">
          <p>
            {Object.keys(now.pieces).length} pieces · {changes === 0 ? 'no change' : `${changes} changed`}
            {took !== null && model.state === 'ready' && ` · ${took.toFixed(2)} s`}
          </p>
          {dressed && dressed.strands > 0 && (
            <p title="Which strands they are made of is not known well enough, or they are body hair">
              {dressed.strands} hair piece{dressed.strands === 1 ? '' : 's'} not drawn
            </p>
          )}
          {model.state === 'ready' && model.value.missing.length > 0 && (
            <p className="text-warning select-text">{model.value.missing.join('\n')}</p>
          )}
          {dressed && dressed.unresolved > 0 && (
            <p title="Items of the outfit no drawable was found for">{dressed.unresolved} items not found</p>
          )}
          {wardrobe.note && <p title={wardrobe.note}>Found otherwise than by name</p>}
          <SavedNote outcome={outcome} className="mt-1" />
          {warning && <p className="mt-1 text-warning select-text">{warning}</p>}
        </footer>
      </aside>
      {shown ? (
        <ModelView path={shown} title={title} actions={actions} busy={busy} banner={failure} keepView ownExport />
      ) : (
        <ModelViewSkeleton title={title} label={`Dressing ${character.name}…`} error={failure} />
      )}
      <aside
        aria-label="Piece"
        className="flex w-80 shrink-0 flex-col overflow-hidden border-l border-border bg-card text-xs"
      >
        {selected.kind === 'body' && (
          <BodyPanel
            tools={tools}
            outfit={now}
            preset={dressed?.bodyShape ?? null}
            onChange={(next, merge) => change(next, merge)}
          />
        )}
        {selected.kind === 'hair' && (
          <HairPanel
            key={selected.slot}
            root={root}
            slot={selected.slot}
            fit={wardrobe.fit}
            outfit={now}
            tools={tools}
            onChange={change}
          />
        )}
        {selected.kind === 'piece' && (
          <PiecePanel
            key={selected.slot}
            root={root}
            slot={selected.slot}
            outfit={now}
            wardrobe={wardrobe}
            candidates={candidates}
            tools={tools}
            onChange={change}
          />
        )}
      </aside>
    </div>
  );
}

function IconButton({
  icon,
  label,
  disabled = false,
  onClick,
}: {
  icon: ReactNode;
  label: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
      className="grid size-6 place-items-center rounded-sm text-foreground hover:bg-muted disabled:opacity-35"
    >
      {icon}
    </button>
  );
}

function Heading({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <h3 className="mb-1.5 flex items-center gap-2 font-title text-accent-solid">
      {children}
      {aside && <span className="ml-auto font-sans font-normal text-muted-foreground">{aside}</span>}
    </h3>
  );
}

/** The body: its sliders, at rest in the middle. */
function BodyPanel({
  tools,
  outfit,
  preset,
  onChange,
}: {
  tools: OutfitTools | null;
  outfit: Outfit;
  preset: string | null;
  onChange: (outfit: Outfit, merge: boolean) => void;
}) {
  /** The slider being dragged: its moves are one edit. */
  const dragging = useRef<string | null>(null);
  const groups: [string, RegExp][] = [
    ['Weight', /^gcweight/],
    ['Muscle', /^gcmuscle/],
  ];
  return (
    <div className="overflow-auto">
      <header className="border-b border-border px-3 py-2">
        <h2 className="font-title text-sm text-foreground">Body</h2>
        <p className="text-muted-foreground">
          The game's own body rig moves the skeleton; clothes follow it.
          {preset && ` The game gives this outfit the preset ${preset}, whose values are not known: it starts at rest.`}
        </p>
      </header>
      {groups.map(([label, pattern]) => (
        <section key={label} className="border-b border-border px-3 py-2">
          <Heading>{label}</Heading>
          {tools?.body
            .filter(([control]) => pattern.test(control))
            .map(([control, below]) => {
              const value = outfit.body[control] ?? 0;
              return (
                <label key={control} className="flex h-6 items-center gap-2">
                  <span className="w-20 truncate text-muted-foreground">{controlLabel(control)}</span>
                  <input
                    type="range"
                    min={below ? -1 : 0}
                    max={1}
                    step={0.05}
                    value={value}
                    onPointerUp={() => {
                      dragging.current = null;
                    }}
                    onKeyUp={() => {
                      dragging.current = null;
                    }}
                    onDoubleClick={() => onChange(reshape(outfit, control, 0), false)}
                    onChange={(event) => {
                      onChange(reshape(outfit, control, Number(event.target.value)), dragging.current === control);
                      dragging.current = control;
                    }}
                    title="Double-click puts it back at rest"
                    className="min-w-0 flex-1 accent-primary"
                  />
                  <span className="w-9 text-right font-mono tabular-nums">{value.toFixed(2)}</span>
                </label>
              );
            })}
        </section>
      ))}
      {Object.keys(outfit.body).length > 0 && (
        <button
          type="button"
          onClick={() => onChange({ ...outfit, body: {} }, false)}
          className="m-3 inline-flex h-6 items-center rounded-sm border border-border px-2 hover:bg-muted"
        >
          Back at rest
        </button>
      )}
    </div>
  );
}

const toHex = (colour: [number, number, number]) =>
  `#${colour.map((value) => value.toString(16).padStart(2, '0')).join('')}`;

/** The colour of a style: its own, or the two of its preset. */
function HairSwatch({ style, tools }: { style: Hair | undefined; tools: OutfitTools | null }) {
  const preset = style?.preset ? tools?.hairColours.find((item) => item.hash === style.preset) : undefined;
  const own = style?.colour ? toHex(style.colour) : null;
  const [a, b] = preset?.colours ?? [];
  const background = own ?? (a && b ? `linear-gradient(135deg, ${a} 50%, ${b} 50%)` : undefined);
  return <span aria-hidden className="size-4 shrink-0 rounded-sm border border-border" style={{ background }} />;
}

/** Hair, brows, lashes or a beard: its style, and its colour. */
function HairPanel({
  root,
  slot,
  fit,
  outfit,
  tools,
  onChange,
}: {
  root: string;
  slot: string;
  fit: string | null;
  outfit: Outfit;
  tools: OutfitTools | null;
  onChange: (outfit: Outfit, merge?: boolean) => void;
}) {
  const style = outfit.hair[slot];
  const [styles, setStyles] = useState<Loaded<HairStyle[]>>({ state: 'loading' });
  const [guesses, setGuesses] = useState(false);
  const [query, setQuery] = useState('');
  useEffect(() => {
    if (!fit) return;
    let current = true;
    setStyles({ state: 'loading' });
    outfitHair(root, fit).then(
      (value) => current && setStyles({ state: 'ready', value }),
      (error: unknown) => current && setStyles({ state: 'failed', error: String(error) }),
    );
    return () => {
      current = false;
    };
  }, [root, fit]);
  const all = useMemo(
    () => (styles.state === 'ready' ? styles.value.filter((item) => item.part === baseSlot(slot)) : []),
    [styles, slot],
  );
  const matching = useMemo(() => {
    const words = query.trim().toLowerCase().split(/\s+/);
    return all.filter(
      (item) =>
        (guesses || item.confidence >= SURE) &&
        words.every((word) => item.name.includes(word) || item.label.includes(word)),
    );
  }, [all, query, guesses]);
  /** A colour being dragged in the picker is one edit. */
  const picking = useRef(false);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="border-b border-border px-3 py-2">
        <p className="text-accent-solid">{slot}</p>
        <div className="flex items-center gap-1">
          <h2 className="min-w-0 truncate font-title text-sm text-foreground select-text" title={style?.name}>
            {style?.name ?? 'None'}
          </h2>
          {style && <CopyButton text={style.name} label="Copy the name" />}
        </div>
        {style && (
          <p className="flex items-center gap-2 text-muted-foreground">
            Grown strand by strand
            <button
              type="button"
              onClick={() => onChange(restyle(outfit, slot, null))}
              className="ml-auto inline-flex h-6 items-center gap-1 rounded-sm px-1.5 text-destructive hover:bg-muted"
            >
              <Trash2 className="size-3.5" />
              Take off
            </button>
          </p>
        )}
      </header>
      {style && (
        <section className="border-b border-border px-3 py-2">
          <Heading aside={style.colour ? 'own colour' : (style.preset ?? 'not given')}>Colour</Heading>
          <div className="flex max-h-32 flex-wrap gap-1 overflow-auto" role="group" aria-label="Hair colours">
            {tools?.hairColours.map((item) => (
              <button
                key={item.hash}
                type="button"
                aria-pressed={!style.colour && style.preset === item.hash}
                aria-label={item.name}
                title={item.name}
                onClick={() => onChange(recolour(outfit, slot, { preset: item.hash, colour: null }))}
                className={`size-5 rounded-sm border ${
                  !style.colour && style.preset === item.hash
                    ? 'border-primary outline-1 outline-primary'
                    : 'border-border hover:border-input'
                }`}
                style={{ background: `linear-gradient(135deg, ${item.colours[0]} 50%, ${item.colours[1]} 50%)` }}
              />
            ))}
          </div>
          <label className="mt-1.5 flex h-6 items-center gap-2 text-muted-foreground">
            Any colour
            <input
              type="color"
              value={style.colour ? toHex(style.colour) : '#3a2a22'}
              onBlur={() => {
                picking.current = false;
              }}
              onChange={(event) => {
                const value = Number.parseInt(event.target.value.slice(1), 16);
                const colour: Hair['colour'] = [(value >> 16) & 255, (value >> 8) & 255, value & 255];
                onChange(recolour(outfit, slot, { preset: style.preset, colour }), picking.current);
                picking.current = true;
              }}
              className="h-5 w-10 rounded-sm border border-border bg-background"
            />
          </label>
        </section>
      )}
      <div className="flex items-center gap-2 border-b border-border px-3 py-2">
        <input
          type="text"
          aria-label="Search styles"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={`Search ${baseSlot(slot)}`}
          spellCheck={false}
          className="h-7 min-w-0 flex-1 rounded-sm border border-border bg-background px-2 text-foreground"
        />
        <label
          className="flex shrink-0 items-center gap-1"
          title="Also the styles whose strands are under 50 % sure: they may be another style's"
        >
          <input
            type="checkbox"
            checked={guesses}
            onChange={(event) => setGuesses(event.target.checked)}
            className="accent-primary"
          />
          Guesses
        </label>
      </div>
      <p className="px-3 py-2 text-muted-foreground">
        {!fit && 'The body this person has is not known.'}
        {fit && styles.state === 'loading' && 'Finding the styles…'}
        {styles.state === 'failed' && <span className="text-destructive select-text">{styles.error}</span>}
        {styles.state === 'ready' &&
          `${matching.length === all.length ? all.length : `${matching.length} of ${all.length}`} that fit`}
      </p>
      <div className="min-h-0 flex-1 overflow-auto pb-2">
        {matching.slice(0, SHOWN).map((item) => (
          <button
            key={item.name}
            type="button"
            aria-pressed={item.name === style?.name}
            title={item.name}
            onClick={() => onChange(restyle(outfit, slot, item.name))}
            className={`flex h-6 w-full items-center gap-2 px-3 text-left ${
              item.name === style?.name ? 'row-selected' : 'hover:bg-secondary'
            }`}
          >
            <span className="min-w-0 flex-1 truncate text-foreground">{item.label}</span>
            <span
              className={`font-mono tabular-nums ${item.confidence >= SURE ? 'text-muted-foreground' : 'text-warning'}`}
              title="How sure its strands are its own: no table of the game links them"
            >
              {Math.round(item.confidence * 100)} %
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

/** One slot: the piece in it, its variants and tint, and what can take its place. */
function PiecePanel({
  root,
  slot,
  outfit,
  wardrobe,
  candidates,
  tools,
  onChange,
}: {
  root: string;
  slot: string;
  outfit: Outfit;
  wardrobe: Wardrobe;
  candidates: Candidate[];
  tools: OutfitTools | null;
  onChange: (outfit: Outfit, merge?: boolean) => void;
}) {
  const piece = outfit.pieces[slot];
  const [query, setQuery] = useState('');
  const [everyone, setEveryone] = useState(true);
  const counts = useMemo(() => wornCounts(wardrobe), [wardrobe]);
  const variants = useMemo(() => (piece ? variantsOf(wardrobe, piece.offset) : []), [wardrobe, piece?.offset]);
  const variant = piece ? variants.findIndex((item) => JSON.stringify(item) === JSON.stringify(piece.finish)) : -1;
  const all = useMemo(() => candidates.filter((item) => item.slot === baseSlot(slot)), [candidates, slot]);
  const matching = useMemo(() => {
    const words = query.trim().toLowerCase().split(/\s+/);
    return all.filter(
      (item) =>
        (everyone || counts.has(item.offset)) &&
        words.every((word) => item.name.includes(word) || item.label.toLowerCase().includes(word)),
    );
  }, [all, query, everyone, counts]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="border-b border-border px-3 py-2">
        <p className="text-accent-solid">{slot}</p>
        <div className="flex items-center gap-1">
          <h2 className="min-w-0 truncate font-title text-sm text-foreground select-text" title={piece?.name}>
            {piece?.name ?? 'Nothing worn'}
          </h2>
          {piece && <CopyButton text={piece.name} label="Copy the name" />}
        </div>
        {piece && (
          <p className="flex items-center gap-2 text-muted-foreground">
            {counts.get(piece.offset) ?? 0} of {wardrobe.outfits.length} outfits
            {piece.colour && <span>· {piece.colour}</span>}
            <button
              type="button"
              onClick={() => onChange(takeOff(outfit, slot))}
              className="ml-auto inline-flex h-6 items-center gap-1 rounded-sm px-1.5 text-destructive hover:bg-muted"
            >
              <Trash2 className="size-3.5" />
              Take off
            </button>
          </p>
        )}
      </header>
      {piece && variants.length > 1 && (
        <section className="border-b border-border px-3 py-2">
          <Heading aside={variant === -1 ? 'own colours' : `${variant + 1} of ${variants.length}`}>Variants</Heading>
          <div className="flex max-h-24 flex-wrap gap-1 overflow-auto">
            {variants.map((finish, index) => (
              <button
                key={JSON.stringify(finish)}
                type="button"
                aria-pressed={index === variant}
                aria-label={`Variant ${index + 1}`}
                title={describeFinish(finish)}
                onClick={() => onChange(refinish(outfit, slot, finish))}
                className={`grid size-6 place-items-center rounded-sm border font-mono ${
                  index === variant ? 'border-primary' : 'border-border hover:border-input'
                }`}
                style={{ background: swatch(finish, tools) ?? undefined }}
              >
                {swatch(finish, tools) ? '' : index + 1}
              </button>
            ))}
          </div>
        </section>
      )}
      {piece && (
        <TintSection
          piece={piece.finish}
          tools={tools}
          onChange={(finish, merge) => onChange(refinish(outfit, slot, finish), merge)}
        />
      )}
      <div className="flex items-center gap-2 border-b border-border px-3 py-2">
        <input
          type="text"
          aria-label="Search pieces"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={`Search ${baseSlot(slot)}`}
          spellCheck={false}
          className="h-7 min-w-0 flex-1 rounded-sm border border-border bg-background px-2 text-foreground"
        />
        <label
          className="flex shrink-0 items-center gap-1"
          title="Every piece that fits this body, or only those of this person's outfits"
        >
          <input
            type="checkbox"
            checked={!everyone}
            onChange={(event) => setEveryone(!event.target.checked)}
            className="accent-primary"
          />
          Own only
        </label>
      </div>
      <p className="px-3 pt-2 text-muted-foreground">
        {matching.length === all.length ? all.length : `${matching.length} of ${all.length}`} that fit
        {matching.length > SHOWN && `, first ${SHOWN}`}
      </p>
      <div className="grid min-h-0 flex-1 auto-rows-max grid-cols-3 content-start gap-1.5 overflow-auto p-3">
        {all.length === 0 && (
          <p className="col-span-3 text-muted-foreground">
            {wardrobe.fit ? 'Nothing else fits this slot.' : 'The body this person has is not known.'}
          </p>
        )}
        {matching.slice(0, SHOWN).map((item) => (
          <button
            key={item.offset}
            type="button"
            aria-pressed={item.offset === piece?.offset}
            title={`${item.name}${item.owner ? ` · named after ${item.owner}` : ''}`}
            onClick={() => onChange(swap(outfit, slot, item, wardrobe))}
            className={`flex flex-col rounded-md border p-1 text-left ${
              item.offset === piece?.offset ? 'border-primary bg-primary/15' : 'border-border hover:border-input'
            }`}
          >
            <Thumb root={root} path={piecePath(root, item)} className="aspect-square w-full" />
            <span className="mt-1 truncate text-foreground">{item.label}</span>
            <span className="truncate font-mono text-muted-foreground">
              {counts.get(item.offset) ? `${counts.get(item.offset)}×` : item.name.split('_').slice(-3).join('_')}
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

/** The colour a finish mostly shows, when one is known. */
function swatch(finish: Finish, tools: OutfitTools | null): string | null {
  const colour = finish.colours.find((item) => item !== null);
  if (colour) return `rgb(${colour.join(' ')})`;
  const { tint } = finish;
  if (!tint) return null;
  return tools?.palettes.find((item) => item.hash === tint.palette)?.rows[tint.rows[0]] ?? null;
}

function describeFinish(finish: Finish): string {
  const parts = [];
  if (finish.colours.some((item) => item !== null)) parts.push('preset colours');
  if (finish.tint) parts.push(`palette ${finish.tint.palette}, row ${finish.tint.rows[0]}`);
  if (finish.remap.length > 0) parts.push(`${finish.remap.length} textures swapped`);
  if (finish.skins.length > 0) parts.push('face');
  return parts.join(', ') || 'as the drawable is';
}

/** The tint of a piece: a palette and one of its rows, as colours to pick. */
function TintSection({
  piece,
  tools,
  onChange,
}: {
  piece: Finish;
  tools: OutfitTools | null;
  onChange: (finish: Finish, merge?: boolean) => void;
}) {
  const { tint } = piece;
  const palettes = tools?.palettes ?? [];
  const palette = palettes.find((item) => item.hash === tint?.palette) ?? null;
  const preset = piece.colours.some((item) => item !== null);
  const first = palettes.find((item) => item.name === 'ped_tint_vstation_generic') ?? palettes[0];

  /** A tint shows only without preset colours, which win over it. */
  const paint = (hash: string, row: number) =>
    onChange({
      ...piece,
      colours: [],
      tint: { palette: hash, rows: [row, tint?.rows[1] ?? 255, tint?.rows[2] ?? 255] },
    });

  return (
    <section className="border-b border-border px-3 py-2">
      <Heading aside={tint ? `row ${tint.rows[0]}` : 'none'}>Tint</Heading>
      {tools?.note && <p className="text-muted-foreground select-text">{tools.note}</p>}
      {palettes.length > 0 && (
        <select
          aria-label="Palette"
          value={palette?.hash ?? ''}
          onChange={(event) => {
            const hash = event.target.value;
            if (hash) paint(hash, tint && tint.rows[0] !== 255 ? tint.rows[0] : 0);
            else onChange({ ...piece, tint: null });
          }}
          className="mb-1.5 h-6 w-full rounded-sm border border-border bg-background px-1 text-foreground"
        >
          <option value="">No tint</option>
          {palettes.map((item) => (
            <option key={item.hash} value={item.hash}>
              {item.name.replace(/^ped_tint_/, '').replaceAll('_', ' ')}
            </option>
          ))}
        </select>
      )}
      {(palette ?? first) && (
        <div
          className="grid max-h-24 grid-cols-[repeat(auto-fill,0.875rem)] gap-px overflow-auto"
          role="group"
          aria-label="Rows"
        >
          {(palette ?? first)?.rows.map((colour, row) => (
            <button
              // oxlint-disable-next-line react/no-array-index-key -- a row is its place in the palette
              key={row}
              type="button"
              aria-pressed={tint?.rows[0] === row && palette !== null}
              aria-label={`Row ${row}`}
              title={`Row ${row} · ${colour}`}
              onClick={() => paint((palette ?? first)?.hash ?? '', row)}
              className={`size-3.5 ${tint?.rows[0] === row && palette !== null ? 'outline-2 -outline-offset-2 outline-foreground' : ''}`}
              style={{ background: colour }}
            />
          ))}
        </div>
      )}
      {preset && (
        <p className="mt-1.5 text-muted-foreground">
          This piece has the colours of a garment preset, which win: picking a tint sets them aside.
        </p>
      )}
      {tint && (tint.rows[1] !== 255 || tint.rows[2] !== 255) && (
        <p className="mt-1.5 text-muted-foreground" title="How the game mixes them is not known">
          Tints 2 and 3 (rows {tint.rows[1]} and {tint.rows[2]}) are kept, not drawn.
        </p>
      )}
    </section>
  );
}
