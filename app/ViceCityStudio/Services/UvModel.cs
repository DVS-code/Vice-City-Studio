using System.Numerics;
using GTA6TechStudio.Models;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A piece of a model: one mesh with one material, and where its points lie on the texture.</summary>
public sealed class UvPiece
{
    public string Name { get; init; } = "";
    public ViewMesh Mesh { get; init; } = null!;
    public ViewMaterial Material { get; init; } = null!;
    /// <summary>The glTF accessor its UVs are in.</summary>
    public int Accessor { get; init; }
    public Vector3[] Positions { get; init; } = Array.Empty<Vector3>();
    public int[] Triangles { get; init; } = Array.Empty<int>();
    /// <summary>The game's own UVs, and those now.</summary>
    public Vector2[] Stock { get; init; } = Array.Empty<Vector2>();
    public Vector2[] Uv { get; set; } = Array.Empty<Vector2>();
    /// <summary>Which island a point is of; -1 for a point no triangle uses.</summary>
    public int[] Island { get; private set; } = Array.Empty<int>();
    public int Islands { get; private set; }
    /// <summary>The lines of the layout, each once.</summary>
    public (int A, int B)[] Edges { get; private set; } = Array.Empty<(int, int)>();

    public bool Changed => !Uv.AsSpan().SequenceEqual(Stock);

    /// <summary>Islands are found on the game's UVs, so they stay what they are while their parts are moved.</summary>
    public void Lay()
    {
        var up = Enumerable.Range(0, Stock.Length).ToArray();
        int Root(int i) { while (up[i] != i) i = up[i] = up[up[i]]; return i; }
        void Join(int a, int b) { a = Root(a); b = Root(b); if (a != b) up[Math.Max(a, b)] = Math.Min(a, b); }

        var used = new bool[Stock.Length];
        var same = new Dictionary<(Vector3, Vector2), int>();
        for (int i = 0; i + 2 < Triangles.Length; i += 3)
        {
            Join(Triangles[i], Triangles[i + 1]);
            Join(Triangles[i], Triangles[i + 2]);
        }
        foreach (int v in Triangles)
        {
            if (used[v]) continue;
            used[v] = true;
            // a hard edge has its points twice, at the same place on the model and on the texture
            if (!same.TryAdd((Positions[v], Stock[v]), v)) Join(v, same[(Positions[v], Stock[v])]);
        }
        Island = new int[Stock.Length];
        var number = new Dictionary<int, int>();
        for (int v = 0; v < Stock.Length; v++)
        {
            if (!used[v]) { Island[v] = -1; continue; }
            int root = Root(v);
            if (!number.TryGetValue(root, out int n)) number[root] = n = number.Count;
            Island[v] = n;
        }
        Islands = number.Count;

        var seen = new HashSet<(int, int)>();
        for (int i = 0; i + 2 < Triangles.Length; i += 3)
            for (int k = 0; k < 3; k++)
            {
                int a = Triangles[i + k], b = Triangles[i + (k + 1) % 3];
                if (a != b) seen.Add(a < b ? (a, b) : (b, a));
            }
        Edges = seen.ToArray();
    }

    /// <summary>The triangle of the layout at a place, the last drawn first; -1 when there is none.</summary>
    public int At(Vector2 p)
    {
        for (int i = Triangles.Length - 3; i >= 0; i -= 3)
        {
            Vector2 a = Uv[Triangles[i]], b = Uv[Triangles[i + 1]], c = Uv[Triangles[i + 2]];
            float x = Side(a, b, p), y = Side(b, c, p), z = Side(c, a, p);
            if ((x >= 0 && y >= 0 && z >= 0 || x <= 0 && y <= 0 && z <= 0) && Side(a, b, c) != 0) return i / 3;
        }
        return -1;
    }

    private static float Side(Vector2 a, Vector2 b, Vector2 p) => (b.X - a.X) * (p.Y - a.Y) - (b.Y - a.Y) * (p.X - a.X);
}

/// <summary>
/// A model of the game whose UVs are edited: where each point of it lies on its texture. Its models for other distances
/// (comet7_mid and comet7 of comet7_hi) follow when it is saved. What is written is the game's own file with other UVs.
/// </summary>
public sealed class UvModel
{
    /// <summary>How far the game's short form of UVs goes, in textures from the corner.</summary>
    public const float Limit = 4f;

    /// <summary>The endings of the models of one thing at several distances, the finest first.</summary>
    private static readonly string[] Endings = { "+hi", "_hi", "", "_mid", "_med", "+lo", "_lod" };

    /// <summary>A file of the game and where its decoded copy is.</summary>
    private sealed record Part(string Entry, ulong Virtual, string Raw);

    public string Entry { get; private init; } = "";
    public string Name => Entry[(Entry.LastIndexOf('/') + 1)..];
    /// <summary>The files for other distances, by name.</summary>
    public IReadOnlyList<string> Followers => _parts.Skip(1).Select(p => p.Entry[(p.Entry.LastIndexOf('/') + 1)..]).ToList();
    public ViewScene Scene { get; private init; } = null!;
    public IReadOnlyList<UvPiece> Pieces { get; private init; } = Array.Empty<UvPiece>();
    /// <summary>
    /// A model of the mod's own (a converted car, parts moved in the Part Editor), not the game's: its UVs as the mod
    /// had them stand for the game's, and saving without changes leaves the mod's model as it was.
    /// </summary>
    public bool Own { get; private init; }

    private List<Part> _parts = new();
    /// <summary>With <see cref="Own"/>: the mod's files as they were opened or last saved here.</summary>
    private List<string?> _revisions = new();
    private string _glb = "";
    private GltfDocument _doc = null!;
    private readonly List<(UvPiece Piece, Vector2[] Uv)> _undo = new(), _redo = new();
    private bool _unsaved;

    public bool Unsaved => _unsaved;
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public bool Changed => Pieces.Any(p => p.Changed);

    public static bool IsModel(string entry) => Path.GetExtension(entry).ToLowerInvariant() is ".zdr" or ".zdd" or ".zft";

    private static string Stem(string file)
    {
        var name = Path.GetFileNameWithoutExtension(file);
        var end = Endings.FirstOrDefault(e => e.Length > 0 && name.EndsWith(e, StringComparison.OrdinalIgnoreCase)) ?? "";
        return name[..^end.Length];
    }

    private static string In(string folder, string entry) => Path.Combine(folder, entry.Replace('/', Path.DirectorySeparatorChar));

    private static readonly Dictionary<string, (DateTime Of, List<ArchiveItem> Items)> Lists = new();

    /// <summary>Opens the model in its finest form, with the UVs the mod has for it.</summary>
    public static async Task<UvModel> OpenAsync(string entry, Action<string>? say = null)
    {
        var s = App.Settings;
        var archive = entry[..entry.LastIndexOf('/')];
        var ending = Path.GetExtension(entry);
        say?.Invoke("Looking it up…");
        var top = Path.Combine(s.GameFolder, archive[..(archive.IndexOf(".rpf", StringComparison.OrdinalIgnoreCase) + 4)].Replace('/', Path.DirectorySeparatorChar));
        var changed = File.GetLastWriteTimeUtc(top);
        if (!Lists.TryGetValue(top + "|" + archive, out var kept) || kept.Of != changed)
            Lists[top + "|" + archive] = kept = (changed, await Vicerpf.ListAsync(archive, recursive: false));
        var items = kept.Items;
        var stem = Stem(entry[(entry.LastIndexOf('/') + 1)..]);
        var family = Endings.Select(e => items.FirstOrDefault(i => i.FileName.Equals(stem + e + ending, StringComparison.OrdinalIgnoreCase)))
            .Where(i => i is { Virtual: > 0 }).Select(i => i!).ToList();
        if (family.Count == 0) family = items.Where(i => i.Path.Equals(entry, StringComparison.OrdinalIgnoreCase) && i.Virtual > 0).ToList();
        if (family.Count == 0) throw new ToolException($"{entry} is not a model of the game.");

        var root = Path.Combine(s.WorkFolder, "uv");
        var newest = new[] { top, ToolRunner.ToolPath(Vicerpf.Exe) }.Max(File.GetLastWriteTimeUtc);
        bool Fresh(string path) => File.Exists(path) && File.GetLastWriteTimeUtc(path) > newest;

        say?.Invoke("Reading the model…");
        async Task<Part> Raw(ArchiveItem i)
        {
            var raw = In(root, i.Path);
            if (!Fresh(raw))
            {
                var got = await Vicerpf.ExtractAsync(archive, root, i.FileName);
                if (!File.Exists(raw)) throw new ToolException(got.Combined);
                File.SetLastWriteTimeUtc(raw, DateTime.UtcNow);
            }
            return new Part(i.Path, i.Virtual, raw);
        }
        var parts = (await Task.WhenAll(family.Select(Raw))).ToList();
        var glb = parts[0].Raw + ".glb";
        if (!Fresh(glb))
        {
            var made = await Vicerpf.ConvertAsync(parts[0].Entry, root);
            if (!File.Exists(glb)) throw new ToolException(made.Combined);
            File.SetLastWriteTimeUtc(glb, DateTime.UtcNow);
        }

        // the mod's own version: this model with other UVs and nothing else, or a model of the mod's own (a converted car,
        // parts moved in the Part Editor), whose UVs are then edited in place of the game's
        var mod = parts.Select(p => In(EditMod.Folder, p.Entry)).ToList();
        var now = Path.Combine(root, "now.glb");
        bool own = false;
        JsonNode read;
        if (!File.Exists(mod[0])) read = await Backend.ReadUvsAsync(parts[0].Raw, parts[0].Virtual, glb, now);
        else if (await OnlyUvsAsync(parts, mod, glb, now, root) is { } same) read = same;
        else
        {
            say?.Invoke("Reading the mod's own model…");
            (parts, glb, read) = await OwnAsync(parts, mod, now);
            own = true;
        }
        var revisions = own ? parts.Select(p => GameFile.Revision(In(EditMod.Folder, p.Entry))).ToList() : new List<string?>();

        say?.Invoke("Laying it out…");
        return await Task.Run(() =>
        {
            var stock = GltfDocument.Load(glb);
            var doc = GltfDocument.Load(now);
            var scene = SceneBuilder.Build(stock);
            var pieces = new List<UvPiece>();
            var shared = new Dictionary<int, (Vector2[] Stock, Vector2[] Uv)>();
            foreach (var at in read["pieces"]!.AsArray().Select(p => (Mesh: p![0]!.GetValue<int>(), Primitive: p[1]!.GetValue<int>())).OrderBy(p => p))
            {
                if (scene.Meshes.FirstOrDefault(m => m.Mesh == at.Mesh && m.Primitive == at.Primitive) is not { } mesh || mesh.Triangles == 0) continue;
                if (mesh.Geometry.Positions!.Count < 3) continue;   // a piece of the game's car that a converted one leaves empty
                var prim = stock.Array("meshes")[at.Mesh]!["primitives"]![at.Primitive]!;
                int accessor = prim["attributes"]!["TEXCOORD_0"]!.GetValue<int>();
                if (!shared.TryGetValue(accessor, out var uv)) shared[accessor] = uv = (Uvs(stock, accessor), Uvs(doc, accessor));
                var piece = new UvPiece
                {
                    Name = NameOf(stock, at.Mesh, prim) ?? $"Piece {pieces.Count + 1}", Mesh = mesh, Material = scene.Materials[mesh.MaterialIndex], Accessor = accessor,
                    Positions = mesh.Geometry.Positions!.Select(p => new Vector3(p.X, p.Y, p.Z)).ToArray(), Triangles = mesh.Geometry.TriangleIndices!.ToArray(),
                    Stock = uv.Stock, Uv = uv.Uv
                };
                piece.Lay();
                pieces.Add(piece);
            }
            if (pieces.Count == 0) throw new ToolException("This model has no UVs.");
            return new UvModel { Entry = parts[0].Entry, Scene = scene, Pieces = pieces, Own = own, _parts = parts, _glb = glb, _doc = doc, _revisions = revisions };
        });
    }

    /// <summary>
    /// The UVs of the mod's files when they are the <paramref name="parts"/> with other UVs and nothing else; null when
    /// they are other models.
    /// </summary>
    private static async Task<JsonNode?> OnlyUvsAsync(List<Part> parts, List<string> mod, string glb, string now, string root)
    {
        try
        {
            var read = await Backend.ReadUvsAsync(mod[0], parts[0].Virtual, glb, now, other: true);
            for (int i = 0; i < parts.Count; i++)
            {
                if (!File.Exists(mod[i])) continue;
                var check = Path.Combine(root, "check.bin");
                await Backend.WriteUvsAsync(parts[i].Raw, parts[i].Virtual, glb, now, check);
                if (!await Task.Run(() => File.ReadAllBytes(check).AsSpan().SequenceEqual(File.ReadAllBytes(mod[i])))) return null;
            }
            return read;
        }
        catch (ToolException ex)
        {
            App.Log($"uv: {mod[0]} is a model of its own: {ex.Message}");
            return null;
        }
    }

    /// <summary>
    /// The mod's own models, those it holds of <paramref name="stock"/>, as the ones whose UVs are edited. A copy of each
    /// (the base) is kept in the work folder and stands for the game's file: what the UV Editor saved into the mod since is
    /// told from it, and taking every change back writes it again. When the mod's files are more than the base with
    /// other UVs (the car was saved again in the Part Editor), they become the new base.
    /// </summary>
    private static async Task<(List<Part> Parts, string Glb, JsonNode Read)> OwnAsync(List<Part> stock, List<string> mod, string now)
    {
        var root = Path.Combine(App.Settings.WorkFolder, "uv", "own", EditMod.Name);
        var held = stock.Select((p, i) => (Part: p, Mod: mod[i])).Where(x => File.Exists(x.Mod)).ToList();
        var parts = held.Select(x => x.Part with { Raw = In(Path.Combine(root, "base"), x.Part.Entry) }).ToList();
        var files = held.Select(x => x.Mod).ToList();
        var glbFolder = Path.Combine(root, "glb");
        var glb = In(glbFolder, parts[0].Entry) + ".glb";
        if (parts.All(p => File.Exists(p.Raw)) && File.Exists(glb) && await OnlyUvsAsync(parts, files, glb, now, root) is { } kept)
            return (parts, glb, kept);

        await Task.Run(() =>
        {
            if (Directory.Exists(root)) Directory.Delete(root, true);
            for (int i = 0; i < parts.Count; i++)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(parts[i].Raw)!);
                File.Copy(files[i], parts[i].Raw);
            }
        });
        var made = await Vicerpf.ConvertFromAsync(parts[0].Entry, parts[0].Raw, glbFolder);
        if (!File.Exists(glb)) throw new ToolException($"The mod's own {Path.GetFileName(parts[0].Entry)} could not be read.\n{made.Combined}");
        return (parts, glb, await Backend.ReadUvsAsync(parts[0].Raw, parts[0].Virtual, glb, now));
    }

    private static Vector2[] Uvs(GltfDocument doc, int accessor)
    {
        var f = doc.ReadFloats(accessor, out int n);
        return Enumerable.Range(0, f.Length / n).Select(i => new Vector2(f[i * n], f[i * n + 1])).ToArray();
    }

    /// <summary>The bone most of a piece hangs on, as words: bonnet, door dside f.</summary>
    private static string? NameOf(GltfDocument doc, int mesh, JsonNode prim)
    {
        if (prim["attributes"]!["JOINTS_0"] is not { } joints || prim["attributes"]!["WEIGHTS_0"] is not { } weights) return null;
        var node = doc.Array("nodes").FirstOrDefault(n => n?["mesh"]?.GetValue<int>() == mesh && n["skin"] != null);
        if (node == null || doc.Array("skins")[node["skin"]!.GetValue<int>()]?["joints"] is not JsonArray bones) return null;
        var of = doc.ReadInts(joints.GetValue<int>());
        var by = doc.ReadFloats(weights.GetValue<int>(), out _);
        var sum = new float[bones.Count];
        for (int i = 0; i < of.Length && i < by.Length; i++)
            if (of[i] >= 0 && of[i] < sum.Length) sum[of[i]] += by[i];
        int best = Array.IndexOf(sum, sum.Max());
        var name = doc.NodeName(bones[best]!.GetValue<int>());
        // a bone only known by its hash says nothing
        return name.StartsWith("node_") || name.StartsWith("0x") || name.Length == 8 && name.All(Uri.IsHexDigit) ? null : name.Replace('_', ' ');
    }

    // ---- changing ----

    /// <summary>Puts a piece's new UVs in; <paramref name="before"/> is what undo brings back.</summary>
    public void Keep(UvPiece piece, Vector2[] before)
    {
        if (piece.Uv.AsSpan().SequenceEqual(before)) return;
        _undo.Add((piece, before));
        if (_undo.Count > 100) _undo.RemoveAt(0);
        _redo.Clear();
        _unsaved = true;
    }

    public UvPiece? Undo() => Step(_undo, _redo);
    public UvPiece? Redo() => Step(_redo, _undo);

    private UvPiece? Step(List<(UvPiece Piece, Vector2[] Uv)> from, List<(UvPiece, Vector2[])> to)
    {
        if (from.Count == 0) return null;
        var (piece, uv) = from[^1];
        from.RemoveAt(from.Count - 1);
        to.Add((piece, (Vector2[])piece.Uv.Clone()));
        Set(piece, uv);
        _unsaved = true;
        return piece;
    }

    /// <summary>The values go into the piece's own list, which pieces can share.</summary>
    public static void Set(UvPiece piece, Vector2[] uv) => uv.CopyTo(piece.Uv, 0);

    // ---- saving ----

    /// <summary>Writes the model and its other distances into the mod; without changes they leave it.</summary>
    public async Task SaveAsync()
    {
        // what is changed while this is written stays unsaved
        _unsaved = false;
        try { await WriteAsync(); }
        catch { _unsaved = true; throw; }
    }

    private async Task WriteAsync()
    {
        var edited = Path.Combine(App.Settings.WorkFolder, "uv", "edited.glb");
        await Task.Run(() =>
        {
            foreach (var p in Pieces.DistinctBy(p => p.Accessor)) Put(p);
            _doc.SaveGlb(edited);
        });
        if (Changed)
        {
            // every distance is made from the UVs as the game stores them, rounded: opening the mod again starts from those,
            // and has to come to the same files
            var rounded = edited + ".rounded";
            await Backend.WriteUvsAsync(_parts[0].Raw, _parts[0].Virtual, _glb, edited, rounded);
            await Backend.ReadUvsAsync(rounded, _parts[0].Virtual, _glb, edited);
            File.Delete(rounded);
        }
        // a model of the mod's own that another editor wrote since it was opened is not written over
        if (Own)
            for (int i = 0; i < _parts.Count; i++)
                GameFile.CheckRevision(In(EditMod.Folder, _parts[i].Entry), _revisions[i]);
        for (int i = 0; i < _parts.Count; i++)
        {
            var part = _parts[i];
            var to = In(EditMod.Folder, part.Entry);
            var made = edited + ".out";
            int changed = Changed ? (await Backend.WriteUvsAsync(part.Raw, part.Virtual, _glb, edited, made))["report"]!["changed"]!.GetValue<int>() : 0;
            if (changed > 0)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                File.Move(made, to, true);
            }
            // the mod's own model stays, with its own UVs; the game's needs no copy in the mod
            else if (Own) File.Copy(part.Raw, to, true);
            else if (File.Exists(to)) File.Delete(to);
            if (Own) _revisions[i] = GameFile.Revision(to);
        }
    }

    private void Put(UvPiece p)
    {
        var accessor = _doc.Array("accessors")[p.Accessor]!;
        var view = _doc.Array("bufferViews")[accessor["bufferView"]!.GetValue<int>()]!;
        var buffer = _doc.Buffers[view["buffer"]!.GetValue<int>()];
        int at = (view["byteOffset"]?.GetValue<int>() ?? 0) + (accessor["byteOffset"]?.GetValue<int>() ?? 0), stride = view["byteStride"]?.GetValue<int>() ?? 8;
        for (int i = 0; i < p.Uv.Length; i++)
        {
            BitConverter.TryWriteBytes(buffer.AsSpan(at + i * stride), p.Uv[i].X);
            BitConverter.TryWriteBytes(buffer.AsSpan(at + i * stride + 4), p.Uv[i].Y);
        }
    }
}

/// <summary>What can be done to some of a piece's UVs at once. Each takes the UVs as they were and gives new ones.</summary>
public static class UvMoves
{
    public static (Vector2 Min, Vector2 Max)? Box(Vector2[] uv, bool[] picked)
    {
        Vector2 min = new(float.MaxValue), max = new(float.MinValue);
        for (int i = 0; i < uv.Length; i++)
            if (picked[i]) { min = Vector2.Min(min, uv[i]); max = Vector2.Max(max, uv[i]); }
        return min.X > max.X ? null : (min, max);
    }

    public static Vector2[] Each(Vector2[] uv, bool[] picked, Func<Vector2, Vector2> move)
    {
        var to = (Vector2[])uv.Clone();
        for (int i = 0; i < uv.Length; i++)
            if (picked[i]) to[i] = move(uv[i]);
        return to;
    }

    public static Vector2[] Shift(Vector2[] uv, bool[] picked, Vector2 by) => Each(uv, picked, p => p + by);
    public static Vector2[] Scale(Vector2[] uv, bool[] picked, Vector2 about, Vector2 by) => Each(uv, picked, p => about + (p - about) * by);

    /// <summary>Turns clockwise on the screen. <paramref name="aspect"/>: the texture's width over its height, so that nothing is sheared on it.</summary>
    public static Vector2[] Turn(Vector2[] uv, bool[] picked, Vector2 about, float degrees, float aspect)
    {
        var (sin, cos) = MathF.SinCos(degrees * MathF.PI / 180);
        return Each(uv, picked, p =>
        {
            float x = (p.X - about.X) * aspect, y = p.Y - about.Y;
            return new Vector2(about.X + (x * cos - y * sin) / aspect, about.Y + x * sin + y * cos);
        });
    }

    /// <summary>The picked points into a box, stretched or as large as they go without that.</summary>
    public static Vector2[] Fit(Vector2[] uv, bool[] picked, Vector2 min, Vector2 max, bool keepShape)
    {
        if (Box(uv, picked) is not { } b) return uv;
        var size = Vector2.Max(b.Max - b.Min, new Vector2(1e-6f));
        var by = (max - min) / size;
        if (keepShape) by = new Vector2(MathF.Min(by.X, by.Y));
        Vector2 from = (b.Min + b.Max) / 2, to = (min + max) / 2;
        return Each(uv, picked, p => to + (p - from) * by);
    }

    /// <summary>
    /// Lays each island out new: as it is seen from straight ahead, in its old place and as large as it was. With points
    /// picked that aren't whole islands, those of one island go together.
    /// </summary>
    public static Vector2[] Flatten(UvPiece piece, Vector2[] uv, bool[] picked, float aspect)
    {
        var to = (Vector2[])uv.Clone();
        var triangles = piece.Triangles;
        foreach (var island in Enumerable.Range(0, uv.Length).Where(i => picked[i] && piece.Island[i] >= 0).GroupBy(i => piece.Island[i]))
        {
            var normal = Vector3.Zero;
            double real = 0, area = 0;
            for (int i = 0; i + 2 < triangles.Length; i += 3)
            {
                int a = triangles[i], b = triangles[i + 1], c = triangles[i + 2];
                if (piece.Island[a] != island.Key || !picked[a] || !picked[b] || !picked[c]) continue;
                var n = Vector3.Cross(piece.Positions[b] - piece.Positions[a], piece.Positions[c] - piece.Positions[a]);
                normal += n;
                real += n.Length();
                Vector2 u = uv[b] - uv[a], v = uv[c] - uv[a];
                area += Math.Abs(u.X * v.Y - u.Y * v.X) * aspect;
            }
            if (normal.LengthSquared() < 1e-20f) continue;
            normal = Vector3.Normalize(normal);
            // up on the model is up on the texture; for something lying flat, its front is
            var up = MathF.Abs(normal.Y) < 0.9f ? Vector3.UnitY : -Vector3.UnitZ;
            var right = Vector3.Normalize(Vector3.Cross(up, normal));
            up = Vector3.Cross(normal, right);
            var points = island.ToArray();
            var flat = points.Select(i => new Vector2(Vector3.Dot(piece.Positions[i], right) / aspect, -Vector3.Dot(piece.Positions[i], up))).ToArray();
            float size = area > 1e-12 && real > 1e-12 ? (float)Math.Sqrt(area / real) : 1;
            var all = Enumerable.Repeat(true, points.Length).ToArray();
            if (Box(flat, all) is not { } f || Box(uv, OnlyOf(uv.Length, points)) is not { } was) continue;
            Vector2 from = (f.Min + f.Max) / 2, centre = (was.Min + was.Max) / 2;
            for (int k = 0; k < points.Length; k++) to[points[k]] = centre + (flat[k] - from) * size;
        }
        return to;
    }

    private static bool[] OnlyOf(int count, int[] points)
    {
        var r = new bool[count];
        foreach (int p in points) r[p] = true;
        return r;
    }

    /// <summary>Whether the game can hold these UVs: no point may leave the limits that was inside them.</summary>
    public static bool Holds(Vector2[] stock, Vector2[] uv)
    {
        static bool Out(Vector2 p) => !(MathF.Abs(p.X) <= UvModel.Limit - 0.001f && MathF.Abs(p.Y) <= UvModel.Limit - 0.001f);
        for (int i = 0; i < uv.Length; i++)
            if (Out(uv[i]) && !Out(stock[i])) return false;
        return true;
    }
}
