import assert from 'node:assert/strict';
import { test } from 'node:test';

import { countModels, findModels, groundNear, placementsOf } from './worldFind.ts';

const names = ['prop_bench_01', 'prop_bench_01_worn', 'lamp', 'bench_unused'];
const models = new Uint32Array([0, 2, 1, 0, 2]);
const positions = new Float32Array([0, 0, 1, 10, 0, 2, 20, 0, 3, 100, 0, 4, 5, 0, 5]);

test('models are found by the words of their name, when they stand somewhere', () => {
  const counts = countModels(models, names.length);
  assert.deepEqual(findModels(names, counts, 'Bench prop', 10), [
    { index: 0, name: 'prop_bench_01', count: 2 },
    { index: 1, name: 'prop_bench_01_worn', count: 1 },
  ]);
  assert.equal(findModels(names, counts, 'bench', 1).length, 1);
  assert.deepEqual(findModels(names, counts, '  ', 10), []);
});

test('the ground is the middle of what stands around', () => {
  assert.equal(groundNear(positions, 0, 0), 3);
  assert.equal(groundNear(positions, 5000, 0), 0);
});

test('placements come nearest first', () => {
  assert.deepEqual(placementsOf(positions, models, 0, { x: 90, y: 0 }), [
    { x: 100, y: 0, z: 4 },
    { x: 0, y: 0, z: 1 },
  ]);
  assert.deepEqual(placementsOf(positions, models, 3, { x: 0, y: 0 }), []);
});
