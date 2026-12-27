# Textured watch replacements

The backend can build an opaque watch in a compatible native watch slot. This is an opt-in path for local-space models. The ordinary garment path still requires numbered vertex colours. For the desktop workflow see [Accessory Editor](11-accessories.md). Item registration and installation are separate steps.

## Discover the target

```text
gta6ts-core garment-places --game GAME --work WORK --fit mr1 --watches
```

Choose a base model name from the result. Repeat for the desired fit. The command checks the three resource files and reports original triangle and vertex counts per level. A rejected entry has an `unsupported` reason. The `specular2` flag tells whether the optional fourth authored map exists throughout this slot. The checks cover the local four-bone rig, bounds, opaque material layout, skin and UV streams. They cannot establish fit on an animated character.

## Author the model

Supply static GLBs with applied transforms, normals, triangle geometry and UV0 in [0,1]. Use the same atlas for every layer and supply images separately. Leave out glass, the wearer, scene props, skins, embedded pictures and print layers. Prepare the geometry in metres in the donor's local coordinates. For the supported family the approximate centre in game coordinates is (0, 0, -1) with the dial facing -Y. In glTF that centre is (0, -1, 0) and the dial faces +Z. Check the dimensions of the target before export.

The watch build preserves the atlas coordinates and the donor's colour convention. It uses the existing weight transfer in local space, keeps the rig and clears unused geometry, including the donor crystal. Every level requires an exact fit after seam splits. Supply a lighter authored mesh for any level that exceeds a buffer limit. See [accessory budgets](accessory-lod.md). A body-space reference cannot measure local-space clearances.

## Build and inspect

Example plan for a slot with both packed maps. The paths are relative to the backend working directory.

```json
{
  "source": "near.glb",
  "replaces": "watchcrowex_mr1_002_regular_ws00_full",
  "watch": {
    "atlas": "atlas.png",
    "normal": "normal.png",
    "specular": "packed.png",
    "specular2": "packed2.png"
  },
  "accessoryLod": {
    "levels": {
      "base0": { "source": "middle.glb" },
      "lo0": { "source": "low.glb" },
      "base1": { "source": "far.glb" }
    }
  }
}
```

| Field | Shader parameter | Input and output |
| --- | --- | --- |
| `atlas` | `c8e8c282` | Required opaque diffuse PNG, embedded in inspection GLBs |
| `normal` | `1e77bf4c` | Optional tangent normal RG, green down, encoded as BC5 DDS with mipmaps |
| `specular` | `c6f46e79` | Optional native packed shading PNG |
| `specular2` | `739e3d0d` | Optional secondary packed PNG, only for slots with this parameter |

Use square, power-of-two, 8-bit RGB or RGBA PNGs from 16 through 4096 pixels. Packed maps are passed through as authored. Check the target shader's channel use before authoring them. A glTF metallic/roughness image has different semantics. Absent optional inputs use the existing flat garment references. The neutral shader parameter stays unchanged. New texture keys and store locations follow the existing VCS ped texture convention. The original shared textures stay in place.

```text
gta6ts-core garment-build --game GAME --work WORK --plan plan.json --lod-preview NEW_LEVELS --out NEW_RAW
```

Omit `--out` for in-memory packing and readback. Use fresh output directories. Require a successful exit and `levels.json`. An error can leave partial inspection files. With `--out`, `files` includes texture entries with `texture` and `parameter`, plus model entries with `triangles`. Inspect the actual shader references on active geometry. Unused shader records may still mention the old texture. The GLBs show diffuse and packed mesh UVs. They cannot establish engine shading, tint or decoration overrides, store mounting, wrist motion or glass behaviour.

## Regression checks

Run `cargo test --locked garment::watch::tests` from `backend`. For local integration, try both shader layouts, an atlas-only plan and a manual four-layer set. Check packed UV0 within half a signed fixed-point step, indices, influence sums and texture keys on each layer. Compare independent builds across thread counts. Confirm that a missing UV, a map absent from the shader, an incompatible rig or an over-budget level fails before native output. Re-run a known non-watch accessory to check the default path.
