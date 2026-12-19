import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type Cast, EYE, walk, type Walker } from './walk.ts';

/** A flat floor at `height`, and a wall at x = `wall` when given. */
const world =
  (height: number, wall: number | null = null): Cast =>
  (from, direction, far) => {
    if (direction[1] === -1) {
      const distance = from[1] - height;
      return distance >= 0 && distance <= far ? distance : null;
    }
    if (wall === null || direction[0] <= 0) return null;
    const distance = (wall - from[0]) / direction[0];
    return distance >= 0 && distance <= far ? distance : null;
  };

const at = (x: number, y: number): Walker => ({ x, y, z: 0, vy: 0 });

test('one walks on the ground, up a step, and stays at eye height', () => {
  assert.deepEqual(walk(at(0, EYE), 1, 0, 0.1, world(0)), { x: 1, y: EYE, z: 0, vy: 0 });
  assert.equal(walk(at(0, EYE), 1, 0, 0.1, world(0.4)).y, 0.4 + EYE);
});

test('walls stop and let one slide', () => {
  const stopped = walk(at(0, EYE), 2, 0, 0.1, world(0, 1));
  assert.equal(stopped.x, 0);
  const slid = walk(at(0, EYE), 2, 3, 0.1, world(0, 1));
  assert.deepEqual([slid.x, slid.z], [0, 3]);
});

test('past an edge one falls, and lands', () => {
  let walker = at(0, 10 + EYE);
  walker = walk(walker, 0, 0, 0.1, world(0));
  assert.ok(walker.y < 10 + EYE && walker.vy < 0);
  for (let frame = 0; frame < 100; frame++) walker = walk(walker, 0, 0, 0.05, world(0));
  assert.equal(walker.y, EYE);
  assert.equal(walker.vy, 0);
});

test('without ground one stays', () => {
  assert.equal(walk(at(0, 50), 1, 0, 0.1, () => null).y, 50);
});
