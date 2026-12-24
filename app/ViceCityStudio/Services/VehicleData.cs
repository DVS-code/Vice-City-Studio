using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A version the game builds of a vehicle: the list of its parts.</summary>
public sealed record VehicleRecipe(uint Name, uint Vehicle, uint[] Parts);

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

    /// <summary>The steps of ride height: what a part lifts the front (axle 0) or the rear (1) by, in metres.</summary>
    public IReadOnlyDictionary<uint, (int Axle, double Metres)> Heights { get; private init; } = new Dictionary<uint, (int, double)>();
    /// <summary>The vehicles whose kits have them.</summary>
    public IReadOnlySet<uint> Lifted { get; private init; } = new HashSet<uint>();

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
        var data = new VehicleData
        {
            Recipes = d["recipes"]!.AsArray().Select(r => new VehicleRecipe(Hex(r![0]), Hex(r[1]), Hashes(r[2]))).ToList(),
            Rims = Hashes(d["rims"]).ToHashSet(),
            Tyres = Hashes(d["tyres"]).ToHashSet(),
            Heights = d["heights"]!.AsArray().ToDictionary(h => Hex(h![0]), h => (h![1]!.GetValue<int>(), h[2]!.GetValue<double>())),
            Lifted = Hashes(d["lifted"]).ToHashSet(),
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
