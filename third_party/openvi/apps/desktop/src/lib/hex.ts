/** Bytes of a row. */
export const ROW = 16;

/** Tallest a scrolled element may be: browsers stop laying out correctly past a few tens of millions of pixels. */
const TALLEST = 8_000_000;

/** How rows map to a scroll bar: one to one, or squeezed when the file has more rows than a page can be tall. */
export type Scroll = { height: number; rows: number; visible: number; rowHeight: number };

export function scrollOf(size: number, viewHeight: number, rowHeight: number): Scroll {
  const rows = Math.max(Math.ceil(size / ROW), 1);
  const visible = Math.max(Math.floor(viewHeight / rowHeight), 1);
  return { height: Math.min(rows * rowHeight, TALLEST), rows, visible, rowHeight };
}

/** The first row shown when the scroll bar stands at `top`. */
export function rowAt(scroll: Scroll, top: number, viewHeight: number): number {
  const last = Math.max(scroll.rows - scroll.visible, 0);
  const range = scroll.height - viewHeight;
  if (range <= 0) return 0;
  return Math.min(Math.round((top / range) * last), last);
}

/** Where the scroll bar stands when `row` is the first shown. */
export function topOf(scroll: Scroll, row: number, viewHeight: number): number {
  const last = Math.max(scroll.rows - scroll.visible, 0);
  const range = Math.max(scroll.height - viewHeight, 0);
  return last === 0 ? 0 : (Math.min(row, last) / last) * range;
}

/** Printable ASCII as itself, anything else as a dot. */
export function ascii(byte: number): string {
  return byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : '·';
}

/**
 * What a search box holds, as bytes: hex pairs (`4b 42 32`, `0x4b4232`) or text. Null when it is empty; text that
 * looks like hex pairs is taken as text when quoted.
 */
export function needleOf(text: string): number[] | null {
  const typed = text.trim();
  if (!typed) return null;
  const quoted = /^"(.*)"$/.exec(typed)?.[1];
  if (quoted !== undefined) return quoted ? [...new TextEncoder().encode(quoted)] : null;
  const hex = typed.replace(/^0x/i, '').replaceAll(/\s+/g, '');
  const spaced = /^([0-9a-f]{2}\s+)+[0-9a-f]{2}$/i.test(typed) || /^0x/i.test(typed);
  if (spaced && hex.length % 2 === 0 && /^[0-9a-f]+$/i.test(hex)) {
    return (hex.match(/../g) ?? []).map((pair) => Number.parseInt(pair, 16));
  }
  return [...new TextEncoder().encode(typed)];
}

/** An offset typed in hex (`1a0`, `0x1a0`) or decimal with a leading `#` (`#416`); null when it is not one. */
export function offsetOf(text: string): number | null {
  const typed = text.trim();
  const decimal = /^#(\d+)$/.exec(typed)?.[1];
  if (decimal !== undefined) return Number(decimal);
  const hex = /^(?:0x)?([0-9a-f]+)$/i.exec(typed)?.[1];
  return hex === undefined ? null : Number.parseInt(hex, 16);
}

/** What the bytes at a position read as, little-endian as the game stores numbers. */
export function inspect(bytes: Uint8Array): [string, string][] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const has = (count: number) => bytes.byteLength >= count;
  const hex = (value: bigint | number, digits: number) => value.toString(16).padStart(digits, '0');
  const rows: [string, string][] = [];
  if (has(1)) rows.push(['u8 / i8', `${view.getUint8(0)} / ${view.getInt8(0)}`]);
  if (has(2)) rows.push(['u16 / i16', `${view.getUint16(0, true)} / ${view.getInt16(0, true)}`]);
  if (has(4)) {
    rows.push(
      ['u32', String(view.getUint32(0, true))],
      ['i32', String(view.getInt32(0, true))],
      ['Hash', hex(view.getUint32(0, true), 8)],
      ['f32', String(Math.fround(view.getFloat32(0, true)))],
    );
  }
  if (has(8)) {
    rows.push(
      ['u64', String(view.getBigUint64(0, true))],
      ['u64 hex', hex(view.getBigUint64(0, true), 16)],
      ['f64', String(view.getFloat64(0, true))],
    );
  }
  if (has(12)) {
    rows.push(['vec3', [0, 4, 8].map((at) => view.getFloat32(at, true).toPrecision(6)).join(', ')]);
  }
  return rows;
}
