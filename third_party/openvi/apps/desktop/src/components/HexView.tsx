import { type KeyboardEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';

import { bytesFind, bytesRead, bytesSize, type HashName, hashNames } from '../lib/bytes';
import { formatSize } from '../lib/format';
import { ascii, inspect, needleOf, offsetOf, ROW, rowAt, scrollOf, topOf } from '../lib/hex';
import { ErrorPanel } from './ErrorPanel';
import { PreviewSection, Properties, useSettled } from './preview';
import { CodeSkeleton } from './skeleton';

const rowHeight = 20;

/** Bytes fetched at a time. */
const CHUNK = 64 * 1024;

const hex = (value: number, digits: number) => value.toString(16).toUpperCase().padStart(digits, '0');

/**
 * The bytes of a file or an inflated resource, sixteen a row, fetched as they come into view; the byte one is on reads
 * as numbers, and as a hash with the names known for it.
 */
export function HexView({ root, path }: { root: string; path: string }) {
  const [size, setSize] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [chunks, setChunks] = useState<ReadonlyMap<number, Uint8Array>>(new Map());
  const asked = useRef(new Set<number>());
  const host = useRef<HTMLDivElement>(null);
  const [viewHeight, setViewHeight] = useState(0);
  const [first, setFirst] = useState(0);
  /** The byte the inspector reads from, and the last one selected with Shift. */
  const [cursor, setCursor] = useState(0);
  const [end, setEnd] = useState(0);
  const [query, setQuery] = useState('');
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    setSize(null);
    setError(null);
    setChunks(new Map());
    asked.current = new Set();
    setFirst(0);
    setCursor(0);
    setEnd(0);
    setMessage(null);
    bytesSize(root, path).then(
      (value) => current && setSize(value),
      (failure: unknown) => current && setError(String(failure)),
    );
    return () => {
      current = false;
    };
  }, [root, path]);

  const ready = size !== null;
  useLayoutEffect(() => {
    const element = host.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setViewHeight(element.clientHeight));
    observer.observe(element);
    setViewHeight(element.clientHeight);
    return () => observer.disconnect();
  }, [ready]);

  const scroll = useMemo(() => scrollOf(size ?? 0, viewHeight, rowHeight), [size, viewHeight]);
  const rows = Math.min(scroll.visible + 1, scroll.rows - first);

  // Fetch what is on show, and a chunk each side.
  const wanted = useRef('');
  wanted.current = `${root}:${path}`;
  useEffect(() => {
    if (size === null) return;
    const request = `${root}:${path}`;
    const from = Math.max(Math.floor((first * ROW) / CHUNK) - 1, 0);
    const to = Math.floor(((first + scroll.visible + 1) * ROW) / CHUNK) + 1;
    for (let chunk = from; chunk <= to && chunk * CHUNK < size; chunk++) {
      if (asked.current.has(chunk)) continue;
      asked.current.add(chunk);
      bytesRead(root, path, chunk * CHUNK, CHUNK).then(
        (bytes) => {
          // Another file was opened meanwhile.
          if (wanted.current !== request) return;
          setChunks((previous) => {
            // A long scroll does not keep every chunk it went through.
            const kept = [...previous].filter(([index]) => Math.abs(index - chunk) < 32);
            for (const [index] of previous) if (Math.abs(index - chunk) >= 32) asked.current.delete(index);
            return new Map([...kept, [chunk, bytes]]);
          });
        },
        (failure: unknown) => wanted.current === request && setError(String(failure)),
      );
    }
  }, [root, path, size, first, scroll.visible]);

  const byteAt = (offset: number) => chunks.get(Math.floor(offset / CHUNK))?.[offset % CHUNK];
  const around = useMemo(() => {
    const bytes: number[] = [];
    for (let i = 0; i < ROW; i++) {
      const byte = byteAt(cursor + i);
      if (byte === undefined) break;
      bytes.push(byte);
    }
    return new Uint8Array(bytes);
  }, [chunks, cursor]);
  const values = useMemo(() => inspect(around), [around]);
  const hash = around.length >= 4 ? new DataView(around.buffer).getUint32(0, true) : null;
  const names = useSettled<HashName[]>(
    `${path}:${hash ?? ''}`,
    hash !== null && hash > 0xffff ? () => hashNames(root, hash) : null,
    400,
  );

  function scrollTo(row: number) {
    const target = Math.min(Math.max(row, 0), Math.max(scroll.rows - scroll.visible, 0));
    setFirst(target);
    if (host.current) host.current.scrollTop = topOf(scroll, target, viewHeight);
  }

  function moveTo(offset: number, extend = false) {
    if (size === null || size === 0) return;
    const target = Math.min(Math.max(offset, 0), size - 1);
    setEnd(target);
    if (!extend) setCursor(target);
    const row = Math.floor(target / ROW);
    if (row < first) scrollTo(row);
    else if (row >= first + scroll.visible) scrollTo(row - scroll.visible + 1);
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const steps: Record<string, number> = {
      ArrowRight: 1,
      ArrowLeft: -1,
      ArrowDown: ROW,
      ArrowUp: -ROW,
      PageDown: scroll.visible * ROW,
      PageUp: -scroll.visible * ROW,
    };
    const step = event.altKey ? undefined : steps[event.key];
    if (step !== undefined) moveTo(end + step, event.shiftKey);
    else if (event.key === 'Home') moveTo(event.ctrlKey ? 0 : end - (end % ROW), event.shiftKey);
    else if (event.key === 'End') {
      moveTo(event.ctrlKey ? (size ?? 1) - 1 : end - (end % ROW) + ROW - 1, event.shiftKey);
    } else return;
    event.preventDefault();
  }

  async function search() {
    const needle = needleOf(query);
    if (!needle || size === null) return;
    setMessage('Searching…');
    try {
      // From after where one is, then from the start.
      const found = (await bytesFind(root, path, needle, cursor + 1)) ?? (await bytesFind(root, path, needle, 0));
      if (found === null) {
        setMessage('Not found');
        return;
      }
      setMessage(found <= cursor ? 'Found, from the start again' : null);
      moveTo(found);
      setCursor(found);
      setEnd(found + needle.length - 1);
    } catch (failure) {
      setMessage(String(failure));
    }
  }

  if (error !== null) return <ErrorPanel title="These bytes cannot be read" error={error} />;
  if (size === null) {
    return (
      <div className="relative min-h-0 flex-1">
        <CodeSkeleton />
      </div>
    );
  }

  const from = Math.min(cursor, end);
  const to = Math.max(cursor, end);
  const digits = Math.max(size.toString(16).length, 8);
  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-8 shrink-0 items-center gap-2 border-b border-border px-3 text-xs text-muted-foreground">
          <span className="font-mono">{formatSize(size)}</span>
          <input
            aria-label="Go to offset"
            placeholder="Go to offset"
            title="Hex, or decimal after #; Enter goes there"
            spellCheck={false}
            onKeyDown={(event) => {
              if (event.key !== 'Enter') return;
              const offset = offsetOf(event.currentTarget.value);
              if (offset === null || offset >= size) setMessage('No such offset');
              else {
                setMessage(null);
                moveTo(offset);
                scrollTo(Math.floor(offset / ROW));
              }
            }}
            className="h-6 w-32 rounded-sm border border-border bg-background px-2 font-mono text-foreground"
          />
          <input
            aria-label="Find text or bytes"
            placeholder='Find text, 4B 42 32 or "text"'
            title="Enter finds the next one"
            spellCheck={false}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void search();
            }}
            className="h-6 w-60 rounded-sm border border-border bg-background px-2 font-mono text-foreground"
          />
          {message && (
            <output className="truncate" title={message}>
              {message}
            </output>
          )}
        </div>
        <div
          tabIndex={0}
          role="application"
          aria-label="Bytes"
          onKeyDown={onKeyDown}
          onWheel={(event) => {
            // The rows sit over the scroll bar's own page (squeezed for a big file): the wheel moves by rows.
            if (event.deltaY !== 0) scrollTo(first + Math.sign(event.deltaY) * 3);
          }}
          className="relative min-h-0 flex-1 overflow-hidden focus-visible:-outline-offset-2"
        >
          <div
            ref={host}
            tabIndex={-1}
            onScroll={(event) => {
              const { scrollTop } = event.currentTarget;
              if (Math.abs(topOf(scroll, first, viewHeight) - scrollTop) > 1)
                setFirst(rowAt(scroll, scrollTop, viewHeight));
            }}
            className="absolute inset-0 overflow-x-hidden overflow-y-scroll"
          >
            <div style={{ height: scroll.height }} />
          </div>
          <div className="absolute inset-y-0 right-4 left-0 overflow-hidden font-mono text-xs">
            <div>
              {Array.from({ length: rows }, (_, index) => {
                const start = (first + index) * ROW;
                return (
                  <div key={start} className="flex items-center whitespace-pre" style={{ height: rowHeight }}>
                    <span className="pr-4 pl-3 text-muted-foreground">{hex(start, digits)}</span>
                    {Array.from({ length: ROW }, (_item, column) => {
                      const offset = start + column;
                      if (offset >= size) {
                        return <span key={column} className={`w-[3ch] ${column === 8 ? 'ml-[1ch]' : ''}`} />;
                      }
                      const byte = byteAt(offset);
                      const inside = offset >= from && offset <= to;
                      return (
                        <span
                          key={column}
                          onMouseDown={(event) => moveTo(offset, event.shiftKey)}
                          onMouseEnter={(event) => event.buttons === 1 && moveTo(offset, true)}
                          className={`w-[3ch] cursor-default text-center ${column === 8 ? 'ml-[1ch]' : ''} ${
                            byte === 0 ? 'text-input' : 'text-foreground'
                          } ${inside ? 'bg-primary/25' : ''}`}
                        >
                          {byte === undefined ? '··' : hex(byte, 2)}
                        </span>
                      );
                    })}
                    <span className="pl-4">
                      {Array.from({ length: ROW }, (_item, column) => {
                        const offset = start + column;
                        const byte = offset < size ? byteAt(offset) : undefined;
                        return (
                          <span
                            key={column}
                            className={`${offset >= from && offset <= to && offset < size ? 'bg-primary/25' : ''} ${
                              byte !== undefined && byte >= 0x20 && byte < 0x7f ? 'text-foreground' : 'text-input'
                            }`}
                          >
                            {byte === undefined ? ' ' : ascii(byte)}
                          </span>
                        );
                      })}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>
      <aside aria-label="Value at the cursor" className="w-72 shrink-0 overflow-auto border-l border-border bg-card">
        <PreviewSection title={`At 0x${hex(cursor, digits)}`}>
          <Properties rows={values.map(([label, value]) => [label, value, true])} />
          {to > from && (
            <p className="mt-2 text-muted-foreground">{(to - from + 1).toLocaleString('en-US')} bytes selected</p>
          )}
        </PreviewSection>
        <PreviewSection title="Name of this hash">
          {names.state === 'loading' && <p className="text-muted-foreground">Looking it up…</p>}
          {names.state === 'failed' && <p className="text-muted-foreground">{names.error}</p>}
          {names.state === 'idle' && <p className="text-muted-foreground">Too small to be a hash.</p>}
          {names.state === 'ready' && names.value.length === 0 && (
            <p className="text-muted-foreground">No known name.</p>
          )}
          {names.state === 'ready' && names.value.length > 0 && (
            <Properties rows={names.value.slice(0, 8).map((item) => [item.source, item.name, true])} />
          )}
        </PreviewSection>
      </aside>
    </div>
  );
}
