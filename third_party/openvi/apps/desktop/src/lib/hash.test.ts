import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatHash, joaat, parseHash } from './hash.ts';

test('joaat matches the published values of the algorithm', () => {
  assert.equal(formatHash(joaat('')), '00000000');
  assert.equal(formatHash(joaat('a')), 'ca2e9442');
  assert.equal(formatHash(joaat('The quick brown fox jumps over the lazy dog', true)), '519e91f5');
});

test('names are hashed in lower case unless exact', () => {
  assert.equal(joaat('ADDER'), joaat('adder'));
  assert.notEqual(joaat('ADDER', true), joaat('adder', true));
});

test('hashes are read in hex and decimal, signed or not', () => {
  const hash = 0xca2e9442;
  assert.equal(parseHash('0xCA2E9442'), hash);
  assert.equal(parseHash('ca2e9442'), hash);
  assert.equal(parseHash(String(hash)), hash);
  assert.equal(parseHash(String(hash | 0)), hash);
  assert.equal(parseHash('prop_bench_01'), null);
  assert.equal(parseHash('9999999999'), null);
});
