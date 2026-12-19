import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  begin,
  bySlot,
  type Candidate,
  changeCount,
  changeOf,
  edit,
  type Finish,
  hairChange,
  hairSlots,
  outfitOf,
  type Piece,
  plain,
  presetOf,
  readPreset,
  recolour,
  redo,
  refinish,
  reshape,
  restyle,
  shuffle,
  slotsOf,
  swap,
  takeOff,
  undo,
  variantsOf,
  type Wardrobe,
  wearPreset,
  wornCounts,
} from './outfitState.ts';

const red: Finish = { ...plain, tint: { palette: '0000abcd', rows: [3, 255, 255] } };

function piece(slot: string, offset: number, finish: Finish = plain): Piece {
  return { slot, offset, name: `${slot}_${offset}`, label: slot, finish, colour: null };
}

function dressed(id: string, pieces: Piece[]) {
  return { id, label: id, bodyShape: null, pieces, hair: [], strands: 0, unresolved: 0 };
}

const wardrobe: Wardrobe = {
  fit: 'fr1',
  note: null,
  outfits: [
    dressed('a', [piece('top', 1), piece('feet', 2, red)]),
    dressed('b', [piece('top', 1, red)]),
    dressed('c', [piece('top', 1, red)]),
  ],
};
const start = outfitOf(wardrobe.outfits[0] ?? dressed('', []));
const boots: Candidate = { slot: 'feet', offset: 9, name: 'boots_fr1', label: 'boots', owner: null };

test('slots go from head to feet, accessories last', () => {
  assert.deepEqual(['hat', 'feet', 'top 2', 'head', 'top'].sort(bySlot), ['head', 'top', 'top 2', 'feet', 'hat']);
});

test('changes are told slot by slot', () => {
  const swapped = swap(start, 'feet', boots, wardrobe);
  assert.equal(changeOf('feet', swapped, start), 'swapped');
  assert.equal(changeOf('top', refinish(start, 'top', red), start), 'refinished');
  assert.equal(changeOf('top', takeOff(start, 'top'), start), 'removed');
  assert.equal(changeOf('hat', swap(start, 'hat', boots, wardrobe), start), 'added');
  assert.deepEqual(slotsOf(takeOff(start, 'top'), start), ['top', 'feet']);
  assert.equal(changeCount(reshape(swapped, 'gcweightbelly', 0.4), start), 2);
  assert.equal(changeCount(reshape(reshape(start, 'x', 1), 'x', 0), start), 0);
});

test('variants are the finishes of a drawable, the commonest first', () => {
  assert.deepEqual(variantsOf(wardrobe, 1), [red, plain]);
  assert.equal(wornCounts(wardrobe).get(1), 3);
  // A piece swapped in wears the finish the game gives it most.
  const top: Candidate = { slot: 'top', offset: 1, name: 'top_1', label: 'top', owner: null };
  assert.deepEqual(swap(start, 'top', top, wardrobe).pieces['top']?.finish, red);
});

test('edits go back and forth', () => {
  let edits = begin(start);
  edits = edit(edits, takeOff(start, 'top'));
  edits = edit(edits, swap(edits.now, 'feet', boots, wardrobe));
  assert.equal(undo(edits).now.pieces['feet']?.offset, 2);
  assert.equal(redo(undo(edits)).now.pieces['feet']?.offset, 9);
  assert.equal(undo(undo(undo(edits))).now, start);
  assert.equal(edit(edits, edits.now), edits);
  // A new edit drops what was ahead; a merged one adds no step.
  assert.equal(edit(undo(edits), start).future.length, 0);
  assert.equal(edit(edits, reshape(edits.now, 'x', 1), true).past.length, edits.past.length);
});

test('a preset reads back, by name', () => {
  const outfit = reshape(swap(start, 'feet', boots, wardrobe), 'gcweightbelly', 0.5);
  const preset = readPreset(JSON.stringify(presetOf('someone', 'fr1', outfit)));
  const worn = wearPreset(preset, wardrobe, [boots]);
  assert.deepEqual(worn.missing, []);
  assert.equal(worn.outfit.pieces['feet']?.offset, 9);
  assert.equal(worn.outfit.body['gcweightbelly'], 0.5);
  assert.deepEqual(wearPreset(preset, wardrobe, []).missing, ['boots_fr1']);
});

test('a bad preset says what is wrong, a damaged one loses only what is', () => {
  assert.throws(() => readPreset('{'), /not JSON/);
  assert.throws(() => readPreset('{}'), /not an outfit preset/);
  assert.throws(() => readPreset('{"kind":"openvi.outfit","version":2}'), /newer version/);
  const text = JSON.stringify({
    kind: 'openvi.outfit',
    version: 1,
    character: 'x',
    pieces: [
      { slot: 'top', name: 'a', finish: { tint: { palette: 'zz', rows: [1, 2, 3] }, colours: [[1, 2, 999]] } },
      4,
    ],
    body: { a: 7, b: 'no' },
  });
  const preset = readPreset(text);
  assert.equal(preset.pieces.length, 1);
  assert.equal(preset.pieces[0]?.finish.tint, null);
  assert.deepEqual(preset.pieces[0]?.finish.colours, [null]);
  assert.deepEqual(preset.body, { a: 1 });
});

test('hair is worn, coloured, taken off and kept in presets', () => {
  let outfit = restyle(start, 'hair', 'hairlob_fr1_018');
  assert.equal(hairChange('hair', outfit, start), 'added');
  outfit = recolour(outfit, 'hair', { preset: '0000abcd', colour: null });
  const other = restyle(outfit, 'hair', 'hairbob_fr1_001');
  // Another style keeps the colour.
  assert.equal(other.hair['hair']?.preset, '0000abcd');
  assert.equal(hairChange('hair', other, outfit), 'swapped');
  assert.equal(hairChange('hair', recolour(outfit, 'hair', { preset: null, colour: [1, 2, 3] }), outfit), 'refinished');
  assert.equal(hairChange('hair', restyle(outfit, 'hair', null), outfit), 'removed');
  assert.deepEqual(hairSlots(outfit, start), ['hair', 'brows', 'lashes', 'beard']);
  const preset = readPreset(JSON.stringify(presetOf('someone', 'fr1', other)));
  assert.deepEqual(wearPreset(preset, wardrobe, []).outfit.hair, other.hair);
});

test('shuffling changes clothes, not the body', () => {
  const head = { ...start, pieces: { ...start.pieces, head: piece('head', 5) } };
  const other: Candidate = { slot: 'head', offset: 6, name: 'h', label: 'h', owner: null };
  const next = shuffle(head, [boots, other], wardrobe, () => 0);
  assert.equal(next.pieces['feet']?.offset, 9);
  assert.equal(next.pieces['head']?.offset, 5);
});
