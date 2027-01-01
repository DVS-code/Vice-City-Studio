using System.Numerics;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>
/// The loose pieces of a part's meshes: triangles that hang together. A converted car's part is all there is of one material in one place, so
/// a single thing on it is some of its pieces. Two pieces that only touch have points of their own there, seldom at the very same spot.
/// </summary>
public sealed class LoosePieces
{
    private readonly int[][] _of;
    /// <summary>The box of each piece, where the part's file has it.</summary>
    public IReadOnlyList<(Vector3 Min, Vector3 Max)> Boxes { get; }
    public IReadOnlyList<int> Triangles { get; }
    public int Count => Boxes.Count;

    /// <param name="finer">only what shares its points hangs together: pieces end at sharp edges too</param>
    /// <param name="single">each triangle is a piece</param>
    public LoosePieces(IReadOnlyList<ViewMesh> meshes, bool finer, bool single = false)
    {
        _of = new int[meshes.Count][];
        var boxes = new List<(Vector3 Min, Vector3 Max)>();
        var triangles = new List<int>();
        for (int m = 0; m < meshes.Count; m++)
        {
            var points = meshes[m].Geometry.Positions!;
            var idx = meshes[m].Geometry.TriangleIndices!;
            var up = new int[points.Count];
            var at = new Dictionary<Vector3, int>(points.Count);
            for (int i = 0; i < up.Length; i++) up[i] = finer || at.TryAdd(At(points[i]), i) ? i : at[At(points[i])];
            int Top(int i)
            {
                while (up[i] != i) i = up[i] = up[up[i]];
                return i;
            }
            for (int i = 0; i + 2 < idx.Count; i += 3)
            {
                int a = Top(idx[i]);
                up[Top(idx[i + 1])] = a;
                up[Top(idx[i + 2])] = a;
            }
            var number = new Dictionary<int, int>();
            var of = _of[m] = new int[idx.Count / 3];
            for (int t = 0; t < of.Length; t++)
            {
                int top = single ? t : Top(idx[3 * t]);
                if (!number.TryGetValue(top, out var n))
                {
                    number[top] = n = boxes.Count;
                    boxes.Add((new Vector3(float.MaxValue), new Vector3(float.MinValue)));
                    triangles.Add(0);
                }
                of[t] = n;
                triangles[n]++;
                var (min, max) = boxes[n];
                for (int k = 0; k < 3; k++)
                {
                    var p = At(points[idx[3 * t + k]]);
                    (min, max) = (Vector3.Min(min, p), Vector3.Max(max, p));
                }
                boxes[n] = (min, max);
            }
        }
        (Boxes, Triangles) = (boxes, triangles);
    }

    private static Vector3 At(SharpDX.Vector3 v) => new(v.X + 0f, v.Y + 0f, v.Z + 0f);   // -0 is 0

    /// <summary>The piece a triangle of a mesh is of.</summary>
    public int Of(int mesh, int triangle) => _of[mesh][triangle];

    /// <summary>The triangles of a mesh that are of these pieces (or of none of them), three points each.</summary>
    public List<int> Of(IReadOnlyList<ViewMesh> meshes, int mesh, IReadOnlySet<int> pieces, bool others = false)
    {
        var idx = meshes[mesh].Geometry.TriangleIndices!;
        var list = new List<int>();
        for (int t = 0; t < _of[mesh].Length; t++)
            if (pieces.Contains(_of[mesh][t]) != others)
                for (int k = 0; k < 3; k++) list.Add(idx[3 * t + k]);
        return list;
    }

    // ---------- files of their own ----------

    /// <summary>Where the files of cut parts are until they are saved with a mod.</summary>
    public static string Folder => Path.Combine(App.Settings.WorkFolder, "parts", "cut");

    /// <summary>Whether a part's file is one the app made and keeps with the mod.</summary>
    public static bool IsOwn(string file) => file.EndsWith(".glb", StringComparison.OrdinalIgnoreCase) && Path.GetDirectoryName(file) is { } of
        && (Path.GetFileName(of) == "vcs-sources" || of.Equals(Folder, StringComparison.OrdinalIgnoreCase));

    /// <summary>Writes some of a part's triangles as a file of their own, with its materials. The same ones give the same file.</summary>
    public static string Write(ViewScene scene, IReadOnlyList<ViewMesh> meshes, IReadOnlyList<List<int>> triangles)
    {
        var from = GltfDocument.Load(scene.SourcePath);
        var bin = new MemoryStream();
        var views = new JsonArray();
        var accessors = new JsonArray();
        int View(byte[] bytes)
        {
            while (bin.Length % 4 != 0) bin.WriteByte(0);
            views.Add(new JsonObject { ["buffer"] = 0, ["byteOffset"] = bin.Length, ["byteLength"] = bytes.Length });
            bin.Write(bytes);
            return views.Count - 1;
        }
        int Accessor<T>(T[] values, int count, int component, string type, JsonObject? more = null) where T : struct
        {
            var a = more ?? new JsonObject();
            a["bufferView"] = View(System.Runtime.InteropServices.MemoryMarshal.AsBytes(values.AsSpan()).ToArray());
            (a["componentType"], a["count"], a["type"]) = (component, count, type);
            accessors.Add(a);
            return accessors.Count - 1;
        }
        var newMeshes = new JsonArray();
        var nodes = new JsonArray();
        for (int m = 0; m < meshes.Count; m++)
        {
            if (triangles[m].Count == 0) continue;
            var g = meshes[m].Geometry;
            var number = new Dictionary<int, int>();
            var points = new List<int>();
            var idx = new uint[triangles[m].Count];
            for (int i = 0; i < idx.Length; i++)
            {
                int v = triangles[m][i];
                if (!number.TryGetValue(v, out var n))
                {
                    number[v] = n = points.Count;
                    points.Add(v);
                }
                idx[i] = (uint)n;
            }
            var pos = points.Select(v => g.Positions![v]).ToArray();
            JsonArray Edge(Func<float, float, float> f) => new(Enumerable.Range(0, 3).Select(k => (JsonNode)pos.Select(p => p[k]).Aggregate(f)).ToArray());
            var attributes = new JsonObject
            {
                ["POSITION"] = Accessor(pos, pos.Length, 5126, "VEC3", new JsonObject { ["min"] = Edge(MathF.Min), ["max"] = Edge(MathF.Max) }),
                ["NORMAL"] = Accessor(points.Select(v => g.Normals![v]).ToArray(), pos.Length, 5126, "VEC3")
            };
            if (g.TextureCoordinates is { } uv && uv.Count == g.Positions!.Count) attributes["TEXCOORD_0"] = Accessor(points.Select(v => uv[v]).ToArray(), pos.Length, 5126, "VEC2");
            var primitive = new JsonObject { ["attributes"] = attributes, ["indices"] = Accessor(idx, idx.Length, 5125, "SCALAR") };
            if (from.Array("materials").Count > 0) primitive["material"] = meshes[m].MaterialIndex;
            newMeshes.Add(new JsonObject { ["name"] = meshes[m].Piece, ["primitives"] = new JsonArray(primitive) });
            nodes.Add(new JsonObject { ["mesh"] = newMeshes.Count - 1, ["name"] = meshes[m].Piece });
        }
        if (nodes.Count == 0) throw new InvalidOperationException("Nothing is left of the part.");
        var json = new JsonObject
        {
            ["asset"] = new JsonObject { ["version"] = "2.0", ["generator"] = "Vice City Studio (pieces of a part)" },
            ["scene"] = 0,
            ["scenes"] = new JsonArray(new JsonObject { ["nodes"] = new JsonArray(Enumerable.Range(0, nodes.Count).Select(i => (JsonNode)i).ToArray()) }),
            ["nodes"] = nodes, ["meshes"] = newMeshes
        };
        foreach (var key in new[] { "materials", "textures", "samplers", "extensionsUsed" })
            if (from.Json[key] is { } own) json[key] = own.DeepClone();
        if (from.Array("images").Count > 0)
            json["images"] = new JsonArray(from.Array("images").Select((image, i) => (JsonNode)new JsonObject
            {
                ["bufferView"] = View(from.ImageBytes(i) ?? throw new InvalidDataException("A picture of the part could not be read.")),
                ["mimeType"] = image?["mimeType"]?.DeepClone() ?? "image/png"
            }).ToArray());
        while (bin.Length % 4 != 0) bin.WriteByte(0);
        (json["accessors"], json["bufferViews"]) = (accessors, views);
        json["buffers"] = new JsonArray(new JsonObject { ["byteLength"] = bin.Length });

        var text = JsonSerializer.SerializeToUtf8Bytes(json).ToList();
        while (text.Count % 4 != 0) text.Add(0x20);
        var glb = new MemoryStream();
        using (var w = new BinaryWriter(glb, System.Text.Encoding.UTF8, leaveOpen: true))
        {
            w.Write(0x46546C67); w.Write(2); w.Write((int)(12 + 8 + text.Count + 8 + bin.Length));
            w.Write(text.Count); w.Write(0x4E4F534A); w.Write(text.ToArray());
            w.Write((int)bin.Length); w.Write(0x004E4942); w.Write(bin.ToArray());
        }
        var bytes = glb.ToArray();
        Directory.CreateDirectory(Folder);
        var file = Path.Combine(Folder, $"{Convert.ToHexString(SHA256.HashData(bytes))[..20].ToLowerInvariant()}.glb");
        if (File.Exists(file) && new FileInfo(file).Length == bytes.Length) return file;
        var part = $"{file}.{Guid.NewGuid():N}";
        File.WriteAllBytes(part, bytes);
        File.Move(part, file, overwrite: true);
        return file;
    }
}
