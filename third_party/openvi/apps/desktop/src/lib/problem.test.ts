import assert from 'node:assert/strict';
import { test } from 'node:test';

import { explain } from './problem.ts';

test('a missing archive is named', () => {
  assert.match(explain('reading C:\\game\\packs.rpf: cannot find the file (os error 2)') ?? '', /needs packs\.rpf/);
});

test('a full disk, a locked file and damaged data are told apart', () => {
  assert.match(explain('There is not enough space (os error 112)') ?? '', /disk is full/);
  assert.match(explain('Access is denied. (os error 5)') ?? '', /refused access/);
  assert.match(explain('failed to fill whole buffer') ?? '', /still be downloading/);
});

test('an unknown failure is left as it is', () => {
  assert.equal(explain('something odd'), null);
});
