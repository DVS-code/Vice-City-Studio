import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type WeatherKey, weatherAt, weatherLabel } from './weather.ts';

const key = (hour: number, fog: number, eased = false): WeatherKey => ({
  hour,
  eased,
  light: [1, 1, 1],
  lightStrength: 1,
  sun: [1, 1, 1],
  sunStrength: 1,
  sky: [1, 1, 1],
  ambient: [1, 1, 1],
  ambientStrength: 0.3,
  haze: 1,
  fog,
});

test('a weather goes from key to key', () => {
  const weather = { name: 'x', clouds: null, keys: [key(0, 0), key(4, 4), key(22, 10)] };
  assert.equal(weatherAt(weather, 0)?.fog, 0);
  assert.equal(weatherAt(weather, 1)?.fog, 1);
  assert.equal(weatherAt(weather, 13)?.fog, 7);
  // The night goes over midnight, back to the first key.
  assert.equal(weatherAt(weather, 23)?.fog, 5);
  assert.equal(weatherAt(weather, 24)?.fog, 0);
  assert.equal(weatherAt(weather, -1)?.fog, 5);
});

test('an eased key leaves slowly', () => {
  const weather = { name: 'x', clouds: null, keys: [key(0, 0, true), key(4, 8), key(22, 8)] };
  const early = weatherAt(weather, 1)?.fog ?? 9;
  assert.ok(early > 0 && early < 0.5);
  assert.equal(weatherAt(weather, 2)?.fog, 4);
});

test('a weather of one key never changes, one of none is none', () => {
  assert.equal(weatherAt({ name: 'x', clouds: null, keys: [key(6, 3)] }, 12)?.fog, 3);
  assert.equal(weatherAt({ name: 'x', clouds: null, keys: [] }, 12), null);
});

test('names read as words', () => {
  assert.equal(weatherLabel('CLOUDSCAPE_THIN'), 'Cloudscape thin');
});
