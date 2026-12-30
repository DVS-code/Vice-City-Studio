using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;

namespace GTA6TechStudio.Services;

/// <summary>What a car's surface is made of, by the number its points have in the game (KNOWLEDGE.md "Surfaces of a vehicle's model").</summary>
/// <param name="Key">the finish it is like (<see cref="PartFinishes"/>), whose colour it has</param>
/// <param name="Rough">how rough and how metal it is, near what the game's <c>materialpalettes</c> have for it</param>
public sealed record CarSurface(string Key, float Rough, float Metal, float Coat = 0)
{
    private static readonly CarSurface Plastic = new("plastic", 0.45f, 0), Soft = new("softtrim", 0.5f, 0), Steel = new("metal", 0.35f, 1), Chrome = new("chrome", 0.12f, 1), Copper = new("copper", 0.3f, 1), Dark = new("darkmetal", 0.45f, 1),
        Engine = new("enginemetal", 0.45f, 1), Lacquer = new("enginepaint", 0.15f, 0, 1), Rubber = new("rubber", 0.6f, 0), Leather = new("leather", 0.5f, 0), Cloth = new("fabric", 0.85f, 0), Carpet = new("carpet", 0.9f, 0);

    private static readonly CarSurface?[] All = Make();

    /// <summary>What surface <paramref name="id"/> is; null: the car's paint.</summary>
    public static CarSurface? Of(byte id) => All[id];

    /// <summary>The surface that is like finish <paramref name="key"/>.</summary>
    public static CarSurface? Named(string key) => All.FirstOrDefault(s => s?.Key == key);

    /// <summary>The finish's colour, linear.</summary>
    public SDX.Color4 Colour
    {
        get
        {
            int c = PartFinishes.Named(Key).Colour;
            static float Linear(int v) => MathF.Pow((v & 255) / 255f, 2.2f);
            return new(Linear(c >> 16), Linear(c >> 8), Linear(c), 1);
        }
    }

    public PBRMaterial Material() => Studio.Material(Colour, Rough, Metal, Coat);

    /// <summary>
    /// The vehicle for the views without the studio's light: its black trim, metals and cloth in their own colours, where the whole body
    /// would be in the paint's. The meshes that have several get split.
    /// </summary>
    public static ViewScene InColours(ViewScene scene)
    {
        var made = new Dictionary<string, int>();
        foreach (var mesh in scene.Meshes.ToList())
        {
            if (mesh.Surfaces == null) continue;
            var parts = Split(mesh).ToList();
            if (parts.All(p => p.Surface == null)) continue;
            int at = scene.Meshes.IndexOf(mesh);
            scene.Meshes.RemoveAt(at);
            scene.Meshes.InsertRange(at, parts.Select(p =>
            {
                int material = mesh.MaterialIndex;
                if (p.Surface is { } s && !made.TryGetValue($"{s.Key} {mesh.MaterialIndex}", out material))
                {
                    int c = PartFinishes.Named(s.Key).Colour;
                    made[$"{s.Key} {mesh.MaterialIndex}"] = material = scene.Materials.Count;
                    scene.Materials.Add(new() { Name = $"finish {s.Key}", BaseColor = new((c >> 16 & 255) / 255f, (c >> 8 & 255) / 255f, (c & 255) / 255f, 1), Factor = s.Colour, DoubleSided = scene.Materials[mesh.MaterialIndex].DoubleSided });
                }
                return new ViewMesh { Name = mesh.Name, Piece = mesh.Piece, Mesh = mesh.Mesh, Primitive = mesh.Primitive, MaterialName = scene.Materials[material].Name, Geometry = p.Geometry, MaterialIndex = material, Transparent = mesh.Transparent };
            }));
        }
        Render.Known.Keep(scene);
        return scene;
    }

    private static CarSurface?[] Make()
    {
        var all = new CarSurface?[256];
        Array.Fill(all, Plastic);
        void Put(CarSurface? what, params byte[] ids) { foreach (var id in ids) all[id] = what; }
        // the paint of the panels and their edges, and the body under them
        Put(null, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x08, 0x24, 0x26, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x4a, 0x4b, 0x4c, 0x4d, 0x71, 0x72, 0x84, 0x89, 0xde);
        Put(Chrome, 0x0b, 0x0c, 0x11, 0x22, 0x39, 0x95, 0xa0, 0xab, 0xcb);
        Put(Copper, 0x1d);
        Put(Steel, 0x0f, 0x17, 0x21, 0x27, 0x57, 0x5b, 0x63, 0x6d, 0x70, 0x7a, 0x81, 0x82, 0x83, 0x8b, 0x91, 0x92, 0x99, 0xa6, 0xd0, 0xd1, 0xf3, 0xf9, 0xfa);
        Put(Dark, 0x0d, 0x0e, 0x10, 0x18, 0x1f, 0x20, 0x59, 0x5a, 0x65, 0x66, 0x88, 0x9b, 0xa1, 0xa2, 0xca, 0xdd, 0xfd, 0xfe);
        Put(Engine, 0x16, 0x98, 0x9a);
        Put(Lacquer, 0x13, 0xa7, 0xa8);
        Put(Rubber, 0x1e, 0x23, 0x35, 0x93, 0x9c, 0x9d, 0xac);
        Put(Soft, 0x28, 0x29, 0x2b, 0x2c, 0x2d, 0x4f, 0x50, 0xb0, 0xb4, 0xb5, 0xb8, 0xb9, 0xba, 0xbd, 0xbf, 0xc1, 0xc2, 0xcd, 0xce, 0xcf);
        Put(Leather, 0x2a, 0x2e, 0x2f, 0x30, 0x37, 0x7f, 0xb1, 0xb2, 0xb6, 0xbb, 0xbc, 0xbe, 0xc0, 0xc3);
        Put(Cloth, 0x25, 0x34, 0x36, 0x87, 0x94, 0x9e, 0x9f, 0xc7, 0xc8, 0xd5, 0xd6, 0xd7);
        Put(Carpet, 0x31, 0x32, 0x33, 0x85, 0xc6);
        return all;
    }

    /// <summary>
    /// Whether a mesh has its triangles twice in the same place, facing either way, as the dominator9's panels: with both sides drawn the inner ones
    /// come through the outer.
    /// </summary>
    public static bool IsShell(MeshGeometry3D g)
    {
        var (p, t) = (g.Positions, g.TriangleIndices);
        if (g.Normals?.Count != p.Count || t.Count < 6) return false;
        var seen = new Dictionary<SDX.Vector3, SDX.Vector3>();
        int pairs = 0;
        for (int i = 0; i + 2 < t.Count; i += 3)
        {
            // the sum of its corners is the same whichever way round they are taken, but for the rounding
            var middle = p[t[i]] + p[t[i + 1]] + p[t[i + 2]];
            var at = new SDX.Vector3(MathF.Round(middle.X, 3), MathF.Round(middle.Y, 3), MathF.Round(middle.Z, 3));
            var facing = g.Normals[t[i]];
            if (!seen.TryAdd(at, facing) && SDX.Vector3.Dot(seen[at], facing) < -0.5f) pairs++;
        }
        return pairs * 3 > t.Count / 4;
    }

    /// <summary>
    /// A mesh's triangles by what they are made of (null: the paint), each with a geometry of its own; the mesh as it is when its surfaces aren't known.
    /// </summary>
    public static IEnumerable<(CarSurface? Surface, MeshGeometry3D Geometry)> Split(ViewMesh mesh)
    {
        var g = mesh.Geometry;
        if (mesh.Surfaces is not { } ids || ids.Length != g.Positions.Count) { yield return (null, g); yield break; }
        var by = new Dictionary<CarSurface, IntCollection>(ReferenceEqualityComparer.Instance);
        var paint = new IntCollection();
        for (int i = 0; i + 2 < g.TriangleIndices.Count; i += 3)
        {
            var to = paint;
            if (Of(ids[g.TriangleIndices[i]]) is { } s && !by.TryGetValue(s, out to)) by[s] = to = new IntCollection();
            for (int k = 0; k < 3; k++) to!.Add(g.TriangleIndices[i + k]);
        }
        foreach (var (surface, idx) in by.Select(b => ((CarSurface?)b.Key, b.Value)).Append((null, paint)))
        {
            if (idx.Count == 0) continue;
            if (idx.Count == g.TriangleIndices.Count) { yield return (surface, g); continue; }
            // its own points only: every geometry has a buffer of its own
            var map = new Dictionary<int, int>();
            var own = new MeshGeometry3D { Positions = new(), Normals = new(), TriangleIndices = new(idx.Count) };
            bool uv = g.TextureCoordinates?.Count == g.Positions.Count, tangents = g.Tangents?.Count == g.Positions.Count && g.BiTangents?.Count == g.Positions.Count;
            if (uv) own.TextureCoordinates = new();
            if (tangents) (own.Tangents, own.BiTangents) = (new(), new());
            foreach (int v in idx)
            {
                if (!map.TryGetValue(v, out int at))
                {
                    map[v] = at = own.Positions.Count;
                    own.Positions.Add(g.Positions[v]);
                    own.Normals.Add(g.Normals[v]);
                    if (uv) own.TextureCoordinates!.Add(g.TextureCoordinates![v]);
                    if (tangents) { own.Tangents!.Add(g.Tangents![v]); own.BiTangents!.Add(g.BiTangents![v]); }
                }
                own.TriangleIndices.Add(at);
            }
            own.UpdateBounds();
            yield return (surface, own);
        }
    }
}
