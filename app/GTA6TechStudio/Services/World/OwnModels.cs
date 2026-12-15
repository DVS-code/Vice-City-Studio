using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using System.Xml;
using System.Xml.Linq;

namespace GTA6TechStudio.Services.World;

/// <summary>
/// Models of the user's own (a .glb from Blender) put into the world. Each is built into a copy of a small prop of the game
/// (the carrier: its material and textures are the ones it is drawn with), added as a new entry beside the carrier, and
/// gets an archetype of its own in the carrier's type file, which the game always loads. The map files then place it by
/// name, as they place the game's own props. There is no collision: nothing can write the game's bounds yet.
/// </summary>
public static class OwnModels
{
    /// <summary>A plain concrete block, in a pack of props the game loads everywhere.</summary>
    public const string Carrier = "levels.rpf/levels/americas/props/roadside/am_utilities.rpf/prefab_am_concrete_base_01.zdr";
    private const uint CarrierArchetype = 0xF6C7F9FE;
    private const string TypeFile = "levels.rpf/levels/americas/props/roadside/am_utilities_metadata.rpf/am_utilities.ztyp";
    private const string Archetypes = "_0x018A3B1B", NameHash = "_0x9A77C7C5";
    public const float Far = 300;   // metres it is drawn within

    /// <summary>The number the map viewer knows it by: no model of the game has one like it.</summary>
    public static ulong Key(string name) => 0xF00D_0000_0000_0000UL | Vehicles.Joaat(name);

    /// <summary>The entry its drawable is in, in the mod.</summary>
    public static string Entry(string name) => $"{Carrier[..Carrier.LastIndexOf('/')]}/{name}.zdr";

    /// <summary>A name for a .glb: small letters, digits and _, starting vcs_, not one in use for another file.</summary>
    public static string NameFor(string glb, IEnumerable<MapEdit> edits)
    {
        var stem = new string(Path.GetFileNameWithoutExtension(glb).ToLowerInvariant().Select(c => c is >= 'a' and <= 'z' or >= '0' and <= '9' ? c : '_').ToArray()).Trim('_');
        if (stem.Length == 0) stem = "model";
        if (stem.Length > 40) stem = stem[..40];
        var taken = edits.Where(e => e.Own != null).GroupBy(e => e.Name).ToDictionary(g => g.Key, g => g.First().Own!);
        var name = "vcs_" + stem;
        for (int n = 2; taken.TryGetValue(name, out var file) && !string.Equals(file, Path.GetFileName(glb), StringComparison.OrdinalIgnoreCase); n++) name = $"vcs_{stem}_{n}";
        return name;
    }

    /// <summary>Copies a .glb into the mod's folder (beside map.json, where nothing goes into the game) and gives its name there.</summary>
    public static string Keep(string glb, string folder, string name)
    {
        Directory.CreateDirectory(folder);
        var file = name + ".glb";
        var to = Path.Combine(folder, file);
        if (!string.Equals(Path.GetFullPath(glb), Path.GetFullPath(to), StringComparison.OrdinalIgnoreCase)) File.Copy(glb, to, true);
        return file;
    }

    /// <summary>The map files' model id of a name: MurmurHash3 (x64, 128) of it, the low half, its bytes in hex.</summary>
    public static string ModelId(string name) =>
        string.Concat(BitConverter.GetBytes(Murmur(Encoding.UTF8.GetBytes(name.ToLowerInvariant()))).Select(b => b.ToString("x2", CultureInfo.InvariantCulture)));

    private static ulong Murmur(byte[] key)
    {
        const ulong c1 = 0x87c37b91114253d5, c2 = 0x4cf5ad432745937f;
        ulong h1 = 0, h2 = 0;
        int blocks = key.Length / 16;
        for (int i = 0; i < blocks; i++)
        {
            ulong k1 = BitConverter.ToUInt64(key, i * 16), k2 = BitConverter.ToUInt64(key, i * 16 + 8);
            h1 ^= ulong.RotateLeft(k1 * c1, 31) * c2;
            h1 = (ulong.RotateLeft(h1, 27) + h2) * 5 + 0x52dce729;
            h2 ^= ulong.RotateLeft(k2 * c2, 33) * c1;
            h2 = (ulong.RotateLeft(h2, 31) + h1) * 5 + 0x38495ab5;
        }
        var tail = key.AsSpan(blocks * 16);
        static ulong Word(ReadOnlySpan<byte> b) { ulong v = 0; for (int i = b.Length - 1; i >= 0; i--) v = v << 8 | b[i]; return v; }
        if (tail.Length > 8) h2 ^= ulong.RotateLeft(Word(tail[8..]) * c2, 33) * c1;
        if (tail.Length > 0) h1 ^= ulong.RotateLeft(Word(tail[..Math.Min(8, tail.Length)]) * c1, 31) * c2;
        h1 ^= (ulong)key.Length;
        h2 ^= (ulong)key.Length;
        h1 += h2;
        h2 += h1;
        h1 = Mix(h1);
        h2 = Mix(h2);
        return h1 + h2;
    }

    private static ulong Mix(ulong k)
    {
        k ^= k >> 33;
        k *= 0xff51afd7ed558ccd;
        k ^= k >> 33;
        k *= 0xc4ceb9fe1a85ec53;
        return k ^ (k >> 33);
    }

    /// <summary>
    /// Builds the drawables of the own models in use and gives them archetypes; takes out those of the ones no longer used.
    /// A drawable is built again when its .glb is newer.
    /// </summary>
    public static async Task SaveAsync(string folder, IEnumerable<MapEdit> before, IEnumerable<MapEdit> now)
    {
        var used = now.Where(e => e.Own != null).GroupBy(e => e.Name).ToDictionary(g => g.Key, g => g.First().Own!);
        var had = before.Where(e => e.Own != null).Select(e => e.Name).Distinct().ToList();
        if (used.Count == 0 && had.Count == 0) return;

        var built = new Dictionary<string, JsonNode>();
        foreach (var (name, file) in used)
        {
            var glb = Path.Combine(folder, file);
            if (!File.Exists(glb)) throw new ToolException($"{file} isn't in the mod's folder any more, so {name} can't be built. Put it back, or delete what uses it.");
            var box = Path.Combine(folder, Path.ChangeExtension(file, ".json"));
            var drawable = Path.Combine(folder, Entry(name).Replace('/', Path.DirectorySeparatorChar));
            if (File.Exists(drawable) && File.Exists(box) && File.GetLastWriteTimeUtc(drawable) >= File.GetLastWriteTimeUtc(glb))
                built[name] = JsonNode.Parse(await File.ReadAllTextAsync(box))!;
            else
            {
                var made = await Backend.MapOwnAsync(glb, name, Carrier, folder);
                await File.WriteAllTextAsync(box, new JsonObject { ["min"] = made["min"]!.DeepClone(), ["max"] = made["max"]!.DeepClone() }.ToJsonString());
                built[name] = made;
            }
        }
        foreach (var name in had.Where(n => !used.ContainsKey(n)))
        {
            var drawable = Path.Combine(folder, Entry(name).Replace('/', Path.DirectorySeparatorChar));
            if (File.Exists(drawable)) File.Delete(drawable);
        }

        var types = await GameFiles.OpenAsync(TypeFile);
        var mine = types.In(folder);
        var xml = XDocument.Load(File.Exists(mine) ? mine : types.Stock, LoadOptions.PreserveWhitespace);
        var list = xml.Root!.Element(Archetypes) ?? throw new ToolException($"{types.Name} has no archetypes.");
        var ours = had.Concat(used.Keys).Select(n => $"0x{Vehicles.Joaat(n):X8}").ToHashSet();
        foreach (var item in list.Elements("Item").Where(i => ours.Contains(i.Element(NameHash)?.Value.Trim() ?? "")).ToList())
        {
            if (item.PreviousNode is XText space) space.Remove();
            item.Remove();
        }
        var carrier = list.Elements("Item").FirstOrDefault(i => i.Element(NameHash)?.Value.Trim() == $"0x{CarrierArchetype:X8}")
            ?? throw new ToolException($"{types.Name} has no {Carrier[(Carrier.LastIndexOf('/') + 1)..]} in it any more: the game was updated.");
        foreach (var (name, box) in built.OrderBy(b => b.Key))
            list.Elements("Item").Last().AddAfterSelf(new XText("\n    "), Archetype(carrier, name, box));
        list.SetAttributeValue("n", list.Elements("Item").Count());

        var stock = XDocument.Load(types.Stock);
        if (Plain(xml.Root) == Plain(stock.Root!))
        {
            if (File.Exists(mine)) File.Delete(mine);
            return;
        }
        Directory.CreateDirectory(Path.GetDirectoryName(mine)!);
        using var s = new StreamWriter(mine, false, new UTF8Encoding(false));
        using var w = XmlWriter.Create(s, new XmlWriterSettings { Indent = false, Encoding = new UTF8Encoding(false), NewLineHandling = NewLineHandling.None });
        xml.Save(w);
    }

    private static string Plain(XElement e) => string.Concat(e.DescendantsAndSelf().Select(x => $"<{x.Name.LocalName}>{(x.HasElements ? "" : x.Value.Trim())}"));

    /// <summary>The carrier's archetype, made this model's: its drawable, its names, its size.</summary>
    private static XElement Archetype(XElement carrier, string name, JsonNode box)
    {
        static float[] V(JsonNode n) => n.AsArray().Select(v => v!.GetValue<float>()).ToArray();
        static string T(float v) => v.ToString("0.###", CultureInfo.InvariantCulture);
        var (lo, hi) = (V(box["min"]!), V(box["max"]!));
        var mid = lo.Zip(hi, (a, b) => (a + b) / 2).ToArray();
        float radius = MathF.Sqrt(lo.Zip(hi, (a, b) => (b - a) / 2).Sum(h => h * h));
        var id = ModelId(name);
        var hash = $"0x{Vehicles.Joaat(name):X8}";
        var stable = SHA256.HashData(Encoding.UTF8.GetBytes("vcs own model " + name));
        var item = new XElement(carrier);
        foreach (var (field, value) in new[]
        {
            ("_0x8BFB6095", id), ("_0x99D56B7B", id), ("_0xD76AC020", "0000000000000000"),
            ("_0xBF74DFA7", T(Far)), ("_0xD9EF8236", string.Join(", ", lo.Select(T))), ("_0xE78AA618", string.Join(", ", hi.Select(T))),
            ("_0xD61872FF", string.Join(", ", mid.Select(T))), ("_0x82E8C5DE", T(radius)),
            ("_0x66D9CB52", hash), ("name", hash), ("_0xD3C717FC", hash), (NameHash, hash),
            ("guid", BitConverter.ToUInt64(stable, 0).ToString(CultureInfo.InvariantCulture)), ("ID", Convert.ToHexString(stable, 8, 8).ToLowerInvariant()),
        })
            if (item.Element(field) is { } e) e.Value = value;
        return item;
    }
}
