import assert from 'node:assert/strict';
import { test } from 'node:test';

import { placeText, readPlace } from './savedPlaces.ts';

test('a place reads back from its text', () => {
  const text = placeText({ x: 10, y: -20.26, z: 3, yaw: 1.5, pitch: -0.25 });
  assert.equal(text, '10.0, -20.3, 3.0, 1.500, -0.250');
  assert.deepEqual(readPlace(text), { x: 10, y: -20.3, z: 3, yaw: 1.5, pitch: -0.25 });
});

test('two or three numbers are a place too, anything else is not', () => {
  assert.equal(readPlace('100; 200')?.y, 200);
  assert.equal(readPlace('1 2 3')?.z, 3);
  assert.equal(readPlace('1'), null);
  assert.equal(readPlace('1, abc'), null);
  assert.equal(readPlace('1,2,3,4,5,6'), null);
});
