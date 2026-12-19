using System.Globalization;
using System.Text;
using System.Text.Json;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>What is changed on a vehicle's wheels; null is as the game has it.</summary>
/// <param name="Paints">the parts of the rim's three colours; 0: the game's own</param>
/// <param name="Finishes">the parts of their finishes; 0: the game's own</param>
/// <param name="Sizes">by <see cref="WheelSize.Id"/> and axle, in the game's numbers</param>
public sealed record WheelLook(uint? Rim, uint? Tyre, uint[] Paints, uint[] Finishes, IReadOnlyDictionary<(string Id, int Axle), double> Sizes)
{
    public static readonly WheelLook Stock = new(null, null, new uint[3], new uint[3], new Dictionary<(string, int), double>());
    public bool IsStock => Rim == null && Tyre == null && Paints.Concat(Finishes).All(p => p == 0) && Sizes.Count == 0;
    public double? Of(string id, int axle) => Sizes.TryGetValue((id, axle), out var v) ? v : null;

    public WheelLook With(string id, int axle, double? value)
    {
        var s = new Dictionary<(string, int), double>(Sizes);
        if (value is { } v) s[(id, axle)] = v; else s.Remove((id, axle));
        return this with { Sizes = s };
    }

    public WheelLook WithPaint(int layer, uint paint, uint finish)
    {
        var (p, f) = ((uint[])Paints.Clone(), (uint[])Finishes.Clone());
        (p[layer], f[layer]) = (paint, finish);
        return this with { Paints = p, Finishes = f };
    }

    public bool Same(WheelLook o) => Rim == o.Rim && Tyre == o.Tyre && Paints.SequenceEqual(o.Paints) && Finishes.SequenceEqual(o.Finishes) && Sizes.Count == o.Sizes.Count && Sizes.All(s => o.Of(s.Key.Id, s.Key.Axle) == s.Value);
}

/// <summary>A rim or tyre from outside the game, in the place of the game's model <paramref name="Model"/> (one few or no vehicles of the game have).</summary>
/// <param name="From">the name of the file it was made from</param>
/// <param name="Source">that file's full path, to build it again turned round (null in mods made before)</param>
/// <param name="Flip">whether it was built turned round</param>
public sealed record ImportedWheel(string Model, bool Tyre, string From, string? Source = null, bool Flip = false);

/// <summary>
/// The wheels of the vehicles. The game builds every vehicle from a recipe, a list of parts, among them its rim, its tyre and their sizes. Most vehicles
/// have several recipes, and a change goes into all of them. The game reads them from one file for all vehicles (the files in each vehicle's own folder
/// hold the same and are not read).
/// </summary>
public sealed class WheelMod
{
    public const string Entry = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/lights_and_vehicleinfo.zmt";
    // the fields' names are known by their hashes only
    private const string ListStart = "<_0xE89B8540 n=\"", ListEnd = "</_0xE89B8540>", VehicleStart = "<_0xFB1F80FF>";

    /// <summary>A recipe's list of parts: where it is in the file, and the parts as the file writes them.</summary>
    private sealed record Recipe(uint Vehicle, int At, int Length, uint[] Parts, string[] Texts);

    private GameFile _file = null!;
    private List<Recipe> _stock = null!;
    private readonly Dictionary<uint, List<int>> _of = new();
    /// <summary>Rims and tyres that only one vehicle has and that its own part of the file holds.</summary>
    private readonly Dictionary<uint, bool> _ownTyres = new();
    private Dictionary<string, WheelLook> _read = new();

    public WheelCatalog Catalog { get; private set; } = null!;

    // ---- rims and tyres from outside the game ----

    /// <summary>In the mod's folder: the rims and tyres imported into it.</summary>
    public const string ImportsFile = "imported-wheels.json";

    /// <summary>The rims and tyres of the mod being edited that come from outside the game.</summary>
    public List<ImportedWheel> Imported { get; private set; } = new();

    /// <summary>The vehicles whose recipes have each model, by the joaat of their names. An import takes the place of one no vehicle has where there is one.</summary>
    private readonly Dictionary<string, HashSet<uint>> _usedModels = new(StringComparer.Ordinal);

    /// <summary>The vehicles of the game that have a model, by the joaat of their names.</summary>
    public IReadOnlySet<uint> VehiclesWith(string model) => _usedModels.GetValueOrDefault(model) ?? new HashSet<uint>();

    /// <summary>Where a mod keeps its wheel models.</summary>
    public static string ModelsIn(string mod) => Path.Combine(mod, "levels.rpf", "levels", "americas", "vehicles", "vehicles_wheels.rpf");

    private static List<ImportedWheel> ReadImports(string mod)
    {
        var file = Path.Combine(mod, ImportsFile);
        try { return File.Exists(file) ? JsonSerializer.Deserialize<List<ImportedWheel>>(File.ReadAllText(file)) ?? new() : new(); }
        catch (JsonException ex) { App.Log($"wheels: {file}: {ex.Message}"); return new(); }
    }

    private static void WriteImports(string mod, List<ImportedWheel> list)
    {
        var file = Path.Combine(mod, ImportsFile);
        if (list.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        Directory.CreateDirectory(mod);
        File.WriteAllText(file, JsonSerializer.Serialize(list, new JsonSerializerOptions { WriteIndented = true }));
    }

    public ImportedWheel? ImportOf(string model) => Imported.FirstOrDefault(i => i.Model == model);

    /// <summary>
    /// A model an import can take the place of, where <paramref name="like"/> goes: one that fits there, that no vehicle of this mod has
    /// otherwise, and that isn't imported already; of those, one no recipe of the game has, else (every tyre of the game is some vehicle's) the
    /// one the fewest vehicles have, which they then all get. Null when there is none left.
    /// </summary>
    public WheelModel? FreeSlot(WheelModel like)
    {
        var taken = Looks.Values.SelectMany(l => new[] { l.Rim, l.Tyre }).OfType<uint>().Select(p => Catalog.ModelParts.GetValueOrDefault(p)?.Model).OfType<string>().ToHashSet();
        return Catalog.Fitting(like).Where(m => !taken.Contains(m.Model) && ImportOf(m.Model) == null)
            .OrderBy(m => VehiclesWith(m.Model).Count).ThenBy(m => m.Model, StringComparer.Ordinal).FirstOrDefault();
    }

    /// <summary>
    /// Builds the rim (or tyre) of <paramref name="file"/> into the mod being edited, in the place of <paramref name="slot"/>: a .glb, or the
    /// zip of a Forza car (its left front wheel). The model is in the mod at once; the vehicles that take it are saved as other changes are.
    /// </summary>
    public async Task<(ImportedWheel Wheel, List<string> Notes)> ImportAsync(string file, WheelModel slot, bool flip, Action<string> say)
    {
        string glb = file;
        string? face = null;
        if (file.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
        {
            // a Forza rim's or car's zip: its wheel model, at +x the face as all of Forza's
            say("Reading the Forza wheel…");
            glb = await Task.Run(() => Forza.WheelToGlb(file));
            face = "high";
        }
        say(slot.Tyre ? "Building the tyre…" : "Building the rim…");
        var mod = EditMod.Folder;
        var r = await Backend.WheelBuildAsync(glb, slot.Model, slot.Tyre, null, flip, mod, face);
        var notes = r["notes"]?.AsArray().Select(n => n!.GetValue<string>()).ToList() ?? new();
        foreach (var n in notes) App.Log($"wheel import {slot.Model}: {n}");
        var w = new ImportedWheel(slot.Model, slot.Tyre, Path.GetFileName(file), file, flip);
        Imported = Imported.Where(i => i.Model != slot.Model).Append(w).ToList();
        WriteImports(mod, Imported);
        return (w, notes);
    }

    /// <summary>Takes an import out of the mod: the game's own model is back in its place, and no vehicle of the mod has it any more.</summary>
    public void Unimport(ImportedWheel w)
    {
        var mod = EditMod.Folder;
        foreach (var d in new[] { "", "_mid", "_hi" })
            if (Path.Combine(ModelsIn(mod), w.Model + d + ".zdr") is var f && File.Exists(f)) File.Delete(f);
        Imported = Imported.Where(i => i.Model != w.Model).ToList();
        WriteImports(mod, Imported);
        foreach (var (vehicle, look) in Looks.ToList())
        {
            bool Is(uint? p) => p is { } x && Catalog.ModelParts.GetValueOrDefault(x)?.Model == w.Model;
            if (Is(look.Rim) || Is(look.Tyre)) Set(vehicle, look with { Rim = Is(look.Rim) ? null : look.Rim, Tyre = Is(look.Tyre) ? null : look.Tyre });
        }
    }

    /// <summary>A picture of an import, drawn as the game's rims are; null while its model isn't there.</summary>
    public static async Task<string?> PictureAsync(ImportedWheel w)
    {
        var file = Path.Combine(ModelsIn(EditMod.Folder), w.Model + "_mid.zdr");
        if (!File.Exists(file)) return null;
        var root = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheel-pictures", "imported");
        var png = Path.Combine(root, $"{EditMod.Name}-{w.Model}-{File.GetLastWriteTimeUtc(file).Ticks:x}.png");
        if (File.Exists(png)) return png;
        var models = Path.Combine(root, "models");
        var entry = Path.Combine(App.Settings.GameFolder, WheelCatalog.Archive.Replace('/', Path.DirectorySeparatorChar), w.Model + "_mid.zdr");
        var result = await Vicerpf.ConvertFromAsync(entry, file, models);
        var glb = Directory.Exists(models) ? Directory.EnumerateFiles(models, w.Model + "_mid.zdr.glb", SearchOption.AllDirectories).FirstOrDefault() : null;
        if (glb == null) throw new ToolException(result.Combined);
        Directory.CreateDirectory(root);
        await File.WriteAllBytesAsync(png, await WheelPictures.PngOfAsync(glb, w.Tyre));
        try { Directory.Delete(models, true); } catch (IOException) { }
        return png;
    }

    /// <summary>What is changed, by the vehicle's name.</summary>
    public Dictionary<string, WheelLook> Looks { get; private set; } = new();
    public WheelLook LookOf(string vehicle) => Looks.GetValueOrDefault(vehicle) ?? WheelLook.Stock;
    public bool IsChanged(string vehicle) => Looks.ContainsKey(vehicle);

    // ---- steps ----

    private readonly List<(Dictionary<string, WheelLook> Looks, string Vehicle, string? Merge)> _steps = new() { (new(), "", null) };
    private int _at, _saved;
    public bool Changed => _at != _saved;
    public bool CanUndo => _at > 0;
    public bool CanRedo => _at < _steps.Count - 1;

    /// <param name="merge">steps of the same name that follow each other are one, as while a slider is moved</param>
    public void Set(string vehicle, WheelLook look, string? merge = null)
    {
        if (look.Same(LookOf(vehicle))) return;
        var next = new Dictionary<string, WheelLook>(Looks);
        if (look.IsStock) next.Remove(vehicle); else next[vehicle] = look;
        _steps.RemoveRange(_at + 1, _steps.Count - _at - 1);
        if (_saved > _at) _saved = -1;
        if (merge != null && _steps[_at].Merge == merge && _steps[_at].Vehicle == vehicle && _at != _saved) _steps[_at] = (next, vehicle, merge);
        else { _steps.Add((next, vehicle, merge)); _at++; }
        Looks = next;
    }

    /// <summary>Goes a step back, and says which vehicle it was on.</summary>
    public string Undo()
    {
        var vehicle = _steps[_at].Vehicle;
        if (CanUndo) Looks = _steps[--_at].Looks;
        return vehicle;
    }

    public string Redo()
    {
        if (CanRedo) Looks = _steps[++_at].Looks;
        return _steps[_at].Vehicle;
    }

    // ---- the file ----

    private static string TextOf(ReadOnlySpan<byte> b) => Encoding.UTF8.GetString(b);

    private static List<Recipe> Read(byte[] all, Dictionary<uint, bool>? own)
    {
        ReadOnlySpan<byte> listStart = Encoding.ASCII.GetBytes(ListStart), listEnd = Encoding.ASCII.GetBytes(ListEnd), vehicleStart = Encoding.ASCII.GetBytes(VehicleStart), itemStart = "<Item>"u8;
        var found = new List<Recipe>();
        var known = new Dictionary<uint, string>();
        for (int at = 0; at < all.Length;)
        {
            int next = all.AsSpan(at).IndexOf(listStart);
            if (next < 0) break;
            int start = at + next;
            int lineEnd = start + all.AsSpan(start).IndexOf((byte)'>');
            if (all[lineEnd - 1] == '/') { at = lineEnd; continue; } // an empty list
            int end = start + all.AsSpan(start).IndexOf(listEnd) + listEnd.Length;
            var before = all.AsSpan(Math.Max(0, start - 800)..start);
            int v = before.LastIndexOf(vehicleStart);
            at = end;
            if (v < 0) continue;
            before = before[(v + vehicleStart.Length)..];
            var vehicle = WheelCatalog.Hash(TextOf(before[..before.IndexOf((byte)'<')]));
            var parts = new List<uint>();
            var texts = new List<string>();
            var list = all.AsSpan(lineEnd..end);
            while (list.IndexOf(itemStart) is var i && i >= 0)
            {
                list = list[(i + itemStart.Length)..];
                int to = list.IndexOf((byte)'<');
                var text = TextOf(list[..to]);
                var hash = WheelCatalog.Hash(text);
                if (known.TryGetValue(hash, out var same)) text = same; else known[hash] = text;
                parts.Add(hash);
                texts.Add(text);
                list = list[to..];
            }
            found.Add(new(vehicle, start, end - start, parts.ToArray(), texts.ToArray()));
        }
        if (own != null)
            foreach (var slot in new[] { WheelCatalog.Rims, WheelCatalog.Tyres })
            {
                var mark = Encoding.ASCII.GetBytes($"<slot>0x{slot:X8}</slot>");
                for (int at = 0; all.AsSpan(at).IndexOf(mark) is var i && i >= 0; at += i + mark.Length)
                {
                    var before = all.AsSpan(Math.Max(0, at + i - 120)..(at + i));
                    int n = before.LastIndexOf("<name>"u8);
                    if (n < 0) continue;
                    before = before[(n + 6)..];
                    own[WheelCatalog.Hash(TextOf(before[..before.IndexOf((byte)'<')]))] = slot == WheelCatalog.Tyres;
                }
            }
        return found;
    }

    public static async Task<WheelMod> OpenAsync(Action<string> say)
    {
        say("Reading the game's wheels…");
        var m = new WheelMod { Catalog = await WheelCatalog.GetAsync() };
        say("Reading the vehicles…");
        m._file = await GameFiles.OpenAsync(Entry);
        await Task.Run(m.ReadFiles);
        return m;
    }

    private void ReadFiles()
    {
        _stock = Read(File.ReadAllBytes(_file.Stock), _ownTyres);
        if (_stock.Count == 0) throw new ToolException("The game's vehicle recipes were not found. A game update may have changed them.");
        foreach (var r in _stock)
            foreach (var part in r.Parts)
                if (Catalog.ModelParts.TryGetValue(part, out var model))
                {
                    if (!_usedModels.TryGetValue(model.Model, out var set)) _usedModels[model.Model] = set = new();
                    set.Add(r.Vehicle);
                }
        Imported = ReadImports(EditMod.Folder);
        for (int i = 0; i < _stock.Count; i++)
        {
            if (!_of.TryGetValue(_stock[i].Vehicle, out var l)) _of[_stock[i].Vehicle] = l = new();
            l.Add(i);
        }
        var at = _file.In(EditMod.Folder);
        if (!File.Exists(at)) return;
        var now = Read(File.ReadAllBytes(at), null);
        if (now.Count != _stock.Count) return; // edited beyond what this page knows
        var changed = Enumerable.Range(0, now.Count).Where(i => !now[i].Parts.AsSpan().SequenceEqual(_stock[i].Parts)).Select(i => _stock[i].Vehicle).ToHashSet();
        if (changed.Count > 0) _unnamed = changed.ToDictionary(v => v, v => LookFrom(_of[v].Select(i => (_stock[i].Parts, now[i].Parts)).ToList()));
    }

    /// <summary>What the mod has changed, until the vehicles' names are known.</summary>
    private Dictionary<uint, WheelLook>? _unnamed;

    /// <summary>The vehicles that have wheels, of <paramref name="all"/>.</summary>
    public List<VehicleInfo> Take(IEnumerable<VehicleInfo> all)
    {
        var list = all.Where(v => RimOf(v.Name) != null).ToList();
        if (_unnamed != null)
        {
            foreach (var v in list) if (_unnamed.TryGetValue(Vehicles.Joaat(v.Name), out var look) && !look.IsStock) _read[v.Name] = look;
            Looks = new(_read);
            _steps[0] = (Looks, "", null);
            _unnamed = null;
        }
        return list;
    }

    // ---- recipes ----

    private bool IsRim(uint part) => Catalog.ModelParts.TryGetValue(part, out var m) ? !m.Tyre : _ownTyres.TryGetValue(part, out var tyre) && !tyre;
    private bool IsTyre(uint part) => Catalog.ModelParts.TryGetValue(part, out var m) ? m.Tyre : _ownTyres.TryGetValue(part, out var tyre) && tyre;
    private bool IsWheelPart(uint part) => IsRim(part) || IsTyre(part) || Catalog.SizeParts.ContainsKey(part) || Catalog.IsPaint(part);

    private static uint? First(IEnumerable<uint> parts, Func<uint, bool> of)
    {
        foreach (var p in parts) if (of(p)) return p;
        return null;
    }

    private Recipe? FirstOf(string vehicle) => _of.TryGetValue(Vehicles.Joaat(vehicle), out var l) ? _stock[l[0]] : null;

    /// <summary>In how many versions the game has a vehicle.</summary>
    public int Versions(string vehicle) => _of.TryGetValue(Vehicles.Joaat(vehicle), out var l) ? l.Count : 0;

    /// <summary>The parts of the vehicle's first version, with the changes. What the preview shows.</summary>
    public uint[] PartsOf(string vehicle) => FirstOf(vehicle) is { } r ? Apply(r.Parts, LookOf(vehicle)) : Array.Empty<uint>();

    public uint? RimOf(string vehicle) => FirstOf(vehicle) is { } r ? First(r.Parts, IsRim) : null;
    public uint? TyreOf(string vehicle) => FirstOf(vehicle) is { } r ? First(r.Parts, IsTyre) : null;

    /// <summary>The rim's colours on the vehicle's first version, as RRGGBB; null where the game takes the body's or the metal's.</summary>
    public int?[] ColorsOf(string vehicle)
    {
        var parts = Catalog.Unpacked(PartsOf(vehicle));
        return Enumerable.Range(0, 3).Select(l => parts.Where(p => Catalog.PaintParts.TryGetValue(p, out var q) && q.Layer == l).Select(p => (int?)Catalog.PaintParts[p].Paint.Color).FirstOrDefault()).ToArray();
    }

    /// <summary>The colour of the three that each piece of a rim takes on the vehicle's first version, by the piece's number; -1: none of them.</summary>
    public int[] LayersOf(string vehicle)
    {
        // without options everything but the bolts and the valve has the first
        var layers = Enumerable.Range(0, 256).Select(i => i is >= 237 and <= 248 or 224 ? 0 : -1).ToArray();
        foreach (var part in Catalog.Unpacked(PartsOf(vehicle)))
            foreach (var (pieces, layer) in Catalog.PaintPlaces.GetValueOrDefault(part) ?? new())
                foreach (int i in pieces) layers[i] = layer;
        return layers;
    }

    /// <summary>The finish of one of the rim's colours on the vehicle's first version; null when it is none of those to choose from.</summary>
    public WheelFinish? FinishOf(string vehicle, int layer)
    {
        var part = First(Catalog.Unpacked(PartsOf(vehicle)), p => Catalog.FinishParts.TryGetValue(p, out int l) && l == layer);
        return Catalog.Finishes.FirstOrDefault(f => f.Parts[layer] == part);
    }

    /// <summary>A size on the vehicle's first version; null when nothing of the recipe says it, or a fixed size does.</summary>
    public double? SizeOf(string vehicle, WheelSize size, int axle) => LookOf(vehicle).Of(size.Id, axle) ?? (FirstOf(vehicle) is { } r ? Have(r.Parts, size, axle).Value : null);

    private (double? Value, WheelOption? Fixed) Have(uint[] parts, WheelSize size, int axle)
    {
        double? sum = null, own = null, both = null;
        WheelOption? fix = null;
        foreach (var p in parts)
        {
            if (!Catalog.SizeParts.TryGetValue(p, out var s) || s.Size != size || s.Axle != axle && s.Axle != WheelCatalog.Both) continue;
            if (s.Option.Fixed) fix = s.Option;
            else if (s.Axle == WheelCatalog.Both) both ??= s.Option.Value;
            else own ??= s.Option.Value;
            if (!s.Option.Fixed) sum = (sum ?? 0) + s.Option.Value;
        }
        return (size.Absolute ? own ?? both : sum, fix);
    }

    private uint[] Apply(uint[] parts, WheelLook look)
    {
        if (look.IsStock) return parts;
        var list = parts.ToList();
        void Put(Func<uint, bool> of, uint part)
        {
            int at = list.FindIndex(p => of(p));
            if (at >= 0) list[at] = part;
        }
        // a vehicle without wheels gets none
        if (look.Rim is { } rim) Put(IsRim, rim);
        if (look.Tyre is { } tyre) Put(IsTyre, tyre);
        if (look.Paints.Concat(look.Finishes).Any(p => p != 0)) list = Catalog.Unpacked(list.ToArray());
        for (int l = 0; l < 3; l++)
        {
            if (!list.Any(IsRim)) break;
            void Paint(Func<uint, bool> of, uint part)
            {
                int at = list.FindIndex(p => of(p));
                if (at >= 0) list[at] = part; else list.Add(part);
            }
            if (look.Finishes[l] != 0) Paint(p => Catalog.FinishParts.TryGetValue(p, out int q) && q == l, look.Finishes[l]);
            if (look.Paints[l] == 0) continue;
            Paint(p => Catalog.PaintParts.TryGetValue(p, out var q) && q.Layer == l, look.Paints[l]);
            Paint(p => Catalog.TintParts.TryGetValue(p, out int q) && q == l, Catalog.PaintParts[look.Paints[l]].Paint.Tint);
        }
        foreach (var size in Catalog.Sizes)
        {
            if (look.Of(size.Id, WheelCatalog.Front) == null && look.Of(size.Id, WheelCatalog.Rear) == null || !list.Any(IsRim)) continue;
            // an axle that stays as it is may have its size from an option for both
            var put = new List<uint>();
            foreach (int axle in new[] { WheelCatalog.Front, WheelCatalog.Rear })
            {
                WheelOption? option;
                if (look.Of(size.Id, axle) is { } v) option = size.Nearest(axle, v);
                else
                {
                    var (value, fix) = Have(parts, size, axle);
                    option = fix != null ? size.Options[axle].Where(o => o.Fixed).MinBy(o => Math.Abs(o.Value - fix.Value)) : value is { } own ? size.Nearest(axle, own) : null;
                }
                if (option != null) put.Add(option.Part);
            }
            bool Is(uint p) => Catalog.SizeParts.TryGetValue(p, out var s) && s.Size == size;
            int first = list.FindIndex(Is);
            list.RemoveAll(Is);
            list.InsertRange(first < 0 ? list.Count : first, put);
        }
        return list.ToArray();
    }

    /// <summary>What makes the recipes <c>Now</c> out of <c>Was</c>.</summary>
    private WheelLook LookFrom(List<(uint[] Was, uint[] Now)> recipes)
    {
        var look = WheelLook.Stock;
        uint? Changed(Func<uint, bool> of) => recipes.Select(r => (Was: First(r.Was, of), Now: First(r.Now, of))).Where(p => p.Now != null && p.Now != p.Was).Select(p => p.Now).FirstOrDefault();
        look = look with { Rim = Changed(IsRim), Tyre = Changed(IsTyre) };
        recipes = recipes.Select(r => (Catalog.Unpacked(r.Was).ToArray(), Catalog.Unpacked(r.Now).ToArray())).ToList();
        for (int l = 0; l < 3; l++)
        {
            int layer = l;
            look = look.WithPaint(l, Changed(p => Catalog.PaintParts.TryGetValue(p, out var q) && q.Layer == layer) ?? 0, Changed(p => Catalog.FinishParts.TryGetValue(p, out int q) && q == layer) ?? 0);
        }
        foreach (var size in Catalog.Sizes)
            for (int axle = 0; axle < 2; axle++)
                foreach (var (was, now) in recipes)
                {
                    var (a, b) = (Have(was, size, axle), Have(now, size, axle));
                    if (a.Fixed == b.Fixed && Math.Abs((a.Value ?? 0) - (b.Value ?? 0)) < 1e-6) continue;
                    if (b.Fixed == null) look = look.With(size.Id, axle, b.Value ?? 0);
                    break;
                }
        return look;
    }

    public async Task SaveAsync()
    {
        await Task.Run(() =>
        {
            var at = _file.In(EditMod.Folder);
            var all = File.ReadAllBytes(File.Exists(at) ? at : _file.Stock);
            var now = File.Exists(at) ? Read(all, null) : _stock;
            if (now.Count != _stock.Count) { all = File.ReadAllBytes(_file.Stock); now = _stock; }
            var looks = Looks.Keys.Union(_read.Keys).Where(v => !LookOf(v).Same(_read.GetValueOrDefault(v) ?? WheelLook.Stock)).ToDictionary(Vehicles.Joaat, LookOf);
            var lists = new Dictionary<int, uint[]>();
            for (int i = 0; i < now.Count; i++)
            {
                if (!looks.TryGetValue(_stock[i].Vehicle, out var look)) continue;
                // other parts that were edited elsewhere stay
                var others = now[i].Parts.Where(p => !IsWheelPart(p)).ToList();
                var stock = _stock[i].Parts;
                if (!others.SequenceEqual(stock.Where(p => !IsWheelPart(p)))) stock = others.Concat(stock.Where(IsWheelPart)).ToArray();
                lists[i] = Apply(stock, look);
            }
            if (lists.Count == 0) return;
            var part = at + ".part";
            Directory.CreateDirectory(Path.GetDirectoryName(at)!);
            using (var to = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None, 1 << 20))
            {
                int from = 0;
                foreach (var (i, parts) in lists.OrderBy(l => l.Key))
                {
                    var r = now[i];
                    to.Write(all, from, r.At - from);
                    to.Write(Encoding.UTF8.GetBytes(Write(parts, r, _stock[i])));
                    from = r.At + r.Length;
                }
                to.Write(all, from, all.Length - from);
            }
            if (Looks.Count == 0 && SameFile(part, _file.Stock)) { File.Delete(part); if (File.Exists(at)) File.Delete(at); }
            else File.Move(part, at, true);
        });
        _saved = _at;
        _read = new(Looks);
    }

    private static string Write(uint[] parts, Recipe now, Recipe stock)
    {
        var texts = new Dictionary<uint, string>();
        foreach (var r in new[] { stock, now })
            for (int i = 0; i < r.Parts.Length; i++) texts[r.Parts[i]] = r.Texts[i];
        var s = new StringBuilder(ListStart).Append(parts.Length.ToString(CultureInfo.InvariantCulture)).Append("\">");
        foreach (var p in parts) s.Append("\n        <Item>").Append(texts.GetValueOrDefault(p) ?? $"0x{p:X8}").Append("</Item>");
        return s.Append("\n      ").Append(ListEnd).ToString();
    }

    private static bool SameFile(string a, string b)
    {
        if (new FileInfo(a).Length != new FileInfo(b).Length) return false;
        return File.ReadAllBytes(a).AsSpan().SequenceEqual(File.ReadAllBytes(b));
    }

    // ---- the preview ----

    /// <summary>The wheels alone as a glTF, as the vehicle's most detailed model has them with these parts: a rim and a tyre for every wheel, in turn.</summary>
    public static async Task<string> GlbAsync(VehicleInfo vehicle, uint[] parts)
    {
        var entry = vehicle.Models.First();
        var root = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheels");
        // the mod's own rims and tyres, where it has them
        var models = WheelMod.ModelsIn(EditMod.Folder);
        var result = await Vicerpf.WheelsAsync(entry, parts.Select(p => $"0x{p:X8}"), root, Directory.Exists(models) ? models : null);
        var glb = Path.Combine(root, Backend.NormalizePath(entry)) + ".glb";
        if (!result.Ok || !File.Exists(glb)) throw new ToolException(result.Combined);
        return glb;
    }
}
