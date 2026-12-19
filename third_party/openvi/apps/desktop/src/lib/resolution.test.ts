import assert from 'node:assert/strict';
import { test } from 'node:test';

import { nextShare } from './resolution.ts';

test('moving slowly lowers the resolution, down to a floor', () => {
  assert.equal(nextShare(1, 30, true), 0.85);
  let share = 1;
  for (let second = 0; second < 20; second++) share = nextShare(share, 10, true);
  assert.equal(share, 0.55);
});

test('standing still or being quick brings it back', () => {
  assert.equal(nextShare(0.55, 20, false), 1);
  assert.ok(nextShare(0.55, 100, true) > 0.55);
  assert.equal(nextShare(0.95, 100, true), 1);
  assert.equal(nextShare(0.8, 60, true), 0.8);
});
