using System.IO.Compression;
using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A glTF 2.0 asset (.glb, or .gltf with its buffers and images), kept as its JSON plus its buffers.</summary>
public sealed class GltfDocument
{
    public JsonObject Json { get; }
    public List<byte[]> Buffers { get; }
    /// <summary>Folder that relative URIs resolve against (null for a GLB read from memory).</summary>
    public string? BaseFolder { get; }
    public string SourcePath { get; }

    internal GltfDocument(JsonObject json, List<byte[]> buffers, string? baseFolder, string sourcePath)
    {
        Json = json;
        Buffers = buffers;
        BaseFolder = baseFolder;
        SourcePath = sourcePath;
    }

    public JsonArray Array(string key) => Json[key] as JsonArray ?? new JsonArray();

    /// <summary>Reads a .glb, a .gltf, or a .zip holding one .glb/.gltf scene (extracted to a temp folder).</summary>
    public static GltfDocument Load(string path)
    {
        var ext = Path.GetExtension(path).ToLowerInvariant();
        if (ext == ".zip")
        {
            if (Forza.IsCarFile(path)) return Load(Forza.ToGlb(path));
            var folder = Path.Combine(Path.GetTempPath(), "GTA6TechStudio", "zip", Path.GetFileNameWithoutExtension(path) + "_" +
                                      File.GetLastWriteTimeUtc(path).Ticks.ToString("x"));
            if (!Directory.Exists(folder))
            {
                // under its name only once it is all there
                var part = $"{folder}.{Guid.NewGuid():N}";
                try
                {
                    ZipFile.ExtractToDirectory(path, part);
                    if (!Directory.Exists(folder)) Directory.Move(part, folder);
                }
                finally { if (Directory.Exists(part)) Directory.Delete(part, true); }
            }
            var scene = Directory.EnumerateFiles(folder, "*.*", SearchOption.AllDirectories)
                .Where(f => f.EndsWith(".glb", StringComparison.OrdinalIgnoreCase) || f.EndsWith(".gltf", StringComparison.OrdinalIgnoreCase))
                .OrderBy(f => f.Length)
                .FirstOrDefault() ?? throw new InvalidDataException("The ZIP holds no .glb or .gltf scene.");
            return Load(scene);
        }

        var bytes = File.ReadAllBytes(path);
        var baseFolder = Path.GetDirectoryName(path);
        if (bytes.Length >= 12 && BitConverter.ToUInt32(bytes, 0) == 0x46546C67) // "glTF"
            return ReadGlb(bytes, baseFolder, path);

        var json = JsonNode.Parse(bytes) as JsonObject ?? throw new InvalidDataException("Not a glTF file.");
        return new GltfDocument(json, LoadBuffers(json, null, baseFolder), baseFolder, path);
    }

    private static GltfDocument ReadGlb(byte[] bytes, string? baseFolder, string path)
    {
        int offset = 12;
        JsonObject? json = null;
        byte[]? bin = null;
        while (offset + 8 <= bytes.Length)
        {
            int length = BitConverter.ToInt32(bytes, offset);
            uint type = BitConverter.ToUInt32(bytes, offset + 4);
            var chunk = bytes.AsSpan(offset + 8, length);
            if (type == 0x4E4F534A) json = JsonNode.Parse(chunk) as JsonObject; // JSON
            else if (type == 0x004E4942) bin = chunk.ToArray(); // BIN
            offset += 8 + length;
        }
        if (json == null) throw new InvalidDataException("The GLB has no JSON chunk.");
        return new GltfDocument(json, LoadBuffers(json, bin, baseFolder), baseFolder, path);
    }

    private static List<byte[]> LoadBuffers(JsonObject json, byte[]? glbBin, string? baseFolder)
    {
        var list = new List<byte[]>();
        if (json["buffers"] is not JsonArray buffers) return list;
        foreach (var buffer in buffers)
        {
            var uri = buffer?["uri"]?.GetValue<string>();
            if (uri == null) list.Add(glbBin ?? System.Array.Empty<byte>());
            else list.Add(ReadUri(uri, baseFolder));
        }
        return list;
    }

    private static byte[] ReadUri(string uri, string? baseFolder)
    {
        if (uri.StartsWith("data:", StringComparison.OrdinalIgnoreCase))
        {
            var comma = uri.IndexOf(',');
            return Convert.FromBase64String(uri[(comma + 1)..]);
        }
        var file = Path.Combine(baseFolder ?? "", Uri.UnescapeDataString(uri).Replace('/', Path.DirectorySeparatorChar));
        return File.ReadAllBytes(file);
    }

    // ---------- accessors ----------

    private static int ComponentSize(int componentType) => componentType switch
    {
        5120 or 5121 => 1,
        5122 or 5123 => 2,
        5125 or 5126 => 4,
        _ => throw new InvalidDataException($"Unknown component type {componentType}")
    };

    private static int ComponentCount(string type) => type switch
    {
        "SCALAR" => 1, "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, "MAT4" => 16, "MAT3" => 9, "MAT2" => 4,
        _ => throw new InvalidDataException($"Unknown accessor type {type}")
    };

    /// <summary>Accessor <paramref name="index"/> as floats (normalized integers are scaled to 0..1 / -1..1).</summary>
    public float[] ReadFloats(int index, out int components)
    {
        var accessor = Array("accessors")[index]!.AsObject();
        int count = accessor["count"]!.GetValue<int>();
        int componentType = accessor["componentType"]!.GetValue<int>();
        components = ComponentCount(accessor["type"]!.GetValue<string>());
        bool normalized = accessor["normalized"]?.GetValue<bool>() ?? false;
        var result = new float[count * components];
        if (accessor["bufferView"] == null) return result; // all zeros (sparse not handled)

        var view = Array("bufferViews")[accessor["bufferView"]!.GetValue<int>()]!.AsObject();
        var buffer = Buffers[view["buffer"]!.GetValue<int>()];
        int start = (view["byteOffset"]?.GetValue<int>() ?? 0) + (accessor["byteOffset"]?.GetValue<int>() ?? 0);
        int elementSize = ComponentSize(componentType) * components;
        int stride = view["byteStride"]?.GetValue<int>() ?? elementSize;
        int size = ComponentSize(componentType);

        for (int i = 0; i < count; i++)
        {
            int at = start + i * stride;
            for (int c = 0; c < components; c++)
            {
                int p = at + c * size;
                float v = componentType switch
                {
                    5126 => BitConverter.ToSingle(buffer, p),
                    5121 => normalized ? buffer[p] / 255f : buffer[p],
                    5120 => normalized ? Math.Max((sbyte)buffer[p] / 127f, -1f) : (sbyte)buffer[p],
                    5123 => normalized ? BitConverter.ToUInt16(buffer, p) / 65535f : BitConverter.ToUInt16(buffer, p),
                    5122 => normalized ? Math.Max(BitConverter.ToInt16(buffer, p) / 32767f, -1f) : BitConverter.ToInt16(buffer, p),
                    5125 => BitConverter.ToUInt32(buffer, p),
                    _ => 0
                };
                result[i * components + c] = v;
            }
        }
        return result;
    }

    public int[] ReadInts(int index)
    {
        var floats = ReadFloats(index, out _);
        var ints = new int[floats.Length];
        for (int i = 0; i < floats.Length; i++) ints[i] = (int)floats[i];
        return ints;
    }

    /// <summary>Index accessors are read exactly (uint32 indices above 2^24 would lose precision as floats).</summary>
    public int[] ReadIndices(int index)
    {
        var accessor = Array("accessors")[index]!.AsObject();
        int count = accessor["count"]!.GetValue<int>();
        int componentType = accessor["componentType"]!.GetValue<int>();
        var view = Array("bufferViews")[accessor["bufferView"]!.GetValue<int>()]!.AsObject();
        var buffer = Buffers[view["buffer"]!.GetValue<int>()];
        int start = (view["byteOffset"]?.GetValue<int>() ?? 0) + (accessor["byteOffset"]?.GetValue<int>() ?? 0);
        int size = ComponentSize(componentType);
        int stride = view["byteStride"]?.GetValue<int>() ?? size;
        var result = new int[count];
        for (int i = 0; i < count; i++)
        {
            int p = start + i * stride;
            result[i] = componentType switch
            {
                5121 => buffer[p],
                5123 => BitConverter.ToUInt16(buffer, p),
                _ => (int)BitConverter.ToUInt32(buffer, p)
            };
        }
        return result;
    }

    // ---------- nodes ----------

    public Matrix4x4 LocalMatrix(int node)
    {
        var n = Array("nodes")[node]!.AsObject();
        if (n["matrix"] is JsonArray m && m.Count == 16)
        {
            var f = m.Select(x => x!.GetValue<float>()).ToArray();
            // glTF matrices are column-major; System.Numerics is row-major with row vectors: the same memory layout.
            return new Matrix4x4(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);
        }
        var t = n["translation"] is JsonArray ta ? new Vector3(ta[0]!.GetValue<float>(), ta[1]!.GetValue<float>(), ta[2]!.GetValue<float>()) : Vector3.Zero;
        var r = n["rotation"] is JsonArray ra
            ? new Quaternion(ra[0]!.GetValue<float>(), ra[1]!.GetValue<float>(), ra[2]!.GetValue<float>(), ra[3]!.GetValue<float>())
            : Quaternion.Identity;
        var s = n["scale"] is JsonArray sa ? new Vector3(sa[0]!.GetValue<float>(), sa[1]!.GetValue<float>(), sa[2]!.GetValue<float>()) : Vector3.One;
        return Matrix4x4.CreateScale(s) * Matrix4x4.CreateFromQuaternion(r) * Matrix4x4.CreateTranslation(t);
    }

    /// <summary>Parent index of every node (-1 for roots).</summary>
    public int[] Parents()
    {
        var nodes = Array("nodes");
        var parents = Enumerable.Repeat(-1, nodes.Count).ToArray();
        for (int i = 0; i < nodes.Count; i++)
        {
            if (nodes[i]?["children"] is JsonArray children)
                foreach (var c in children) parents[c!.GetValue<int>()] = i;
        }
        return parents;
    }

    /// <summary>World matrix of every node at rest.</summary>
    public Matrix4x4[] WorldMatrices()
    {
        var nodes = Array("nodes");
        var parents = Parents();
        var world = new Matrix4x4[nodes.Count];
        var done = new bool[nodes.Count];
        Matrix4x4 Get(int i)
        {
            if (done[i]) return world[i];
            var local = LocalMatrix(i);
            world[i] = parents[i] < 0 ? local : local * Get(parents[i]);
            done[i] = true;
            return world[i];
        }
        for (int i = 0; i < nodes.Count; i++) Get(i);
        return world;
    }

    public string NodeName(int node) => Array("nodes")[node]?["name"]?.GetValue<string>() ?? $"node_{node}";

    /// <summary>The bytes of image <paramref name="index"/> (embedded or from its file), or null.</summary>
    public byte[]? ImageBytes(int index)
    {
        var image = Array("images")[index]?.AsObject();
        if (image == null) return null;
        try
        {
            if (image["bufferView"] is JsonNode bv)
            {
                var view = Array("bufferViews")[bv.GetValue<int>()]!.AsObject();
                var buffer = Buffers[view["buffer"]!.GetValue<int>()];
                int start = view["byteOffset"]?.GetValue<int>() ?? 0;
                int length = view["byteLength"]!.GetValue<int>();
                return buffer.AsSpan(start, length).ToArray();
            }
            var uri = image["uri"]?.GetValue<string>();
            return uri == null ? null : ReadUri(uri, BaseFolder);
        }
        catch
        {
            return null;
        }
    }

    /// <summary>The image a texture index points at.</summary>
    public int? TextureImage(int texture)
    {
        var t = Array("textures")[texture]?.AsObject();
        if (t == null) return null;
        if (t["source"] is JsonNode s) return s.GetValue<int>();
        // KHR_texture_basisu / EXT_texture_webp and similar put the source in an extension.
        if (t["extensions"] is JsonObject ext)
            foreach (var kv in ext)
                if (kv.Value?["source"] is JsonNode es) return es.GetValue<int>();
        return null;
    }

    // ---------- writing ----------

    /// <summary>Writes the document as one GLB: every buffer merged into the BIN chunk, file images embedded.</summary>
    public void SaveGlb(string path)
    {
        var json = Json.DeepClone().AsObject();
        using var bin = new MemoryStream();
        var bufferStarts = new List<long>();
        foreach (var buffer in Buffers)
        {
            Pad(bin);
            bufferStarts.Add(bin.Position);
            bin.Write(buffer);
        }
        if (json["bufferViews"] is JsonArray views)
        {
            foreach (var view in views)
            {
                var v = view!.AsObject();
                int b = v["buffer"]!.GetValue<int>();
                v["buffer"] = 0;
                v["byteOffset"] = (v["byteOffset"]?.GetValue<long>() ?? 0) + bufferStarts[b];
            }
        }
        if (json["images"] is JsonArray images)
        {
            var viewList = json["bufferViews"] as JsonArray ?? new JsonArray();
            json["bufferViews"] = viewList;
            for (int i = 0; i < images.Count; i++)
            {
                var image = images[i]!.AsObject();
                if (image["uri"] == null) continue;
                var bytes = ImageBytes(i);
                if (bytes == null) continue;
                Pad(bin);
                viewList.Add(new JsonObject { ["buffer"] = 0, ["byteOffset"] = bin.Position, ["byteLength"] = bytes.Length });
                bin.Write(bytes);
                image.Remove("uri");
                image["bufferView"] = viewList.Count - 1;
                image["mimeType"] ??= IsPng(bytes) ? "image/png" : "image/jpeg";
            }
        }
        Pad(bin);
        json["buffers"] = new JsonArray(new JsonObject { ["byteLength"] = bin.Length });

        var jsonBytes = Encoding.UTF8.GetBytes(json.ToJsonString(new JsonSerializerOptions { WriteIndented = false }));
        int jsonPadded = (jsonBytes.Length + 3) & ~3;
        int total = 12 + 8 + jsonPadded + 8 + (int)bin.Length;

        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        using var output = File.Create(path);
        using var w = new BinaryWriter(output);
        w.Write(0x46546C67u);
        w.Write(2u);
        w.Write((uint)total);
        w.Write((uint)jsonPadded);
        w.Write(0x4E4F534Au);
        w.Write(jsonBytes);
        for (int i = jsonBytes.Length; i < jsonPadded; i++) w.Write((byte)0x20);
        w.Write((uint)bin.Length);
        w.Write(0x004E4942u);
        w.Write(bin.ToArray());
    }

    private static void Pad(Stream s)
    {
        while (s.Position % 4 != 0) s.WriteByte(0);
    }

    private static bool IsPng(byte[] b) => b.Length > 4 && b[0] == 0x89 && b[1] == 0x50;
}
