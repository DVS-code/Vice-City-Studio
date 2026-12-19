import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ascii, inspect, needleOf, offsetOf, rowAt, scrollOf, topOf } from './hex.ts';

test('a small file scrolls row by row, a huge one is squeezed but reaches its end', () => {
  const small = scrollOf(16 * 100, 200, 20);
  assert.equal(small.height, 2000);
  assert.equal(rowAt(small, 1800, 200), 90);
  const huge = scrollOf(76e9, 200, 20);
  assert.equal(huge.height, 8_000_000);
  assert.equal(rowAt(huge, huge.height - 200, 200), huge.rows - huge.visible);
  const middle = Math.round(huge.rows / 2);
  assert.ok(Math.abs(rowAt(huge, topOf(huge, middle, 200), 200) - middle) <= 1);
});

test('searches are text, hex pairs or quoted text', () => {
  assert.deepEqual(needleOf('4b 42 32'), [0x4b, 0x42, 0x32]);
  assert.deepEqual(needleOf('0x4b42'), [0x4b, 0x42]);
  assert.deepEqual(needleOf('"4b 42"'), [...new TextEncoder().encode('4b 42')]);
  assert.deepEqual(needleOf('car'), [0x63, 0x61, 0x72]);
  assert.equal(needleOf('  '), null);
});

test('offsets are hex, or decimal after #', () => {
  assert.equal(offsetOf('0x1A0'), 0x1a0);
  assert.equal(offsetOf('1a0'), 0x1a0);
  assert.equal(offsetOf('#416'), 416);
  assert.equal(offsetOf('xyz'), null);
});

test('bytes read as little-endian numbers', () => {
  const rows = new Map(inspect(new Uint8Array([0x42, 0x94, 0x2e, 0xca, 0, 0, 0x80, 0x3f])));
  assert.equal(rows.get('Hash'), 'ca2e9442');
  assert.equal(rows.get('u8 / i8'), '66 / 66');
  assert.equal(rows.get('vec3'), undefined);
  assert.equal(ascii(0), '·');
  assert.equal(ascii(0x41), 'A');
});
