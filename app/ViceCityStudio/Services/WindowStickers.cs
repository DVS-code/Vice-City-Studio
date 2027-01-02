using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using Windows.Graphics.Imaging;

namespace GTA6TechStudio.Services;

/// <summary>A window sticker the game's shops offer. <paramref name="On"/>: what the part puts on, the sticker's place among it.</summary>
/// <param name="Number">as the app counts them: the game has no names for them</param>
/// <param name="Layout">where it is on the glass (<see cref="WindowStickers.Spots"/>)</param>
public sealed record WindowSticker(uint Part, int Number, string Window, uint Place, uint Sticker, string Layout, uint[] On, StickerLook Look)
{
    public string Name => $"{WindowStickers.Windows.First(w => w.Id == Window).One} {Number}";
}

/// <summary>A sticker's picture (16 hex digits) and, where that only has the shapes (<paramref name="Tint"/>: in red, green and blue), their colours.</summary>
public sealed record StickerLook(string Picture, bool Tint, string[] Colours);

/// <summary>A place on the glass, in the glass's UVs: its middle and its size.</summary>
public sealed record StickerSpot(float[] At, float[] Size)
{
    public double Aspect => Size[0] / Size[1];
}

/// <summary>The window stickers of the game: which vehicles' shops offer which, what they look like and where they are (vicerpf <c>stickers</c>).</summary>
public sealed class WindowStickers
{
    public static readonly (string Id, string Title, string One)[] Windows =
    {
        ("windscreen", "Windscreen", "Windscreen"), ("sunstrip", "Sunstrip", "Sunstrip"), ("rear", "Rear window", "Rear"),
        ("small", "Rear window, small", "Small"), ("sides", "Side windows", "Side"),
    };

    /// <summary>The lists of stickers each vehicle's shop has, and the parts in each list: not only stickers.</summary>
    public IReadOnlyDictionary<uint, uint[]> Cars { get; private init; } = new Dictionary<uint, uint[]>();
    public IReadOnlyDictionary<uint, uint[]> Groups { get; private init; } = new Dictionary<uint, uint[]>();
    /// <summary>Each vehicle's kits (what its shop offers) and their lists as the game has them: a mod puts lists of stickers more into them.</summary>
    public IReadOnlyDictionary<uint, (uint Kit, uint[] Offers)[]> Kits { get; private init; } = new Dictionary<uint, (uint, uint[])[]>();
    public IReadOnlyDictionary<uint, WindowSticker> Parts { get; private set; } = new Dictionary<uint, WindowSticker>();
    public IReadOnlyDictionary<string, StickerSpot> Spots { get; private init; } = new Dictionary<string, StickerSpot>();
    /// <summary>The pictures nothing in the game uses, which own ones go into: their store and size.</summary>

    private static string Dir => Path.Combine(App.Settings.WorkFolder, "stickers");
    private static Task<WindowStickers>? _one;
    private static string _of = "";

    public static Task<WindowStickers> GetAsync()
    {
        var game = App.Settings.GameFolder;
        if (_one is { IsFaulted: false } && _of == game) return _one;
        _of = game;
        return _one = LoadAsync(game);
    }

    /// <summary>The file of one of the game's stickers' pictures.</summary>
    public static string PictureOf(string picture) => Path.Combine(Dir, "pictures", picture + ".png");

    private static async Task<WindowStickers> LoadAsync(string game)
    {
        var file = Path.Combine(Dir, "stickers.json");
        var newest = new[] { Path.Combine(game, "packs.rpf"), Path.Combine(game, "data.rpf"), ToolRunner.ToolPath(Vicerpf.Exe) }.Max(File.GetLastWriteTimeUtc);
        if (!File.Exists(file) || File.GetLastWriteTimeUtc(file) < newest)
        {
            var part = file + ".part";
            var pictures = Path.Combine(Dir, "pictures");
            if (Directory.Exists(pictures)) Directory.Delete(pictures, true);
            var result = await Vicerpf.StickersAsync(game, part, pictures);
            if (!result.Ok || !File.Exists(part)) throw new ToolException($"The game's window stickers could not be read.\n{result.Combined}");
            File.Move(part, file, true);
        }
        return await Task.Run(() => Read(JsonNode.Parse(File.ReadAllBytes(file))!.AsObject()));
    }

    private static WindowStickers Read(JsonObject d)
    {
        static uint Key(string k) => uint.Parse(k, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        static uint[] Hashes(JsonNode? n) => n!.AsArray().Select(VehicleData.Hex).ToArray();
        static float[] Floats(JsonNode? n) => n!.AsArray().Select(v => (float)v!.GetValue<double>()).ToArray();
        var looks = d["stickers"]!.AsObject().ToDictionary(s => Key(s.Key), s => new StickerLook(s.Value!["picture"]!.GetValue<string>(), s.Value["tint"]!.GetValue<bool>(),
            s.Value["colours"]!.AsArray().Select(c => c!.GetValue<uint>()).Select(c => $"{c & 255:X2}{c >> 8 & 255:X2}{c >> 16 & 255:X2}").ToArray()));
        var pictures = d["pictures"]!.AsObject();
        var all = new WindowStickers
        {
            Cars = d["cars"]!.AsObject().ToDictionary(c => Key(c.Key), c => Hashes(c.Value)),
            Groups = d["groups"]!.AsObject().ToDictionary(c => Key(c.Key), c => Hashes(c.Value)),
            Kits = d["kits"]?.AsObject().ToDictionary(c => Key(c.Key), c => c.Value!.AsArray().Select(k => (VehicleData.Hex(k!["kit"]), Hashes(k["offers"]))).ToArray())
                ?? new Dictionary<uint, (uint, uint[])[]>(),
            Spots = d["layouts"]!.AsObject().ToDictionary(l => l.Key, l => new StickerSpot(Floats(l.Value!["at"]), Floats(l.Value["size"]))),
        };
        // the same number in every vehicle's list: counted over the longest lists first
        var parts = d["parts"]!.AsObject().ToDictionary(p => Key(p.Key), p => p.Value!);
        var count = new Dictionary<string, int>();
        var known = new Dictionary<uint, WindowSticker>();
        foreach (var part in all.Groups.OrderByDescending(g => g.Value.Count(parts.ContainsKey)).ThenBy(g => g.Key).SelectMany(g => g.Value).Where(parts.ContainsKey).Distinct())
        {
            var p = parts[part];
            var (window, layout, sticker) = (p["window"]!.GetValue<string>(), p["layout"]!.GetValue<string>(), VehicleData.Hex(p["sticker"]));
            var look = looks[sticker];
            // some have a picture that isn't there: nothing to see or change
            if (!pictures.ContainsKey(look.Picture) || !all.Spots.ContainsKey(layout)) continue;
            count[window] = count.GetValueOrDefault(window) + 1;
            known[part] = new(part, count[window], window, VehicleData.Hex(p["place"]), sticker, layout, Hashes(p["on"]), look);
        }
        all.Parts = known;
        if (known.Count == 0) throw new ToolException("The game's window stickers were not found. A game update may have changed them.");
        return all;
    }

    /// <summary>What a vehicle's shop offers for a window.</summary>
    /// <param name="more">lists a mod puts into its shop as well (<see cref="StickerProject.Offered"/>)</param>
    public List<WindowSticker> Of(string vehicle, string window, IEnumerable<uint>? more = null) =>
        GroupsOf(vehicle, more).SelectMany(g => Groups[g]).Distinct().Select(p => Parts.GetValueOrDefault(p)).OfType<WindowSticker>().Where(s => s.Window == window).OrderBy(s => s.Number).ToList();

    public IEnumerable<uint> GroupsOf(string vehicle, IEnumerable<uint>? more = null) =>
        (Cars.GetValueOrDefault(Vehicles.Joaat(vehicle)) ?? Array.Empty<uint>()).Concat(more ?? Array.Empty<uint>()).Distinct().Where(Groups.ContainsKey);

    /// <summary>The vehicle's list that own stickers for a window go into: the one with the most of them.</summary>
    public uint? ListFor(string vehicle, string window, IEnumerable<uint>? more = null)
    {
        var best = GroupsOf(vehicle, more).Select(g => (Group: g, Count: StickersIn(g, window))).OrderByDescending(g => g.Count).FirstOrDefault();
        return best.Count > 0 ? best.Group : null;
    }

    private int StickersIn(uint group, string window) => Groups[group].Count(p => Parts.GetValueOrDefault(p)?.Window == window);

    /// <summary>
    /// The list of stickers for a window that a vehicle's shop can offer as well, when it has none for it: the game's with the most of them, and
    /// of those the one most vehicles have. Null when the vehicle has no kit to put it into, or the game has none for the window.
    /// </summary>
    public uint? OfferFor(string vehicle, string window)
    {
        if (Kits.GetValueOrDefault(Vehicles.Joaat(vehicle)) is not { Length: > 0 }) return null;
        var best = Groups.Keys.Select(g => (Group: g, Count: StickersIn(g, window))).Where(g => g.Count > 0)
            .OrderByDescending(g => g.Count).ThenByDescending(g => VehiclesWith(new[] { g.Group })).ThenBy(g => g.Group).FirstOrDefault();
        return best.Count > 0 ? best.Group : null;
    }

    /// <summary>How many vehicles' shops have one of the lists.</summary>
    public int VehiclesWith(IReadOnlyCollection<uint> groups) => Cars.Count(c => c.Value.Any(groups.Contains));
    public IReadOnlyCollection<uint> ListsWith(uint part) => Groups.Where(g => g.Value.Contains(part)).Select(g => g.Key).ToHashSet();
}

/// <summary>What a mod makes of a window sticker: other colours or an own picture, or a sticker more (<see cref="Id"/>) made after one of the game's.</summary>
public sealed record StickerChange
{
    /// <summary>The game's part that it changes, or after which the added one is made (8 hex digits).</summary>
    public string Part { get; init; } = "";
    public string? Id { get; init; }
    /// <summary>An added one's list in the shops (8 hex digits).</summary>
    public string? List { get; init; }
    /// <summary>RRGGBB, as many as the game's has; null as they are.</summary>
    public string[]? Colours { get; init; }
    /// <summary>The own picture: in the mod's folder once saved. Its name as the user picked it.</summary>
    public string? File { get; init; }
    public string? Title { get; init; }
    /// <summary>The picture fills its place whatever its shape, else it is seen whole in its own.</summary>
    public bool Stretch { get; init; }
    /// <summary>Where its middle is on the glass, in the glass's UVs, and how many times its size it has; null as its place has it.</summary>
    public float[]? At { get; init; }
    public float? Scale { get; init; }
    /// <summary>The game's unused picture it goes into, and its store and size.</summary>
    public string? Texture { get; init; }
    public string? Store { get; init; }
    public int Width { get; init; }
    public int Height { get; init; }

    [JsonIgnore] public uint Of => uint.Parse(Part, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
    [JsonIgnore] public bool Moved => At != null || Scale != null;
    [JsonIgnore] public bool Nothing => Id == null && Colours == null && File == null && !Moved;
    [JsonIgnore] public string Key => Id ?? Part;

    /// <summary>Where it is, its place being <paramref name="place"/>.</summary>
    public StickerSpot On(StickerSpot place) => Moved ? new(At ?? place.At, place.Size.Select(s => s * (Scale ?? 1)).ToArray()) : place;

    public string PathIn(string folder) => Path.IsPathFullyQualified(File!) ? File! : Path.Combine(folder, File!.Replace('/', Path.DirectorySeparatorChar));
}

/// <summary>
/// A mod's window stickers, kept in <c>vcs-sources/window-stickers.json</c>. In the game's data they are copies under names of their
/// own, put in the place of the game's: the same sticker record may be on other things too.
/// </summary>
public sealed class StickerProject
{
    public const string FileName = "vcs-sources/window-stickers.json";
    private const string Sources = "vcs-sources/stickers/";
    private const string Items = "B411FA7E", Parts = "BF340AAB", Puts = "61E1E572", StickerOf = "22C10B34", PlaceOf = "B13F2C2F";
    /// <summary>The game's places on the glass: a moved sticker has one of its own there.</summary>
    private const string Layouts = "data.rpf/data/sticker_layout_presets.zmt";
    private static readonly string[] Colours = { "9DBBD803", "9B5DCD73", "B5752AE0" };
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true, DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull };

    public List<StickerChange> Stickers { get; init; } = new();
    /// <summary>The game's lists of stickers (8 hex digits) the mod's car is offered in the shops as well: for windows its own kit has none for.</summary>
    public List<string> Offered { get; init; } = new();

    [JsonIgnore] public IEnumerable<uint> More => Offered.Select(o => uint.Parse(o, NumberStyles.HexNumber, CultureInfo.InvariantCulture));

    /// <summary>Whether the mod offers its lists where 0.6.2 put them, among the kit's single parts, where the shop does not show them: <see cref="SaveAsync"/> moves them.</summary>
    public bool OfferedAsParts(string folder)
    {
        if (Offered.Count == 0 || !VehicleChanges.Any(folder)) return false;
        var mine = More.ToHashSet();
        var changes = VehicleChanges.Open(folder);
        return new[] { changes.Shared, changes.Own }.SelectMany(d => d.Lists).Any(l => l.Key.EndsWith("/" + PartsOffered, StringComparison.Ordinal)
            && l.Value.Now.Except(l.Value.Was).Any(h => mine.Contains(Convert.ToUInt32(h, 16))));
    }

    /// <summary>Whether a file of a mod is the stickers' (they stay when another editor writes the mod anew).</summary>
    public static bool Owns(string file) => file.Equals(FileName, StringComparison.OrdinalIgnoreCase) || file.StartsWith(Sources, StringComparison.OrdinalIgnoreCase);

    public static string FileIn(string folder) => Path.Combine(folder, FileName.Replace('/', Path.DirectorySeparatorChar));

    public static StickerProject Load(string folder)
    {
        var file = FileIn(folder);
        try { return File.Exists(file) ? JsonSerializer.Deserialize<StickerProject>(File.ReadAllText(file), Json) ?? new() : new(); }
        catch (JsonException ex)
        {
            ProjectFile.Damaged(file, ex);
            return new();
        }
    }

    public StickerChange? Of(WindowSticker s) => Stickers.FirstOrDefault(c => c.Id == null && c.Of == s.Part);

    /// <summary>Puts a changed sticker in the place of what it was; one that is as the game's goes.</summary>
    public void Set(StickerChange change)
    {
        int at = Stickers.FindIndex(c => c.Key == change.Key);
        if (change.Nothing) { if (at >= 0) Stickers.RemoveAt(at); }
        else if (at >= 0) Stickers[at] = change;
        else Stickers.Add(change);
    }

    /// <summary>The sizes own pictures have: those that both of the vehicles' stores have, by their shape.</summary>
    private static readonly (int Width, int Height)[] Sizes = { (1024, 128), (1024, 256), (1024, 512), (1024, 1024), (512, 1024) };

    /// <summary>The change with a texture for its picture, of the shape of its place. One that has it keeps it.</summary>
    /// <param name="aspect">its width by its height</param>
    public static StickerChange WithRoom(StickerChange change, double aspect)
    {
        var (w, h) = Sizes.MinBy(s => Math.Abs(Math.Log2((double)s.Width / s.Height / aspect)));
        if (change.Texture != null && (change.Width, change.Height) == (w, h)) return change;
        var (texture, store) = StoreTexture.New(StoreTexture.Vehicles);
        return change with { Texture = texture, Store = store, Width = w, Height = h };
    }

    /// <summary>Writes the stickers into the mod: the project, the pictures and what is changed in the game's data.</summary>
    /// <param name="vehicle">the vehicle they are on: its shop is offered the lists of <see cref="Offered"/></param>
    public async Task SaveAsync(string folder, WindowStickers game, string vehicle)
    {
        var before = Load(folder);
        if (Stickers.Count == 0 && before.Stickers.Count == 0 && Offered.Count == 0 && before.Offered.Count == 0) return;
        string InMod(StickerChange c) => StoreTexture.FileIn(folder, c.Store!, c.Texture!);
        var own = Path.Combine(folder, "vcs-sources", "stickers");
        for (int i = 0; i < Stickers.Count; i++)
        {
            var c = Stickers[i];
            if (c.File == null || c.Texture == null) continue;
            var (from, to) = (c.PathIn(folder), Path.Combine(own, c.Key + Path.GetExtension(c.File)));
            if (!Path.GetFullPath(from).Equals(Path.GetFullPath(to), StringComparison.OrdinalIgnoreCase))
            {
                if (!File.Exists(from)) throw new ToolException($"The picture {from} is gone.");
                Directory.CreateDirectory(own);
                File.Copy(from, to, true);
                Stickers[i] = c = c with { File = Path.GetRelativePath(folder, to).Replace('\\', '/') };
            }
            var spot = game.Spots[game.Parts[c.Of].Layout];
            var px = await StickerPictures.LayAsync(to, c.Width, c.Height, spot.Aspect, c.Stretch, game.Parts[c.Of].Window == "sides");
            Directory.CreateDirectory(Path.GetDirectoryName(InMod(c))!);
            await File.WriteAllBytesAsync(InMod(c), await Pictures.PngAsync(c.Width, c.Height, px));
        }
        var textures = Stickers.Select(c => c.Texture).OfType<string>().ToHashSet();
        foreach (var old in before.Stickers.Where(c => c.Texture != null && !textures.Contains(c.Texture) && File.Exists(InMod(c)))) File.Delete(InMod(old));
        if (Directory.Exists(own))
        {
            var kept = Stickers.Select(c => Path.GetFileName(c.File)).OfType<string>().ToHashSet(StringComparer.OrdinalIgnoreCase);
            foreach (var f in Directory.EnumerateFiles(own).Where(f => !kept.Contains(Path.GetFileName(f)))) File.Delete(f);
        }
        var common = DataChanges.Read(folder, VehicleData.Common);
        Put(common, game);
        common.Write(folder, VehicleData.Common);
        await PutPlacesAsync(folder, game);
        await OfferAsync(folder, game, vehicle);
        var file = FileIn(folder);
        if (Stickers.Count == 0 && Offered.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await ProjectFile.WriteAsync(file, JsonSerializer.Serialize(this, Json));
    }

    private static uint NameOf(string what, StickerChange c) => Vehicles.Joaat($"vcs_{what}_{c.Key}".ToLowerInvariant());

    /// <summary>Writes the places of the moved stickers (vicerpf's sticker_places), or takes the file away.</summary>
    private async Task PutPlacesAsync(string folder, WindowStickers game)
    {
        var file = DataChanges.FileIn(folder, Layouts);
        var places = new JsonArray();
        foreach (var c in Stickers.Where(c => c.Moved))
        {
            if (!game.Parts.TryGetValue(c.Of, out var of)) continue;
            var (spot, names) = (c.On(game.Spots[of.Layout]), of.Layout.Split('/'));
            places.Add(new JsonObject
            {
                ["like"] = names[0], ["shape"] = names[1], ["name"] = $"{NameOf("stickerlayout", c):X8}",
                ["at"] = new JsonArray(spot.At[0], spot.At[1]), ["size"] = new JsonArray(spot.Size[0], spot.Size[1]),
            });
        }
        if (places.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await ProjectFile.WriteAsync(file, new JsonObject { ["sticker_places"] = places }.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
    }

    /// <summary>The stickers in the place of those <paramref name="common"/> had; what other editors changed in it stays.</summary>
    private void Put(DataChanges common, WindowStickers game)
    {
        var paint = VehiclePaint.MadeIn(common);
        common.Copies.RemoveAll(c => c.In == Items && !Plates.Owns(c) && !paint.Contains(c) && (c.Values.ContainsKey("54EC9205") || c.Values.Keys.Any(Colours.Contains) || c.Values.ContainsKey(StickerOf) || c.Lists.ContainsKey(Puts)));
        foreach (var v in common.Values.Keys.Where(k => k.EndsWith("/" + StickerOf) || k.EndsWith("/" + PlaceOf)).ToList()) common.Values.Remove(v);
        foreach (var l in common.Lists.Keys.Where(k => k.EndsWith("/" + Parts)).ToList()) common.Lists.Remove(l);
        // a list the shop has no menu for: it gets one while the mod offers it or puts stickers on that window
        foreach (var (list, menu) in Unlisted)
        {
            var at = $"{Items}[{list:X8}]/{Menus}";
            common.Lists.Remove(at);
            if (More.Contains(list) || Stickers.Any(c => game.Parts.TryGetValue(c.Of, out var p) && p.Window == "sides"))
                common.Lists[at] = (Array.Empty<string>(), new[] { DataChanges.Hash(menu) });
        }
        SortedDictionary<string, string> Values() => new(StringComparer.Ordinal);
        SortedDictionary<string, string[]> Lists() => new(StringComparer.Ordinal);
        foreach (var c in Stickers)
        {
            if (!game.Parts.TryGetValue(c.Of, out var of)) continue;
            uint Name(string what) => NameOf(what, c);
            var (layout, moved) = ("0x" + of.Layout.Split('/')[0], DataChanges.Hash(Name("stickerlayout")));
            var sticker = of.Sticker;
            var look = Values();
            if (c.File != null && c.Texture != null)
            {
                // the XML's way to show these eight bytes: the lowest first
                look["3950A760"] = string.Concat(Enumerable.Range(0, 8).Select(i => c.Texture.Substring(14 - 2 * i, 2)));
                look["54EC9205"] = "false";
                (look["8DE4F2EC"], look["718A6BBB"]) = (ShapeOf(c.Width, c.Height), $"{(int)Math.Log2(Math.Max(c.Width, c.Height)) - 7}");
            }
            else if (c.Colours != null)
                for (int i = 0; i < Colours.Length; i++)
                    if (c.Colours[i] != of.Look.Colours[i]) look[Colours[i]] = Number(c.Colours[i]);
            if (look.Count > 0)
            {
                sticker = Name("sticker");
                common.Copies.Add(new(Items, $"{of.Sticker:X8}", $"{sticker:X8}", look, Lists()));
            }
            if (c.Id == null)
            {
                if (sticker != of.Sticker) common.Values[$"{Items}[{of.Place:X8}]/{StickerOf}"] = (DataChanges.Hash(of.Sticker), DataChanges.Hash(sticker));
                if (c.Moved) common.Values[$"{Items}[{of.Place:X8}]/{PlaceOf}"] = (layout, moved);
                continue;
            }
            if (c.List == null || !game.Groups.TryGetValue(uint.Parse(c.List, NumberStyles.HexNumber, CultureInfo.InvariantCulture), out var list)) continue;
            var (place, part) = (Name("stickerplace"), Name("stickerpart"));
            var on = Values();
            on[StickerOf] = DataChanges.Hash(sticker);
            if (c.Moved) on[PlaceOf] = moved;
            common.Copies.Add(new(Items, $"{of.Place:X8}", $"{place:X8}", on, Lists()));
            var puts = Lists();
            puts[Puts] = DataChanges.Hashes(of.On.Select(o => o == of.Place ? place : o));
            common.Copies.Add(new(Items, $"{of.Part:X8}", $"{part:X8}", Values(), puts));
            var at = $"{Items}[{c.List}]/{Parts}";
            var now = common.Lists.TryGetValue(at, out var was) ? was.Now : DataChanges.Hashes(list);
            common.Lists[at] = (DataChanges.Hashes(list), now.Append(DataChanges.Hash(part)).ToArray());
        }
    }

    /// <summary>A group's list of the shop menus (slots) it shows its parts under: a group with none is never in a shop.</summary>
    private const string Menus = "59A59C3E";
    /// <summary>
    /// The one sticker list of the game whose menus are empty, the 21 side-window stickers, and the side menu it needs: without it no shop shows
    /// them, not even the 22 cars that offer them (in game 2026-12-21: with it zion2 and penumbraff list all 21 and they show on the glass).
    /// </summary>
    private static readonly (uint List, uint Menu)[] Unlisted = { (0x40EE6953, 0xB341236F) };

    /// <summary>A kit's list of the groups its shop offers, the game's lists of stickers among them (all 964 of them; vicerpf <c>pso/stickers.rs</c>).</summary>
    private const string Offers = "AB8E6E7D";
    /// <summary>The kit's list of single parts beside it, where 0.6.2 put the lists, which the shop then did not show (the owner's GT-R, 2026-12-21).</summary>
    private const string PartsOffered = "381BAF1B";

    /// <summary>
    /// Puts the lists of <see cref="Offered"/> into the kits of the car's shop, in the place of those the mod put there before. A new car of a parts mod
    /// gets them in its own copy of the kit, the vehicle it is made of keeps its own; a kit two vehicles have offers them on both.
    /// </summary>
    private async Task OfferAsync(string folder, WindowStickers game, string vehicle)
    {
        var (car, addOn) = PartProject.CarOf(folder);
        bool parts = car.Length > 0 && (vehicle.Equals(car, StringComparison.OrdinalIgnoreCase) || vehicle.Equals(addOn, StringComparison.OrdinalIgnoreCase));
        var changes = parts ? new VehicleChanges(folder, car, addOn) : new VehicleChanges(folder, vehicle, null);
        var id = Vehicles.Joaat(parts ? car : vehicle);
        var to = changes.Of(id);
        bool IsList(string h) => game.Groups.ContainsKey(Convert.ToUInt32(h, 16));
        var old = to.Lists.Keys.Where(k => k.EndsWith("/" + Offers, StringComparison.Ordinal)).ToList();
        // where 0.6.2 put them, among the kit's single parts: only the lists come out of it
        var misplaced = to.Lists.Where(l => l.Key.EndsWith("/" + PartsOffered, StringComparison.Ordinal) && l.Value.Now.Except(l.Value.Was).Any(IsList)).ToList();
        var more = More.Where(game.Groups.ContainsKey).ToList();
        if (old.Count == 0 && misplaced.Count == 0 && more.Count == 0) return;
        foreach (var k in old) to.Lists.Remove(k);
        foreach (var (k, (was, now)) in misplaced)
        {
            var kept = now.Where(h => was.Contains(h) || !IsList(h)).ToArray();
            if (kept.SequenceEqual(was)) to.Lists.Remove(k);
            else to.Lists[k] = (was, kept);
        }
        foreach (var (kit, offers) in game.Kits.GetValueOrDefault(id) ?? Array.Empty<(uint, uint[])>())
        {
            var add = more.Where(g => !offers.Contains(g)).ToArray();
            if (add.Length > 0) to.Lists[$"{Items}[{kit:X8}]/{Offers}"] = (DataChanges.Hashes(offers), DataChanges.Hashes(offers.Concat(add)));
        }
        await changes.SaveAsync();
    }

    /// <summary>RRGGBB as the game has it: the lowest byte is red.</summary>
    private static string Number(string c) => (0xFF000000u | Convert.ToUInt32(c.Substring(4, 2) + c.Substring(2, 2) + c[..2], 16)).ToString(CultureInfo.InvariantCulture);

    /// <summary>The game's number for a picture's shape.</summary>
    private static string ShapeOf(int width, int height) => width >= height ? $"{(int)Math.Log2(width / height)}" : $"{3 + (int)Math.Log2(height / width)}";
}

/// <summary>Stickers' pictures as they are on the glass: BGRA pixels with straight alpha.</summary>
public static class StickerPictures
{
    /// <summary>A sticker as the game draws it.</summary>
    /// <param name="most">no wider or higher than this</param>
    /// <param name="used">which of the three colours are in it</param>
    public static async Task<(int Width, int Height, byte[] Px, bool[] Used)> PaintAsync(WindowSticker of, StickerChange? change, string folder, StickerSpot spot, int most = 2048)
    {
        if (change?.File != null)
        {
            double aspect = change.Width > 0 ? (double)change.Width / change.Height : spot.Aspect;
            int w = aspect >= 1 ? Math.Min(most, Math.Max(change.Width, 512)) : (int)(Math.Min(most, Math.Max(change.Height, 512)) * aspect), h = Math.Max(1, (int)Math.Round(w / aspect));
            return (w, h, await LayAsync(change.PathIn(folder), w, h, spot.Aspect, change.Stretch, of.Window == "sides"), new bool[3]);
        }
        var (width, height, px) = await ReadAsync(WindowStickers.PictureOf(of.Look.Picture), most);
        if (!of.Look.Tint) return (width, height, px, new bool[3]);
        var colours = (change?.Colours ?? of.Look.Colours).Select(c => Convert.FromHexString(c)).ToArray();
        var seen = new int[3];
        await Task.Run(() =>
        {
            for (int i = 0; i < px.Length; i += 4)
            {
                int b = px[i], g = px[i + 1], r = px[i + 2], all = r + g + b;
                if (r > 64) seen[0]++;
                if (g > 64) seen[1]++;
                if (b > 64) seen[2]++;
                if (all == 0) { px[i + 3] = 0; continue; }
                for (int k = 0; k < 3; k++) px[i + 2 - k] = (byte)((colours[0][k] * r + colours[1][k] * g + colours[2][k] * b) / all);
                px[i + 3] = (byte)Math.Min(255, all);
            }
        });
        return (width, height, px, seen.Select(n => n > px.Length / 4 / 2000).ToArray());
    }

    private static async Task<(int Width, int Height, byte[] Px)> ReadAsync(string file, int most, BitmapTransform? to = null, ColorManagementMode colours = ColorManagementMode.DoNotColorManage)
    {
        using var s = File.OpenRead(file).AsRandomAccessStream();
        var d = await BitmapDecoder.CreateAsync(s);
        double k = Math.Min(1, (double)most / Math.Max(d.PixelWidth, d.PixelHeight));
        to ??= new BitmapTransform { ScaledWidth = (uint)Math.Max(1, Math.Round(d.PixelWidth * k)), ScaledHeight = (uint)Math.Max(1, Math.Round(d.PixelHeight * k)), InterpolationMode = BitmapInterpolationMode.Fant };
        var data = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, to, ExifOrientationMode.IgnoreExifOrientation, colours);
        return ((int)to.ScaledWidth, (int)to.ScaledHeight, data.DetachPixelData());
    }

    /// <summary>
    /// An own picture laid into the sticker's: that is <paramref name="width"/> by <paramref name="height"/> pixels, and <paramref name="aspect"/> on the glass.
    /// A side window's has both sides' in one: the upper half is the left one's, the lower the right one's, upside down.
    /// </summary>
    public static async Task<byte[]> LayAsync(string file, int width, int height, double aspect, bool stretch, bool sides)
    {
        int half = sides ? height / 2 : height;
        var (pw, ph) = await Pictures.SizeAsync(file);
        double place = sides ? aspect * 2 : aspect, shape = (double)pw / ph;
        int w = width, h = half;
        if (!stretch)
        {
            if (shape > place) h = Math.Max(1, (int)Math.Round(half * place / shape));
            else w = Math.Max(1, (int)Math.Round(width * shape / place));
        }
        var (_, _, px) = await ReadAsync(file, 0, new BitmapTransform { ScaledWidth = (uint)w, ScaledHeight = (uint)h, InterpolationMode = BitmapInterpolationMode.Fant }, ColorManagementMode.ColorManageToSRgb);
        var to = new byte[4 * width * height];
        int x0 = (width - w) / 2, y0 = (half - h) / 2;
        for (int y = 0; y < h; y++) Array.Copy(px, 4 * w * y, to, 4 * (width * (y0 + y) + x0), 4 * w);
        if (sides)
            for (int y = 0; y < half; y++)
                for (int x = 0; x < width; x++)
                    Array.Copy(to, 4 * (width * y + x), to, 4 * (width * (height - 1 - y) + width - 1 - x), 4);
        return to;
    }
}
