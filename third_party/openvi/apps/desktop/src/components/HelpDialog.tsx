import { X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { hashNames } from '../lib/bytes';
import { formatHash, joaat, parseHash } from '../lib/hash';
import { sectionKey, sections } from '../lib/sections';
import { CopyButton } from './copy';
import { useSettled } from './preview';

const keys: [string, string][] = [
  ['Ctrl+F or /', 'Go to the filter box'],
  ['Enter (filter box)', 'Search every indexed archive (explorer)'],
  ['Alt+← / Alt+→', 'Back, forward'],
  ['Alt+↑ or Backspace', 'Up one level'],
  ['Esc', 'Close what is open on its own; clear the filter'],
  ['Ctrl+O', 'Open a game folder'],
  ['↑ ↓ Home End PgUp PgDn', 'Move through a list'],
  ['Letters', 'Jump to a name in the explorer’s list'],
  ['Enter', 'Open the selected item'],
  ['← →', 'Fold, unfold (folder tree); change tab (tabs)'],
  ['Shift+F10 or Menu', 'Actions on the selected item'],
  ['F1 or ?', 'This window'],
];

const searches: [string, string][] = [
  ['bench', 'Any part of a name'],
  ['type:drawable', 'A type; texture_dictionary for two words'],
  ['in:levels', 'An archive'],
  ['size:>1mb', 'Bytes once inflated: >1mb, <4kb, 1kb..2kb'],
  ['offset:0x1f0000', 'A place in an archive'],
  ['is:unnamed', 'Resources whose data does not say their name'],
  ['/^prop_.*_01$/', 'A regular expression'],
];

const words: [string, string][] = [
  [
    'RPF',
    'An archive of the game, like a zip whose list of files is encrypted: OpenVI finds what it holds by its data.',
  ],
  ['0x…', 'A resource whose data does not say its name: it goes by its offset, its place in the archive.'],
  ['Hash', 'The game refers to most things by a number computed from their name (joaat), not by the name.'],
  ['Drawable, fragment', 'A 3D model; a fragment is one that can break or move (vehicles, doors).'],
  ['Sub type, tag', 'What the resource’s own header says it is.'],
  ['Streams', 'Compressed pieces a resource is stored in.'],
];

/** Keyboard shortcuts, the sections, the words used, and a name hash calculator. */
export function HelpDialog({ root, onClose }: { root: string | null; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState('');
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const typed = name.trim();
  const asHash = parseHash(typed);
  const names = useSettled(String(asHash), root && asHash !== null ? () => hashNames(root, asHash) : null, 300);

  return (
    <dialog
      ref={dialog}
      aria-label="Help"
      onClose={onClose}
      className="m-auto max-h-[85vh] w-[44rem] max-w-[92vw] overflow-auto rounded-lg border border-border bg-popover p-0 text-xs text-foreground backdrop:bg-background/70"
    >
      <header className="sticky top-0 flex items-center border-b border-border bg-popover px-4 py-2">
        <h2 className="font-title text-sm">Help</h2>
        <button
          type="button"
          aria-label="Close"
          onClick={() => dialog.current?.close()}
          className="ml-auto grid size-6 place-items-center rounded-sm hover:bg-muted"
        >
          <X className="size-4" />
        </button>
      </header>
      <div className="grid grid-cols-2 gap-x-6 gap-y-4 p-4">
        <section>
          <h3 className="mb-1.5 font-title text-accent-solid">Keyboard</h3>
          <dl className="grid grid-cols-[9.5rem_1fr] gap-x-3 gap-y-1">
            {keys.map(([key, what]) => (
              <div key={key} className="contents">
                <dt className="font-mono text-muted-foreground">{key}</dt>
                <dd>{what}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section>
          <h3 className="mb-1.5 font-title text-accent-solid">Sections</h3>
          <dl className="grid grid-cols-[4rem_5rem_1fr] gap-x-2 gap-y-1">
            {sections.map((section, index) => (
              <div key={section.id} className="contents">
                <dt className="font-mono text-muted-foreground">{sectionKey(index) ?? ''}</dt>
                <dd>{section.label}</dd>
                <dd className="text-muted-foreground">{section.hint}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section className="col-span-2">
          <h3 className="mb-1.5 font-title text-accent-solid">Search</h3>
          <dl className="grid grid-cols-[9.5rem_1fr] gap-x-3 gap-y-1">
            {searches.map(([query, meaning]) => (
              <div key={query} className="contents">
                <dt className="font-mono text-muted-foreground select-text">{query}</dt>
                <dd>{meaning}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section className="col-span-2">
          <h3 className="mb-1.5 font-title text-accent-solid">Words</h3>
          <dl className="grid grid-cols-[9.5rem_1fr] gap-x-3 gap-y-1">
            {words.map(([word, meaning]) => (
              <div key={word} className="contents">
                <dt className="font-mono text-muted-foreground">{word}</dt>
                <dd>{meaning}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section className="col-span-2">
          <h3 className="mb-1.5 font-title text-accent-solid">Name hash (joaat)</h3>
          <input
            aria-label="Name or hash"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="A name to hash, or a hash to convert"
            spellCheck={false}
            className="h-7 w-full rounded-sm border border-border bg-background px-2 font-mono text-foreground"
          />
          {typed && (
            <dl className="mt-2 grid grid-cols-[9.5rem_1fr] gap-x-3">
              {(asHash === null
                ? [
                    ['Hex', formatHash(joaat(typed))],
                    ['Unsigned', String(joaat(typed))],
                    ['Signed', String(joaat(typed) | 0)],
                    ['Hex, case kept', formatHash(joaat(typed, true))],
                  ]
                : [
                    ['Hex', formatHash(asHash)],
                    ['Unsigned', String(asHash)],
                    ['Signed', String(asHash | 0)],
                  ]
              ).map(([label, value]) => (
                <div key={label} className="contents">
                  <dt className="flex h-5 items-center text-muted-foreground">{label}</dt>
                  <dd className="flex h-5 items-center gap-1 font-mono select-text">
                    {value}
                    <CopyButton text={value ?? ''} label={`Copy ${label ?? ''}`} />
                  </dd>
                </div>
              ))}
            </dl>
          )}
          {names.state === 'ready' && (
            <p className="mt-2 font-mono text-muted-foreground select-text">
              {names.value.length === 0
                ? 'No name known for it in this install.'
                : names.value.map((item) => `${item.name} (${item.source})`).join(', ')}
            </p>
          )}
        </section>
      </div>
    </dialog>
  );
}
