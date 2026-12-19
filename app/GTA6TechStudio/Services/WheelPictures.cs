using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>A small picture of every rim and tyre, drawn once from the game's models and kept in the work folder.</summary>
public static class WheelPictures
{
    private const int Size = 160, Fine = 2;
    private static Task<string>? _folder;
    /// <summary>Goes up when the pictures are drawn another way.</summary>
    private const string Kind = "2";

    /// <summary>The folder with the pictures, "rim_donk_001.png" and so on. The first time makes them, in about 15 seconds.</summary>
    public static Task<string> FolderAsync() => _folder is { IsFaulted: false } ? _folder : _folder = MakeAsync();

    public static string? Of(string folder, string model) => Path.Combine(folder, model + ".png") is var f && File.Exists(f) ? f : null;

    private static async Task<string> MakeAsync()
    {
        var root = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheel-pictures");
        var done = Path.Combine(root, "done.txt");
        var archive = Path.Combine(App.Settings.GameFolder, WheelCatalog.Archive.Split('/')[0]);
        if (File.Exists(done) && File.GetLastWriteTimeUtc(done) > File.GetLastWriteTimeUtc(archive) && await File.ReadAllTextAsync(done) == Kind) return root;
        var models = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheel-models");
        try
        {
            var result = await Vicerpf.ConvertAsync(Path.Combine(App.Settings.GameFolder, WheelCatalog.Archive.Replace('/', Path.DirectorySeparatorChar)), models);
            if (!Directory.Exists(models)) throw new ToolException(result.Combined);
            Directory.CreateDirectory(root);
            await Task.Run(() => Parallel.ForEach(Directory.EnumerateFiles(models, "*_mid.zdr.glb", SearchOption.AllDirectories), file =>
            {
                var name = Path.GetFileName(file)[..^"_mid.zdr.glb".Length];
                if (!name.StartsWith("rim_") && !name.StartsWith("tyre_")) return;
                try { File.WriteAllBytes(Path.Combine(root, name + ".png"), Pictures.PngAsync(Size, Size, Draw(GltfDocument.Load(file), name.StartsWith("tyre_"))).GetAwaiter().GetResult()); }
                catch (Exception ex) { App.Log($"wheel picture {name}: {ex.Message}"); }
            }));
            await File.WriteAllTextAsync(done, Kind);
        }
        finally
        {
            // only the pictures are kept: the models are 500 MB
            try { if (Directory.Exists(models)) await Task.Run(() => Directory.Delete(models, true)); } catch (IOException) { }
        }
        return root;
    }

    /// <summary>A picture of one model (a glTF of a rim or tyre) as the others are drawn.</summary>
    public static Task<byte[]> PngOfAsync(string glb, bool tyre) => Pictures.PngAsync(Size, Size, Draw(GltfDocument.Load(glb), tyre));

    /// <summary>The model from a little beside its outer face, lit from the upper left. BGRA.</summary>
    private static byte[] Draw(GltfDocument doc, bool tyre)
    {
        const int n = Size * Fine;
        var depth = new float[n * n];
        var light = new float[n * n];
        Array.Fill(depth, float.MinValue);
        // the outer face of a left wheel is towards -x; a tyre shows its tread
        var turn = Matrix4x4.CreateRotationY(MathF.PI / 2 + (tyre ? 0.75f : 0.35f)) * Matrix4x4.CreateRotationX(0.08f);
        var world = doc.WorldMatrices();
        var parts = new List<(Vector3[] P, Vector3[] N, int[] T)>();
        for (int node = 0; node < world.Length; node++)
        {
            if (doc.Array("nodes")[node]?["mesh"]?.GetValue<int>() is not int mesh) continue;
            foreach (var p in doc.Array("meshes")[mesh]!["primitives"]!.AsArray())
            {
                if (p?["attributes"]?["NORMAL"] is not { } normals || p["indices"] is not { } indices) continue;
                Vector3[] Read(int accessor, bool point)
                {
                    var f = doc.ReadFloats(accessor, out _);
                    // a tyre's model is as wide as it is tall; the game makes it narrow
                    var m = world[node] * (tyre ? Matrix4x4.CreateScale(0.38f, 1, 1) : Matrix4x4.Identity) * turn;
                    return Enumerable.Range(0, f.Length / 3).Select(i => new Vector3(f[3 * i], f[3 * i + 1], f[3 * i + 2])).Select(v => point ? Vector3.Transform(v, m) : Vector3.Normalize(Vector3.TransformNormal(v, m))).ToArray();
                }
                parts.Add((Read(p["attributes"]!["POSITION"]!.GetValue<int>(), true), Read(normals.GetValue<int>(), false), doc.ReadIndices(indices.GetValue<int>())));
            }
        }
        if (parts.Count == 0) return new byte[Size * Size * 4];
        Vector3 min = new(float.MaxValue), max = new(float.MinValue);
        foreach (var v in parts.SelectMany(p => p.P)) { min = Vector3.Min(min, v); max = Vector3.Max(max, v); }
        var mid = (min + max) / 2;
        float scale = n * 0.94f / Math.Max(max.X - min.X, max.Y - min.Y);
        var sun = Vector3.Normalize(new Vector3(-0.45f, 0.75f, 0.8f));
        foreach (var (pos, nrm, tri) in parts)
            for (int t = 0; t + 2 < tri.Length; t += 3)
            {
                int ia = tri[t], ib = tri[t + 1], ic = tri[t + 2];
                Vector2 At(Vector3 v) => new((v.X - mid.X) * scale + n / 2f, n / 2f - (v.Y - mid.Y) * scale);
                Vector2 a = At(pos[ia]), b = At(pos[ib]), c = At(pos[ic]);
                float area = (b.X - a.X) * (c.Y - a.Y) - (b.Y - a.Y) * (c.X - a.X);
                if (MathF.Abs(area) < 1e-6f) continue;
                int x0 = Math.Max(0, (int)MathF.Min(a.X, MathF.Min(b.X, c.X))), x1 = Math.Min(n - 1, (int)MathF.Ceiling(MathF.Max(a.X, MathF.Max(b.X, c.X))));
                int y0 = Math.Max(0, (int)MathF.Min(a.Y, MathF.Min(b.Y, c.Y))), y1 = Math.Min(n - 1, (int)MathF.Ceiling(MathF.Max(a.Y, MathF.Max(b.Y, c.Y))));
                for (int y = y0; y <= y1; y++)
                    for (int x = x0; x <= x1; x++)
                    {
                        float px = x + 0.5f, py = y + 0.5f;
                        float wc = ((b.X - a.X) * (py - a.Y) - (b.Y - a.Y) * (px - a.X)) / area, wb = ((px - a.X) * (c.Y - a.Y) - (py - a.Y) * (c.X - a.X)) / area, wa = 1 - wb - wc;
                        if (wa < 0 || wb < 0 || wc < 0) continue;
                        float z = wa * pos[ia].Z + wb * pos[ib].Z + wc * pos[ic].Z;
                        int i = y * n + x;
                        if (z <= depth[i]) continue;
                        depth[i] = z;
                        var normal = Vector3.Normalize(wa * nrm[ia] + wb * nrm[ib] + wc * nrm[ic]);
                        if (normal.Z < 0) normal = -normal;
                        float soft = Math.Max(0, Vector3.Dot(normal, sun)), shine = MathF.Pow(Math.Max(0, Vector3.Dot(normal, Vector3.Normalize(sun + Vector3.UnitZ))), 24);
                        // what lies deeper in the wheel is darker
                        float deep = Math.Clamp(1 - (max.Z - z) / Math.Max(0.001f, max.Z - min.Z) * 0.75f, 0.2f, 1);
                        light[i] = tyre ? 0.07f + 0.3f * soft + 0.1f * shine : (0.16f + 0.62f * soft + 0.45f * shine) * deep;
                    }
            }
        var px4 = new byte[Size * Size * 4];
        for (int y = 0; y < Size; y++)
            for (int x = 0; x < Size; x++)
            {
                float sum = 0;
                int on = 0;
                for (int dy = 0; dy < Fine; dy++)
                    for (int dx = 0; dx < Fine; dx++)
                        if ((y * Fine + dy) * n + x * Fine + dx is var i && depth[i] > float.MinValue) { sum += light[i]; on++; }
                if (on == 0) continue;
                byte v = (byte)Math.Clamp(sum / on * 255, 0, 255);
                int o = (y * Size + x) * 4;
                px4[o] = px4[o + 1] = px4[o + 2] = v;
                px4[o + 3] = (byte)(255 * on / (Fine * Fine));
            }
        return px4;
    }
}
