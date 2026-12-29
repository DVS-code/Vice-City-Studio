using System.Globalization;
using System.Numerics;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Xml;
using System.Xml.Linq;

namespace GTA6TechStudio.Services.World;

/// <summary>
/// Models of the user's own (a .glb from Blender) put into the world. Each is built into a copy of a small prop of the game
/// (the carrier: its material and textures are the ones it is drawn with).
/// <para>
/// The game only knows the models of a type file it has loaded whole; without that it knows only the models some map
/// places (runs g14 to g17). So by default an own model is an add-on: its drawable is a new entry beside the carrier and
/// its archetype a new item of the carrier's type file, and Vice City Studio's mod loader asks the game to load that type
/// file whole and keep it (gamelink <c>types_keep</c>, as the game's own loader of listed type files does).
/// </para>
/// <para>
/// Where that can't run (another version of the game than the one the loader knows, or the user's choice for hosts
/// without the loader) an own model takes over a prop the maps do place, the one of the carrier's archive with the fewest
/// placements (its donor): its drawable is written in the donor's place, the donor's archetype is made the model's, and
/// the donor's own placements are taken out of the map files. Which donor each model has is kept in the mod
/// (<see cref="DonorsFile"/>); a donor's placements come back when it is freed, and a donor another saved mod uses is
/// not taken. Its collision is the carrier's box, fitted around the model by map-own (run g21: the player stands on it).
/// </para>
/// </summary>
public static class OwnModels
{
    /// <summary>A placement of a donor, and the entries of the map files that make it.</summary>
    public sealed record Placement(float[] Position, List<MapTarget> Targets);

    /// <summary>A prop the maps place, which an own model can take the place of.</summary>
    public sealed record Donor(string Name, string Archetype, string Entry, List<Placement> Placements);

    /// <summary>In a mod's folder: each own model's donor, by the model's name.</summary>
    public const string DonorsFile = "own-models.json";

    /// <summary>
    /// Whether own models are add-ons: the game's version is the one whose type store the mod loader knows (1.0.2.1),
    /// and the user didn't choose donors.
    /// </summary>
    public static bool AddOns => !App.Settings.OwnModelsTakeOverProps && Vicerpf.GameBuild() is { } build && build.StartsWith("1.0.2.1", StringComparison.Ordinal);

    /// <summary>
    /// Whether an own model of the mod needs building again: its .glb exported again or solid as something else since (newer than its drawable),
    /// or built by an older version (<see cref="Maker"/>). Then a save writes it even with nothing else changed.
    /// </summary>
    public static bool Stale(string folder, IEnumerable<MapEdit> edits)
    {
        var donors = Assigned(folder);
        foreach (var e in edits.Where(e => e.Own != null && !e.Deleted).DistinctBy(e => e.Name))
        {
            var glb = Path.Combine(folder, e.Own!);
            var box = Path.ChangeExtension(glb, ".json");
            var entry = donors.TryGetValue(e.Name, out var donor) ? $"{Carrier[..Carrier.LastIndexOf('/')]}/{donor}.zdr" : Entry(e.Name);
            var drawable = Path.Combine(folder, entry.Replace('/', Path.DirectorySeparatorChar));
            if (!File.Exists(glb)) continue;
            if (!File.Exists(drawable) || !File.Exists(box) || Changed(glb) > File.GetLastWriteTimeUtc(drawable)) return true;
            try { if (!OfThisMaker(JsonNode.Parse(File.ReadAllText(box)))) return true; }
            catch (JsonException) { return true; }
        }
        return false;
    }

    /// <summary>Goes up when own models and what places them are written another way, so a save writes those of before again. Up to 0.7.0 (no number)
    /// nothing stood on them in the game; up to 0.7.3 (1) they had colours only.</summary>
    private const int Maker = 2;

    private static bool OfThisMaker(JsonNode? built) => built?["pieces"] != null && built["maker"]?.GetValue<int>() >= Maker;

    /// <summary>
    /// Whether the mod's own models were saved the other way (with donors while they are add-ons now, or the other way
    /// round): then a save writes them again even with nothing changed.
    /// </summary>
    public static async Task<bool> OtherWayAsync(string folder, IEnumerable<MapEdit> edits)
    {
        bool donors = File.Exists(Path.Combine(folder, DonorsFile));
        if (AddOns) return donors;
        if (!donors) return edits.Any(e => e.IsChanged && e.Own != null);
        // a donor that can't be one any more (an unplaced prop an earlier version took, say)
        var eligible = await EligibleAsync();
        return Assigned(folder).Values.Any(d => !eligible.Any(e => e.Name.Equals(d, StringComparison.OrdinalIgnoreCase)));
    }

    /// <summary>
    /// The donors an own model can take: those whose archetype has no extensions (lights, effects and the like, which the
    /// model would get; and a type file's lists can't be made shorter).
    /// </summary>
    private static async Task<List<Donor>> EligibleAsync()
    {
        var all = await DonorsAsync();
        var file = (await GameFiles.OpenAsync(TypeFile)).Stock;
        var written = File.GetLastWriteTimeUtc(file);
        if (_eligible is { } known && known.Of == written) return known.List;
        var stock = (await Task.Run(() => XDocument.Load(file))).Root!.Element(Archetypes)!;
        var plain = stock.Elements("Item").Where(i => i.Element("Extensions") is not { HasElements: true }).Select(i => i.Element(NameHash)?.Value.Trim() ?? "").ToHashSet(StringComparer.OrdinalIgnoreCase);
        _eligible = (written, all.Where(d => plain.Contains(d.Archetype)).ToList());
        return _eligible.Value.List;
    }

    private static (DateTime Of, List<Donor> List)? _eligible;

    private static List<Donor>? _donors;

    /// <summary>The props of the carrier's archive placed a few times, fewest first (asked once a session: it needs the map's index).</summary>
    public static async Task<List<Donor>> DonorsAsync()
    {
        if (_donors != null) return _donors;
        var node = await Backend.MapDonorsAsync(Carrier[..Carrier.LastIndexOf('/')]);
        static float[] V(JsonNode? n) => n!.AsArray().Select(v => v!.GetValue<float>()).ToArray();
        _donors = node["donors"]!.AsArray().Select(d => new Donor(
            d!["name"]!.GetValue<string>(), d["archetype"]!.GetValue<string>(), d["entry"]!.GetValue<string>(),
            d["placements"]!.AsArray().Select(p => new Placement(V(p!["position"]), p["targets"]!.AsArray()
                .Select(t => new MapTarget(t!["file"]!.GetValue<string>(), t["kind"]!.GetValue<string>(), t["archetype"]!.GetValue<uint>(), V(t["position"]))).ToList())).ToList())).ToList();
        return _donors;
    }

    /// <summary>A donor by name: from the list, or (one the list no longer has, as the unplaced props an earlier version took) its name alone.</summary>
    private static Donor Known(string name, Dictionary<string, Donor> byName) =>
        byName.TryGetValue(name, out var d) ? d : new Donor(name, $"0x{Vehicles.Joaat(name):X8}", $"{Carrier[..Carrier.LastIndexOf('/')]}/{name}.zdr", new());

    private static Dictionary<string, string> Assigned(string folder) => MapEdits.Kept<Dictionary<string, string>>(folder, DonorsFile);

    /// <summary>The donors other saved mods have (not this one, nor a save of it under way).</summary>
    private static HashSet<string> TakenElsewhere(string folder)
    {
        var self = Path.GetFileName(Path.TrimEndingDirectorySeparator(folder));
        int cut = self.IndexOf(".saving-", StringComparison.Ordinal);
        if (cut >= 0) self = self[..cut];
        var taken = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var projects = App.Settings.ProjectsFolder;
        if (!Directory.Exists(projects)) return taken;
        foreach (var dir in Directory.EnumerateDirectories(projects))
        {
            var name = Path.GetFileName(dir);
            if (name.Equals(self, StringComparison.OrdinalIgnoreCase) || name.Contains(".saving-", StringComparison.Ordinal)) continue;
            // another mod's list that is damaged doesn't keep this one from being saved
            try { taken.UnionWith(Assigned(dir).Values); }
            catch (ToolException) { }
        }
        return taken;
    }

    /// <summary>
    /// Gives each own model in use a donor when own models aren't add-ons, keeping the ones it had, and writes the list into
    /// the mod. Also gives the donors it had that are free again (all of them, for add-ons).
    /// </summary>
    public static async Task<(Dictionary<string, Donor> Now, List<Donor> Freed)> AssignAsync(string folder, IEnumerable<MapEdit> now)
    {
        var names = AddOns ? new List<string>() : now.Where(e => e.Own != null).Select(e => e.Name).Distinct().OrderBy(n => n, StringComparer.Ordinal).ToList();
        var had = Assigned(folder);
        if (names.Count == 0 && had.Count == 0) return (new(), new());
        // all of them to find the ones it had (a freed one's placements come back), the eligible ones to take
        var byName = (await DonorsAsync()).ToDictionary(d => d.Name, StringComparer.OrdinalIgnoreCase);
        var donors = names.Count > 0 ? await EligibleAsync() : new List<Donor>();
        var elsewhere = TakenElsewhere(folder);
        var result = new Dictionary<string, Donor>();
        foreach (var name in names)
            if (had.TryGetValue(name, out var d) && donors.FirstOrDefault(e => e.Name.Equals(d, StringComparison.OrdinalIgnoreCase)) is { } donor && !elsewhere.Contains(d)) result[name] = donor;
        foreach (var name in names.Where(n => !result.ContainsKey(n)))
        {
            var free = donors.FirstOrDefault(d => !elsewhere.Contains(d.Name) && !result.Values.Contains(d))
                ?? throw new ToolException($"Only {donors.Count} props of the game can take the place of your own models, and all are in use (by this mod or other saved mods). Delete an own model, here or in another mod, to free one.");
            result[name] = free;
        }
        var freed = had.Values.Where(d => !result.Values.Any(r => r.Name.Equals(d, StringComparison.OrdinalIgnoreCase))).Select(d => Known(d, byName)).ToList();
        var file = Path.Combine(folder, DonorsFile);
        if (result.Count > 0)
        {
            Directory.CreateDirectory(folder);
            await File.WriteAllTextAsync(file, JsonSerializer.Serialize(result.ToDictionary(r => r.Key, r => r.Value.Name), new JsonSerializerOptions { WriteIndented = true }));
        }
        else if (File.Exists(file)) File.Delete(file);
        return (result, freed);
    }

    /// <summary>
    /// The donors' placements, as edits that take them out of the map files (made at each save from the donors, not kept
    /// in map.json: a freed donor's come back by being among the edits before).
    /// </summary>
    public static IEnumerable<MapEdit> Removals(IEnumerable<Donor> donors) =>
        donors.SelectMany(d => d.Placements.Select(p => new MapEdit
        {
            Name = d.Name, Archetype = Vehicles.Joaat(d.Name), Stock = Matrix4x4.CreateTranslation(p.Position[0], p.Position[2], -p.Position[1]),
            Now = Matrix4x4.CreateTranslation(p.Position[0], p.Position[2], -p.Position[1]), Deleted = true, AnyTurn = true, Targets = p.Targets,
        }));

    /// <summary>A plain concrete block, in a pack of props the game loads everywhere.</summary>
    public const string Carrier = "levels.rpf/levels/americas/props/roadside/am_utilities.rpf/prefab_am_concrete_base_01.zdr";
    private const uint CarrierArchetype = 0xF6C7F9FE;
    private const string TypeFile = "levels.rpf/levels/americas/props/roadside/am_utilities_metadata.rpf/am_utilities.ztyp";
    private const string Archetypes = "_0x018A3B1B", NameHash = "_0x9A77C7C5";
    public const float Far = 300;   // metres it is drawn within

    /// <summary>The number the map viewer knows it by: no model of the game has one like it.</summary>
    public static ulong Key(string name) => 0xF00D_0000_0000_0000UL | Vehicles.Joaat(name);

    /// <summary>The entry its drawable is in, in the mod.</summary>
    // ---------- looks: the .glb's picture in a texture no one sees ----------

    /// <summary>Which store texture each own model of the mod shows its picture in.</summary>
    public const string LooksFile = "own-textures.json";

    /// <summary>The props' texture stores (loose files under the game's data/ttdb).</summary>

    /// <summary>A store's texture an own model's picture goes into: its hash (16 hex digits), its store, its size.</summary>
    public sealed record Look(string Texture, string Store, uint Width, uint Height, Sheet? Bumps = null, Sheet? Shine = null);

    /// <summary>A new texture of a store for a material's bumps or its shine.</summary>
    public sealed record Sheet(string Texture, string Store)
    {
        public string FileIn(string folder) => StoreTexture.DdsIn(folder, Store, Texture);
        /// <summary>What the piece needs of it: the one it has (<paramref name="had"/>), a new one, or none.</summary>
        public static Sheet? For(string folder, Sheet? had, bool wanted)
        {
            if (wanted) return had ?? NewSheet();
            if (had != null && File.Exists(had.FileIn(folder))) File.Delete(had.FileIn(folder));
            return null;
        }
        private static Sheet NewSheet() { var (texture, store) = StoreTexture.New(StoreTexture.Props); return new Sheet(texture, store); }
    }


    private static Dictionary<string, Look> Looks(string folder) => MapEdits.Kept<Dictionary<string, Look>>(folder, LooksFile);

    private static void SaveLooks(string folder, Dictionary<string, Look> looks)
    {
        var file = Path.Combine(folder, LooksFile);
        if (looks.Count == 0) { if (File.Exists(file)) File.Delete(file); }
        else File.WriteAllText(file, JsonSerializer.Serialize(looks));
    }

    private static void DropLook(string folder, Look look)
    {
        var picture = StoreTexture.FileIn(folder, look.Store, look.Texture);
        if (File.Exists(picture)) File.Delete(picture);
        Sheet.For(folder, look.Bumps, false);
        Sheet.For(folder, look.Shine, false);
    }

    /// <summary>A texture for a new picture, of a size all the props' stores have.</summary>
    private static Look NewLook()
    {
        var (texture, store) = StoreTexture.New(StoreTexture.Props);
        return new Look(texture, store, 1024, 1024);
    }

    // ---------- pieces: each material of a model its own drawable, so each shows its own picture ----------

    /// <summary>The name of piece <paramref name="k"/> of an own model (the first is the model's own name).</summary>
    public static string PieceName(string name, int k) => k == 0 ? name : $"{name}_m{k}";

    /// <summary>How many pieces a model is built in at most, as map.rs has it.</summary>
    private const int MostPieces = 64;

    private static readonly Dictionary<string, (DateTime When, string Solid, Backend.OwnPieces Built)> KnownPieces = new(StringComparer.OrdinalIgnoreCase);

    private static async Task<Backend.OwnPieces> BuiltAsync(string glb)
    {
        var (when, solid) = (File.GetLastWriteTimeUtc(glb), SolidOf(glb));
        if (KnownPieces.TryGetValue(glb, out var known) && known.When == when && known.Solid == solid) return known.Built;
        var built = await Backend.MapOwnPiecesAsync(glb, solid);
        KnownPieces[glb] = (when, solid, built);
        return built;
    }

    /// <summary>What an add-on can be solid as: the backend's name for it, and what it is called.</summary>
    public static readonly (string Id, string Name)[] Solids = { ("box", "A box around it"), ("boxes", "Its shape, in boxes"), ("none", "Nothing") };

    /// <summary>Where a mod keeps what its own model is solid as, beside the model; without the file it is a box.</summary>
    private static string SolidFile(string glb) => Path.ChangeExtension(glb, ".solid");

    /// <summary>When the model, or what it is solid as, was last changed.</summary>
    private static DateTime Changed(string glb) => new[] { glb, SolidFile(glb) }.Where(File.Exists).Max(File.GetLastWriteTimeUtc);

    public static string SolidOf(string glb)
    {
        try { return File.Exists(SolidFile(glb)) && File.ReadAllText(SolidFile(glb)).Trim() is var id && Solids.Any(s => s.Id == id) ? id : Solids[0].Id; }
        catch (IOException) { return Solids[0].Id; }
    }

    public static void SetSolid(string glb, string id) => File.WriteAllText(SolidFile(glb), id);

    /// <summary>What of the model of <paramref name="file"/> (in the mod's folder) doesn't come into the game as it is; null when all does.</summary>
    public static async Task<string?> LossAsync(string folder, string file)
    {
        var built = await BuiltAsync(Path.Combine(folder, file));
        var notes = new List<string>();
        // in a prop's place it is built in one piece
        if (AddOns && built.Left > 0) notes.Add($"{built.Left} of its {built.Materials} materials don't fit and are left out.");
        if (built.Stretched.Count > 0) notes.Add($"The picture of {string.Join(", ", built.Stretched.Take(3))}{(built.Stretched.Count > 3 ? " and others" : "")} repeats too often and is stretched.");
        return notes.Count == 0 ? null : string.Join("\n", notes);
    }

    /// <summary>
    /// What to size a model by that looks made in centimetres or millimetres, which a .glb can't say (it is in metres); null
    /// when it doesn't look so. Ground may be that wide: a flat one is left alone.
    /// </summary>
    public static (float By, string Unit)? Unit(Vector3 size)
    {
        float wide = MathF.Max(size.X, MathF.Max(size.Y, size.Z));
        if (size.Y < wide * 0.05f) return null;
        return wide >= 2000 ? (0.001f, "millimetres") : wide >= 60 ? (0.01f, "centimetres") : null;
    }

    /// <summary>
    /// The pieces the model of <paramref name="file"/> (in the mod's folder) is built in: one a material, as an add-on;
    /// one piece (null: the whole model, as before 0.6.3) in a donor's place.
    /// </summary>
    public static async Task<List<Backend.OwnPiece?>> PiecesAsync(string folder, string file, bool addOn)
    {
        if (!addOn) return new() { null };
        var pieces = (await BuiltAsync(Path.Combine(folder, file))).Pieces.Select(p => (Backend.OwnPiece?)p).ToList();
        if (pieces.Count == 0) pieces.Add(null);
        return pieces;
    }

    /// <summary>The names of the pieces of the own model <paramref name="name"/>, as the map files place them.</summary>
    public static async Task<List<string>> PieceNamesAsync(string folder, string name, string file, bool addOn) =>
        (await PiecesAsync(folder, file, addOn)).Select((_, k) => PieceName(name, k)).ToList();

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

    /// <summary>What a changed copy of a model is called: a name no file of the mod has yet, since an undo goes back to the one before.</summary>
    public static string StemFor(string model, bool own, string folder)
    {
        var stem = own ? Regex.Replace(Regex.Replace(model, "^vcs_", ""), @"_\d+$", "") : model + "_edit";
        if (stem.Length > 36) stem = stem[..36].TrimEnd('_');
        for (int n = 1; ; n++)
            if (((n == 1 ? stem : $"{stem}_{n}") is var one) && !File.Exists(Path.Combine(folder, $"vcs_{one}.glb"))) return one;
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
    /// A drawable is built again when its .glb is newer. A model with a donor (in <paramref name="donors"/>) goes in the
    /// donor's place; one without is an add-on.
    /// </summary>
    public static async Task SaveAsync(string folder, IEnumerable<MapEdit> before, IEnumerable<MapEdit> now, Dictionary<string, Donor> donors, List<Donor> freed)
    {
        var used = now.Where(e => e.Own != null).GroupBy(e => e.Name).ToDictionary(g => g.Key, g => g.First().Own!);
        var had = before.Where(e => e.Own != null).Select(e => e.Name).Distinct().ToList();
        if (used.Count == 0 && had.Count == 0 && freed.Count == 0) return;
        static string At(string folder, string entry) => Path.Combine(folder, entry.Replace('/', Path.DirectorySeparatorChar));
        string EntryOf(string name) => donors.TryGetValue(name, out var d) ? d.Entry : Entry(name);

        // the drawables no longer wanted where they are: of models gone, or moved between add-on and donor
        foreach (var name in had.Concat(used.Keys).Distinct())
            if (!(used.ContainsKey(name) && !donors.ContainsKey(name)) && File.Exists(At(folder, Entry(name)))) File.Delete(At(folder, Entry(name)));
        foreach (var donor in freed)
            if (File.Exists(At(folder, donor.Entry))) File.Delete(At(folder, donor.Entry));
        // and the further pieces of models gone
        foreach (var name in had.Where(n => !used.ContainsKey(n)))
            for (int k = 1; k < MostPieces; k++)
                if (File.Exists(At(folder, Entry(PieceName(name, k))))) File.Delete(At(folder, Entry(PieceName(name, k))));

        var looks = Looks(folder);

        var built = new Dictionary<string, JsonNode>();
        var wanted = new HashSet<string>();
        foreach (var (name, file) in used)
        {
            var glb = Path.Combine(folder, file);
            if (!File.Exists(glb)) throw new ToolException($"{file} isn't in the mod's folder any more, so {name} can't be built. Put it back, or delete what uses it.");
            var box = Path.Combine(folder, Path.ChangeExtension(file, ".json"));
            var addOn = !donors.ContainsKey(name);
            var pieces = await PiecesAsync(folder, file, addOn);
            var names = pieces.Select((_, k) => PieceName(name, k)).ToList();
            wanted.UnionWith(names);
            // the pieces of an earlier build that this one hasn't
            for (int k = pieces.Count; k < MostPieces; k++)
                if (File.Exists(At(folder, Entry(PieceName(name, k))))) File.Delete(At(folder, Entry(PieceName(name, k))));
            var known = File.Exists(box) ? JsonNode.Parse(await File.ReadAllTextAsync(box)) : null;
            var drawables = names.Select((n, k) => At(folder, k == 0 ? EntryOf(name) : Entry(n))).ToList();
            // built before models had looks, or pieces, of their own: built again
            var changed = Changed(glb);
            if (OfThisMaker(known) && known!["pieces"] is JsonArray prior && prior.Count == names.Count && drawables.All(f => File.Exists(f) && File.GetLastWriteTimeUtc(f) >= changed))
            {
                for (int k = 0; k < names.Count; k++) built[names[k]] = prior[k]!;
                continue;
            }
            var ways = new Look?[pieces.Count];
            for (int k = 0; k < pieces.Count; k++)
            {
                var piece = pieces[k];
                looks.TryGetValue(names[k], out var look);
                // the collision piece draws nothing, so it needs no picture
                if (piece?.Collision == true) { if (look != null) { DropLook(folder, look); looks.Remove(names[k]); look = null; } }
                else
                {
                    look ??= NewLook();
                    look = look with { Bumps = Sheet.For(folder, look.Bumps, piece?.Bumps == true), Shine = Sheet.For(folder, look.Shine, piece?.Shine == true) };
                }
                ways[k] = look;
            }
            // each piece writes files of its own, so a few are built at once
            using var few = new SemaphoreSlim(4);
            async Task<JsonNode> BuildAsync(int k)
            {
                await few.WaitAsync();
                try
                {
                    var look = ways[k];
                    return await Backend.MapOwnAsync(glb, names[k], Carrier, folder, k == 0 && donors.TryGetValue(name, out var d) ? d.Name : null,
                        look == null ? null : (look.Texture, look.Width, look.Height, StoreTexture.FileIn(folder, look.Store, look.Texture)), pieces[k],
                        look?.Bumps is { } bumps ? $"{bumps.Texture}={bumps.FileIn(folder)}" : null, look?.Shine is { } shine ? $"{shine.Texture}={shine.FileIn(folder)}" : null);
                }
                finally { few.Release(); }
            }
            var ones = await Task.WhenAll(Enumerable.Range(0, pieces.Count).Select(BuildAsync));
            var made = new JsonArray();
            for (int k = 0; k < pieces.Count; k++)
            {
                var (look, one) = (ways[k], ones[k]);
                // a piece without a picture or colour of its own keeps the concrete, and no texture
                if (look != null && one["texture"] == null) { DropLook(folder, look); looks.Remove(names[k]); }
                else if (look != null) looks[names[k]] = look;
                var entry = new JsonObject { ["min"] = one["min"]!.DeepClone(), ["max"] = one["max"]!.DeepClone(), ["look"] = one["texture"]?.GetValue<string>() ?? "" };
                made.Add(entry);
                built[names[k]] = entry.DeepClone();
            }
            await File.WriteAllTextAsync(box, new JsonObject { ["maker"] = Maker, ["pieces"] = made }.ToJsonString());
        }
        // the pictures of pieces gone
        foreach (var gone in looks.Keys.Where(n => !wanted.Contains(n)).ToList())
        {
            DropLook(folder, looks[gone]);
            looks.Remove(gone);
        }
        SaveLooks(folder, looks);

        var types = await GameFiles.OpenAsync(TypeFile);
        var mine = types.In(folder);
        var xml = XDocument.Load(File.Exists(mine) ? mine : types.Stock, LoadOptions.PreserveWhitespace);
        var list = xml.Root!.Element(Archetypes) ?? throw new ToolException($"{types.Name} has no archetypes.");
        // the add-ons' items
        var ours = had.Concat(used.Keys).SelectMany(n => Enumerable.Range(0, MostPieces).Select(k => PieceName(n, k))).Select(n => $"0x{Vehicles.Joaat(n):X8}").ToHashSet();
        foreach (var item in list.Elements("Item").Where(i => ours.Contains(i.Element(NameHash)?.Value.Trim() ?? "")).ToList())
        {
            if (item.PreviousNode is XText space) space.Remove();
            item.Remove();
        }
        var stock = XDocument.Load(types.Stock);
        var stockList = stock.Root!.Element(Archetypes)!;
        XElement? Of(XElement l, string archetype) => l.Elements("Item").FirstOrDefault(i => i.Element(NameHash)?.Value.Trim().Equals(archetype, StringComparison.OrdinalIgnoreCase) == true);
        // a donor freed, or taken again, is the game's first
        foreach (var donor in freed.Concat(donors.Values))
            if (Of(list, donor.Archetype) is { } item && Of(stockList, donor.Archetype) is { } was) item.ReplaceWith(new XElement(was));
        var carrier = Of(list, $"0x{CarrierArchetype:X8}")
            ?? throw new ToolException($"{types.Name} has no {Carrier[(Carrier.LastIndexOf('/') + 1)..]} in it any more: the game was updated.");
        foreach (var (name, box) in built.OrderBy(b => b.Key, StringComparer.Ordinal))
        {
            if (donors.TryGetValue(name, out var donor))
            {
                var item = Of(list, donor.Archetype) ?? throw new ToolException($"{types.Name} has no {donor.Name} in it any more: the game was updated. Delete {name} and add it again.");
                item.ReplaceWith(DonorArchetype(carrier, item, box));
            }
            else list.Elements("Item").Last().AddAfterSelf(new XText("\n    "), AddOnArchetype(carrier, name, box));
        }
        list.SetAttributeValue("n", list.Elements("Item").Count());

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

    private static string T(float v) => v.ToString("0.###", CultureInfo.InvariantCulture);

    /// <summary>The box fields of an archetype: far, min, max, middle, radius.</summary>
    private static (string Field, string Value)[] Size(JsonNode box)
    {
        static float[] V(JsonNode n) => n.AsArray().Select(v => v!.GetValue<float>()).ToArray();
        var (lo, hi) = (V(box["min"]!), V(box["max"]!));
        var mid = lo.Zip(hi, (a, b) => (a + b) / 2).ToArray();
        float radius = MathF.Sqrt(lo.Zip(hi, (a, b) => (b - a) / 2).Sum(h => h * h));
        return new[]
        {
            ("_0xBF74DFA7", T(Far)), ("_0xD9EF8236", string.Join(", ", lo.Select(T))), ("_0xE78AA618", string.Join(", ", hi.Select(T))),
            ("_0xD61872FF", string.Join(", ", mid.Select(T))), ("_0x82E8C5DE", T(radius)),
        };
    }

    /// <summary>The carrier's archetype, made an add-on's: its drawable, its names and ids, its size.</summary>
    private static XElement AddOnArchetype(XElement carrier, string name, JsonNode box)
    {
        var id = ModelId(name);
        var hash = $"0x{Vehicles.Joaat(name):X8}";
        var stable = SHA256.HashData(Encoding.UTF8.GetBytes("vcs own model " + name));
        var item = new XElement(carrier);
        foreach (var (field, value) in new[]
        {
            ("_0x8BFB6095", id), ("_0x99D56B7B", id), ("_0xD76AC020", "0000000000000000"),
            ("_0x66D9CB52", hash), ("name", hash), ("_0xD3C717FC", hash), (NameHash, hash),
            ("guid", BitConverter.ToUInt64(stable, 0).ToString(CultureInfo.InvariantCulture)), ("ID", Convert.ToHexString(stable, 8, 8).ToLowerInvariant()),
        }.Concat(Size(box)))
            if (item.Element(field) is { } e) e.Value = value;
        return item;
    }

    /// <summary>The carrier's archetype, made the donor's (its drawable, names and ids stay the donor's), the model's size.</summary>
    private static XElement DonorArchetype(XElement carrier, XElement donor, JsonNode box)
    {
        var item = new XElement(carrier);
        foreach (var field in new[] { "_0x8BFB6095", "_0x99D56B7B", "_0x66D9CB52", "name", "_0xD3C717FC", NameHash, "guid", "ID" })
            if (item.Element(field) is { } e && donor.Element(field) is { } d) e.Value = d.Value;
        foreach (var (field, value) in new[] { ("_0xD76AC020", "0000000000000000") }.Concat(Size(box)))
            if (item.Element(field) is { } e) e.Value = value;
        return item;
    }
}
