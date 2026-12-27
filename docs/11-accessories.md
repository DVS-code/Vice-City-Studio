# Accessory Editor

Open **Character Tools → Accessory Editor** to inspect a watch, chain, pendant, ring, earring, piercing or bracelet before using it in a mod. Work on one replacement at a time. This page keeps the current outfit and mod untouched.

## First preview

1. Choose the accessory type, fit and replacement model. The model ID under the picker identifies the exact variant. Check the intended side and whether the stock piece is a pair. A single replacement can remove the other piece.
2. Choose a source GLB. Use metres, apply transforms and omit the scene, lights and body. Keep the design files in their original folder.
3. For a watch, select a diffuse atlas. For jewellery, check placement and colours. Choose a contact reference only if you have a static GLB of the surface in the same coordinates.
4. Click **Preview levels**. Select a row under the viewport to compare the fitted source with each level read back from the packed model. Drag to orbit, scroll to zoom, and use **Front** or **Angle** to frame the item again. The camera stays in place while switching levels.
5. Use **Save plan** to keep the settings for the next session. Plans reference files by path. Keep the models and textures with them. **Open plan** also reads relative paths from the plan's folder.

## Watches

Use a static GLB with UV0 in the watch slot's local coordinates. The dial faces +Z in glTF, around (0, -1, 0) metres. The diffuse atlas must be opaque. The optional normal and two packed maps use the target shader's conventions. The second packed map appears only when supported. See [Watch texture inputs](watch-replacements.md) for channels and sizes.

The inspection view shows the diffuse atlas. It does not simulate the engine's specular response, glass, clock movement or wrist motion. For UV safety every level must fit exactly. If a level is too large, choose a lighter mesh under **Level overrides**.

## Jewellery

**Fit to replacement** positions the main model using the stock bounds. **Keep body coordinates** keeps a static source at its authored position. Manual levels always use final coordinates. Extra scale, rotation and movement apply to the main model only. Reset them when switching from a fitted model to an already placed one.

**Fit and colour** controls the source palette and optional artwork projection. Choose **Add hand weights** for a ring or **Add head weights** for a piercing to include that fit's hand or head in weight transfer. You can edit or remove the model names in the donor field. Donors are separate from contact references.

Packed jewellery uses a neutral inspection material. Select **Source** for fitted colours. Enable **Export source artwork as prints** to write projected artwork separately when available.

## Reading the results

**Exact** uses the source geometry. **Manual** uses the static GLB assigned to that level. **Reduced** uses automatic simplification. To stop on overflow, turn on **Require exact geometry at every level**. A capacity multiplier overrides both point and face budgets. The stock values shown above the source picker are before multipliers. Keep the defaults unless you have a reason to test different budgets.

Compare faces and points with their limits. Hover over the details below the list for individual buffers. A part counts as retained when at least one triangle remains. Check fine features and gaps yourself. Contacts count touching triangle pairs on the supplied surface. A dash means no check. Intentional contact such as an ear post may be expected. A zero cannot rule out full containment or clipping in motion.

## Files

Each successful preview has a new folder under **work/accessories**. **Show files** opens the last successful run with the plan, source GLB, individual levels and reports. Input changes clear the displayed result. Earlier folders remain available.

**Build files** repeats the checks and writes the native replacement files under **raw**. When present, projected clothing artwork appears under **prints**. Individual builds do not register wearable items or install a mod. Failed runs can leave incomplete inspection files. Use a successful run and review its report before sharing anything. Plans and reports can contain local file paths.
