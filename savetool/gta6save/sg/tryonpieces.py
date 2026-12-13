# Save Garage - Copyright (C) 2026 NotHGM - GNU GPL v3 with the additional terms in NOTICE; see LICENSE.
# Copied into gta6save.sg from Save Garage 1.56.2 (through After Hours Save Lab's source) by tools/vendor_sg.py:
# the only change is that imports of the other engine modules are package-relative.
"""Other characters' costume pieces the Outfit editor offers Lucia and Jason to try on (1.54.0, experimental, not tested
on a PS5). Data only, written by hand; nothing here reads or writes a save.

WHAT THESE ARE
  Garments whose model is made for Jason's body (mr1) or Lucia's (fr1), that only other characters wear in the game: the
  mascot costume's other colours and heads, animal masks, a mermaid tail, the firefighter's turnout gear, a maid's dress
  and more. None is in the game's item database (gamewardrobeitems.GAME_ITEMS) or in a player's wardrobe, so none is a
  catalogue item: nothing ever adds one to a wardrobe, and the bulk adds never see them. They are display data for the
  Outfit editor's picker, exactly like the Costume Bondage suit c98f25b5 of 1.53.1 (items.TRY_ON): an outfit holding one
  is written only through the outfit's "Allow pieces the game hasn't given" (outfiteditor.py, allowUnwritten), and on
  the other character it is refused as not_compatible (the model is made for one body).

WHERE THE FACTS COME FROM
  * Item ids, colour words and colours (the first colour of the kit's garment preset): GTA VI Explorer (six.mics.dev),
    whose clothes data lists every kit of a garment model and whether it is in Jason's or Lucia's own wardrobe; every
    piece here is listed for other characters only. Who wears a piece: the same site's "worn by" data.
  * Internal names: where 'internal' is set, joaat(internal) is the item id (garment_<model>_<set>_<colour>, the
    pattern of the mascot costume's own pieces, e.g. garment_costumeanimal_mr1_004_003_006 = 6df7e091); the names were
    tried against the ids of the same model only. The drawables are in NotHGM/gta6-hash-database and the game's files.
  * What a piece is: the site's renders of the model (a few models have no texture there, so the colour is left out
    where the data gives none).
  The game drops ids from other characters' wardrobes, so a piece may not stay on. A mascot costume's head came off even
  from a car trunk (Discord, 6 Dec 2026): the mascot heads get no trunk tip ('trunk' False); the other masks get the
  tip any mask gets (outfits.trunk_piece).

BAGS (after 1.54.0; the waist bags were removed after the owner's PS5 test, 8 Dec 2026; docs/outfit-notes.md "Bags" has
the whole survey)
  The waist bags (beltattachmentfannypack) are no longer offered: the owner's PS5 (8 Dec 2026) found a waist bag added
  by a save edit does not appear on the character in game. Only the scuba air tank colours stay. The text below still
  describes the whole bag survey for the record.
  The only bags the game has as clothes for Jason's and Lucia's bodies are waist bags (beltattachmentfannypack, at the
  belt) and the scuba air tank (backpacktank, the kit slot the game's character customiser calls "Bag"). The backpack,
  duffle, tote and military bag models of the two bodies (backpackcasual, backpackhiking, backpacksling,
  backpacksports, backpackdrawstring, bagduffle, strapduffle, bagclipmilitary) have no item id anywhere: not in the
  item database, not in any wardrobe or outfit of the game's ped data, not in GTA VI Explorer's item table, not in any
  save. An outfit names items, so nothing can put those on. The bags the player carries in the game are inventory
  containers drawn as props (the item database's Backpack 2ee67ffc is prop_am_con_bag_player_rucksack_01a, its Tote Bag
  prop_am_con_bag_player_tote_01a), not clothes.
  Here: other characters' waist bags made for each body (Donnie and Zach wear Jason's model 000, Donnie his model 002;
  Lucia's three models are worn by passers-by), and the air tank's other colours (Jason's own tank d28a15ab and Lucia's
  1f0413a1 are the game's: every game-written save holds them in two of the game's own outfit slots, 1d58649e and
  687cb981, and they are already in the picker). One kit per colour the item table gives, all kits made by the game for
  other characters ('c' kits, none in Jason's or Lucia's wardrobe), all worn in BASE in the game's ped variations. They
  hold nothing: a garment is no inventory item (none of these is in the item database), so wearing one is for looks
  only, whatever it is. The tanks get the car trunk tip, as the game's tank does (outfits.TRUNK_KINDS).

MASKS (1.55.0; the neck gaiters were removed after the owner's PS5 test, 8 Dec 2026; docs/outfit-notes.md "Masks" has
the survey)
  The neck gaiters (wrapneckgaiter, worn by cartel characters) are no longer offered: the owner's PS5 (8 Dec 2026) found
  the colour variants do not stay on, and every gaiter row was a colour variant (there is no plain, colourless gaiter for
  the model), so the whole set was removed. The game's own shop Neck Gaiter items are unaffected.
  The owner's PS5 (7 Dec 2026): masks stay on when the outfit is worn from the car trunk (Saved Outfits takes them off,
  outfits.py). Two groups, all at 'hats' > 'masks' (the picker's Hats & masks > Masks) with the trunk tip (MASK_TIP):
  * The masks the owner's PS5 dropped from the wardrobe after a load (2 Dec 2026, garmentdrops.DROPPED; the Leonida
    garment test: shop-pattern ids found by joaat, garment_s01_<model>_<colour>): Lucia's masksnovelty_fr1_046, 047 and
    048 and Jason's masksnovelty_mr1_012, 046, 047 and 048 in the colours no shop sells, and the tactical masks
    fr1_000/002/003/004 and mr1_000/002. For most of these models they are the only ids there are. That test wore them
    from the wardrobe as owned rows, which is where masks come off anyway, so the Outfit editor lets them through like
    any try-on piece ('dropped': True, outfiteditor.py) instead of refusing them as garment_dropped. Lucia's 046 and 048
    are her models of Jason's werewolf and rabbit masks (same number, the same kind of mesh and nearly the same vertex
    count). The 3D export (fixes-155) shows Jason's 012 as a horned demon mask, the tactical model 002 as a gas mask
    with a goggle visor and two filters, and 003 as a skull-like mask of armour plates; they are named so.
  * Other characters' masks made for each body (GTA VI Explorer's item table, 'c' kits listed for other characters
    only, none in the item database, the catalogue, the drops or equip.HIDES): ski masks (wrapbalaclava, 1 hole, 3
    holes and the large model 2; Dre'Quan, Papa Audacity, Burim, Erjon, Jasir, Bledar, Gabriel, Emilio Rayos, Andrea),
    neck gaiters (Thiago, Raul, Ricky Miller, EJ), diving masks, Jason's plain hockey masks, half respirators, full
    respirator, gas masks and armoured skull masks (tactical models 2 and 3) and the monster mask
    (masksnovelty_mr1_050, his model of Lucia's 1304977e).
    One kit per model and colour (the item table's colour word, its preset colour where it agrees), a kit a story
    character wears first; colours the catalogue already sells (surgical mask light blue, full and half respirator
    black) are left out. Face bandanas, helmets, armour and costumes are not here.
  Their states: BASE, as the game's ped variations wear every one.

BOOTS PLAYERS ASKED FOR (1.56.0, experimental, not tested on a PS5)
  * Vicki's dancer boots for Lucia (GitHub #184, larcoix's picture: Vicki in fishnet sleeves and stockings, a bikini
    top and black high-heeled lace-up boots). Vicki (cs_vicki) is on Lucia's body, fr1. Her ped data (SixNG ped-parts,
    gamefiles/work/npc152/cs_vicki) wears bootscombat_fr1_003_calf_sh_full, item b9871841, in her three fishnet looks
    (the screenshot's), and bootscombat_fr1_002_calf_sh_full, item fb74931b, in her bikini and G-string look; Mona Lisa
    wears b9871841 too. 'sh' is the heel word of the game's high-heeled shoes (shoescourts_fr1_004_slider_sh, ...);
    Lucia's own Combat Boots are model 001, flat ('fh'). Each model has only that one kit (GTA VI Explorer's item
    table: black, made for other characters), none is in the item database, the catalogue or the garment drops, and
    npcgarments.SWAPPED_LOOKS already has b9871841 in Vicki's beach look as a piece no shop sells. A PC player's mod
    test put Vicki's pieces on Lucia, and the game swapped them for her defaults after a save and reload
    (dev_notes/npc_clothing.md), so they may not stay on.
  * Billy's white racing boots for Jason (gtanonsense on Discord). Billy (cs_billy, mr1) wears
    bootsmotorcross_mr1_000_calf_fh_full, item 87eaf5ef, white, in 7 of his 9 outfits: the model of Jason's own
    Motocross Boots (the catalogue family J:bootsmotorcross_mr1_000, black, blue and navy, and the Dirt Bike outfit's
    870b4320) in a colour no shop sells, so it joins that family. EJ (cs_ej_billysgang) wears another white kit of the
    model, de0c284b, with the same colours; one is enough. Lucia's model of the boots has no white kit in the game, so
    there is none for her.

PIECES: one per item: id, who, cat (the picker's category: full, tops, bottoms, shoes, hats, glasses, under, other),
  name (the readable name, English like every garment name), model (<type>_<body>_<number>), drawable (the game's 3D
  file), internal (joaat-checked internal name or None), colour (a colour word or None) and rgb ('#rrggbb' or None),
  fam (the garment family key, '<L|J>:<model>' unless given), worn (characters wearing it in the game), trunk (whether
  Saved Outfits takes it off, as any mask), state (the StateName an outfit wears it in: BASE, or LACED for the novelty
  shoes, as the game's Mascot outfit wears them), what (one line for the piece's note), words (search words) and sub
  (the picker's subcategory, 'bags' for the bags, 'masks' for every mask model at 'hats', else None: the page files it
  under "Other" then), dropped (MASKS: an id garmentdrops.DROPPED holds, which the Outfit editor lets through as a
  try-on piece).
"""
BASE, LACED = '44e21c90', '1e2f0834'

# search words shared by a group of pieces
_FURRY = ['furry', 'fursuit', 'mascot', 'animal', 'costume', 'animal costume']        # the mascot costume's pieces
_ANIMAL = ['furry', 'animal', 'costume', 'animal costume']                              # other animal pieces
_MASK = ['mask', 'costume', 'halloween']
_MERMAN = ['merman', 'mermaid', 'fish', 'sea', 'costume', 'animal']


_TANK = ['air tank', 'scuba tank', 'oxygen tank', 'tank', 'scuba', 'diving', 'diver', 'backpack', 'bag', 'bags']


def _p(id, who, cat, name, model, drawable, what, words, internal=None, colour=None, rgb=None, fam=None, worn=(),
       trunk=False, state=BASE, sub=None, dropped=False):
    if sub is None and cat == 'hats' and model.startswith('masks'):
        sub = 'masks'                                   # 1.55.0: Hats & masks > Masks, with the catalogue's masks
    return {'id': id, 'who': who, 'cat': cat, 'name': name, 'model': model, 'drawable': drawable, 'internal': internal,
            'colour': colour, 'rgb': rgb, 'fam': fam or '%s:%s' % ('J' if who == 'jason' else 'L', model),
            'worn': list(worn), 'trunk': trunk, 'state': state, 'what': what, 'words': list(words), 'sub': sub,
            'dropped': dropped}


def _bag(id, who, kind, colour, rgb=None, worn=(), internal=None):
    """A bag piece: kind is one of BAG_KINDS' keys; the name, model, drawable, words and note line come from it."""
    name, model, drawable, what, words, trunk = BAG_KINDS[kind]
    return _p(id, who, 'other', '%s (%s)' % (name, colour) if colour else name, model, drawable, what,
              words + ([colour] if colour and colour not in words else []), internal=internal, colour=colour, rgb=rgb,
              worn=worn, trunk=trunk, sub='bags')


# kind -> (name, model, drawable, what, words, trunk tip)
# The waist bags (beltattachmentfannypack) were removed after the owner's PS5 test (8 Dec 2026): a waist bag added by a
# save edit does not appear on the character in game, so Save Garage no longer offers them. The scuba air tanks stay.
BAG_KINDS = {
    'tank_j0': ('Air tank backpack', 'backpacktank_mr1_000', 'backpacktank_mr1_000_regular_ws00_full',
                'The scuba air tank on its harness, the model of Jason’s own (d28a15ab) in another colour', _TANK, True),
    'tank_j1': ('Air tank backpack, model 2', 'backpacktank_mr1_001', 'backpacktank_mr1_001_regular_ws00_full',
                'Another scuba air tank on a harness, a second model for Jason’s body that only passers-by wear', _TANK, True),
    'tank_l0': ('Air tank backpack', 'backpacktank_fr1_000', 'backpacktank_fr1_000_regular_ws00_full',
                'The scuba air tank on its harness, the model of Lucia’s own (1f0413a1) in another colour', _TANK, True),
}


# ---------------------------------------------------------------- MASKS (1.55.0, module docstring)
MASK_TIP = 'Masks stay on when you wear the outfit from your car trunk: add the outfit to the trunk and change there.'
_SKI = ['ski mask', 'balaclava', 'mask', 'heist', 'robber']
_DIVE = ['diving mask', 'dive mask', 'scuba mask', 'scuba', 'snorkel', 'diving', 'diver', 'mask']
_TAC = ['tactical mask', 'tactical', 'mask']
_RESP = ['respirator', 'gas mask', 'mask', 'tactical']
_HOCKEY = ['hockey mask', 'hockey', 'slasher', 'horror', 'mask', 'tactical']
_GAS = _TAC + ['gas mask', 'respirator', 'goggles', 'filter']                       # tactical model 2 (the 3D export)
_ARMOUR = _TAC + ['armour', 'armor', 'armoured', 'armored', 'skull', 'plates']        # tactical model 3


def _mask(id, who, kind, colour=None, rgb=None, label=None, worn=(), internal=None, dropped=False):
    """A mask piece: kind is one of MASK_KINDS' keys; the name (with the colour, or label), model, drawable, words,
    note line and family come from it. Always at Hats & masks > Masks, always with the car trunk tip."""
    name, model, drawable, what, words, fam = MASK_KINDS[kind]
    shown = label or colour
    return _p(id, who, 'hats', '%s (%s)' % (name, shown) if shown else name, model, drawable, what,
              words + ([colour] if colour and colour not in words else []), internal=internal, colour=colour, rgb=rgb,
              fam=fam, worn=worn, trunk=True, sub='masks', dropped=dropped)


def _drop(id, who, kind, n):
    """A mask the PS5 dropped (MASKS): its id is joaat('garment_s01_<model>_<colour>'), a colour no shop sells."""
    model = MASK_KINDS[kind][1]
    return _mask(id, who, kind, label='shop colour %d' % n, internal='garment_s01_%s_%03d' % (model, n), dropped=True)


# kind -> (name, model, drawable, what, words, family key or None: the model's own, '<L|J>:<model>')
MASK_KINDS = {
    # the PS5's dropped ids (shop colours); a model the catalogue sells joins its family
    'wolf_l': ('Werewolf mask', 'masksnovelty_fr1_046', 'masksnovelty_fr1_046_hc_un_full',
               'A full-head werewolf mask, Lucia’s model of Jason’s werewolf mask (b93f835c)',
               _ANIMAL + _MASK + ['werewolf', 'wolf', 'dog', 'monster'], None),
    'creepy_l': ('Creepy Woman Mask', 'masksnovelty_fr1_047', 'masksnovelty_fr1_047_hc_un_full',
                 'The Creepy Woman Mask’s model in a colour no shop sells', _MASK + ['creepy', 'woman', 'horror'],
                 'L:masksnovelty_fr1_047:9fd137f1'),
    'rabbit_l': ('Rabbit mask', 'masksnovelty_fr1_048', 'masksnovelty_fr1_048_fc_un_full',
                 'A rabbit face mask, Lucia’s model of Jason’s rabbit mask (04912531)',
                 _ANIMAL + _MASK + ['rabbit', 'bunny', 'easter'], None),
    'hockey_ld': ('Hockey Mask', 'maskstactical_fr1_000', 'maskstactical_fr1_000_fc_un_full',
                  'The Hockey Mask’s model in a colour no shop sells', _HOCKEY, 'L:maskstactical_fr1_000:615ea54c'),
    'tac2_l': ('Gas mask', 'maskstactical_fr1_002', 'maskstactical_fr1_002_fc_un_full',
               'A gas mask with a goggle visor and two filters, a tactical model no shop sells (model 2)', _GAS, None),
    'tac3_l': ('Armoured skull mask', 'maskstactical_fr1_003', 'maskstactical_fr1_003_fc_un_full',
               'A tactical face mask of hard armour plates, shaped like a skull, a model no shop sells (model 3)', _ARMOUR, None),
    'half_ld': ('Half Respirator', 'maskstactical_fr1_004', 'maskstactical_fr1_004_fc_un_full',
                'The Half Respirator’s model in a colour no shop sells', _RESP, 'L:maskstactical_fr1_004:bae26331'),
    'novelty12_j': ('Horned demon mask', 'masksnovelty_mr1_012', 'masksnovelty_mr1_012_hc_un_full',
                    'A full-head horned demon mask no shop sells (model 12)', _MASK + ['novelty', 'demon', 'devil', 'oni', 'horns', 'horned', 'monster'], None),
    'wolf_j': ('Werewolf mask', 'masksnovelty_mr1_046', 'masksnovelty_mr1_046_hc_un_full',
               'The werewolf mask’s model (b93f835c) in a shop colour', _ANIMAL + _MASK + ['werewolf', 'wolf', 'dog', 'monster'],
               None),
    'creepy_j': ('Creepy Man Mask', 'masksnovelty_mr1_047', 'masksnovelty_mr1_047_hc_un_full',
                 'The Creepy Man Mask’s model in a colour no shop sells', _MASK + ['creepy', 'man', 'horror'],
                 'J:masksnovelty_mr1_047:c024779b'),
    'rabbit_j': ('Rabbit mask', 'masksnovelty_mr1_048', 'masksnovelty_mr1_048_fc_un_full',
                 'The rabbit mask’s model (04912531) in a shop colour', _ANIMAL + _MASK + ['rabbit', 'bunny', 'easter'], None),
    'hockey_jd': ('Hockey Mask', 'maskstactical_mr1_000', 'maskstactical_mr1_000_fc_un_full',
                  'The Hockey Mask’s model in a colour no shop sells', _HOCKEY, 'J:maskstactical_mr1_000:615ea54c'),
    # other characters' masks made for each body
    'ski1_j': ('Ski mask, 1 hole', 'wrapbalaclava_mr1_000', 'wrapbalaclava_mr1_000_regular_ws00_full',
               'A balaclava with one opening, the model of the 1 Hole Ski Mask, in a colour no shop sells', _SKI + ['1 hole'], None),
    'ski3_j': ('Ski mask, 3 holes', 'wrapbalaclava_mr1_001', 'wrapbalaclava_mr1_001_regular_ws00_full',
               'A balaclava with eye and mouth holes, the model of the 3 Hole Ski Mask, in a colour no shop sells', _SKI + ['3 hole'], None),
    'ski2_j': ('Ski mask, model 2', 'wrapbalaclava_mr1_002', 'wrapbalaclava_mr1_002_large_ws00_full',
               'A balaclava on a larger model no shop sells', _SKI, None),
    'dive_j': ('Diving mask', 'masksdiving_mr1_000', 'masksdiving_mr1_000_ud_un_full',
               'A diving mask, the model of the Diving Mask, in a colour no shop sells', _DIVE, None),
    'dive1_j': ('Diving mask, model 1', 'masksdiving_mr1_001', 'masksdiving_mr1_001_ud_un_full',
                'A diving mask on a model no shop sells', _DIVE, None),
    'dive2_j': ('Diving mask, model 2', 'masksdiving_mr1_002', 'masksdiving_mr1_002_fc_un_full',
                'A diving mask, the model of the one Jason wears in his own story looks', _DIVE, None),
    'hockey_j': ('Hockey mask', 'maskstactical_mr1_000', 'maskstactical_mr1_000_fc_un_full',
                 'The Hockey Mask’s model in a colour no shop sells', _HOCKEY, None),
    'spiked_j': ('Hockey mask with spikes', 'maskstactical_mr1_001', 'maskstactical_mr1_001_fc_un_full',
                 'The spiked Hockey Mask’s model in a colour no shop sells', _HOCKEY + ['spikes', 'spiked'], None),
    'tac2_j': ('Gas mask', 'maskstactical_mr1_002', 'maskstactical_mr1_002_fc_un_full',
               'A gas mask with a goggle visor and two filters, a tactical model no shop sells (model 2)', _GAS, None),
    'tac3_j': ('Armoured skull mask', 'maskstactical_mr1_003', 'maskstactical_mr1_003_fc_un_full',
               'A tactical face mask of hard armour plates, shaped like a skull, a model no shop sells (model 3)', _ARMOUR, None),
    'half_j': ('Half respirator', 'maskstactical_mr1_004', 'maskstactical_mr1_004_fc_un_full',
               'A half respirator, Jason’s model of Lucia’s Half Respirator', _RESP, None),
    'resp_j': ('Full respirator', 'masksrespirator_mr1_000', 'masksrespirator_mr1_000_fc_un_full',
               'The Full Respirator’s model in a colour no shop sells', _RESP + ['full respirator'], None),
    'monster_j': ('Monster mask', 'masksnovelty_mr1_050', 'masksnovelty_mr1_050_fc_un_full',
                  'A monster face mask, Jason’s model of Lucia’s monster mask (1304977e)',
                  _MASK + ['monster', 'creature', 'horror'], None),
    'ski1_l': ('Ski mask, 1 hole', 'wrapbalaclava_fr1_000', 'wrapbalaclava_fr1_000_regular_ws00_full',
               'A balaclava with one opening, the model of the 1 Hole Ski Mask, in a colour no shop sells', _SKI + ['1 hole'], None),
    'ski3_l': ('Ski mask, 3 holes', 'wrapbalaclava_fr1_001', 'wrapbalaclava_fr1_001_regular_ws00_full',
               'A balaclava with eye and mouth holes, the model of the 3 Hole Ski Mask, in a colour no shop sells', _SKI + ['3 hole'], None),
    'ski2_l': ('Ski mask, model 2', 'wrapbalaclava_fr1_002', 'wrapbalaclava_fr1_002_large_ws00_full',
               'A balaclava on a larger model no shop sells', _SKI, None),
    'dive_l': ('Diving mask', 'masksdiving_fr1_000', 'masksdiving_fr1_000_ud_un_full',
               'A diving mask, the model of the Diving Mask, in a colour no shop sells', _DIVE, None),
}


PIECES = [
    # ---------------------------------------------------------------- Jason (mr1): the mascot costume's other colours
    _p('408405aa', 'jason', 'full', 'Animal suit (Mascot costume, orange)', 'costumeanimal_mr1_004',
       'costumeanimal_mr1_004_regular_ws00_full', 'The Mascot outfit’s one-piece animal suit, in orange',
       _FURRY + ['animal suit', 'onesie', 'full body', 'orange'], internal='garment_costumeanimal_mr1_004_003_007',
       colour='orange'),
    _p('6515cecd', 'jason', 'full', 'Animal suit (Mascot costume, pink)', 'costumeanimal_mr1_004',
       'costumeanimal_mr1_004_regular_ws00_full', 'The Mascot outfit’s one-piece animal suit, in pink',
       _FURRY + ['animal suit', 'onesie', 'full body', 'pink'], internal='garment_costumeanimal_mr1_004_003_005',
       colour='pink'),
    _p('c69879c5', 'jason', 'hats', 'Novelty mask (Mascot costume, orange)', 'masksnovelty_mr1_060',
       'masksnovelty_mr1_060_hc_un_full', 'The Mascot outfit’s big animal head, in orange',
       _FURRY + ['mascot head', 'animal head', 'head', 'mask', 'orange'], internal='garment_masksnovelty_mr1_060_001_001',
       colour='orange', rgb='#bc4a00'),
    _p('31e1a092', 'jason', 'other', 'Novelty gloves (Mascot costume, colour 7)', 'glovesnovelty_mr1_000',
       'glovesnovelty_mr1_000_large_short_full', 'The mascot costume’s gloves, colour 7 (the orange suit’s number)',
       _FURRY + ['gloves', 'paws', 'mascot gloves'], internal='garment_glovesnovelty_mr1_000_003_007'),
    _p('23a0040f', 'jason', 'other', 'Novelty gloves (Mascot costume, colour 6)', 'glovesnovelty_mr1_000',
       'glovesnovelty_mr1_000_large_short_full', 'The mascot costume’s gloves, colour 6 (the white suit’s number)',
       _FURRY + ['gloves', 'paws', 'mascot gloves'], internal='garment_glovesnovelty_mr1_000_003_006'),
    _p('d33c31b3', 'jason', 'other', 'Novelty gloves (costume, colour 1)', 'glovesnovelty_mr1_000',
       'glovesnovelty_mr1_000_large_short_full', 'The mascot costume’s glove model in another set’s colour 1',
       _FURRY + ['gloves', 'paws'], internal='garment_glovesnovelty_mr1_000_002_001'),
    _p('8c896b7a', 'jason', 'shoes', 'Novelty shoes (Mascot costume, colour 6)', 'shoesnovelty_mr1_000',
       'shoesnovelty_mr1_000_low_fh_full', 'The mascot costume’s big shoes, colour 6 (the white suit’s number)',
       _FURRY + ['shoes', 'feet', 'paws', 'mascot shoes'], internal='garment_shoesnovelty_mr1_000_003_006', state=LACED),
    _p('07e75ff4', 'jason', 'shoes', 'Novelty shoes (costume, colour 1)', 'shoesnovelty_mr1_000',
       'shoesnovelty_mr1_000_low_fh_full', 'The mascot costume’s shoe model in another set’s colour 1',
       _FURRY + ['shoes', 'feet', 'paws'], internal='garment_shoesnovelty_mr1_000_002_001', state=LACED),
    _p('a839d1ac', 'jason', 'shoes', 'Novelty shoes (costume, model 3)', 'shoesnovelty_mr1_003',
       'shoesnovelty_mr1_003_low_fh_full', 'Another model of big novelty shoes',
       _ANIMAL + ['shoes', 'feet', 'paws'], internal='garment_shoesnovelty_mr1_003_002_001', state=LACED),
    _p('7fe398da', 'jason', 'other', 'Tail (Mascot costume, colour 7)', 'beltattachmentnovelty_mr1_000',
       'beltattachmentnovelty_mr1_000_large_ws00_full',
       'A fluffy tail worn at the belt, the model of the Mascot outfit’s belt piece, colour 7 (the orange suit’s number)',
       _FURRY + ['tail', 'fluffy tail', 'fox tail', 'belt'], internal='garment_beltattachmentnovelty_mr1_000_003_007'),
    _p('5424b945', 'jason', 'other', 'Tail (costume, tan)', 'beltattachmentnovelty_mr1_001',
       'beltattachmentnovelty_mr1_001_large_ws00_full', 'A tan tail worn at the belt',
       _ANIMAL + ['tail', 'dog tail', 'cat tail', 'belt', 'tan'], internal='garment_beltattachmentnovelty_mr1_001_002_001',
       colour='tan'),
    # ---------------------------------------------------------------- Jason: other suits and animal heads
    _p('ae55c064', 'jason', 'full', 'Animal onesie (costume)', 'costumeanimal_mr1_000',
       'costumeanimal_mr1_000_regular_ws00_full',
       'A one-piece onesie, the model number of Lucia’s Peewees x Mr Enigma Onesie (costumeanimal_fr1_000) on Jason’s body',
       _ANIMAL + ['onesie', 'kigurumi', 'pyjamas', 'full body', 'peewees'], internal='garment_costumeanimal_mr1_000_001_001'),
    _p('83350801', 'jason', 'full', 'Animal onesie (costume, colour 2)', 'costumeanimal_mr1_000',
       'costumeanimal_mr1_000_regular_ws00_full', 'The same onesie from another set of colours',
       _ANIMAL + ['onesie', 'kigurumi', 'pyjamas', 'full body', 'peewees'], internal='garment_costumeanimal_mr1_000_003_001'),
    _p('1a63cd8e', 'jason', 'full', 'Animal bodysuit (costume)', 'costumeanimal_mr1_005',
       'costumeanimal_mr1_005_regular_ws00_full', 'A close-fitting one-piece animal bodysuit',
       _ANIMAL + ['bodysuit', 'body suit', 'onesie', 'catsuit', 'full body'], internal='garment_costumeanimal_mr1_005_002_001'),
    _p('764295ab', 'jason', 'hats', 'Eagle mascot head (costume)', 'masksnovelty_mr1_058',
       'masksnovelty_mr1_058_hc_un_full', 'A big cartoon eagle head with a yellow beak, like the Mascot outfit’s head',
       _FURRY + ['mascot head', 'animal head', 'head', 'bird', 'eagle', 'mask']),
    _p('f253ef95', 'jason', 'hats', 'Cat mascot head (costume)', 'masksnovelty_mr1_059',
       'masksnovelty_mr1_059_hc_un_full', 'A big cartoon cat head, like the Mascot outfit’s head',
       _FURRY + ['mascot head', 'animal head', 'head', 'cat', 'kitty', 'mask', 'brown'],
       internal='garment_masksnovelty_mr1_059_002_001', colour='brown', rgb='#5b4326'),
    _p('04912531', 'jason', 'hats', 'Rabbit mask (costume)', 'masksnovelty_mr1_048', 'masksnovelty_mr1_048_fc_un_full',
       'A rabbit face mask with long ears', _ANIMAL + _MASK + ['rabbit', 'bunny', 'easter'],
       internal='garment_masksnovelty_mr1_048_002_001', trunk=True),
    _p('b93f835c', 'jason', 'hats', 'Werewolf mask (costume)', 'masksnovelty_mr1_046', 'masksnovelty_mr1_046_hc_un_full',
       'A full-head werewolf mask with fangs', _ANIMAL + _MASK + ['werewolf', 'wolf', 'dog', 'monster'], trunk=True),
    _p('ed18ae9d', 'jason', 'hats', 'Animal head mask (costume)', 'masksnovelty_mr1_073', 'masksnovelty_mr1_073_hc_un_full',
       'A full-head animal mask with a snout and pointed ears', _ANIMAL + _MASK + ['animal head', 'pig', 'bear'],
       internal='garment_masksnovelty_mr1_073_002_001', trunk=True),
    _p('9a68cb54', 'jason', 'hats', 'Bird head mask (costume)', 'masksnovelty_mr1_066', 'masksnovelty_mr1_066_hcfo_un_full',
       'A full-head bird mask with a crest and a beak', _ANIMAL + _MASK + ['bird', 'rooster', 'chicken', 'animal head'],
       colour='yellow', rgb='#bebebe', trunk=True),
    _p('5275975e', 'jason', 'hats', 'Antlers (costume)', 'hatnovelty_mr1_008', 'hatnovelty_mr1_008_large_ws00_full',
       'Deer antlers worn on the head', _ANIMAL + ['antlers', 'deer', 'reindeer', 'horns', 'hat', 'christmas'],
       internal='garment_hatnovelty_mr1_008_002_001'),
    _p('0bd741ce', 'jason', 'hats', 'Bunny masquerade mask (red)', 'masksmasquerade_mr1_011',
       'masksmasquerade_mr1_011_fc_un_full', 'A masquerade eye mask with bunny ears', ['bunny', 'rabbit', 'masquerade',
       'animal', 'furry', 'ears'] + _MASK, colour='red', worn=['Dante Fresh', 'Gil Reynolds'], trunk=True),
    _p('8a8f4553', 'jason', 'bottoms', 'Mermaid tail (Merman costume)', 'costumetail_mr1_000',
       'costumetail_mr1_000_compression_ws00_full', 'A blue scaled fish tail over both legs, the Merman’s',
       _MERMAN + ['tail', 'fish tail', 'blue', 'furry'], internal='garment_costumetail_mr1_000_002_001', colour='blue',
       rgb='#2d7dcc', worn=['the Merman']),
    _p('13275913', 'jason', 'under', 'Shell pasties (Merman costume)', 'tapepasties_mr1_001',
       'tapepasties_mr1_001_chest_ws01_full', 'Two sea shells on the chest, the Merman’s', _MERMAN + ['shells', 'pasties'],
       internal='garment_tapepasties_mr1_001_002_001', worn=['the Merman']),
    _p('738cc501', 'jason', 'glasses', 'Novelty goggles (costume)', 'gogglesnovelty_mr1_000',
       'gogglesnovelty_mr1_000_regular_ws00_full', 'Big novelty goggles', ['goggles', 'novelty', 'costume', 'party'],
       internal='garment_gogglesnovelty_mr1_000_002_001'),
    _p('b049e8a5', 'jason', 'glasses', 'Star shades (orange)', 'shadesnovelty_mr1_001', 'shadesnovelty_mr1_001_regular_ws00_full',
       'Star-shaped party shades', ['star', 'stars', 'shades', 'sunglasses', 'party', 'novelty', 'costume', 'orange'],
       internal='garment_shadesnovelty_mr1_001_002_001', colour='orange', rgb='#e59e39'),
    # ---------------------------------------------------------------- Jason: masks
    _p('f6ecd8e2', 'jason', 'hats', 'Zombie mask (costume)', 'masksnovelty_mr1_057', 'masksnovelty_mr1_057_hc_un_full',
       'A full-head rotting zombie mask', _MASK + ['zombie', 'monster', 'horror'],
       internal='garment_masksnovelty_mr1_057_002_001', trunk=True),
    _p('7164f04c', 'jason', 'hats', 'Gimp hood (costume, black)', 'masksnovelty_mr1_044', 'masksnovelty_mr1_044_hc_un_full',
       'A tight full-head hood with a collar', _MASK + ['gimp', 'bondage', 'latex', 'hood', 'black'],
       internal='garment_masksnovelty_mr1_044_002_002', colour='black', rgb='#0b0b0b', worn=['Gil Reynolds'], trunk=True),
    _p('45ea9958', 'jason', 'hats', 'Gimp hood (costume, charcoal)', 'masksnovelty_mr1_044', 'masksnovelty_mr1_044_hc_un_full',
       'A tight full-head hood with a collar', _MASK + ['gimp', 'bondage', 'latex', 'hood', 'black'],
       internal='garment_masksnovelty_mr1_044_002_001', colour='charcoal', rgb='#1e1e1e', worn=['Gil Reynolds'], trunk=True),
    _p('98c44f30', 'jason', 'hats', 'Ball gag (costume)', 'masksnovelty_mr1_067', 'masksnovelty_mr1_067_ud_un_full',
       'A ball gag on a strap', ['gag', 'ball gag', 'bondage', 'gimp', 'costume'],
       internal='garment_masksnovelty_mr1_067_002_001', trunk=True),
    _p('82545bdc', 'jason', 'hats', 'Creepy Man Mask (costume, red)', 'masksnovelty_mr1_047', 'masksnovelty_mr1_047_hc_un_full',
       'The Creepy Man Mask’s model in a red colour no shop sells', _MASK + ['creepy', 'red'], colour='red', trunk=True),
    _p('e4230d32', 'jason', 'hats', 'Old Person Mask (costume)', 'masksnovelty_mr1_053', 'masksnovelty_mr1_053_hc_un_full',
       'The Old Person Mask’s model in a colour no shop sells', _MASK + ['old man', 'old person'],
       internal='garment_masksnovelty_mr1_053_002_001', worn=['Gil Reynolds'], trunk=True),
    _p('2aa17e91', 'jason', 'hats', 'Caricature mask (costume, slicked hair)', 'masksnovelty_mr1_064', 'masksnovelty_mr1_064_fc_un_full',
       'A rubber face mask of a man with slicked hair', _MASK + ['man', 'politician', 'caricature'],
       internal='garment_masksnovelty_mr1_064_002_001', trunk=True),
    _p('e5853c87', 'jason', 'hats', 'Caricature mask (costume, grinning man)', 'masksnovelty_mr1_071', 'masksnovelty_mr1_071_hc_un_full',
       'A full-head mask of a grinning man', _MASK + ['man', 'grin', 'caricature'],
       internal='garment_masksnovelty_mr1_071_002_001', trunk=True),
    _p('b5e1e9e8', 'jason', 'hats', 'Caricature mask (costume, side parting)', 'masksnovelty_mr1_072', 'masksnovelty_mr1_072_hc_un_full',
       'A full-head mask of a man with a side parting', _MASK + ['man', 'caricature'],
       internal='garment_masksnovelty_mr1_072_002_001', trunk=True),
    _p('c961c1de', 'jason', 'hats', 'Gas mask (costume)', 'masksgas_mr1_000', 'masksgas_mr1_000_hc_un_full',
       'A full-face gas mask with a filter', ['gas mask', 'mask', 'hazmat', 'respirator', 'costume'],
       internal='garment_masksgas_mr1_000_002_001', trunk=True),
    _p('db90cf40', 'jason', 'hats', 'Dust mask (costume)', 'masksdust_mr1_000', 'masksdust_mr1_000_fc_un_full',
       'A white dust mask', ['dust mask', 'mask', 'costume'], internal='garment_masksdust_mr1_000_002_001',
       trunk=True),
    _p('566c6919', 'jason', 'hats', 'Demon horns (costume)', 'schornsdemon_mr1_000', 'schornsdemon_mr1_000_regular_ws00_full',
       'A pair of curved horns', ['demon', 'devil', 'horns', 'halloween', 'costume'],
       internal='garment_schornsdemon_mr1_000_002_001'),
    _p('9851d678', 'jason', 'hats', 'Wooden demon mask (costume)', 'schelmetdemon_mr1_000',
       'schelmetdemon_mr1_000_regular_ws00_full', 'A long carved wooden face mask', ['demon', 'devil', 'mask', 'wooden mask',
       'halloween', 'costume'], internal='garment_schelmetdemon_mr1_000_002_001'),
    # ---------------------------------------------------------------- Jason: Billy's white racing boots (BOOTS above)
    _p('87eaf5ef', 'jason', 'shoes', 'Motocross boots (Billy’s, white)', 'bootsmotorcross_mr1_000',
       'bootsmotorcross_mr1_000_calf_fh_full', 'Billy’s white motocross racing boots, the model of Jason’s own Motocross '
       'Boots in a colour no shop sells', ['boots', 'motocross', 'motorcross', 'racing boots', 'race boots', 'dirt bike',
       'billy', 'alpine', 'white'], colour='white', rgb='#acacac', fam='J:bootsmotorcross_mr1_000:669806ce',
       worn=['Billy']),
    # ---------------------------------------------------------------- Jason: uniforms and work wear
    _p('5622698a', 'jason', 'tops', 'Firefighter coat (costume)', 'coatturnout_mr1_000', 'coatturnout_mr1_000_loose_c_hl_full',
       'A firefighter’s turnout coat with reflective stripes', ['firefighter', 'fireman', 'turnout', 'coat', 'uniform',
       'costume'], colour='khaki', rgb='#a09068'),
    _p('dc93521c', 'jason', 'bottoms', 'Firefighter trousers (costume)', 'pantsturnout_mr1_000',
       'pantsturnout_mr1_000_loose_mw_long_full', 'A firefighter’s turnout trousers', ['firefighter', 'fireman', 'turnout',
       'trousers', 'pants', 'uniform', 'costume'], colour='brown', rgb='#7a6c52'),
    _p('fd2bb3ed', 'jason', 'hats', 'Firefighter helmet (costume)', 'helmetfirefighter_mr1_000',
       'helmetfirefighter_mr1_000_large_ws00_full', 'A firefighter’s helmet', ['firefighter', 'fireman', 'helmet', 'uniform',
       'costume'], colour='black', rgb='#1e1e1e'),
    _p('f2b22559', 'jason', 'full', 'Flight suit (costume, green)', 'fullbodyflightsuit_mr1_000',
       'fullbodyflightsuit_mr1_000_regular_ws00_full', 'A pilot’s one-piece flight suit', ['flight suit', 'pilot', 'jumpsuit',
       'coverall', 'uniform', 'astronaut', 'costume', 'green'], colour='green', rgb='#3b4c39'),
    _p('5a4a0cb8', 'jason', 'full', 'Flight suit (costume, white)', 'fullbodyflightsuit_mr1_000',
       'fullbodyflightsuit_mr1_000_regular_ws00_full', 'A pilot’s one-piece flight suit', ['flight suit', 'pilot', 'jumpsuit',
       'coverall', 'uniform', 'astronaut', 'space suit', 'costume', 'white'], colour='white', rgb='#ececea'),
    _p('6d4b34aa', 'jason', 'full', 'Wetsuit (costume, black)', 'fullbodyscuba_mr1_000',
       'fullbodyscuba_mr1_000_compression_ws00_full', 'A full scuba wetsuit', ['wetsuit', 'scuba', 'diver', 'diving',
       'bodysuit', 'swim', 'costume', 'black'], colour='black', rgb='#1e1e1e'),
    _p('65af7810', 'jason', 'tops', 'Lab coat (costume)', 'coatmedical_mr1_000', 'coatmedical_mr1_000_regular_o_hl_full',
       'A white doctor’s coat', ['lab coat', 'doctor', 'medical', 'scientist', 'coat', 'uniform', 'costume', 'white'],
       colour='white', rgb='#d0d0ce'),
    _p('f70c339b', 'jason', 'tops', 'Scrubs top (costume, blue)', 'tshirtscrubs_mr1_000',
       'tshirtscrubs_mr1_000_regular_cc_un_short_full', 'A short-sleeved hospital scrubs top', ['scrubs', 'doctor', 'nurse',
       'medical', 'hospital', 'uniform', 'costume', 'blue'], colour='blue', rgb='#3863a3'),
    _p('abfc95ad', 'jason', 'shoes', 'Shoe covers (costume)', 'shoescovers_mr1_000', 'shoescovers_mr1_000_low_fh_full',
       'Disposable shoe covers', ['shoe covers', 'booties', 'medical', 'hospital', 'forensic', 'costume'],
       internal='garment_shoescovers_mr1_000_002_001'),
    _p('ce622271', 'jason', 'hats', 'Top hat (costume)', 'hattophat_mr1_000', 'hattophat_mr1_000_large_ws00_full',
       'A tall top hat with a band', ['top hat', 'hat', 'magician', 'ringmaster', 'costume', 'red'], colour='red',
       rgb='#920000'),
    _p('37afc76e', 'jason', 'hats', 'Campaign hat (costume, black)', 'hatcampaign_mr1_000', 'hatcampaign_mr1_000_large_ws00_full',
       'A wide-brimmed campaign hat, as rangers and drill sergeants wear', ['campaign hat', 'ranger', 'drill sergeant',
       'smokey', 'hat', 'uniform', 'costume', 'black'], colour='black', rgb='#212121'),
    _p('585bd111', 'jason', 'hats', 'Uniform cap (costume, black)', 'hatuniform_mr1_000', 'hatuniform_mr1_000_regular_ws00_full',
       'A peaked uniform cap', ['uniform cap', 'captain', 'pilot', 'chauffeur', 'sailor', 'hat', 'cap', 'costume', 'black'],
       colour='black', rgb='#212121'),
    _p('499964a2', 'jason', 'tops', 'Pyjama shirt (costume, navy)', 'shirtpajama_mr1_000',
       'shirtpajama_mr1_000_regular_c_cc_un_short_full', 'A short-sleeved pyjama shirt with piping', ['pyjamas', 'pajamas',
       'pjs', 'sleepwear', 'shirt', 'costume', 'navy'], internal='garment_shirtpajama_mr1_000_002_001', colour='navy',
       rgb='#000042'),
    _p('9e0cbabd', 'jason', 'bottoms', 'Pyjama shorts (costume, navy)', 'shortspajama_mr1_000',
       'shortspajama_mr1_000_regular_mw_mid_full', 'Pyjama shorts with piping', ['pyjamas', 'pajamas', 'pjs', 'sleepwear',
       'shorts', 'costume', 'navy'], internal='garment_shortspajama_mr1_000_002_001', colour='navy', rgb='#000042'),
    # ---------------------------------------------------------------- Lucia (fr1)
    # Vicki's dancer boots (BOOTS above, GitHub #184)
    _p('b9871841', 'lucia', 'shoes', 'High-heeled combat boots (Vicki’s dancer outfit)', 'bootscombat_fr1_003',
       'bootscombat_fr1_003_calf_sh_full', 'Black lace-up calf boots on a high heel, from Vicki’s dancer outfit with the '
       'fishnets', ['boots', 'heels', 'high heels', 'heeled boots', 'platform', 'combat boots', 'dancer', 'stripper',
       'vicki', 'black'], colour='black', rgb='#1c1c1c', worn=['Vicki', 'Monalisa']),
    _p('fb74931b', 'lucia', 'shoes', 'High-heeled combat boots, model 2 (Vicki’s dancer outfit)', 'bootscombat_fr1_002',
       'bootscombat_fr1_002_calf_sh_full', 'Black high-heeled calf boots from Vicki’s bikini dancer look',
       ['boots', 'heels', 'high heels', 'heeled boots', 'platform', 'combat boots', 'dancer', 'stripper', 'vicki',
        'black'], colour='black', worn=['Vicki']),
    _p('7f442986', 'lucia', 'hats', 'Bunny masquerade mask (red)', 'masksmasquerade_fr1_011',
       'masksmasquerade_fr1_011_fc_un_full', 'A masquerade eye mask with bunny ears', ['bunny', 'rabbit', 'masquerade',
       'animal', 'furry', 'ears'] + _MASK, colour='red', worn=['Camila Fuentes'], trunk=True),
    _p('33c11108', 'lucia', 'glasses', 'Star shades (yellow)', 'shadesnovelty_fr1_001', 'shadesnovelty_fr1_001_regular_ws00_full',
       'Star-shaped party shades', ['star', 'stars', 'shades', 'sunglasses', 'party', 'novelty', 'costume', 'yellow'],
       colour='yellow', rgb='#efe93f'),
    _p('1304977e', 'lucia', 'hats', 'Monster mask (costume)', 'masksnovelty_fr1_050', 'masksnovelty_fr1_050_fc_un_full',
       'A green monster face mask with red eyes', _MASK + ['monster', 'creature', 'green', 'horror'], trunk=True),
    _p('739e9f8d', 'lucia', 'hats', 'Cyborg mask (costume)', 'masksnovelty_fr1_075', 'masksnovelty_fr1_075_fc_un_full',
       'A white face mask with glass eyes and wires', _MASK + ['cyborg', 'robot', 'doll', 'creepy', 'horror'],
       internal='garment_masksnovelty_fr1_075_002_001', trunk=True),
    _p('759d771d', 'lucia', 'hats', 'Demon horns (costume)', 'schornsdemon_fr1_001', 'schornsdemon_fr1_001_regular_ws00_full',
       'A pair of long curved horns', ['demon', 'devil', 'horns', 'halloween', 'costume'],
       internal='garment_schornsdemon_fr1_001_002_001'),
    _p('b44fbbd1', 'lucia', 'other', 'Demon claws (costume)', 'fingernailscostume_fr1_000',
       'sc_fast_demon_fingernailscostume_fr1_000_long_ws00_full', 'Long pointed costume fingernails',
       ['demon', 'devil', 'claws', 'nails', 'fingernails', 'halloween', 'costume'],
       internal='garment_sc_fast_demon_fingernailscostume_fr1_000_002_001'),
    _p('be89e82d', 'lucia', 'other', 'Demon toenails (costume)', 'toenailscostume_fr1_000',
       'sc_fast_demon_toenailscostume_fr1_000_long_ws00_full', 'Long pointed costume toenails',
       ['demon', 'devil', 'claws', 'nails', 'toenails', 'halloween', 'costume'],
       internal='garment_sc_fast_demon_toenailscostume_fr1_000_002_001'),
    _p('356158ca', 'lucia', 'tops', 'Demon strap top (costume)', 'scuppergarmentdemon_fr1_000',
       'scuppergarmentdemon_fr1_000_regular_ws00_full', 'A red strappy top with hanging ribbons', ['demon', 'devil', 'top',
       'straps', 'halloween', 'costume', 'red'], internal='garment_scuppergarmentdemon_fr1_000_002_001', colour='red'),
    _p('38a6b07a', 'lucia', 'full', 'Maid dress (costume)', 'dressuniform_fr1_001', 'dressuniform_fr1_001_regular_mid_full',
       'A black maid’s dress with a white apron and collar', ['maid', 'french maid', 'housekeeper', 'apron', 'dress',
       'uniform', 'costume', 'black'], internal='garment_dressuniform_fr1_001_002_001', worn=['Emelda']),
    _p('80c79f84', 'lucia', 'tops', 'Firefighter coat (costume)', 'coatturnout_fr1_000', 'coatturnout_fr1_000_loose_c_hl_full',
       'A firefighter’s turnout coat with reflective stripes', ['firefighter', 'turnout', 'coat', 'uniform', 'costume'],
       colour='khaki', rgb='#a09068'),
    _p('2e37a72a', 'lucia', 'bottoms', 'Firefighter trousers (costume)', 'pantsturnout_fr1_000',
       'pantsturnout_fr1_000_loose_mw_long_full', 'A firefighter’s turnout trousers', ['firefighter', 'turnout', 'trousers',
       'pants', 'uniform', 'costume'], colour='khaki', rgb='#a09068'),
    _p('c0ef1b4e', 'lucia', 'hats', 'Firefighter helmet (costume)', 'helmetfirefighter_fr1_000',
       'helmetfirefighter_fr1_000_large_ws00_full', 'A firefighter’s helmet', ['firefighter', 'helmet', 'uniform', 'costume'],
       internal='garment_helmetfirefighter_fr1_000_002_001', colour='black', rgb='#1e1e1e'),
    _p('8d087f6a', 'lucia', 'tops', 'Lab coat (costume)', 'coatmedical_fr1_000', 'coatmedical_fr1_000_regular_o_hl_full',
       'A white doctor’s coat', ['lab coat', 'doctor', 'medical', 'scientist', 'coat', 'uniform', 'costume', 'white'],
       colour='white', rgb='#d0d0ce'),
    _p('44e14540', 'lucia', 'tops', 'Scrubs top (costume, blue)', 'tshirtscrubs_fr1_000',
       'tshirtscrubs_fr1_000_regular_cc_un_short_full', 'A short-sleeved hospital scrubs top', ['scrubs', 'doctor', 'nurse',
       'medical', 'hospital', 'uniform', 'costume', 'blue'], colour='blue', rgb='#3863a3'),
    _p('21ad8296', 'lucia', 'tops', 'Scrubs top (costume, purple)', 'tshirtscrubs_fr1_000',
       'tshirtscrubs_fr1_000_regular_cc_un_short_full', 'A short-sleeved hospital scrubs top', ['scrubs', 'doctor', 'nurse',
       'medical', 'hospital', 'uniform', 'costume', 'purple'], colour='purple', rgb='#532a62'),
    _p('760b7e9d', 'lucia', 'shoes', 'Shoe covers (costume, blue)', 'shoescovers_fr1_000', 'shoescovers_fr1_000_low_fh_full',
       'Disposable shoe covers', ['shoe covers', 'booties', 'medical', 'hospital', 'forensic', 'costume', 'blue'],
       colour='blue'),
    _p('040588cb', 'lucia', 'hats', 'Dust mask (costume)', 'masksdust_fr1_000', 'masksdust_fr1_000_fc_un_full',
       'A blue dust mask', ['dust mask', 'mask', 'costume'], internal='garment_masksdust_fr1_000_002_001',
       trunk=True),
    _p('6a346878', 'lucia', 'hats', 'Campaign hat (costume, green)', 'hatcampaign_fr1_000', 'hatcampaign_fr1_000_large_ws00_full',
       'A wide-brimmed campaign hat, as park rangers wear', ['campaign hat', 'ranger', 'park ranger', 'smokey', 'hat',
       'uniform', 'costume', 'green'], colour='green', rgb='#002413'),
    _p('fea8ef09', 'lucia', 'under', 'Bondage harness (costume, black)', 'brabondage_fr1_000',
       'brabondage_fr1_000_regular_ws00_full', 'A strappy chest harness', ['bondage', 'harness', 'straps', 'bra', 'lingerie',
       'costume', 'black'], colour='black', worn=['Monalisa']),
    _p('bf973a9e', 'lucia', 'under', 'Bondage harness (costume, red)', 'brabondage_fr1_000',
       'brabondage_fr1_000_regular_ws00_full', 'A strappy chest harness', ['bondage', 'harness', 'straps', 'bra', 'lingerie',
       'costume', 'red'], colour='red', worn=['Monalisa']),
    _p('6e835cda', 'lucia', 'under', 'Lingerie teddy (costume, red)', 'lingerieteddy_fr1_003',
       'lingerieteddy_fr1_003_slim_ws00_full', 'A corset-style lingerie teddy', ['lingerie', 'teddy', 'corset', 'bunny',
       'costume', 'red'], colour='red'),
    _p('7d769fff', 'lucia', 'under', 'Pasties (costume, gold)', 'tapepasties_fr1_001', 'tapepasties_fr1_001_chest_ws01_full',
       'Two round gold pasties', ['pasties', 'showgirl', 'costume', 'gold'], colour='gold', worn=['Monalisa']),
    _p('d37144eb', 'lucia', 'full', 'Nightgown (costume, pink)', 'dressnightgown_fr1_000', 'dressnightgown_fr1_000_loose_mid_full',
       'A loose short-sleeved nightgown', ['nightgown', 'nightie', 'nightdress', 'pyjamas', 'sleepwear', 'dress', 'costume',
       'pink'], colour='pink', rgb='#e1b4e3', worn=['Rita']),
    # ---------------------------------------------------------------- bags (BAGS above): Jason (mr1)
    # The waist bags (beltattachmentfannypack) were dropped after the owner's PS5 test (8 Dec 2026): they do not appear
    # on the character after a save edit. Only the scuba air tanks are offered now.
    _bag('4dae84cd', 'jason', 'tank_j0', 'black', worn=['Chart Friend']),
    _bag('846ee34e', 'jason', 'tank_j0', 'green'),
    _bag('0d04898d', 'jason', 'tank_j1', None, internal='garment_backpacktank_mr1_001_002_001'),
    # ---------------------------------------------------------------- bags: Lucia (fr1)
    # Waist bags dropped (owner's PS5 test, 8 Dec 2026, as above); only the air tanks remain.
    _bag('be75df73', 'lucia', 'tank_l0', 'black'),
    _bag('2d717649', 'lucia', 'tank_l0', 'green'),
    _bag('99de687d', 'lucia', 'tank_l0', 'silver'),
    # ---------------------------------------------------------------- masks (MASKS above): the PS5's dropped ids, Jason
    _drop('07d365ef', 'jason', 'novelty12_j', 1),
    _drop('4ffd3a23', 'jason', 'wolf_j', 1),
    _drop('423b9ea0', 'jason', 'wolf_j', 2),
    _drop('537cc122', 'jason', 'wolf_j', 3),
    _drop('3b91d3f6', 'jason', 'creepy_j', 1),
    _drop('6d3fb751', 'jason', 'creepy_j', 2),
    _drop('5f059add', 'jason', 'creepy_j', 3),
    _drop('6ee43aa6', 'jason', 'creepy_j', 4),
    _drop('a0446deb', 'jason', 'rabbit_j', 1),
    _drop('69267fb0', 'jason', 'rabbit_j', 2),
    _drop('5255520e', 'jason', 'rabbit_j', 3),
    _drop('e987e8e6', 'jason', 'hockey_jd', 4),
    _drop('50e92edf', 'jason', 'tac2_j', 1),
    _drop('3ed38ab4', 'jason', 'tac2_j', 2),
    # ---------------------------------------------------------------- the PS5's dropped ids, Lucia
    _drop('bbf65c54', 'lucia', 'wolf_l', 1),
    _drop('696fb740', 'lucia', 'wolf_l', 2),
    _drop('585f151f', 'lucia', 'wolf_l', 3),
    _drop('32b227c2', 'lucia', 'creepy_l', 1),
    _drop('2080835f', 'lucia', 'creepy_l', 2),
    _drop('5ebd7fd8', 'lucia', 'creepy_l', 3),
    _drop('d1ce4b4d', 'lucia', 'rabbit_l', 1),
    _drop('e708f5c2', 'lucia', 'rabbit_l', 2),
    _drop('74629077', 'lucia', 'rabbit_l', 3),
    _drop('60ce5f51', 'lucia', 'hockey_ld', 4),
    _drop('8bbacef2', 'lucia', 'tac2_l', 1),
    _drop('324d2df4', 'lucia', 'tac3_l', 1),
    _drop('d127451a', 'lucia', 'half_ld', 3),
    # ---------------------------------------------------------------- other characters' masks, Jason (mr1)
    _mask('457baaa0', 'jason', 'ski1_j', 'black', '#141515', worn=["Dre'Quan", 'Papa Audacity']),
    _mask('6aa07bc6', 'jason', 'ski1_j', 'black', '#212121', label='black, Erjon', worn=['Erjon']),
    _mask('8322c5ff', 'jason', 'ski1_j', 'blue', '#25313d'),
    _mask('3e36550b', 'jason', 'ski1_j', 'dark grey', '#454545', worn=['Papa Audacity']),
    _mask('44092d54', 'jason', 'ski1_j', 'dark red', '#850000', worn=['Burim']),
    _mask('61ba4e85', 'jason', 'ski1_j', 'green', '#70c263'),
    _mask('262abf64', 'jason', 'ski1_j', 'grey', '#706663', worn=['Papa Audacity']),
    _mask('d9f44208', 'jason', 'ski1_j', 'grey', '#75787d', label='grey, Papa Audacity', worn=['Papa Audacity']),
    _mask('00331e29', 'jason', 'ski1_j', 'navy', '#081e3d'),
    _mask('199a2846', 'jason', 'ski1_j', 'olive'),
    _mask('bd0c620d', 'jason', 'ski1_j', 'red', '#900000'),
    _mask('7eebf4fe', 'jason', 'ski1_j', 'sand', '#bba88a', worn=['Papa Audacity']),
    _mask('86a8f594', 'jason', 'ski1_j', 'tan', '#bd9571'),
    _mask('41ddaa43', 'jason', 'ski1_j', 'white', '#e5e1de'),
    _mask('f2a53c14', 'jason', 'ski3_j', 'blue', '#25313d'),
    _mask('6c919508', 'jason', 'ski3_j', 'dark grey', '#282f35', worn=['Jasir']),
    _mask('83d72b9d', 'jason', 'ski3_j', 'light purple', '#beb0d1'),
    _mask('a77c3806', 'jason', 'ski3_j', 'red', '#900000', worn=['Bledar']),
    _mask('702b32b0', 'jason', 'ski3_j', 'sand', '#bba88a'),
    _mask('b80ec4f0', 'jason', 'ski3_j', 'white', '#e5e1de'),
    _mask('dd0e08b7', 'jason', 'ski3_j', 'yellow', '#fcff01'),
    _mask('3cb73d53', 'jason', 'ski2_j', 'black'),
    _mask('b8024552', 'jason', 'ski2_j', 'blue', worn=['Gabriel']),
    _mask('30e97fb6', 'jason', 'ski2_j', 'pink', worn=['Emilio Rayos']),
    _mask('c4539598', 'jason', 'ski2_j', 'red'),
    # The neck gaiters (wrapneckgaiter, worn by cartel characters Thiago, Raul, Ricky Miller, EJ) were dropped after the
    # owner's PS5 test (8 Dec 2026): the colour variants do not stay on. Every gaiter row here was a colour variant (no
    # plain, colourless gaiter exists for the model), so the whole set is removed. The game's own shop Neck Gaiter items
    # are unaffected.
    _mask('a47368b8', 'jason', 'dive_j', 'blue'),
    _mask('dc3fb7e1', 'jason', 'dive_j', 'brown'),
    _mask('16ab09f8', 'jason', 'dive_j', 'charcoal', '#2b2b2b'),
    _mask('773dca1c', 'jason', 'dive_j', 'green'),
    _mask('aea5ca5f', 'jason', 'dive_j', 'orange'),
    _mask('381f9ee6', 'jason', 'dive_j', 'red'),
    _mask('c829904e', 'jason', 'dive_j', 'white'),
    _mask('a2e5ef14', 'jason', 'dive1_j'),
    _mask('aec16a48', 'jason', 'dive2_j', 'black', '#212121', internal='garment_masksdiving_mr1_002_002_001'),
    _mask('44b41d4b', 'jason', 'dive2_j', 'blue'),
    _mask('dce8fc00', 'jason', 'dive2_j', 'grey'),
    _mask('b16c4586', 'jason', 'hockey_j', 'beige', '#d8ccbc'),
    _mask('d25e3d81', 'jason', 'hockey_j', 'khaki', '#aea292'),
    _mask('21ef99fc', 'jason', 'hockey_j', 'sand', '#c7b59a'),
    _mask('0e65362b', 'jason', 'spiked_j'),
    _mask('cdc9fafa', 'jason', 'tac2_j', 'olive'),
    _mask('62600721', 'jason', 'tac3_j'),
    _mask('5659a4cf', 'jason', 'half_j', 'black'),
    _mask('87fe65df', 'jason', 'half_j', 'brown'),
    _mask('b81a0d3e', 'jason', 'half_j', 'olive'),
    _mask('c37cf5d1', 'jason', 'resp_j', 'charcoal', '#3c3d37', internal='garment_masksrespirator_mr1_000_002_001'),
    _mask('a28d8da0', 'jason', 'monster_j', internal='garment_masksnovelty_mr1_050_002_001'),
    # ---------------------------------------------------------------- other characters' masks, Lucia (fr1)
    _mask('fbda2fe9', 'lucia', 'ski1_l', 'blue', '#2a5e6b'),
    _mask('f46ca6d9', 'lucia', 'ski1_l', 'dark grey', '#454545'),
    _mask('165f6e1d', 'lucia', 'ski1_l', 'olive'),
    _mask('81415503', 'lucia', 'ski3_l', 'green'),
    _mask('208fb72a', 'lucia', 'ski3_l', 'white'),
    _mask('d0f91787', 'lucia', 'ski2_l', 'black'),
    _mask('58ca7cb0', 'lucia', 'ski2_l', 'pink', worn=['Andrea']),
    # Lucia's neck gaiters dropped (owner's PS5 test, 8 Dec 2026, as above): colour variants only, none stay on.
    _mask('605a72f3', 'lucia', 'dive_l', 'blue'),
    _mask('635da1f8', 'lucia', 'dive_l', 'dark grey', '#2b2b2b'),
    _mask('c98adb3b', 'lucia', 'dive_l', 'green'),
    _mask('adf716f6', 'lucia', 'dive_l', 'pink'),
    _mask('bff7e672', 'lucia', 'dive_l', 'red'),
    _mask('897b8231', 'lucia', 'dive_l', 'white'),
    _mask('29af43ee', 'lucia', 'dive_l', 'yellow'),
]
BY_ID = {p['id']: p for p in PIECES}
TRUNK = frozenset(int(p['id'], 16) for p in PIECES if p['trunk'])
DROPPED_OK = frozenset(int(p['id'], 16) for p in PIECES if p['dropped'])   # MASKS: the PS5's dropped masks
_WHO = {'jason': 'Jason', 'lucia': 'Lucia'}


def try_on():
    """{id: {who, cat, words}}, and 'sub' for a piece with one (the bags): the Outfit editor's try-on entries
    (items.TRY_ON's shape)."""
    return {p['id']: dict({'who': p['who'], 'cat': p['cat'], 'words': p['words']}, **({'sub': p['sub']} if p['sub'] else {}))
            for p in PIECES}


def labels():
    """{id: [name, None, None, None, 'costume']}: the readable names table's rows."""
    return {p['id']: [p['name'], None, None, None, 'costume'] for p in PIECES}


def family_rows():
    """{family key: [who, model, type, None, None, [], [ids]]} and {id: [key, colour, 'derived' or None, rgb, 'preset' or
    None, colour]}: the garment family rows (a key the generated table has already gets the ids appended)."""
    fams, variants = {}, {}
    for p in PIECES:
        f = fams.setdefault(p['fam'], [p['who'], p['model'], p['model'].split('_')[0], None, None, [], []])
        f[6].append(p['id'])
        variants[p['id']] = [p['fam'], p['colour'], 'derived' if p['colour'] else None, p['rgb'], 'preset' if p['rgb'] else None,
                             p['colour']]
    return fams, variants


def note(p):
    """The piece's note: what it is, its model and name, who wears it, where its id comes from, and the risk."""
    who = _WHO[p['who']]
    out = [p['what'] + '.', 'Model %s (%s’s body).' % (p['drawable'], who)]
    if p['internal']:
        out.append('Internal name %s.' % p['internal'])
    if p['worn']:
        out.append('Worn in the game by %s.' % ' and '.join([', '.join(p['worn'][:-1]), p['worn'][-1]] if len(p['worn']) > 1
                                                             else p['worn']))
    if p['dropped']:
        out.append('Item id found by its internal name, a colour no shop sells; a PS5 dropped it from %s’s wardrobe after '
                   'loading a save that gave it, so it may not stay on. Not tested in an outfit on a PS5.' % who)
    else:
        out.append('Item id from GTA VI Explorer, which lists it for other characters only, none in %s’s wardrobe; the game '
                   'drops ids from other characters’ wardrobes, so it may not stay on. Not tested on a PS5.' % who)
    if p['cat'] == 'hats' and not p['trunk'] and 'mascot head' in p['words']:
        out.append('A mascot costume’s head came off even from a car trunk.')
    if p['sub'] == 'bags':
        out.append('For looks only: it holds nothing, as no garment is an inventory item.')
    elif p['trunk']:
        out.append(MASK_TIP)
    return ' '.join(out)


def evidence():
    """{id: {label, who, note, models}}: the garment notes' rows (garments.EVIDENCE's shape)."""
    return {p['id']: {'label': p['name'], 'who': p['who'], 'note': note(p), 'models': [p['model']]} for p in PIECES}
