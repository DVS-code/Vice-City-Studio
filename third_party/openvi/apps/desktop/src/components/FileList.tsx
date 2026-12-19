import { ArrowDown, ArrowUp, ChevronRight } from 'lucide-react';
import { type KeyboardEvent, type MouseEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { formatOffset, formatSize, typeLabel } from '../lib/format';
import type { Entry } from '../lib/fs';
import { EntryIcon } from './EntryIcon';

type FileListProps = {
  entries: Entry[];
  selected: string | null;
  onSelect: (path: string) => void;
  onActivate: (entry: Entry) => void;
  onUp: () => void;
  /** Said in place of the rows when there are none. */
  empty: string;
  /** A right click on an entry, or the menu key on the selected one, at window coordinates. */
  onMenu: (entry: Entry, x: number, y: number) => void;
};

type SortKey = 'name' | 'size' | 'offset' | 'archive';
type Sort = { key: SortKey; descending: boolean };

/** Entries of a group in the order picked; null: as they came (the backend sorts by name). */
function sortEntries(entries: Entry[], sort: Sort | null): Entry[] {
  if (!sort) return entries;
  const { key } = sort;
  const sign = sort.descending ? -1 : 1;
  if (key === 'name' || key === 'archive') {
    const collator = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
    const text = (entry: Entry) => (key === 'name' ? entry.name : (entry.location ?? ''));
    return [...entries].sort((a, b) => sign * collator.compare(text(a), text(b)));
  }
  const number = (entry: Entry) => (key === 'size' ? (entry.items ?? entry.size) : (entry.offset ?? 0));
  return [...entries].sort((a, b) => sign * (number(a) - number(b)));
}

type Group = { label: string; entries: Entry[] };

/** One line of the list: a group header or an entry, at a fixed height so only the visible lines are rendered. */
type Line = { top: number; header: Group; entry?: undefined } | { top: number; entry: Entry; header?: undefined };

/** The column after Size: offsets in an archive, the archive in search results. */
type Extra = 'offset' | 'archive' | null;

const extraColumns = {
  none: 'grid-cols-[minmax(0,1fr)_11rem_7rem]',
  offset: 'grid-cols-[minmax(0,1fr)_11rem_7rem_7rem]',
  archive: 'grid-cols-[minmax(0,1fr)_11rem_7rem_minmax(0,16rem)]',
};

/** Search results show where each resource lives; an archive listing shows offsets. */
function extraOf(entries: Entry[]): Extra {
  if (entries.some((entry) => entry.location !== undefined)) return 'archive';
  if (entries.some((entry) => entry.offset !== undefined)) return 'offset';
  return null;
}

const headerHeight = 32;
const rowHeight = 24;
/** Lines rendered above and below the viewport, so fast scrolling does not show blanks. */
const overscan = 400;

/** How long a pause ends the name being typed to jump to. */
const typingPause = 800;

const rowId = (path: string) => `row:${path}`;

/** Folders first, archives next, then the other types alphabetically, as in the backend's sort. */
function groupByType(entries: Entry[]): Group[] {
  const groups = new Map<string, Entry[]>();
  for (const entry of entries) {
    const label = typeLabel(entry);
    const group = groups.get(label);
    if (group) group.push(entry);
    else groups.set(label, [entry]);
  }
  const leading = ['Folder', 'Rage Package File'];
  const rank = (group: Group) => {
    const index = leading.indexOf(group.label);
    return index === -1 ? leading.length : index;
  };
  return [...groups]
    .map(([label, items]) => ({ label, entries: items }))
    .sort((a, b) => rank(a) - rank(b) || a.label.localeCompare(b.label));
}

/** Lines of every group; a collapsed group keeps only its header. */
function layOut(groups: Group[], collapsed: ReadonlySet<string>): { lines: Line[]; height: number } {
  const lines: Line[] = [];
  let top = 0;
  for (const group of groups) {
    lines.push({ top, header: group });
    top += headerHeight;
    if (collapsed.has(group.label)) continue;
    for (const entry of group.entries) {
      lines.push({ top, entry });
      top += rowHeight;
    }
  }
  return { lines, height: top };
}

/** Index of the last line starting at or above `y`. */
function lineAt(lines: Line[], y: number): number {
  let low = 0;
  let high = lines.length - 1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if ((lines[middle]?.top ?? 0) <= y) low = middle;
    else high = middle - 1;
  }
  return low;
}

export function FileList({ entries, selected, onSelect, onActivate, onUp, empty, onMenu }: FileListProps) {
  const [sort, setSort] = useState<Sort | null>(null);
  const groups = useMemo(
    () => groupByType(entries).map((group) => ({ ...group, entries: sortEntries(group.entries, sort) })),
    [entries, sort],
  );
  /** Letters typed in a row to jump to a name. */
  const typed = useRef({ text: '', at: 0 });
  /** Group labels folded to their header; kept while browsing, so a type stays folded from folder to folder. */
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const { lines, height } = useMemo(() => layOut(groups, collapsed), [groups, collapsed]);
  // Keyboard order: the rows on show, so the arrows skip folded groups.
  const ordered = useMemo(() => lines.flatMap((line) => (line.entry ? [line.entry] : [])), [lines]);
  const headers = useMemo(() => lines.filter((line) => line.header !== undefined), [lines]);
  const extra = extraOf(entries);
  const columns = `grid ${extraColumns[extra ?? 'none']} items-center gap-4`;

  const scroller = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState({ top: 0, height: 0 });

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const measure = () => setViewport({ top: element.scrollTop, height: element.clientHeight });
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, []);

  // A new listing or filter starts at the top, or at the selection when one was given with it.
  useEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const line = selected ? lines.find((candidate) => candidate.entry?.path === selected) : undefined;
    element.scrollTop = line ? Math.max(line.top - element.clientHeight / 2, 0) : 0;
  }, [entries]);

  function reveal(path: string) {
    const element = scroller.current;
    const line = lines.find((candidate) => candidate.entry?.path === path);
    if (!element || !line) return;
    if (line.top < element.scrollTop) element.scrollTop = line.top;
    else if (line.top + rowHeight > element.scrollTop + element.clientHeight) {
      element.scrollTop = line.top + rowHeight - element.clientHeight;
    }
  }

  function pick(entry: Entry | undefined) {
    if (!entry) return;
    onSelect(entry.path);
    reveal(entry.path);
  }

  /** Folds or unfolds `label`; Ctrl or Cmd folds or unfolds every group. */
  function toggle(label: string, event: MouseEvent) {
    const element = scroller.current;
    const header = headers.find((line) => line.header.label === label);
    // Folding the group stuck at the top brings its header back into view.
    if (element && header && element.scrollTop > header.top) element.scrollTop = header.top;
    setCollapsed((previous) => {
      if (event.ctrlKey || event.metaKey) {
        const everyFolded = groups.every((group) => previous.has(group.label));
        return everyFolded ? new Set() : new Set(groups.map((group) => group.label));
      }
      const next = new Set(previous);
      if (next.has(label)) next.delete(label);
      else next.add(label);
      return next;
    });
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const index = ordered.findIndex((entry) => entry.path === selected);
    const page = Math.max(Math.floor(viewport.height / rowHeight) - 1, 1);
    const targets: Record<string, number> = {
      ArrowDown: index + 1,
      ArrowUp: index - 1,
      PageDown: index + page,
      PageUp: index - page,
      Home: 0,
      End: ordered.length - 1,
    };
    const target = event.altKey ? undefined : targets[event.key];
    if (target !== undefined) {
      event.preventDefault();
      pick(ordered[Math.min(Math.max(target, 0), ordered.length - 1)]);
    } else if (event.key === 'Enter') {
      const entry = ordered[index];
      if (entry) onActivate(entry);
    } else if (event.key === 'Backspace') {
      onUp();
    } else if (event.key === 'ContextMenu' || (event.key === 'F10' && event.shiftKey)) {
      const entry = ordered[index];
      const row = event.currentTarget.querySelector('[aria-selected="true"]')?.getBoundingClientRect();
      if (!entry || !row) return;
      event.preventDefault();
      onMenu(entry, row.left + 40, row.bottom);
    } else if (/^[\w.-]$/.test(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const continues = event.timeStamp - typed.current.at < typingPause;
      const text = (continues ? typed.current.text : '') + event.key.toLowerCase();
      typed.current = { text, at: event.timeStamp };
      // A longer word may still match the row one is on; a first letter moves on from it.
      const from = text.length > 1 ? Math.max(index, 0) : index + 1;
      const after = ordered.slice(from).find((entry) => entry.name.toLowerCase().startsWith(text));
      pick(after ?? ordered.find((entry) => entry.name.toLowerCase().startsWith(text)));
    }
  }

  const first = lines.length ? lineAt(lines, viewport.top - overscan) : 0;
  const last = lines.length ? lineAt(lines, viewport.top + viewport.height + overscan) : -1;
  const visible = lines.slice(first, last + 1);
  // The group the top of the view is in; its header stays pinned once the real one scrolls away.
  const current = headers.filter((line) => line.top <= viewport.top).at(-1);
  const pinned = current && viewport.top > current.top ? current.header : undefined;

  return (
    <section
      tabIndex={0}
      role="grid"
      aria-label="Items"
      aria-rowcount={entries.length}
      aria-activedescendant={selected ? rowId(selected) : undefined}
      onKeyDown={onKeyDown}
      className="flex min-w-0 flex-1 flex-col overflow-hidden focus-visible:-outline-offset-2"
    >
      <div
        role="row"
        className={`${columns} h-7 shrink-0 border-b border-border bg-card px-3 text-xs text-muted-foreground`}
      >
        <SortHeader label="Name" sortKey="name" sort={sort} onSort={setSort} />
        <span role="columnheader">Type</span>
        <SortHeader label="Size" sortKey="size" sort={sort} onSort={setSort} right />
        {extra === 'offset' && <SortHeader label="Offset" sortKey="offset" sort={sort} onSort={setSort} right />}
        {extra === 'archive' && <SortHeader label="Archive" sortKey="archive" sort={sort} onSort={setSort} />}
      </div>
      <div className="relative min-h-0 flex-1">
        {pinned && (
          <GroupHeader
            group={pinned}
            collapsed={collapsed.has(pinned.label)}
            onToggle={toggle}
            className="absolute top-0 right-2 left-0 z-10 bg-background"
          />
        )}
        <div
          ref={scroller}
          onScroll={(event) =>
            setViewport({ top: event.currentTarget.scrollTop, height: event.currentTarget.clientHeight })
          }
          className="absolute inset-0 overflow-auto"
        >
          {groups.length === 0 && <p className="px-3 py-6 text-center text-muted-foreground">{empty}</p>}
          <div className="relative" style={{ height: height + 8 }}>
            {visible.map((line) =>
              line.header ? (
                <GroupHeader
                  key={`group:${line.header.label}`}
                  group={line.header}
                  collapsed={collapsed.has(line.header.label)}
                  onToggle={toggle}
                  top={line.top}
                  className="absolute inset-x-0"
                />
              ) : (
                <Row
                  key={line.entry.path}
                  entry={line.entry}
                  top={line.top}
                  columns={columns}
                  extra={extra}
                  selected={line.entry.path === selected}
                  onSelect={onSelect}
                  onActivate={onActivate}
                  onMenu={onMenu}
                />
              ),
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

/** A column title that sorts the rows of every group: up, down, then back to the order they came in. */
function SortHeader({
  label,
  sortKey,
  sort,
  onSort,
  right = false,
}: {
  label: string;
  sortKey: SortKey;
  sort: Sort | null;
  onSort: (sort: Sort | null) => void;
  right?: boolean;
}) {
  const active = sort?.key === sortKey ? sort : null;
  // Names sort up first, numbers down first: the biggest is what one looks for.
  const first = sortKey === 'size';
  let next: Sort | null = { key: sortKey, descending: first };
  if (active) next = active.descending === first ? { key: sortKey, descending: !first } : null;
  let direction: 'ascending' | 'descending' | 'none' = 'none';
  if (active) direction = active.descending ? 'descending' : 'ascending';
  return (
    <span role="columnheader" aria-sort={direction} className={`flex ${right ? 'justify-end' : ''}`}>
      <button
        type="button"
        tabIndex={-1}
        title={`Sort by ${label.toLowerCase()}`}
        onClick={() => onSort(next)}
        className={`inline-flex items-center gap-1 hover:text-foreground ${active ? 'text-foreground' : ''}`}
      >
        {label}
        {active && (active.descending ? <ArrowDown className="size-3" /> : <ArrowUp className="size-3" />)}
      </button>
    </span>
  );
}

/** A group title: click to fold or unfold the group, Ctrl or Cmd click for every group. */
function GroupHeader({
  group,
  collapsed,
  onToggle,
  top,
  className,
}: {
  group: Group;
  collapsed: boolean;
  onToggle: (label: string, event: MouseEvent) => void;
  top?: number;
  className: string;
}) {
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-expanded={!collapsed}
      title="Click to fold or unfold; Ctrl+click for every group"
      onClick={(event) => onToggle(group.label, event)}
      style={{ top, height: headerHeight }}
      className={`${className} flex cursor-default items-end gap-1.5 px-3 pb-1 text-left font-title text-xs text-accent-solid hover:text-primary`}
    >
      <ChevronRight
        className={`mb-0.5 size-3.5 shrink-0 text-muted-foreground transition-transform ${collapsed ? '' : 'rotate-90'}`}
      />
      {group.label}
      <span className="text-muted-foreground">({group.entries.length.toLocaleString('en-US')})</span>
      <span className="mb-1.5 h-px flex-1 bg-muted" />
    </button>
  );
}

function Row({
  entry,
  top,
  columns,
  extra,
  selected,
  onSelect,
  onActivate,
  onMenu,
}: {
  entry: Entry;
  top: number;
  columns: string;
  extra: Extra;
  selected: boolean;
  onSelect: (path: string) => void;
  onActivate: (entry: Entry) => void;
  onMenu: FileListProps['onMenu'];
}) {
  // Resources the data does not name go by their offset; dimmed so named ones stand out.
  const unnamed = entry.kind === 'resource' && entry.name.startsWith('0x');
  return (
    <div
      id={rowId(entry.path)}
      role="row"
      aria-selected={selected}
      onClick={() => onSelect(entry.path)}
      onDoubleClick={() => onActivate(entry)}
      onContextMenu={(event) => {
        event.preventDefault();
        onSelect(entry.path);
        onMenu(entry, event.clientX, event.clientY);
      }}
      style={{ top, height: rowHeight }}
      className={`${columns} absolute inset-x-0 cursor-default px-3 ${
        selected ? 'row-selected' : 'hover:bg-secondary'
      }`}
    >
      <span className="flex min-w-0 items-center gap-2">
        <EntryIcon entry={entry} />
        <span className={`truncate ${unnamed ? 'font-mono text-xs text-muted-foreground' : ''}`}>{entry.name}</span>
      </span>
      <span className="truncate text-muted-foreground">{typeLabel(entry)}</span>
      <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
        {entry.kind === 'folder' ? `${entry.items ?? '?'} items` : formatSize(entry.size)}
      </span>
      {extra === 'offset' && (
        <span className="text-right font-mono text-xs text-muted-foreground tabular-nums">
          {entry.offset === undefined ? '' : formatOffset(entry.offset)}
        </span>
      )}
      {extra === 'archive' && <span className="truncate text-muted-foreground">{entry.location}</span>}
    </div>
  );
}
