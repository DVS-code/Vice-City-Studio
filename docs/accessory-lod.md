# Inspect accessory levels

The backend has an opt-in fitting path for necklace chains and pendants, bracelets, watches, rings, earrings and piercings. Use an existing accessory replacement plan and a fresh inspection directory. Whole characters and in-place prints are excluded.

```text
gta6ts-core garment-build --game GAME --work WORK --plan plan.json --lod-preview NEW_DIRECTORY
```

This builds the levels in memory. Add `--out NEW_RAW_DIRECTORY` for native files. The usual `--preview` still shows the source after fitting. The new directory contains a neutral GLB for each level read from packed mesh buffers, plus `levels.json` on success. A failed trial may leave partial previews. Discard them and use a fresh directory. Supplying neither the new flag nor the plan block keeps the ordinary simplifier.

For local-space watches with an authored atlas, see [textured watch replacements](watch-replacements.md). That mode embeds the diffuse atlas in the GLBs and requires exact geometry at every level.

## Controls

In the desktop app, [Accessory Editor](11-accessories.md) builds the same plan. Set `accessoryLod.bodySpace` to `true` to preserve an already positioned static main model in metres. The default fits the main source to its donor. Scale, rotation and move still apply to the main mesh. Manual levels use final coordinates in either mode. Watch plans always use watch-local space.

The optional block below belongs inside the existing plan. File paths are resolved from the process working directory. Use absolute paths when launching from another folder.

```json
{
  "accessoryLod": {
    "reference": "fitting-surface.glb",
    "exact": false,
    "levels": {
      "base1": { "source": "far-band.glb" },
      "lo0": { "factor": 4 }
    }
  }
}
```

- Run once with the flag alone to discover available keys. Keys combine the file suffix (`base`, `hi`, `lo`) and the zero-based level within that file. Distances depend on the game. Unknown keys fail before native files are written.
- **Automatic fit.** Try the complete mesh first. When it overflows, group touching triangles by coincident positions within a material, limb and coverage group. Allocate detail by component extent, reserve space for larger parts, simplify locally from the source and test the real front/back splits and geometry budgets. Retry with smaller targets. If necessary relax protection of medium parts. Very small settings may reduce to one facet or disappear. Welding may change shading at coincident UV and normal seams. Review the result, especially hollow forms and links.
- **Manual fit.** Give a level a static opaque GLB already fitted in body space, with metres and glTF Y up. The main placement transform is skipped. The main palette and projection offsets are sampled by nearest vertex. Weights are fitted to the replacement and its available bones. A manual level must fit without simplification. Set `exact` to require the same for every automatic level.
- **Reference.** Optionally provide a static surface in the same coordinates. The fitter prefers candidates that avoid new intersections. The report counts overlapping triangle pairs after packing. Touching counts. This test cannot identify intended piercings, full containment, motion, clearance or collisions with omitted surfaces.
- **Experimental capacity.** An integer `factor` from 1 to 4 scales the original per-buffer triangle and vertex budgets. The existing defaults are 4 for level zero of each file and 1 for later levels. Native limits still apply. Higher factors can change silhouettes and contacts and need independent runtime testing.

## Review

For each key inspect `manual`, `factor`, `triangles`, `referencePairs` (null without a reference) and `fit`. The latter includes input triangles, aggregate and per-buffer budgets, used vertices, component counts and the chosen attempt. Attempt zero used the original indices. A retained component has contributed at least one facet. It may still lose holes or detail. Unused placeholder geometries are omitted from GLBs. The preview uses a neutral material and contains no reference body.

Run `cargo test --locked garment::accessory::tests` from `backend` for synthetic tests without game data.
