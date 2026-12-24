using System.Text.Json;
using System.Text.Json.Nodes;
using System.Globalization;
using System.Text;
using System.Xml;
using System.Xml.Linq;

namespace GTA6TechStudio.Services;

/// <summary>A point of an engine's torque curve: the engine speed, and the torque there as a share of the peak.</summary>
public sealed record TorquePoint(float Rpm, float Fraction);

/// <summary>The numbers of a vehicle's handling that the Car Tuning Shop reads and changes.</summary>
/// <param name="PeakTorque">the engine's torque at the top of its curve; read as N·m (fits the cars: futo 147, bogan 240, mule 877), not checked in the game</param>
/// <param name="Ratios">the forward gears, first gear first</param>
/// <param name="TopSpeed">a number of the gearbox's that reads as a top speed in m/s (bogan 54.43); what the game does with it is not known</param>
public sealed record HandlingValues(TorquePoint[] Curve, float PeakTorque, float FinalDrive, float[] Ratios, float? Reverse, float? TopSpeed, float? Mass)
{
    public bool Same(HandlingValues o) =>
        PeakTorque == o.PeakTorque && FinalDrive == o.FinalDrive && Ratios.SequenceEqual(o.Ratios) && Curve.SequenceEqual(o.Curve);
}

/// <summary>A vehicle's handling: its numbers, and where each block of them comes from.</summary>
/// <param name="EngineFrom">null when the vehicle's own entry has its engine; else the entry it takes it from (other vehicles share it)</param>
/// <param name="GearsFrom">the same for its gearbox</param>
/// <param name="NewCar">the new car the open mod makes of the vehicle, when these are that car's own numbers and not the vehicle's</param>
public sealed record VehicleHandling(string Vehicle, HandlingValues Values, HandlingValues Game, uint? EngineFrom, uint? GearsFrom, string? NewCar = null)
{
    public bool OwnEngine => EngineFrom == null;
    public bool OwnGears => GearsFrom == null;
    public bool Changed => !Values.Same(Game);
}

/// <summary>
/// A change an upgrade makes to a handling field (named by the field's hash, as the handling's own fields are). Every modifier of the game names a
/// field the handling has. Kind 0, 1 and 2 are read as: set to, add, and scale by 1 + the value (kind 2's values are fractions such as 0.05 and
/// -0.25) — read off the data, not checked in the game.
/// </summary>
public sealed record HandlingModifier(uint Field, int Kind, float Value)
{
    public const uint PeakTorque = 0x81B322E1, TopSpeed = 0xB52D7A76;

    public string FieldName => Field switch
    {
        PeakTorque => "peak torque", TopSpeed => "top speed", 0x50FEE6C4 => "final drive", 0x23762435 => "mass",
        0x17C18A65 or 0x3DD36F76 => $"engine speed number {Field:X8}", _ => $"field {Field:X8}"
    };

    public float Apply(float v) => Kind switch { 0 => Value, 1 => v + Value, 2 => v * (1 + Value), _ => v };

    public override string ToString()
    {
        string n = Value.ToString("0.###", CultureInfo.InvariantCulture);
        return Kind switch
        {
            0 => $"{FieldName} = {n}",
            1 => $"{FieldName} {(Value < 0 ? "" : "+")}{n}",
            2 => $"{FieldName} ×{(1 + Value).ToString("0.###", CultureInfo.InvariantCulture)}",
            _ => $"{FieldName} (kind {Kind}) {n}"
        };
    }
}

/// <summary>A level of an upgrade the game offers a vehicle, and what its handling entry holds.</summary>
/// <param name="Part">the kit item the game puts on the vehicle for it</param>
/// <param name="Modifiers">its handling entry's modifiers</param>
public sealed record UpgradeLevel(string Name, uint Part, IReadOnlyList<HandlingModifier> Modifiers)
{
    public string Effect => Modifiers.Count == 0 ? "no numbers in the game's data" : string.Join(", ", Modifiers);
}

/// <summary>One kind of performance upgrade the game offers a vehicle (an exhaust, pistons, …), with its levels.</summary>
public sealed record UpgradeSlot(string Kind, string Name, IReadOnlyList<UpgradeLevel> Levels);

/// <summary>
/// The game's handling of every vehicle (<see cref="Entry"/>, PSIN): one entry a vehicle, named by the joaat of its model name, with typed blocks
/// (engine, gearbox, body, …). An entry without a block takes it from its parent entry. The numbers' meanings are read off the data and are not
/// named by the game; see KNOWLEDGE.md "Handling". A mod's edits go into its copy of the whole file as XML, changing only the vehicle's own
/// entry, so the other vehicles that share a parent stay as they are.
/// </summary>
public static class Handling
{
    public const string Entry = "data.rpf/data/vehiclehandling.zmt";
    private const string Metadata = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/";

    // the fields' names are known by their hashes only
    private const string List = "_0xD7D2768D", Name = "_0x93DB5464", Parent = "_0x49A01A86", Blocks = "_0x41C8DEC7";
    private const string EngineBlock = "_0x88D3A1A3", GearBlock = "_0x6FDD2F18", BodyBlock = "_0xB4E0F8B0", ModifierBlock = "_0xE6CE26EA";
    private const string CurvePoint = "_0x175B6EEB", Rpm = "_0x4AA61533", Fraction = "_0x38CF7186", Peak = "_0x81B322E1";
    private const string Ratios = "_0x15ADD5EF", FinalDrive = "_0x50FEE6C4", TopSpeed = "_0xB52D7A76", Mass = "_0x23762435";
    private const string Modifier = "_0x53902009", ModifierKind = "_0x98B0F52D", ModifierValue = "_0xD76D5429";

    private sealed record Engine(TorquePoint[] Curve, float Peak);
    private sealed record Gears(float[] All, float FinalDrive, float TopSpeed);
    private sealed record Raw(uint Parent, Engine? Engine, Gears? Gears, float? Mass, List<HandlingModifier> Modifiers);

    private static Dictionary<uint, Raw>? _game;
    private static string? _gameFile;
    private static Dictionary<uint, Raw>? _mine;
    private static (string Path, DateTime Time)? _mineFile;

    private static float F(XElement? e) => e == null ? 0 : float.Parse(e.Value, CultureInfo.InvariantCulture);
    private static string Text(float v) => v.ToString(CultureInfo.InvariantCulture);

    private static uint FieldOf(XElement name) => (string?)name.Attribute("hex") == "1" && name.Value.Trim() is { Length: 8 } hex
        ? BitConverter.ToUInt32(Convert.FromHexString(hex)) : WheelCatalog.Hash(name.Value.Trim());

    private static XElement? Block(XElement item, string type) => item.Element(Blocks)?.Elements("Item").FirstOrDefault(b => (string?)b.Attribute("type") == type);

    private static Dictionary<uint, Raw> Read(XDocument doc)
    {
        var all = new Dictionary<uint, Raw>();
        foreach (var item in doc.Root!.Element(List)?.Elements("Item") ?? Enumerable.Empty<XElement>())
        {
            var engine = Block(item, EngineBlock);
            var gears = Block(item, GearBlock);
            var body = Block(item, BodyBlock);
            var modifiers = Block(item, ModifierBlock);
            all.TryAdd(WheelCatalog.Hash(item.Element(Name)!.Value), new(
                WheelCatalog.Hash(item.Element(Parent)?.Value ?? "0x00000000"),
                engine == null ? null : new(engine.Descendants("Item").Where(i => (string?)i.Attribute("type") == CurvePoint)
                    .Select(i => new TorquePoint(F(i.Element(Rpm)), F(i.Element(Fraction)))).ToArray(), F(engine.Element(Peak))),
                gears == null ? null : new(gears.Element(Ratios)?.Elements("Item").Select(F).ToArray() ?? Array.Empty<float>(), F(gears.Element(FinalDrive)), F(gears.Element(TopSpeed))),
                body?.Element(Mass) is { } m ? F(m) : null,
                modifiers?.Descendants("Item").Where(i => (string?)i.Attribute("type") == Modifier)
                    // the field's hash as the file's bytes (hex="1"): e122b381 is 0x81B322E1
                    .Select(i => new HandlingModifier(FieldOf(i.Element("name")!), (int)F(i.Element(ModifierKind)), F(i.Element(ModifierValue)))).ToList() ?? new()));
        }
        return all;
    }

    /// <summary>The game's handling and the mod's (null: the mod has none), read again when the files change.</summary>
    private static async Task<(Dictionary<uint, Raw> Game, Dictionary<uint, Raw>? Mine, GameFile File)> OpenAsync()
    {
        var file = await GameFiles.OpenAsync(Entry);
        if (_game == null || _gameFile != file.Stock)
        {
            _game = await Task.Run(() => Read(XDocument.Load(file.Stock)));
            _gameFile = file.Stock;
            if (_game.Count == 0) throw new ToolException("The game's vehicle handling was not found. A game update may have changed it.");
        }
        var mine = file.In(EditMod.Folder);
        if (!File.Exists(mine)) { _mine = null; _mineFile = null; }
        else if (_mineFile is not { } seen || seen.Path != mine || seen.Time != File.GetLastWriteTimeUtc(mine))
        {
            var time = File.GetLastWriteTimeUtc(mine);
            _mine = await Task.Run(() => Read(XDocument.Load(mine)));
            _mineFile = (mine, time);
        }
        return (_game, _mine, file);
    }

    /// <summary>The entry a block comes from, following parents: the entry's own key when it has the block.</summary>
    private static uint? Owner(Dictionary<uint, Raw> all, uint key, Func<Raw, bool> has)
    {
        for (int depth = 0; depth < 16 && all.TryGetValue(key, out var raw); depth++)
        {
            if (has(raw)) return key;
            if (raw.Parent == 0) return null;
            key = raw.Parent;
        }
        return null;
    }

    private static HandlingValues? ValuesOf(Dictionary<uint, Raw> all, uint key)
    {
        if (Owner(all, key, r => r.Engine != null) is not { } e || Owner(all, key, r => r.Gears != null) is not { } g) return null;
        var engine = all[e].Engine!;
        var gears = all[g].Gears!;
        float? mass = Owner(all, key, r => r.Mass != null) is { } b ? all[b].Mass : null;
        return new(engine.Curve, engine.Peak, gears.FinalDrive, gears.All.Where(r => r > 0).ToArray(), gears.All.Where(r => r < 0).Select(r => (float?)r).FirstOrDefault(),
            gears.TopSpeed, mass);
    }

    /// <summary>A vehicle's handling, with the mod's changes; null when the game has none for it (trailers, trains, …). For a vehicle the mod
    /// makes a new car of, the new car's.</summary>
    public static async Task<VehicleHandling?> OfAsync(string vehicle)
    {
        var (game, mine, _) = await OpenAsync();
        uint key = Vehicles.Joaat(vehicle);
        if (ValuesOf(game, key) is not { } stock) return null;
        var own = OwnOf(EditMod.Folder, vehicle);
        var now = own is { } car ? Changed(game, key, stock, car.Entry) : mine != null && ValuesOf(mine, key) is { } m ? m : stock;
        uint? From(Func<Raw, bool> has) => Owner(game, key, has) is { } o && o != key ? o : null;
        return new(vehicle, now, stock, From(r => r.Engine != null), From(r => r.Gears != null), own?.Name);
    }

    // ---- a new car's own ----

    // vicerpf (`mod addon`, src/pso/handling.rs) gives a new car a copy of its donor's entry; the file beside the handling says so and holds
    // what is changed in the copy, by path
    private const string PeakPath = "88D3A1A3/81B322E1", FinalPath = "6FDD2F18/50FEE6C4", RatioPath = "6FDD2F18/15ADD5EF";

    private static string OwnFile(string folder) => Path.Combine(folder, Entry.Replace('/', Path.DirectorySeparatorChar)) + ".vcsadd";

    /// <summary>The new car the mod makes of <paramref name="vehicle"/> and its entry in the file; null when it makes none, or was saved before
    /// new cars had handling of their own.</summary>
    private static (string Name, JsonObject Entry, JsonNode File)? OwnOf(string folder, string vehicle)
    {
        var (car, addOn) = PartProject.CarOf(folder);
        return addOn != null && vehicle.Equals(car, StringComparison.OrdinalIgnoreCase) ? OwnNamed(folder, addOn) : null;
    }

    private static (string Name, JsonObject Entry, JsonNode File)? OwnNamed(string folder, string? addOn)
    {
        var file = OwnFile(folder);
        if (!File.Exists(file) || JsonNode.Parse(File.ReadAllText(file)) is not { } node) return null;
        var entry = node["handling"]?.AsArray().OfType<JsonObject>().FirstOrDefault(e => addOn == null || addOn.Equals((string?)e["name"], StringComparison.OrdinalIgnoreCase));
        return entry == null ? null : ((string)entry["name"]!, entry, node);
    }

    private static void WriteOwn(string folder, JsonNode node) => File.WriteAllText(OwnFile(folder), node.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));

    /// <summary><paramref name="stock"/> with the changes of a new car's entry.</summary>
    private static HandlingValues Changed(Dictionary<uint, Raw> game, uint key, HandlingValues stock, JsonObject entry)
    {
        var at = (entry["values"]?.AsArray() ?? new()).ToDictionary(v => (string)v!["at"]!, v => (float)v!["now"]!.GetValue<double>());
        var ratios = stock.Ratios.ToArray();
        var places = Forward(game, key);
        for (int i = 0; i < ratios.Length && i < places.Count; i++) if (at.TryGetValue($"{RatioPath}[{places[i]}]", out var r)) ratios[i] = r;
        return stock with
        {
            PeakTorque = at.TryGetValue(PeakPath, out var peak) ? peak : stock.PeakTorque,
            FinalDrive = at.TryGetValue(FinalPath, out var final) ? final : stock.FinalDrive,
            Ratios = ratios
        };
    }

    /// <summary>Where the forward gears are in the entry's list of ratios (the reverse gear is in it too).</summary>
    private static List<int> Forward(Dictionary<uint, Raw> game, uint key) =>
        game.TryGetValue(key, out var raw) && raw.Gears is { } g ? Enumerable.Range(0, g.All.Length).Where(i => g.All[i] > 0).ToList() : new();

    /// <summary>What differs from the game's in <paramref name="values"/>, of the blocks the entry has itself, as the new car's file has it.</summary>
    private static JsonArray Changes(Dictionary<uint, Raw> game, uint key, HandlingValues stock, HandlingValues values)
    {
        var list = new JsonArray();
        void Set(string at, float was, float now) { if (was != now) list.Add(new JsonObject { ["at"] = at, ["now"] = double.Parse(Text(now), CultureInfo.InvariantCulture) }); }
        if (game[key].Engine != null) Set(PeakPath, stock.PeakTorque, values.PeakTorque);
        if (game[key].Gears == null) return list;
        Set(FinalPath, stock.FinalDrive, values.FinalDrive);
        var places = Forward(game, key);
        for (int i = 0; i < places.Count && i < values.Ratios.Length; i++) Set($"{RatioPath}[{places[i]}]", stock.Ratios[i], values.Ratios[i]);
        return list;
    }

    /// <summary>Keeps a new car's tune when its mod <paramref name="from"/> is built anew in <paramref name="to"/>. A mod saved before new cars
    /// had handling of their own tuned the donor in their place: that tune goes to the new car, and the donor gets the game's numbers back.</summary>
    public static async Task KeepOwnAsync(string from, string to, string vehicle, string addOn)
    {
        if (OwnNamed(to, addOn) is not { } made) return;
        if (OwnNamed(from, null) is { } was)
        {
            if (was.Entry["values"] is not { } values) return;
            made.Entry["values"] = values.DeepClone();
            WriteOwn(to, made.File);
            return;
        }
        var (game, _, file) = await OpenAsync();
        uint key = Vehicles.Joaat(vehicle);
        var tuned = file.In(to);
        if (!File.Exists(tuned) || ValuesOf(game, key) is not { } stock) return;
        if (ValuesOf(await Task.Run(() => Read(XDocument.Load(tuned))), key) is not { } mine || Changes(game, key, stock, mine) is not { Count: > 0 } changes) return;
        made.Entry["values"] = changes;
        WriteOwn(to, made.File);
        await PutAsync(tuned, file.Stock, game, new[] { (vehicle, (HandlingValues?)null) });
    }

    /// <summary>The vehicles of <paramref name="names"/> whose block comes from the same entry as <paramref name="vehicle"/>'s.</summary>
    public static async Task<List<string>> SharingAsync(string vehicle, IEnumerable<string> names, bool engine)
    {
        var (game, _, _) = await OpenAsync();
        Func<Raw, bool> has = engine ? r => r.Engine != null : r => r.Gears != null;
        var owner = Owner(game, Vehicles.Joaat(vehicle), has);
        return owner == null ? new() : names.Where(n => !n.Equals(vehicle, StringComparison.OrdinalIgnoreCase) && Owner(game, Vehicles.Joaat(n), has) == owner).ToList();
    }

    /// <summary>
    /// Puts <paramref name="values"/> into the vehicle's own entry in the mod's copy of the handling (null: the game's own numbers back). Only the
    /// blocks the entry has itself change; a block it takes from its parent is shared, and is left alone. The copy is deleted when nothing in it
    /// differs from the game's any more.
    /// </summary>
    public static Task SaveAsync(string vehicle, HandlingValues? values) => SaveAsync(new[] { (vehicle, values) });

    /// <summary>Several vehicles' numbers at once (one write of the file).</summary>
    public static async Task SaveAsync(IReadOnlyCollection<(string Vehicle, HandlingValues? Values)> changes)
    {
        if (changes.Count == 0) return;
        var (game, _, file) = await OpenAsync();
        var others = new List<(string Vehicle, HandlingValues? Values)>();
        foreach (var change in changes)
        {
            uint key = Vehicles.Joaat(change.Vehicle);
            if (OwnOf(EditMod.Folder, change.Vehicle) is not { } own || ValuesOf(game, key) is not { } stock) { others.Add(change); continue; }
            var values = Changes(game, key, stock, change.Values ?? stock);
            if (values.Count > 0) own.Entry["values"] = values; else own.Entry.Remove("values");
            WriteOwn(EditMod.Folder, own.File);
        }
        if (others.Count > 0) await PutAsync(file.In(EditMod.Folder), file.Stock, game, others);
        _mineFile = null;
    }

    /// <summary>Writes vehicles' numbers into the copy <paramref name="mine"/> of the game's handling <paramref name="stock"/>.</summary>
    private static Task PutAsync(string mine, string stock, Dictionary<uint, Raw> game, IReadOnlyCollection<(string Vehicle, HandlingValues? Values)> changes) =>
        Task.Run(() =>
        {
            var doc = XDocument.Load(File.Exists(mine) ? mine : stock, LoadOptions.PreserveWhitespace);
            // one name (0xA851F143, no vehicle's) has two entries: the first is taken, as when reading
            var items = new Dictionary<uint, XElement>();
            foreach (var i in doc.Root!.Element(List)?.Elements("Item") ?? Enumerable.Empty<XElement>()) items.TryAdd(WheelCatalog.Hash(i.Element(Name)!.Value), i);
            foreach (var (vehicle, wanted) in changes)
            {
                uint key = Vehicles.Joaat(vehicle);
                var values = wanted ?? ValuesOf(game, key) ?? throw new ToolException($"The game has no handling for {vehicle}.");
                Put(items.GetValueOrDefault(key) ?? throw new ToolException($"The game has no handling entry for {vehicle}."), values);
            }
            Directory.CreateDirectory(Path.GetDirectoryName(mine)!);
            if (SameAsGame(doc, stock))
            {
                if (File.Exists(mine)) File.Delete(mine);
            }
            else
            {
                // as vicerpf writes it: UTF-8 without a byte order mark, its own line ends kept
                using var writer = XmlWriter.Create(mine, new XmlWriterSettings { Encoding = new UTF8Encoding(false), NewLineHandling = NewLineHandling.None });
                doc.Save(writer);
            }
        });

    /// <summary>Writes <paramref name="values"/> into the blocks the entry <paramref name="item"/> has itself.</summary>
    private static void Put(XElement item, HandlingValues values)
    {
        // a number the same as the file's keeps its text
        static void Set(XElement? e, float v) { if (e != null && F(e) != v) e.Value = Text(v); }
        if (Block(item, EngineBlock) is { } engine)
        {
            Set(engine.Element(Peak), values.PeakTorque);
            var points = engine.Descendants("Item").Where(i => (string?)i.Attribute("type") == CurvePoint).ToList();
            if (points.Count == values.Curve.Length)
                for (int i = 0; i < points.Count; i++)
                {
                    Set(points[i].Element(Rpm), values.Curve[i].Rpm);
                    Set(points[i].Element(Fraction), values.Curve[i].Fraction);
                }
        }
        if (Block(item, GearBlock) is { } gears)
        {
            Set(gears.Element(FinalDrive), values.FinalDrive);
            // the forward gears in order; the list's size can't change, nor the reverse gear
            var forward = gears.Element(Ratios)?.Elements("Item").Where(r => F(r) > 0).ToList() ?? new();
            for (int i = 0; i < forward.Count && i < values.Ratios.Length; i++) Set(forward[i], values.Ratios[i]);
        }
    }

    /// <summary>Whether every value of <paramref name="doc"/> is the game's.</summary>
    private static bool SameAsGame(XDocument doc, string stock)
    {
        static IEnumerable<string> Leaves(XDocument d) => d.Descendants().Where(e => !e.HasElements).Select(e => e.Value);
        return Leaves(doc).SequenceEqual(Leaves(XDocument.Load(stock)));
    }

    // ---- upgrades ----

    /// <summary>The game's lists of performance upgrades, by the name of their file (vehicle_metadata.rpf/_common/power_mod_*.zmt).</summary>
    public static readonly (string File, string Name)[] UpgradeKinds =
    {
        ("air_filters", "Air filter"), ("camshafts", "Camshafts"), ("coolings", "Cooling"), ("cylinder_heads", "Cylinder heads"),
        ("exhaust_manifolds", "Exhaust manifold"), ("exhausts", "Exhaust"), ("fuel_systems", "Fuel system"), ("ignitions", "Ignition"),
        ("intake_manifolds", "Intake manifold"), ("pistons", "Pistons"), ("valves", "Valves")
    };

    private static async Task<XDocument> LoadAsync(string entry)
    {
        var file = await GameFiles.OpenAsync(entry);
        return await Task.Run(() => XDocument.Load(file.Stock));
    }

    private const string ModGroups = "_0xAB8E6E7D";

    private static IEnumerable<XElement> Typed(XDocument doc, string type) => doc.Descendants("Item").Where(i => (string?)i.Attribute("type") == type);
    private static IEnumerable<uint> Hashes(XElement? list) => list?.Elements("Item").Select(i => WheelCatalog.Hash(i.Value)) ?? Enumerable.Empty<uint>();

    /// <summary>
    /// The performance upgrades the game offers <paramref name="vehicle"/>: its vehicleinfo names its sets of mods (_0xAEB6536D), modsetcollections
    /// lists the groups in each, and a group of a power_mod_* file lists the levels of one kind of upgrade (kit items, whose elements name the handling
    /// entries that hold their modifiers).
    /// </summary>
    public static async Task<List<UpgradeSlot>> UpgradesAsync(string vehicle)
    {
        // all at once: what isn't kept yet is converted in one run
        var (gameTask, infoTask, collectionsTask) = (OpenAsync(), LoadAsync($"{Metadata}{vehicle.ToLowerInvariant()}/vehicleinfo.zmt"), LoadAsync($"{Metadata}_common/modsetcollections.zmt"));
        var kinds = UpgradeKinds.ToDictionary(k => k.File, k => LoadAsync($"{Metadata}_common/power_mod_{k.File}.zmt"));
        await Task.WhenAll(kinds.Values.Cast<Task>().Concat(new Task[] { gameTask, infoTask, collectionsTask }));
        var (game, _, _) = await gameTask;
        var info = await infoTask;
        var sets = Hashes(info.Descendants("_0xAEB6536D").FirstOrDefault()).ToHashSet();
        var collections = await collectionsTask;
        // groups of mods (_0xAB8E6E7D; _0x59A59C3E beside it lists slots): the vehicle's own, and its sets'
        var groups = info.Descendants(ModGroups).SelectMany(Hashes)
            .Concat(Typed(collections, "_0x02EBC22C").Where(c => sets.Contains(WheelCatalog.Hash(c.Element("name")!.Value))).SelectMany(c => Hashes(c.Element(ModGroups))))
            .ToHashSet();
        var slots = new List<UpgradeSlot>();
        foreach (var (kind, title) in UpgradeKinds)
        {
            var doc = await kinds[kind];
            var elements = Typed(doc, "_0xB8A87455").ToDictionary(e => WheelCatalog.Hash(e.Element("name")!.Value), e => WheelCatalog.Hash(e.Element("HASH")!.Value));
            var items = Typed(doc, "_0x0CAEF606").ToDictionary(e => WheelCatalog.Hash(e.Element("name")!.Value), e => Hashes(e.Element("_0x61E1E572")).ToList());
            var levels = Typed(doc, "_0x63368D27").Where(g => groups.Contains(WheelCatalog.Hash(g.Element("name")!.Value)))
                .SelectMany(g => Hashes(g.Element("_0xBF340AAB"))).Distinct().ToList();
            if (levels.Count == 0) continue;
            // the levels in the order of the file's kit items: 1, 2, 3
            var order = items.Keys.ToList();
            levels.Sort((a, b) => order.IndexOf(a).CompareTo(order.IndexOf(b)));
            slots.Add(new(kind, title, levels.Select(part =>
            {
                var modifiers = items.GetValueOrDefault(part)?.Select(el => elements.GetValueOrDefault(el)).Where(h => h != 0)
                    .SelectMany(h => game.TryGetValue(h, out var raw) ? raw.Modifiers : new()).ToList() ?? new();
                return new UpgradeLevel($"Level {order.IndexOf(part) + 1}", part, modifiers);
            }).ToList()));
        }
        return slots;
    }
}
