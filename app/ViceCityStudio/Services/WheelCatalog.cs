using System.Globalization;
using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace GTA6TechStudio.Services;

/// <summary>A rim or a tyre of the game.</summary>
/// <param name="Part">the joaat a recipe lists it by</param>
/// <param name="Model">its model, as "rim_donk_001"</param>
/// <param name="Bones">the wheels it can be put on</param>
public sealed record WheelModel(uint Part, bool Tyre, string Model, string Style, string Name, IReadOnlySet<string> Bones)
{
    /// <summary>What it is made for; a car's rim doesn't go on a bicycle.</summary>
    public string Family => Style switch
    {
        "Motorbike" or "Bicycle" => "bike",
        "Quad" => "quad",
        "Train" => "train",
        "Aircraft" => "aircraft",
        _ => "car"
    };
}

/// <summary>A paint for rims. <paramref name="Color"/> is RRGGBB.</summary>
/// <param name="Tint">the part that colours its shine. Without it the rim stays dark.</param>
public sealed record WheelPaint(uint Part, int Color, uint Tint);

/// <summary>What a paint looks like: gloss, matte, chrome. One part for each of the rim's three colours.</summary>
public sealed record WheelFinish(string Name, uint[] Parts);

/// <summary>A size the game has as an option. <paramref name="Fixed"/>: it is the size itself (of a monster truck) and is not added to the vehicle's own.</summary>
public sealed record WheelOption(uint Part, double Value, bool Fixed);

/// <summary>Something wheels can have more or less of, for the front, the rear, or (in stock recipes) both at once.</summary>
/// <param name="Scale">from the game's number to the one shown</param>
public sealed record WheelSize(string Id, string Name, string Tip, string Unit, double Scale, int Decimals, string[] Fields, string Table, string? Also = null)
{
    /// <summary>The number is the size itself and not a change of it.</summary>
    public bool Absolute => Id == "rim";
    public List<WheelOption>[] Options { get; } = { new(), new(), new() };
    public double Min => Options[WheelCatalog.Front].Where(o => !o.Fixed).Min(o => o.Value);
    public double Max => Options[WheelCatalog.Front].Where(o => !o.Fixed).Max(o => o.Value);

    /// <summary>The option nearest to a value. Null for 0 where 0 is the vehicle's own.</summary>
    public WheelOption? Nearest(int axle, double value) =>
        !Absolute && Math.Abs(value) < 1e-6 ? null : Options[axle].Where(o => !o.Fixed).MinBy(o => Math.Abs(o.Value - value));
}

/// <summary>Every rim, tyre, rim paint and wheel size of the game (vehicle_metadata.rpf/_common).</summary>
public sealed class WheelCatalog
{
    public const int Front = 0, Rear = 1, Both = 2;
    /// <summary>The <see cref="WheelSize.Id"/> of the ride height.</summary>
    public const string Height = "height";
    private const string Metadata = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/";
    public const string Archive = "levels.rpf/levels/americas/vehicles/vehicles_wheels.rpf";

    // types and fields that are known by their hashes only
    private const string PartType = "_0x0CAEF606", SizeType = "_0x9A172293", AttachType = "_0xCFFA35BD", ElementType = "_0x77F2B89E";
    private const string Features = "_0x61E1E572", ModelField = "_0x8605BF0E", BoneField = "_0xCA4BA271";
    public const uint Rims = 0x5FBD8E4D, Tyres = 0x85BE39BE;

    public List<WheelModel> Models { get; } = new();
    /// <summary>The paints of a rim's three colours.</summary>
    public List<WheelPaint>[] Paints { get; } = { new(), new(), new() };
    public List<WheelFinish> Finishes { get; } = new();
    /// <summary>The sets of the game's own finishes. Their names are known by hashes only; these are after how they look in the game.</summary>
    private static readonly (string Name, uint Set)[] FinishSets =
    {
        ("Gloss", 0x11B191F9), ("Metallic", 0x1859188F), ("Satin", 0x10A365C5), ("Satin metallic", 0x1D81117E),
        ("Matte", 0xC3771857), ("Matte metallic", 0x902033B9), ("Metal", 0x3D0E5521), ("Chrome", 0x5FFE0D22)
    };
    public WheelSize[] Sizes { get; } =
    {
        // the springs' and not the wheels', and in no table of its own kind: VehicleData has its steps
        new(Height, "Ride height", "Below 0 the car sits lower, above 0 higher", "cm", 100, 0, Array.Empty<string>(), ""),
        new("size", "Wheel size", "How much taller the whole wheel is", "cm", 200, 1, new[] { "_0x50A76E0E" }, "wheel_size"),
        new("rim", "Rim", "How much of the wheel is rim. More rim leaves a thinner tyre.", "%", 100, 0, new[] { "_0x3D37E0DF" }, "wheel_rim_size"),
        new("width", "Width", "", "cm", 100, 0, new[] { "width" }, "wheel_width"),
        // wheel and suspension: the game's own options move both, and both move the wheel
        new("track", "Further out", "How far the wheels stand out from the body", "cm", 100, 0, new[] { "_0x161B797E", "_0x534C819F" }, "wheel_spacing", "wheel_suspension_spacing"),
        new("camber", "Camber", "Below 0 the wheels lean in at the top", "°", -180 / Math.PI, 0, new[] { "_0x9C11C059" }, "wheel_camber"),
        new("depth", "Rim position", "The rim further in or out inside the tyre", "cm", 100, 0, new[] { "_0x44028028" }, "wheel_rim_offset")
    };

    /// <summary>What a part of a recipe does to the wheels: its size, the axle (<see cref="Front"/>, <see cref="Rear"/>, <see cref="Both"/>) and the option.</summary>
    public Dictionary<uint, (WheelSize Size, int Axle, WheelOption Option)> SizeParts { get; } = new();
    public Dictionary<uint, (int Layer, WheelPaint Paint)> PaintParts { get; } = new();
    /// <summary>The colour of the three a tint or a finish is for.</summary>
    public Dictionary<uint, int> TintParts { get; } = new();
    public Dictionary<uint, int> FinishParts { get; } = new();
    /// <summary>Sets of a car maker's rim colours, and the parts they stand for. In the game a set counts more than a part beside it.</summary>
    public Dictionary<uint, uint[]> PaintSets { get; } = new();
    /// <summary>The slots of everything that has to do with rim colours; a recipe has one part for a slot.</summary>
    private readonly Dictionary<uint, uint> _paintSlots = new();

    /// <summary>Where the options of a recipe put the rim's colours: the numbers of the rim's pieces, and the colour of the three (-1: another of the vehicle's paints).</summary>
    public Dictionary<uint, List<(int[] Pieces, int Layer)>> PaintPlaces { get; } = new();

    /// <summary>The numbers an imported rim's materials have, for the first, second and third colour: each is in one slot of a recipe only.</summary>
    public static readonly int[] ColourPieces = { 240, 244, 246 };

    /// <summary>The game's paint nearest to a colour (RRGGBB) for one of the rim's three; null when it has none.</summary>
    public WheelPaint? Near(int layer, string colour)
    {
        int to = Convert.ToInt32(colour, 16);
        double Far(int c) => Math.Pow((c >> 16) - (to >> 16), 2) + Math.Pow((c >> 8 & 255) - (to >> 8 & 255), 2) + Math.Pow((c & 255) - (to & 255), 2);
        return Paints[layer].MinBy(p => Far(p.Color));
    }

    /// <summary>The options that give <see cref="ColourPieces"/> their colours.</summary>
    public uint[] ColourPlaces { get; private set; } = Array.Empty<uint>();

    public bool IsPaint(uint part) => _paintSlots.ContainsKey(part) || PaintSets.ContainsKey(part);

    /// <summary>Gives a recipe without sets <see cref="ColourPlaces"/> in place of its own.</summary>
    public void PutPlaces(List<uint> parts)
    {
        foreach (var part in ColourPlaces)
        {
            int at = parts.FindIndex(p => _paintSlots.TryGetValue(p, out var s) && s == _paintSlots[part]);
            if (at >= 0) parts[at] = part; else parts.Add(part);
        }
    }

    /// <summary>A recipe's parts with those of its sets in place of the sets.</summary>
    public List<uint> Unpacked(uint[] parts)
    {
        var list = parts.Where(p => !PaintSets.ContainsKey(p)).ToList();
        foreach (var part in parts.Where(PaintSets.ContainsKey).SelectMany(p => PaintSets[p]))
        {
            if (_paintSlots.TryGetValue(part, out var slot)) list.RemoveAll(p => _paintSlots.TryGetValue(p, out var s) && s == slot);
            list.Add(part);
        }
        return list;
    }
    public Dictionary<uint, WheelModel> ModelParts { get; } = new();

    private static Task<WheelCatalog>? _one;
    public static Task<WheelCatalog> GetAsync() => _one is { IsFaulted: false } ? _one : _one = LoadAsync();

    /// <summary>The joaat a file shows as 0x and eight digits, or as the name when that is known.</summary>
    public static uint Hash(string text) =>
        text.Length == 10 && text.StartsWith("0x") && uint.TryParse(text.AsSpan(2), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var h) ? h : Vehicles.Joaat(text);

    private static async Task<Dictionary<uint, XElement>> TableAsync(string name)
    {
        var file = await GameFiles.OpenAsync($"{Metadata}_common/{name}.zmt");
        return await Task.Run(() =>
        {
            var d = new Dictionary<uint, XElement>();
            foreach (var i in XDocument.Load(file.Stock).Root!.Element("_0xB411FA7E")!.Elements("Item"))
                if (i.Element("name") is { } n) d.TryAdd(Hash(n.Value), i);
            return d;
        });
    }

    private static string? TypeOf(XElement i) => (string?)i.Attribute("type");
    private static IEnumerable<XElement> Of(XElement part, string list, Dictionary<uint, XElement> table, string type) =>
        (part.Element(list)?.Elements("Item") ?? Array.Empty<XElement>()).Select(f => table.GetValueOrDefault(Hash(f.Value))).OfType<XElement>().Where(f => TypeOf(f) == type);

    private static double Number(XElement i, string field) => double.TryParse(i.Element(field)?.Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var v) ? v : 0;

    private static async Task<WheelCatalog> LoadAsync()
    {
        var c = new WheelCatalog();
        // the files at once: converting one takes a second
        await Task.WhenAll(c.Sizes.Where(s => s.Table.Length > 0).SelectMany(s => new[] { s.Table, s.Also }.OfType<string>()).SelectMany(t => new[] { t + "_fronts", t + "_rears", t + "s" })
            .Concat(new[] { "wheels", "albedopalettes", "specularpalettes", "manufacturer_wheel_paint_types", "manufacturer_wheel_colourways", "respray_wheel_options", "respraylayouts", "respray_wheel_rim1", "respray_wheel_rim2", "respray_wheel_rim3" }).Select(t => GameFiles.OpenAsync($"{Metadata}_common/{t}.zmt")));
        await c.ReadModelsAsync();
        var height = c.Sizes.First(s => s.Id == Height);
        foreach (var (part, (axle, metres)) in (await VehicleData.GetAsync()).Heights)
        {
            var option = new WheelOption(part, metres, false);
            c.SizeParts[part] = (height, axle, option);
            height.Options[axle].Add(option);
        }
        foreach (var o in height.Options) o.Sort((a, b) => a.Value.CompareTo(b.Value));
        foreach (var s in c.Sizes.Where(s => s.Table.Length > 0))
            for (int axle = 0; axle < 3; axle++)
            {
                var end = axle == Front ? "_fronts" : axle == Rear ? "_rears" : "s";
                var table = await TableAsync(s.Table + end);
                var also = s.Also == null ? new() : await TableAsync(s.Also + end);
                // an option for the wheel has the suspension's feature too, which is in the other file
                c.ReadSizes(s, axle, table, also, true);
                c.ReadSizes(s, axle, also, also, false);
            }
        await c.ReadPaintsAsync();
        if (c.Models.Count == 0 || c.Sizes.Any(s => s.Options.Take(s.Id == Height ? 2 : 3).Any(o => o.Count == 0))) throw new ToolException("The game's wheels were not found. A game update may have changed them.");
        return c;
    }

    private async Task ReadModelsAsync()
    {
        var table = await TableAsync("wheels");
        // a part names its model by a hash; the archive's list has the names
        var names = (await Vicerpf.ListAsync(Path.Combine(App.Settings.GameFolder, Archive.Replace('/', Path.DirectorySeparatorChar)), false))
            .Where(e => e.Name != null).GroupBy(e => e.Hash, StringComparer.OrdinalIgnoreCase).ToDictionary(g => g.Key, g => Path.GetFileNameWithoutExtension(g.First().Name!), StringComparer.OrdinalIgnoreCase);
        foreach (var (hash, part) in table)
        {
            if (TypeOf(part) != PartType || part.Element("slot") is not { } slot) continue;
            var kind = Hash(slot.Value);
            if (kind is not (Rims or Tyres)) continue;
            var field = Of(part, "elements", table, ElementType).FirstOrDefault()?.Element(ModelField)?.Value.Trim();
            if (field?.Length != 16) continue;
            // the bytes of the hash, the lowest first
            var model = names.GetValueOrDefault(string.Concat(Enumerable.Range(0, 8).Select(i => field.Substring(14 - 2 * i, 2))));
            if (model == null) continue;
            var bones = Of(part, Features, table, AttachType).SelectMany(a => a.Descendants(BoneField)).Select(b => b.Value).ToHashSet();
            var (style, name) = NameOf(model);
            var m = new WheelModel(hash, kind == Tyres, model, style, name, bones);
            Models.Add(m);
            ModelParts[hash] = m;
        }
        Models.Sort((a, b) => string.CompareOrdinal(a.Model, b.Model));
    }

    private static readonly (string Start, string Style)[] Styles =
    {
        ("rim_donk", "Donk"), ("rim_highend", "High end"), ("rim_hotrod", "Hot rod"), ("rim_lowrider", "Lowrider"), ("rim_muscle", "Muscle"), ("rim_offroad", "Offroad"),
        ("rim_race", "Race"), ("rim_retro", "Retro"), ("rim_street", "Street"), ("rim_uni_steel", "Steel"), ("rim_uni", "Factory"), ("rim_serv", "Police and rescue"),
        ("rim_truck", "Truck"), ("rim_industrial", "Industrial"), ("rim_motorbike_bicycle", "Bicycle"), ("rim_bicycle", "Bicycle"), ("rim_motorbike", "Motorbike"),
        ("rim_quad", "Quad"), ("rim_metrotrain", "Train"), ("rim_train", "Train"), ("tyre_bicycle", "Bicycle"), ("tyre_motorbike", "Motorbike"), ("tyre_quad", "Quad"), ("tyre_aircraft", "Aircraft"),
        ("tyre_lowpro", "Low profile"), ("tyre_vdrag", "Drag"), ("tyre_offroad2d", "Offroad 2D"), ("tyre_car", "Road")
    };

    private static (string Style, string Name) NameOf(string model)
    {
        static string Up(string s) => s.Length == 0 ? s : char.ToUpperInvariant(s[0]) + s[1..];
        var rest = model[(model.IndexOf('_') + 1)..];
        var style = Styles.FirstOrDefault(s => model.StartsWith(s.Start)).Style ?? Up(Regex.Match(rest, "^[a-z]+").Value);
        // rim_uni_10_suv_011: a factory rim of the 2010s
        if (Regex.Match(rest, @"^uni_(\d\d)_([a-z]+)_0*(\d+)") is { Success: true } uni)
            return (style, $"{(uni.Groups[1].Value is "00" or "10" ? "20" : "19")}{uni.Groups[1].Value}s {(uni.Groups[2].Value == "suv" ? "SUV" : uni.Groups[2].Value)} {uni.Groups[3].Value}");
        var number = Regex.Match(rest, @"_0*(\d+)").Groups[1].Value;
        var kind = Regex.Match(rest, "^(?:motorbike|quad|bicycle)_([a-z]{2,})").Groups[1].Value;
        return (style, $"{(kind is "" or "bicycle" ? style : kind == "bmx" ? "BMX" : Up(kind))} {number}".Trim());
    }

    private void ReadSizes(WheelSize s, int axle, Dictionary<uint, XElement> table, Dictionary<uint, XElement> also, bool offered)
    {
        foreach (var (hash, part) in table)
        {
            if (TypeOf(part) != PartType) continue;
            // an axle in the middle has a feature of its own with the same numbers
            var f = Of(part, Features, table, SizeType).Concat(table == also ? Array.Empty<XElement>() : Of(part, Features, also, SizeType)).GroupBy(f => f.Element("_0xA12D16C3")?.Value).FirstOrDefault()?.ToList();
            if (f == null) continue;
            double value = Math.Round(f.Sum(i => s.Fields.Sum(k => Number(i, k))), 4);
            bool own = s.Id == "rim" ? value == 0 : s.Id is "size" or "width" && f.Any(i => i.Element("_0x0341FF8F")?.Value != "true");
            if (own && s.Id == "rim") value = f.Sum(i => Number(i, "_0xAF61C6DA"));
            var option = new WheelOption(hash, value, own);
            SizeParts[hash] = (s, axle, option);
            if (offered && (own || s.Options[axle].All(o => o.Fixed || o.Value != value))) s.Options[axle].Add(option);
        }
        s.Options[axle].Sort((a, b) => a.Value.CompareTo(b.Value));
    }

    private async Task ReadPaintsAsync()
    {
        // red is the lowest byte
        static int? Rgb(XElement? color, string field) => uint.TryParse(color?.Element(field)?.Value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var c) ? (int)((c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF) : null;
        static double Far(int a, int b) => Math.Pow((a >> 16) - (b >> 16), 2) + Math.Pow((a >> 8 & 255) - (b >> 8 & 255), 2) + Math.Pow((a & 255) - (b & 255), 2);
        var paints = await TableAsync("albedopalettes");
        var tints = await TableAsync("specularpalettes");
        var sets = await TableAsync("manufacturer_wheel_paint_types");
        (uint Paint, uint Tint, uint Finish)[] slots = { (0x8AC08784, 0x4FDCEC19, 0xB4E0AA5F), (0x5DEA4CAC, 0xDD63A61F, 0x815F9AAD), (0x838441F1, 0x37F76518, 0xDB0D6047) };
        for (int layer = 0; layer < 3; layer++)
        {
            var table = await TableAsync($"respray_wheel_rim{layer + 1}");
            IEnumerable<(uint Part, XElement Item)> In(uint slot) => table.Where(p => TypeOf(p.Value) == PartType && p.Value.Element("slot") is { } s && Hash(s.Value) == slot).Select(p => (p.Key, p.Value));
            uint NameIn(XElement part, string type, string field) => Of(part, Features, table, type).FirstOrDefault()?.Element(field)?.Value is { } n ? Hash(n) : 0;

            var tint = new List<(uint Part, uint Name, int Color)>();
            foreach (var (hash, part) in In(slots[layer].Tint))
            {
                TintParts[hash] = layer;
                var name = NameIn(part, "_0x84F5099B", "_0xB2E15619");
                if (Rgb(tints.GetValueOrDefault(name), "_0x8D7D1121") is { } color) tint.Add((hash, name, color));
            }
            foreach (var (hash, part) in In(slots[layer].Paint))
            {
                var name = NameIn(part, "_0xC328E66E", "_0xC8D27281");
                if (Rgb(paints.GetValueOrDefault(name), "_0x5BDC13E3") is not { } color || tint.Count == 0) continue;
                // most paints have a tint of the same name
                var paint = new WheelPaint(hash, color, tint.MinBy(t => t.Name == name ? -1 : Far(t.Color, color)).Part);
                PaintParts[hash] = (layer, paint);
                Paints[layer].Add(paint);
            }
            foreach (var (hash, _) in In(slots[layer].Finish)) FinishParts[hash] = layer;
            ReadSlots(table);
        }
        var options = await TableAsync("respray_wheel_options");
        ReadSlots(options);
        // a place has several lists of pieces; the shortest has no other place's
        var pieces = (await TableAsync("respraylayouts")).Values.Where(i => TypeOf(i) == "_0x6225734F").GroupBy(i => i.Element("_0x662D9B79")?.Value ?? "").ToDictionary(g => g.Key,
            g => g.Select(i => i.Element("_0xE9BF9F2D")?.Elements("Item").Select(n => int.Parse(n.Value, CultureInfo.InvariantCulture)).ToArray() ?? Array.Empty<int>()).MinBy(l => l.Length)!);
        // each colour has two groups, for two kinds of material
        uint[] groups = { 0x7589180F, 0xE40CAB85, 0xD4993132, 0xF4AE6178, 0xB73A280D, 0x1B2EE36E };
        foreach (var (hash, part) in options)
            if (TypeOf(part) == PartType)
                PaintPlaces[hash] = Of(part, Features, options, "_0x501FF112").Where(f => pieces.ContainsKey(f.Element("_0x662D9B79")?.Value ?? ""))
                    .Select(f => (pieces[f.Element("_0x662D9B79")!.Value], Array.IndexOf(groups, Hash(f.Element("_0x178CC382")?.Value ?? "")) is var g && g >= 0 ? g / 2 : -1)).ToList();
        ColourPlaces = ColourPieces.Select((n, l) => PaintPlaces.Where(p => p.Value.Count == 2 && p.Value.All(x => x.Layer == l && x.Pieces.Length == 1 && x.Pieces[0] == n)).Select(p => p.Key).FirstOrDefault()).Where(p => p != 0).ToArray();
        foreach (var table in new[] { sets, await TableAsync("manufacturer_wheel_colourways") })
            foreach (var (hash, part) in table.Where(p => TypeOf(p.Value) == PartType))
                PaintSets[hash] = Of(part, Features, table, "_0xF5E9D7DF").SelectMany(f => f.Element("_0xBF340AAB")?.Elements("Item") ?? Array.Empty<XElement>()).Select(p => Hash(p.Value)).ToArray();

        void ReadSlots(Dictionary<uint, XElement> table)
        {
            foreach (var (hash, part) in table)
                if (TypeOf(part) == PartType && part.Element("slot") is { } s) _paintSlots[hash] = Hash(s.Value);
        }
        foreach (var (name, set) in FinishSets)
        {
            var parts = new uint[3];
            foreach (var p in PaintSets.GetValueOrDefault(set) ?? Array.Empty<uint>())
                if (FinishParts.TryGetValue(p, out int layer)) parts[layer] = p;
            if (parts.All(p => p != 0)) Finishes.Add(new(name, parts));
        }
        if (Finishes.Count == 0 || Paints.Any(p => p.Count == 0)) throw new ToolException("The game's rim colours were not found. A game update may have changed them.");
    }

    /// <summary>The rims or tyres that fit where <paramref name="now"/> is, one part a model.</summary>
    public List<WheelModel> Fitting(WheelModel now) =>
        Models.Where(m => m.Tyre == now.Tyre && m.Family == now.Family && (m.Part == now.Part || now.Bones.IsSubsetOf(m.Bones)))
            .GroupBy(m => m.Model).Select(g => g.OrderByDescending(m => m.Part == now.Part).ThenByDescending(m => m.Bones.SetEquals(now.Bones)).ThenBy(m => m.Bones.Count).First()).ToList();
}
