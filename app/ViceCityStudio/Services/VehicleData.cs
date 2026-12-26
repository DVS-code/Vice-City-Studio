using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A version the game builds of a vehicle: the list of its parts, and the colour that stands for its paint (red, green, blue, 255 from the lowest byte up, linear).</summary>
public sealed record VehicleRecipe(uint Name, uint Vehicle, uint[] Parts, uint Colour);

/// <summary>What a car's paint is like: the game's part for each of the body's three layers of paint. All are in recipes of the game's.</summary>
public sealed record PaintCoat(string Id, string Name, uint[] Parts)
{
    public static readonly PaintCoat[] All =
    {
        new("gloss", "Gloss", new uint[] { 0xFB76CEB1, 0x6FDFBF3F, 0xF33FD98E }),
        new("metallic", "Metallic", new uint[] { 0x11682522, 0x642A68CA, 0xDE2F9A81 }),
        new("flake", "Metal flake", new uint[] { 0x5AA0677C, 0x80F7B8A4, 0x5AF820C9 }),
        new("pearl", "Pearl", new uint[] { 0xC5B6704A, 0x9CB3DDF1, 0x68F821B8 }),
        new("shift", "Colour shift", new uint[] { 0xC66B774D, 0x9B841B5B, 0x807D555D }),
        new("satin", "Satin", new uint[] { 0xE3F888F4, 0xCDC6CD1E, 0x2CC959A4 }),
        new("matte", "Matte", new uint[] { 0x630AF3E6, 0xF36E3644, 0xFE2C6D59 }),
        new("anodized", "Anodized", new uint[] { 0xB9FDD85A, 0x9EDC4DB3, 0x14BE0963 }),
        new("chrome", "Chrome", new uint[] { 0xD7D4FABA, 0xE82E4E98, 0x147395C8 }),
        new("brushed", "Brushed steel", new uint[] { 0x8A9D3F38, 0x61920338, 0x9DBE557E }),
    };

    public static PaintCoat? Of(string? id) => All.FirstOrDefault(f => f.Id == id);
}

/// <summary>The colour the game paints a vehicle: one a mod gives all its recipes in place of theirs.</summary>
public static class VehiclePaint
{
    private static double ToLinear(double s) => s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
    private static double ToScreen(double l) => l <= 0.0031308 ? l * 12.92 : 1.055 * Math.Pow(l, 1 / 2.4) - 0.055;

    public static (byte R, byte G, byte B) Bytes(string c) => (Convert.ToByte(c[..2], 16), Convert.ToByte(c[2..4], 16), Convert.ToByte(c[4..6], 16));

    /// <summary>A colour of the screen (RRGGBB) as the backend has it, linear.</summary>
    public static string Linear(string c) => string.Concat(new[] { Bytes(c).R, Bytes(c).G, Bytes(c).B }.Select(v => ((int)Math.Round(ToLinear(v / 255.0) * 255)).ToString("X2")));

    /// <summary>What a linear RRGGBB is on the screen.</summary>
    public static (byte R, byte G, byte B) Screen(string linear)
    {
        byte Of(int at) => (byte)Math.Round(ToScreen(Convert.ToByte(linear.Substring(at, 2), 16) / 255.0) * 255);
        return (Of(0), Of(2), Of(4));
    }

    private const string Items = "B411FA7E", Kit = "E89B8540", Colour = "5BDC13E3", Puts = "61E1E572", PaletteOf = "C8D27281", Palette = "F1379639", PutKind = "C328E66E";

    private static uint Packed(int r, int g, int b) => 0xFF000000 | (uint)(b << 16 | g << 8 | r);

    /// <summary>The copies <paramref name="common"/> has of a paint of a mod's own: its palette, what puts that on, and the parts.</summary>
    public static HashSet<DataChanges.Copy> MadeIn(DataChanges common)
    {
        var made = common.Copies.Where(c => c.In == Items && (c.Of.EndsWith(":" + Palette) || c.Of.EndsWith(":" + PutKind))).ToHashSet();
        var puts = made.Where(c => c.Of.EndsWith(":" + PutKind)).Select(c => "0x" + c.As).ToHashSet();
        made.UnionWith(common.Copies.Where(c => c.In == Items && c.Lists.TryGetValue(Puts, out var on) && on.Any(puts.Contains)));
        return made;
    }

    /// <summary>
    /// Every version of the vehicle in this colour (RRGGBB as on the screen), or in its own (null). A version has a part for the colour of each of
    /// the body's three layers of paint, which names a palette: the mod gets a palette of its own with three such parts, made after the
    /// game's paint that is nearest, and the tint of that paint's shine, or the game's nearest to <paramref name="shine"/>.
    /// <paramref name="finish"/>: what every version's paint is like (<see cref="PaintCoat"/>), or null for its own.
    /// <paramref name="cabin"/>: the colour (RRGGBB) of what is in the cabin's own, by the game's nearest.
    /// </summary>
    public static async Task WriteAsync(string folder, VehicleChanges changes, string vehicle, string? colour, string? shine = null, string? finish = null, string? cabin = null)
    {
        uint of = Vehicles.Joaat(vehicle);
        var to = changes.Of(of);
        var common = DataChanges.Read(folder, VehicleData.Common);
        var before = MadeIn(common);
        bool had = common.Copies.RemoveAll(before.Contains) > 0;
        var data = await VehicleData.GetAsync();
        var like3 = PaintCoat.Of(finish);
        // a mod saved with a finish before has it in its recipes still
        bool finished = like3 != null || data.Recipes.Any(r => r.Vehicle == of && to.Lists.TryGetValue($"{Items}[{r.Name:X8}]/{Kit}", out var l)
            && !Finishes(data, l.Now.Select(h => Convert.ToUInt32(h[2..], 16))).SetEquals(Finishes(data, r.Parts)));
        bool Cabined(uint[] stock, IEnumerable<uint> now) => now.Any(p => data.PaintSlots.TryGetValue(p, out var s) && data.CabinSlots.Contains(s) && !stock.Contains(p));
        uint[] Now(VehicleRecipe r) => to.Lists.TryGetValue($"{Items}[{r.Name:X8}]/{Kit}", out var l) ? l.Now.Select(h => Convert.ToUInt32(h[2..], 16)).ToArray() : r.Parts;
        if (data.CabinPiece == null || data.CabinPaints.All(p => p.Tint || p.Colour == null)) cabin = null;
        bool cabined = cabin != null || data.Recipes.Any(r => r.Vehicle == of && Cabined(r.Parts, Now(r)));
        if (colour == null && !had && !finished && !cabined && !to.Values.Keys.Any(k => k.EndsWith("/" + Colour))) return;
        var mine = before.Select(c => Convert.ToUInt32(c.As, 16)).ToHashSet();
        var put = new Dictionary<uint, uint>();
        uint seen = 0;
        if (colour != null)
        {
            var (r, g, b) = Bytes(colour);
            uint Name(string what) => Vehicles.Joaat($"vcs_paint_{what}_{colour}".ToLowerInvariant());
            var near = data.Paints.Where(p => !p.Tint && p.Colour != null && data.Paints.Any(t => t.Tint && t.Palette == p.Palette)).MinBy(p => Apart(p.Colour!.Value, colour))
                ?? throw new ToolException("The game's car paints were not found. A game update may have changed them.");
            common.Copies.Add(new(Items, $"{near.Palette:X8}:{Palette}", $"{Name("palette"):X8}", new(StringComparer.Ordinal) { [Colour] = $"{Packed(r, g, b)}" }, new(StringComparer.Ordinal)));
            var lit = shine == null ? null : Shines(data).MinBy(s => Apart(s.Colour, shine)).Parts;
            foreach (var layer in data.Paints.GroupBy(p => p.Layer))
            {
                var like = layer.FirstOrDefault(p => !p.Tint && p.Palette == near.Palette) ?? layer.First(p => !p.Tint);
                var (puts, part) = (Name($"put{layer.Key}"), Name($"part{layer.Key}"));
                common.Copies.Add(new(Items, $"{like.Puts:X8}:{PutKind}", $"{puts:X8}", new(StringComparer.Ordinal) { [PaletteOf] = DataChanges.Hash(Name("palette")) }, new(StringComparer.Ordinal)));
                common.Copies.Add(new(Items, $"{like.Part:X8}", $"{part:X8}", new(StringComparer.Ordinal), new(StringComparer.Ordinal) { [Puts] = new[] { DataChanges.Hash(puts) } }));
                foreach (var p in layer.Where(p => !p.Tint).Select(p => p.Slot).Distinct()) put[p] = part;
                // black has five: its own, and those of four paints that change colour with the light, which all put the same thing on
                if (lit != null) { foreach (var p in lit.Where(p => p.Layer == layer.Key)) put[p.Slot] = p.Part; }
                else if (layer.Where(p => p.Tint && p.Palette == near.Palette).MinBy(p => layer.Count(o => o.Puts == p.Puts)) is { } tint) put[tint.Slot] = tint.Part;
            }
            // what stands for a bright paint in the game's own versions is darker than the paint
            var l = new[] { r, g, b }.Select(v => ToLinear(v / 255.0)).ToArray();
            double less = 255 / (1 + 4.5 * (0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]));
            seen = Packed((int)Math.Round(l[0] * less), (int)Math.Round(l[1] * less), (int)Math.Round(l[2] * less));
        }
        if (like3 != null)
        {
            if (data.Finishes.Count != 3 || like3.Parts.Where((p, i) => !data.Finishes[i].Parts.Contains(p)).Any()) throw new ToolException($"The game has no {like3.Name.ToLowerInvariant()} paint any more. A game update may have changed it.");
            for (int i = 0; i < 3; i++) put[data.Finishes[i].Slot] = like3.Parts[i];
        }
        if (cabin != null)
        {
            var near = data.CabinPaints.Where(p => !p.Tint && p.Colour != null).MinBy(p => Apart(p.Colour!.Value, cabin))!;
            put[near.Slot] = near.Part;
            if (data.CabinPaints.Where(p => p.Tint).OrderBy(p => p.Palette == near.Palette ? 0 : 1).ThenBy(p => p.Shine is { } s ? Apart(s, cabin) : double.MaxValue).FirstOrDefault() is { } tint) put[tint.Slot] = tint.Part;
            put[data.CabinPiece!.Value.Slot] = data.CabinPiece.Value.Part;
        }
        foreach (var r in data.Recipes.Where(r => r.Vehicle == of))
        {
            var (at, value) = ($"{Items}[{r.Name:X8}]/{Kit}", $"{Items}[{r.Name:X8}]/{Colour}");
            to.Values.Remove(value);
            if (colour != null && seen != r.Colour) to.Values[value] = ($"{r.Colour}", $"{seen}");
            var now = to.Lists.TryGetValue(at, out var list) ? list.Now.Select(h => Convert.ToUInt32(h[2..], 16)).ToArray() : r.Parts;
            bool was = Cabined(r.Parts, now);
            if (colour == null && !finished && cabin == null && !was && !now.Any(mine.Contains)) continue;
            now = now.Where(p => !mine.Contains(p)).ToArray();
            if (was) now = Apply(data, r.Parts, now, new()).ToArray();
            // the finish the mod had before, unless there is another
            if (like3 == null && !Finishes(data, now).SetEquals(Finishes(data, r.Parts))) now = Apply(data, r.Parts, now, new()).ToArray();
            var parts = Apply(data, r.Parts, now, put);
            to.Lists.Remove(at);
            if (!parts.SequenceEqual(r.Parts)) to.Lists[at] = (DataChanges.Hashes(r.Parts), DataChanges.Hashes(parts));
        }
        common.Write(folder, VehicleData.Common);
    }

    private static HashSet<uint> Finishes(VehicleData data, IEnumerable<uint> parts) => parts.Where(p => data.Finishes.Any(f => f.Parts.Contains(p))).ToHashSet();

    private static double Apart(uint c, string to)
    {
        var (r, g, b) = Bytes(to);
        double Of(int at, byte to) => Math.Pow((int)(c >> at & 255) - to, 2);   // signed: a uint less than the byte would come round to four billion
        return Of(0, r) + Of(8, g) + Of(16, b);
    }

    /// <summary>The game's shines that every layer of paint has: the colour, and the part for each.</summary>
    private static IEnumerable<(uint Colour, BodyPaint[] Parts)> Shines(VehicleData data)
    {
        int layers = data.Paints.Select(p => p.Layer).Distinct().Count();
        // the parts of the paints that change colour with the light put the same thing on, which isn't a tint of their own
        var shared = data.Paints.Where(p => p.Tint).GroupBy(p => p.Puts).Where(g => g.Count() > 1).Select(g => g.Key).ToHashSet();
        return data.Paints.Where(p => p.Tint && p.Shine != null && !shared.Contains(p.Puts)).GroupBy(p => p.Palette)
            .Select(g => (g.First().Shine!.Value, g.DistinctBy(p => p.Layer).ToArray())).Where(s => s.Item2.Length == layers);
    }

    /// <summary>A version's parts with the paint <paramref name="put"/> (the part for each slot), or the paint it has in the game where that is empty.</summary>
    private static List<uint> Apply(VehicleData data, uint[] stock, uint[] now, Dictionary<uint, uint> put)
    {
        var slots = data.PaintSlots;
        var list = now.ToList();
        void Put(uint slot, uint part)
        {
            int at = list.FindIndex(p => slots.GetValueOrDefault(p) == slot);
            if (at >= 0) list[at] = part; else list.Add(part);
        }
        if (put.Count == 0)
        {
            // back to the game's: a set comes back too, and what it brings goes
            foreach (var p in stock.Where(p => slots.ContainsKey(p))) Put(slots[p], p);
            foreach (var p in stock.Where(p => data.PaintSets.ContainsKey(p) && !list.Contains(p)))
            {
                list.RemoveAll(x => data.PaintSets[p].Any(s => s.Part == x) && !stock.Contains(x));
                list.Add(p);
            }
            list.RemoveAll(p => slots.ContainsKey(p) && !stock.Contains(p));
            return list.ToHashSet().SetEquals(stock) ? stock.ToList() : list;
        }
        // a set brings paint of its own: its parts go on by themselves, in place of others in their slots
        var known = data.PaintSets.Values.SelectMany(s => s).Concat(slots.Select(s => (Part: s.Key, Slot: s.Value))).DistinctBy(p => p.Part).ToDictionary(p => p.Part, p => p.Slot);
        var sets = list.Where(p => data.PaintSets.TryGetValue(p, out var its) && its.Any(s => put.ContainsKey(s.Slot))).ToList();
        foreach (var (part, slot) in sets.SelectMany(s => data.PaintSets[s]))
        {
            list.RemoveAll(p => p == part || slot != 0 && known.GetValueOrDefault(p) == slot);
            list.Add(part);
        }
        list.RemoveAll(sets.Contains);
        foreach (var (slot, part) in put) Put(slot, part);
        return list;
    }
}

/// <summary>A paint for a vehicle's body: the part, its slot and layer (0 to 2), what it puts on, and the palette that names. A <paramref name="Tint"/> is that of its shine.</summary>
/// <param name="Colour">red, green, blue from the lowest byte up, as on the screen</param>
/// <param name="Shine">the same of a tint: what the paint shines in</param>
public sealed record BodyPaint(uint Part, uint Slot, int Layer, bool Tint, uint Puts, uint Palette, uint? Colour, uint? Shine = null);

/// <summary>What lights a vehicle up: its groups of lamps. <paramref name="Also"/>: the other vehicles that have the same one.</summary>
/// <param name="Common">in the file of what the vehicles share, not the one of the vehicles</param>
public sealed record LightRecord(uint Name, bool Common, int Recipes, uint[] Groups, uint[] Also);

/// <summary>Lamps of one kind (<paramref name="Slot"/>) that go together, as a pair of headlights.</summary>
public sealed record LampGroup(uint Name, uint Slot, bool Common, VehicleLamp[] Lamps);

/// <summary>A lamp: the bone it hangs on and the light it shines, one of a light model's.</summary>
public sealed record VehicleLamp(uint Name, uint Bone, string Model, uint Light, float[] Turn, float[] At);

/// <summary>What a light does: its colour (0 to 255), power, reach in metres and the angles its beam is full within and ends at.</summary>
/// <param name="Picture">the pattern it shines, a picture of the game's stores (16 hex digits), or null for a plain beam</param>
public sealed record LightValues(double[] Colour, double Power, double Reach, double Inner, double Outer, string? Picture = null);

/// <summary>A part of a vehicle's kit, which the game can fit to it: the slot it goes into, and its models.</summary>
public sealed record VehicleOption(uint Part, uint Slot, OptionElement[] Models);

/// <summary>A model of a <see cref="VehicleOption"/>: its id (16 hex digits), the bone it hangs on and those it hides.</summary>
public sealed record OptionElement(uint Name, string Model, uint Bone, uint[] Hides, bool Common);

/// <param name="Extension">which of the model's extensions holds it</param>
public sealed record ModelLight(int Extension, LightValues[] Lights);

/// <summary>How a license plate looks: what the kit's part puts on, and which of that (<paramref name="PicturesAs"/>) names its set of pictures (<paramref name="Pictures"/>).</summary>
public sealed record PlateStyle(uint Part, uint[] On, uint? PicturesAs, uint? Pictures);

/// <summary>The parts of the vehicles' kits that are license plates: their styles, what holds them, the switch for one at the front, the fixed texts
/// (eight characters) and what makes a text up.</summary>
public sealed record PlateParts(IReadOnlyDictionary<uint, PlateStyle> Styles, IReadOnlySet<uint> Mounts, IReadOnlySet<uint> Fronts, IReadOnlyDictionary<uint, string> Texts, IReadOnlySet<uint> Controls)
{
    public bool Any(uint part) => Styles.ContainsKey(part) || Mounts.Contains(part) || Fronts.Contains(part) || Texts.ContainsKey(part) || Controls.Contains(part);
}

/// <summary>The game's recipes, tuning options, lamps and lights of all vehicles, read straight from its data by vicerpf (<c>vehicles</c>).</summary>
public sealed class VehicleData
{
    public const string Lights = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/lights_and_vehicleinfo.zmt";
    public const string Common = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/common_vehicle.zmt";

    public IReadOnlyList<VehicleRecipe> Recipes { get; private init; } = Array.Empty<VehicleRecipe>();
    /// <summary>Rims and tyres only one vehicle has.</summary>
    public IReadOnlySet<uint> Rims { get; private init; } = new HashSet<uint>();
    public IReadOnlySet<uint> Tyres { get; private init; } = new HashSet<uint>();
    public IReadOnlyDictionary<uint, LightRecord[]> Cars { get; private init; } = new Dictionary<uint, LightRecord[]>();
    public IReadOnlyDictionary<uint, LampGroup> Groups { get; private init; } = new Dictionary<uint, LampGroup>();
    /// <summary>The light models by their id (16 hex digits), each with its lights by name.</summary>
    public IReadOnlyDictionary<string, (int Index, uint Name, IReadOnlyDictionary<uint, ModelLight> Lights)> Models { get; private init; } = new Dictionary<string, (int, uint, IReadOnlyDictionary<uint, ModelLight>)>();

    /// <summary>What the vehicles' kits have, by the vehicle.</summary>
    public IReadOnlyDictionary<uint, VehicleOption[]> Options { get; private init; } = new Dictionary<uint, VehicleOption[]>();

    public PlateParts Plates { get; private init; } = new(new Dictionary<uint, PlateStyle>(), new HashSet<uint>(), new HashSet<uint>(), new Dictionary<uint, string>(), new HashSet<uint>());

    public IReadOnlyList<BodyPaint> Paints { get; private init; } = Array.Empty<BodyPaint>();
    /// <summary>For each of a body's three layers of paint, the slot of what it is like and the parts that go there.</summary>
    public IReadOnlyList<(uint Slot, IReadOnlySet<uint> Parts)> Finishes { get; private init; } = Array.Empty<(uint, IReadOnlySet<uint>)>();
    /// <summary>The slot of each part that is a paint of a body, or says what one is like.</summary>
    public IReadOnlyDictionary<uint, uint> PaintSlots { get; private init; } = new Dictionary<uint, uint>();
    /// <summary>The parts that are sets with paint in them: the parts of each, with their slots.</summary>
    public IReadOnlyDictionary<uint, (uint Part, uint Slot)[]> PaintSets { get; private init; } = new Dictionary<uint, (uint, uint)[]>();

    /// <summary>The colours a cabin can have, and the tints of their shine.</summary>
    public IReadOnlyList<BodyPaint> CabinPaints { get; private init; } = Array.Empty<BodyPaint>();
    /// <summary>The slots of a cabin's first colour and of what takes it.</summary>
    public IReadOnlySet<uint> CabinSlots { get; private init; } = new HashSet<uint>();
    /// <summary>The part that gives the cabin's leather that colour, and its slot; null: the game has none.</summary>
    public (uint Slot, uint Part)? CabinPiece { get; private init; }
    private const uint CabinLeather = 0xF95B2EB3;

    /// <summary>The steps of ride height: what a part lifts the front (axle 0) or the rear (1) by, in metres.</summary>
    public IReadOnlyDictionary<uint, (int Axle, double Metres)> Heights { get; private init; } = new Dictionary<uint, (int, double)>();
    /// <summary>The vehicles whose kits have them.</summary>
    public IReadOnlySet<uint> Lifted { get; private init; } = new HashSet<uint>();

    /// <summary>The recipes' parts that are a livery or stand for none.</summary>
    public IReadOnlySet<uint> Liveries { get; private init; } = new HashSet<uint>();

    private static Task<VehicleData>? _one;
    private static string _of = "";

    public static Task<VehicleData> GetAsync()
    {
        var game = App.Settings.GameFolder;
        if (_one is { IsFaulted: false } && _of == game) return _one;
        _of = game;
        return _one = LoadAsync(game);
    }

    private static async Task<VehicleData> LoadAsync(string game)
    {
        var file = Path.Combine(App.Settings.WorkFolder, "vehicles", "data.json");
        var newest = new[] { Path.Combine(game, "packs.rpf"), Path.Combine(game, "levels.rpf"), Path.Combine(game, "data.rpf"), ToolRunner.ToolPath(Vicerpf.Exe) }.Max(File.GetLastWriteTimeUtc);
        if (!File.Exists(file) || File.GetLastWriteTimeUtc(file) < newest)
        {
            var part = file + ".part";
            var result = await Vicerpf.VehiclesAsync(game, part);
            if (!result.Ok || !File.Exists(part)) throw new ToolException($"The game's vehicles could not be read.\n{result.Combined}");
            File.Move(part, file, true);
        }
        return await Task.Run(() => Read(JsonNode.Parse(File.ReadAllBytes(file))!.AsObject()));
    }

    internal static uint Hex(JsonNode? n) => uint.Parse(n!.GetValue<string>(), NumberStyles.HexNumber, CultureInfo.InvariantCulture);
    private static uint[] Hashes(JsonNode? n) => n?.AsArray().Select(Hex).ToArray() ?? Array.Empty<uint>();

    private static VehicleData Read(JsonObject d)
    {
        float[] Floats(JsonNode? n) => n?.AsArray().Select(v => (float)v!.GetValue<double>()).ToArray() ?? Array.Empty<float>();
        var paints = d["paints"]!["parts"]!.AsArray().Select(p => new BodyPaint(Hex(p![0]), Hex(p[1]), p[2]!.GetValue<int>(), p[3]!.GetValue<bool>(), Hex(p[4]), Hex(p[5]), p[6]?.GetValue<uint>(), p.AsArray().Count > 7 ? p[7]?.GetValue<uint>() : null)).ToList();
        var finishes = d["paints"]!["finishes"]!.AsArray().Select(f => (Slot: Hex(f![0]), Parts: (IReadOnlySet<uint>)Hashes(f[1]).ToHashSet())).ToList();
        // the cabin's colour is listed as a fourth layer, and what gives it to the leather as a fourth finish
        var cabin = finishes.Count > 3 ? finishes[3].Slot : 0;
        var data = new VehicleData
        {
            Paints = paints.Where(p => p.Layer < 3).ToList(),
            CabinPaints = paints.Where(p => p.Layer == 3).ToList(),
            CabinSlots = paints.Where(p => p.Layer == 3).Select(p => p.Slot).Append(cabin).Where(s => s != 0).ToHashSet(),
            CabinPiece = finishes.Count > 3 && finishes[3].Parts.Contains(CabinLeather) ? (cabin, CabinLeather) : null,
            Finishes = finishes.Take(3).ToList(),
            PaintSlots = paints.Select(p => (p.Part, p.Slot)).Concat(finishes.SelectMany(f => f.Parts.Select(p => (Part: p, f.Slot)))).DistinctBy(p => p.Part).ToDictionary(p => p.Part, p => p.Slot),
            PaintSets = d["paints"]!["sets"]!.AsObject().ToDictionary(s => Hex(JsonValue.Create(s.Key)), s => s.Value!.AsArray().Select(p => (Hex(p![0]), Hex(p[1]))).ToArray()),
            Recipes = d["recipes"]!.AsArray().Select(r => new VehicleRecipe(Hex(r![0]), Hex(r[1]), Hashes(r[2]), r[3]!.GetValue<uint>())).ToList(),
            Rims = Hashes(d["rims"]).ToHashSet(),
            Tyres = Hashes(d["tyres"]).ToHashSet(),
            Heights = d["heights"]!.AsArray().ToDictionary(h => Hex(h![0]), h => (h![1]!.GetValue<int>(), h[2]!.GetValue<double>())),
            Lifted = Hashes(d["lifted"]).ToHashSet(),
            Liveries = Hashes(d["liveries"]).ToHashSet(),
            Plates = new(d["plates"]!["styles"]!.AsArray().Select(s => new PlateStyle(Hex(s![0]), Hashes(s[1]), s[2] is { } a ? Hex(a) : null, s[3] is { } p ? Hex(p) : null)).ToDictionary(s => s.Part),
                Hashes(d["plates"]!["mounts"]).ToHashSet(), Hashes(d["plates"]!["fronts"]).ToHashSet(),
                d["plates"]!["texts"]!.AsObject().ToDictionary(t => Hex(JsonValue.Create(t.Key)), t => t.Value?.GetValue<string>() ?? ""), Hashes(d["plates"]!["controls"]).ToHashSet()),
            Cars = d["cars"]!.AsObject().ToDictionary(c => Hex(JsonValue.Create(c.Key)), c => c.Value!.AsArray()
                .Select(r => new LightRecord(Hex(r!["record"]), r["common"]!.GetValue<bool>(), r["recipes"]!.GetValue<int>(), Hashes(r["groups"]), Hashes(r["also"]))).ToArray()),
            Groups = d["groups"]!.AsObject().ToDictionary(g => Hex(JsonValue.Create(g.Key)), g => new LampGroup(Hex(JsonValue.Create(g.Key)), Hex(g.Value!["slot"]), g.Value["common"]!.GetValue<bool>(),
                g.Value["lamps"]!.AsArray().Select(l => new VehicleLamp(Hex(l!["name"]), Hex(l["bone"]), l["model"]!.GetValue<string>(), Hex(l["light"]), Floats(l["turn"]), Floats(l["at"]))).ToArray())),
            Options = d["options"]!.AsObject().ToDictionary(c => Hex(JsonValue.Create(c.Key)), c => c.Value!.AsArray().Select(o => new VehicleOption(Hex(o![0]), Hex(o[1]),
                o[2]!.AsArray().Select(m => new OptionElement(Hex(m![0]), m[1]!.GetValue<string>(), Hex(m[2]), Hashes(m[3]), m[4]!.GetValue<bool>())).ToArray())).ToArray()),
            Models = d["models"]!.AsObject().ToDictionary(m => m.Key, m => (m.Value!["index"]!.GetValue<int>(), Hex(m.Value["name"]), (IReadOnlyDictionary<uint, ModelLight>)m.Value["lights"]!.AsObject().ToDictionary(
                l => Hex(JsonValue.Create(l.Key)), l => new ModelLight(l.Value!["extension"]!.GetValue<int>(), l.Value["lights"]!.AsArray().Select(v => new LightValues(
                    v!["colour"]!.AsArray().Select(x => x!.GetValue<double>()).ToArray(), Number(v["power"]), Number(v["reach"]), Number(v["inner"]), Number(v["outer"]), v["picture"]?.GetValue<string>())).ToArray()))))
        };
        if (data.Recipes.Count == 0) throw new ToolException("The game's vehicle recipes were not found. A game update may have changed them.");
        return data;
    }

    private static double Number(JsonNode? n) => n?.GetValue<double>() ?? 0;
}

/// <summary>
/// What a mod changes in one of the game's data files, by the names of the items in it (<c>&lt;entry&gt;.vcsadd</c>, vicerpf's
/// pso/items.rs): lists of hashes, values, and copies of items under names of their own. The files are a few kilobytes
/// where the same changes as XML are 130 MB, and what several mods change is put together at install. Several editors
/// change one file: each takes out what is its own and leaves the rest.
/// </summary>
public sealed class DataChanges
{
    public sealed record Copy(string In, string Of, string As, SortedDictionary<string, string> Values, SortedDictionary<string, string[]> Lists);

    public SortedDictionary<string, (string[] Was, string[] Now)> Lists { get; } = new(StringComparer.Ordinal);
    public SortedDictionary<string, (string Was, string Now)> Values { get; } = new(StringComparer.Ordinal);
    public List<Copy> Copies { get; } = new();
    /// <summary>A new car's own file, whose records go into the game's list of vehicles (vicerpf writes it).</summary>
    private JsonNode? _records;
    public bool IsEmpty => _records == null && Lists.Count == 0 && Values.Count == 0 && Copies.Count == 0;

    public static string FileIn(string mod, string entry) => Path.Combine(mod, entry.Replace('/', Path.DirectorySeparatorChar)) + ".vcsadd";
    public static string Hash(uint h) => $"0x{h:X8}";
    public static string[] Hashes(IEnumerable<uint> h) => h.Select(Hash).ToArray();

    public static DataChanges Read(string mod, string entry) => ReadFile(FileIn(mod, entry));

    public static DataChanges ReadFile(string file)
    {
        var c = new DataChanges();
        if (!File.Exists(file)) return c;
        static string[] Texts(JsonNode? n) => n?.AsArray().Select(x => x!.GetValue<string>()).ToArray() ?? Array.Empty<string>();
        try
        {
            var d = JsonNode.Parse(File.ReadAllText(file))!.AsObject();
            c._records = d["records"]?.DeepClone();
            foreach (var l in d["lists"]?.AsArray() ?? new()) c.Lists[l!["at"]!.GetValue<string>()] = (Texts(l["was"]), Texts(l["now"]));
            foreach (var v in d["values"]?.AsArray() ?? new()) c.Values[v!["at"]!.GetValue<string>()] = (v["was"]!.GetValue<string>(), v["now"]!.GetValue<string>());
            foreach (var x in d["copies"]?.AsArray() ?? new())
                c.Copies.Add(new(x!["in"]!.GetValue<string>(), x["of"]!.GetValue<string>(), x["as"]!.GetValue<string>(),
                    new(x["values"]?.AsObject().ToDictionary(v => v.Key, v => v.Value!.GetValue<string>()) ?? new(), StringComparer.Ordinal),
                    new(x["lists"]?.AsObject().ToDictionary(v => v.Key, v => Texts(v.Value)) ?? new(), StringComparer.Ordinal)));
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or NullReferenceException)
        {
            throw new ToolException($"{file} can't be read: {ex.Message}");
        }
        return c;
    }

    /// <summary>Writes the file, or deletes it when nothing is changed any more.</summary>
    public void Write(string mod, string entry) => WriteFile(FileIn(mod, entry));

    public void WriteFile(string file)
    {
        if (IsEmpty) { if (File.Exists(file)) File.Delete(file); return; }
        static JsonArray Texts(IEnumerable<string> t) => new(t.Select(x => (JsonNode)x).ToArray());
        var d = new JsonObject();
        if (_records != null) d["records"] = _records.DeepClone();
        if (Copies.Count > 0)
            d["copies"] = new JsonArray(Copies.Select(c =>
            {
                var o = new JsonObject { ["in"] = c.In, ["of"] = c.Of, ["as"] = c.As };
                if (c.Values.Count > 0) o["values"] = new JsonObject(c.Values.Select(v => KeyValuePair.Create(v.Key, (JsonNode?)v.Value)));
                if (c.Lists.Count > 0) o["lists"] = new JsonObject(c.Lists.Select(v => KeyValuePair.Create(v.Key, (JsonNode?)Texts(v.Value))));
                return (JsonNode)o;
            }).ToArray());
        if (Lists.Count > 0) d["lists"] = new JsonArray(Lists.Select(l => (JsonNode)new JsonObject { ["at"] = l.Key, ["was"] = Texts(l.Value.Was), ["now"] = Texts(l.Value.Now) }).ToArray());
        if (Values.Count > 0) d["values"] = new JsonArray(Values.Select(v => (JsonNode)new JsonObject { ["at"] = v.Key, ["was"] = v.Value.Was, ["now"] = v.Value.Now }).ToArray());
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        var part = file + ".part";
        File.WriteAllText(part, d.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        File.Move(part, file, true);
    }
}

/// <summary>
/// What a mod changes of the vehicles' own data: their wheels and lamps. Where the mod makes a new car of a vehicle, that vehicle stays
/// as it is: the changes are for the new car's own file, which is made again with them.
/// </summary>
public sealed class VehicleChanges
{
    /// <summary>In the mod's folder: what its new car has otherwise than the vehicle it was made of.</summary>
    internal const string OwnFile = "vcs-sources/new-car-data.json";

    private readonly string _folder, _vehicle;
    private readonly string? _addOn;
    private readonly uint _donor;
    private bool _remake;

    /// <summary>For all vehicles.</summary>
    public DataChanges Shared { get; }
    /// <summary>For the new car the mod makes.</summary>
    public DataChanges Own { get; }

    /// <param name="vehicle">the vehicle a parts mod is of</param>
    /// <param name="addOn">the model name of the new car it makes of it, or null</param>
    public VehicleChanges(string folder, string vehicle, string? addOn)
    {
        (_folder, _vehicle, _addOn, _donor) = (folder, vehicle, addOn, Vehicles.Joaat(vehicle));
        Shared = DataChanges.Read(folder, VehicleData.Lights);
        Own = DataChanges.ReadFile(Path.Combine(folder, OwnFile));
    }

    public static VehicleChanges Open(string mod)
    {
        var (vehicle, addOn) = PartProject.CarOf(mod);
        return new(mod, vehicle, addOn);
    }

    public static bool Any(string mod) => File.Exists(DataChanges.FileIn(mod, VehicleData.Lights)) || File.Exists(Path.Combine(mod, OwnFile));

    /// <summary>The time and size of the files, to tell whether they were changed.</summary>
    public static string StampOf(string mod) => string.Join("|", new[] { DataChanges.FileIn(mod, VehicleData.Lights), Path.Combine(mod, OwnFile) }
        .Select(f => new FileInfo(f)).Select(f => f.Exists ? $"{f.LastWriteTimeUtc.Ticks},{f.Length}" : "-"));

    /// <summary>Where what is changed of a vehicle goes.</summary>
    public DataChanges Of(uint vehicle) => _addOn != null && vehicle == _donor ? Own : Shared;

    /// <summary>The new car's file is made again with the next <see cref="SaveAsync"/>, changed or not.</summary>
    public void Remake() => _remake = true;

    public async Task SaveAsync()
    {
        Shared.Write(_folder, VehicleData.Lights);
        var file = Path.Combine(_folder, OwnFile);
        var was = File.Exists(file) ? await File.ReadAllTextAsync(file) : "";
        if (_addOn == null) { if (was.Length > 0) File.Delete(file); return; }
        Own.WriteFile(file);
        if (!_remake && was == (File.Exists(file) ? await File.ReadAllTextAsync(file) : "")) return;
        _remake = false;
        var result = await Vicerpf.ModAddonAsync(_folder, _vehicle, _addOn, null, File.Exists(file) ? file : null, infoOnly: true);
        if (result.ExitCode == 0) return;
        // the next save has to make it again, not take it as made
        if (File.Exists(file)) File.Delete(file);
        if (was.Length > 0) await File.WriteAllTextAsync(file, was);
        _remake = true;
        throw new ToolException($"The data of {_addOn} could not be made.\n{result.Combined}");
    }
}
