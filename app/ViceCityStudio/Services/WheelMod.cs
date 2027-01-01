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
/// <param name="Colours">whether its materials have the rim's three colours (not in mods made before 0.6.8)</param>
public sealed record ImportedWheel(string Model, bool Tyre, string From, string? Source = null, bool Flip = false, bool Colours = false);

/// <summary>A vehicle's wheels on their way from one mod into another.</summary>
internal sealed record CarriedWheels(string Vehicle, WheelLook Look, List<(ImportedWheel Wheel, string Folder)> Imports);

/// <summary>
/// The wheels of the vehicles. The game builds every vehicle from a recipe, a list of parts, among them its rim, its tyre and their sizes. Most vehicles
/// have several recipes, and a change goes into all of them. The game reads them from one file for all vehicles (the files in each vehicle's own folder
/// hold the same and are not read). A mod keeps only the lists it changes (<see cref="DataChanges"/>); mods saved before 0.6.1 have the whole file as XML,
/// which is read here and written anew when the mod is saved.
/// </summary>
public sealed class WheelMod
{
    public const string Entry = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/lights_and_vehicleinfo.zmt";
    // the fields' names are known by their hashes only
    private const string ListStart = "<_0xE89B8540 n=\"", ListEnd = "</_0xE89B8540>", VehicleStart = "<_0xFB1F80FF>";

    private VehicleData _data = null!;
    private IReadOnlyList<VehicleRecipe> Stock => _data.Recipes;

    private string? _folder;
    /// <summary>The mod these are the wheels of: the one being edited (also after it got another name) unless one was named.</summary>
    public string Folder => _folder ?? EditMod.Folder;
    private readonly Dictionary<uint, List<int>> _of = new();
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
        catch (JsonException ex) { ProjectFile.Damaged(file, ex); return new(); }
    }

    private static void WriteImports(string mod, List<ImportedWheel> list)
    {
        var file = Path.Combine(mod, ImportsFile);
        if (list.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        Directory.CreateDirectory(mod);
        ProjectFile.Write(file, JsonSerializer.Serialize(list, new JsonSerializerOptions { WriteIndented = true }));
    }

    public ImportedWheel? ImportOf(string model) => Imported.FirstOrDefault(i => i.Model == model);

    /// <summary>The models the user's other mods have a rim or tyre of their own for.</summary>
    private HashSet<string> ImportedElsewhere()
    {
        var root = App.Settings.ProjectsFolder;
        if (!Directory.Exists(root)) return new();
        return Directory.EnumerateDirectories(root).Where(d => !CarWheels.SameFolder(d, Folder)).SelectMany(ReadImports).Select(i => i.Model).ToHashSet();
    }

    /// <summary>
    /// A model an import can take the place of, where <paramref name="like"/> goes: one that fits there, that no vehicle of this mod has
    /// otherwise, and that isn't imported already; of those, one no recipe of the game has, else (every tyre of the game is some vehicle's) the
    /// one the fewest vehicles have, which they then all get. One that another of the user's mods has comes last: with both installed, the cars of
    /// one would have the other's. Null when there is none left.
    /// </summary>
    public WheelModel? FreeSlot(WheelModel like)
    {
        var taken = Looks.Values.SelectMany(l => new[] { l.Rim, l.Tyre }).OfType<uint>().Select(p => Catalog.ModelParts.GetValueOrDefault(p)?.Model).OfType<string>().ToHashSet();
        var elsewhere = ImportedElsewhere();
        return Catalog.Fitting(like).Where(m => !taken.Contains(m.Model) && ImportOf(m.Model) == null)
            .OrderBy(m => elsewhere.Contains(m.Model)).ThenBy(m => VehiclesWith(m.Model).Count).ThenBy(m => m.Model, StringComparer.Ordinal).FirstOrDefault();
    }

    /// <summary>
    /// Builds the rim (or tyre) of <paramref name="file"/> into the mod being edited, in the place of <paramref name="slot"/>: a .glb, or the
    /// zip of a Forza car (its left front wheel). A rim's materials take the three colours, the largest the first. The model is in the mod at once; the vehicles that take it are saved as other changes are.
    /// </summary>
    /// <param name="wait">a folder the model stays in until a vehicle with it is saved, instead of going into the mod at once: a converted car's own
    /// rims, that nobody asked to have in the mod that happens to be open</param>
    /// <returns>the rim, what was said of it, and the colour (RRGGBB) the model has where each of the three is, or null</returns>
    public async Task<(ImportedWheel Wheel, List<string> Notes, string?[] Colours)> ImportAsync(string file, WheelModel slot, bool flip, Action<string> say, string? wait = null)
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
        else if (file.EndsWith(SplitCar.OwnWheelEnd, StringComparison.OrdinalIgnoreCase)) face = "low";
        say(slot.Tyre ? "Building the tyre…" : "Building the rim…");
        var mod = wait ?? Folder;
        if (wait != null && Directory.Exists(ModelsIn(wait))) await Task.Run(() => Directory.Delete(ModelsIn(wait), true));
        var r = await Backend.WheelBuildAsync(glb, slot.Model, slot.Tyre, null, flip, mod, face, slot.Tyre ? null : WheelCatalog.ColourPieces);
        var notes = r["notes"]?.AsArray().Select(n => n!.GetValue<string>()).ToList() ?? new();
        foreach (var n in notes) App.Log($"wheel import {slot.Model}: {n}");
        var w = new ImportedWheel(slot.Model, slot.Tyre, Path.GetFileName(file), file, flip, !slot.Tyre);
        // a rim built again over one of before 0.6.8 has other places for its colours: to be saved
        if (ImportOf(slot.Model) is { } before && before.Colours != w.Colours) (_saved, _again) = (-1, slot.Model);
        Imported = Imported.Where(i => i.Model != slot.Model).Append(w).ToList();
        if (wait != null) _waiting[slot.Model] = wait;
        else
        {
            _waiting.Remove(slot.Model);
            WriteImports(mod, Mine);
        }
        return (w, notes, WheelCatalog.ColourPieces.Select(n => r["colours"]?[$"{n}"]?.GetValue<string>()).ToArray());
    }

    /// <summary>Imports that aren't in the mod yet, by the game's model, and the folder each is in until then.</summary>
    private readonly Dictionary<string, string> _waiting = new();
    private List<ImportedWheel> Mine => Imported.Where(i => !_waiting.ContainsKey(i.Model)).ToList();
    private string FolderOf(string model) => _waiting.GetValueOrDefault(model) ?? Folder;
    private IEnumerable<string> ModelsOf(WheelLook look) => new[] { look.Rim, look.Tyre }.OfType<uint>().Select(p => Catalog.ModelParts.GetValueOrDefault(p)?.Model).OfType<string>();

    private void CopyModel(string model, string folder)
    {
        foreach (var d in new[] { "", "_mid", "_hi" })
            if (Path.Combine(ModelsIn(FolderOf(model)), model + d + ".zdr") is var f && File.Exists(f))
            {
                Directory.CreateDirectory(ModelsIn(folder));
                File.Copy(f, Path.Combine(ModelsIn(folder), model + d + ".zdr"), true);
            }
    }

    /// <summary>The imports that waited and that a vehicle has go into the mod with it.</summary>
    private void Settle()
    {
        var had = Looks.Values.SelectMany(ModelsOf).Where(_waiting.ContainsKey).Distinct().ToList();
        if (had.Count == 0) return;
        foreach (var m in had)
        {
            CopyModel(m, Folder);
            _waiting.Remove(m);
        }
        WriteImports(Folder, Mine);
    }

    /// <summary>Takes an import out of the mod: the game's own model is back in its place, and no vehicle of the mod has it any more.</summary>
    public void Unimport(ImportedWheel w)
    {
        var mod = FolderOf(w.Model);
        foreach (var d in new[] { "", "_mid", "_hi" })
            if (Path.Combine(ModelsIn(mod), w.Model + d + ".zdr") is var f && File.Exists(f)) File.Delete(f);
        Imported = Imported.Where(i => i.Model != w.Model).ToList();
        if (!_waiting.Remove(w.Model)) WriteImports(mod, Mine);
        foreach (var (vehicle, look) in Looks.ToList())
        {
            bool Is(uint? p) => p is { } x && Catalog.ModelParts.GetValueOrDefault(x)?.Model == w.Model;
            if (Is(look.Rim) || Is(look.Tyre)) Set(vehicle, look with { Rim = Is(look.Rim) ? null : look.Rim, Tyre = Is(look.Tyre) ? null : look.Tyre });
        }
    }

    /// <summary>A picture of an import, drawn as the game's rims are; null while its model isn't there.</summary>
    public async Task<string?> PictureAsync(ImportedWheel w)
    {
        var file = Path.Combine(ModelsIn(FolderOf(w.Model)), w.Model + "_mid.zdr");
        if (!File.Exists(file)) return null;
        var root = Path.Combine(App.Settings.WorkFolder, "vehicles", "wheel-pictures", "imported");
        var png = Path.Combine(root, $"{Path.GetFileName(Folder)}-{w.Model}-{File.GetLastWriteTimeUtc(file).Ticks:x}.png");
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
    /// <summary>A rim whose colours have other places since it was built again: its vehicles are to be written though they look as before.</summary>
    private string? _again;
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
        Version++;
    }

    /// <summary>A vehicle's wheels with the imports they need and where those are, to go into another mod; null when they are the game's.</summary>
    internal CarriedWheels? Carry(string vehicle) => !IsChanged(vehicle) ? null
        : new(vehicle, LookOf(vehicle), ModelsOf(LookOf(vehicle)).Select(ImportOf).OfType<ImportedWheel>().Select(w => (w, FolderOf(w.Model))).ToList());

    /// <summary>Takes in wheels from another mod; they are saved with this one. False when it has another import in the same place.</summary>
    internal bool Take(CarriedWheels wheels)
    {
        if (wheels.Imports.Any(i => ImportOf(i.Wheel.Model) is { } mine && (mine.From, mine.Source) != (i.Wheel.From, i.Wheel.Source))) return false;
        foreach (var (wheel, folder) in wheels.Imports.Where(i => ImportOf(i.Wheel.Model) == null))
        {
            Imported = Imported.Append(wheel).ToList();
            _waiting[wheel.Model] = folder;
        }
        Set(wheels.Vehicle, wheels.Look);
        return true;
    }

    /// <summary>Counts the changes: what shows wheels tells by it whether they are still the same.</summary>
    public int Version { get; private set; }

    /// <summary>A vehicle's wheels as they were saved (its changes went into another mod).</summary>
    public void Forget(string vehicle)
    {
        bool open = _at != _saved;
        Set(vehicle, _read.GetValueOrDefault(vehicle) ?? WheelLook.Stock);
        if (open && Looks.Count == _read.Count && Looks.All(l => _read.TryGetValue(l.Key, out var was) && was.Same(l.Value))) _saved = _at;
        // rims that waited for it went with it
        var had = Looks.Values.SelectMany(ModelsOf).ToHashSet();
        foreach (var m in _waiting.Keys.Where(m => !had.Contains(m)).ToList())
        {
            _waiting.Remove(m);
            Imported = Imported.Where(i => i.Model != m).ToList();
        }
    }

    /// <summary>Goes a step back, and says which vehicle it was on.</summary>
    public string Undo()
    {
        var vehicle = _steps[_at].Vehicle;
        if (CanUndo) { Looks = _steps[--_at].Looks; Version++; }
        return vehicle;
    }

    public string Redo()
    {
        if (CanRedo) { Looks = _steps[++_at].Looks; Version++; }
        return _steps[_at].Vehicle;
    }

    // ---- the file ----

    private static string TextOf(ReadOnlySpan<byte> b) => Encoding.UTF8.GetString(b);

    /// <summary>The recipes' lists of parts in an XML of the file, in its order, and where each is.</summary>
    private static List<(int At, int Length, uint[] Parts)> ReadXml(byte[] all)
    {
        ReadOnlySpan<byte> listStart = Encoding.ASCII.GetBytes(ListStart), listEnd = Encoding.ASCII.GetBytes(ListEnd), vehicleStart = Encoding.ASCII.GetBytes(VehicleStart), itemStart = "<Item>"u8;
        var found = new List<(int, int, uint[])>();
        for (int at = 0; at < all.Length;)
        {
            int next = all.AsSpan(at).IndexOf(listStart);
            if (next < 0) break;
            int start = at + next;
            int lineEnd = start + all.AsSpan(start).IndexOf((byte)'>');
            if (all[lineEnd - 1] == '/') { at = lineEnd; continue; } // an empty list
            int end = start + all.AsSpan(start).IndexOf(listEnd) + listEnd.Length;
            at = end;
            if (all.AsSpan(Math.Max(0, start - 800)..start).LastIndexOf(vehicleStart) < 0) continue;
            var parts = new List<uint>();
            var list = all.AsSpan(lineEnd..end);
            while (list.IndexOf(itemStart) is var i && i >= 0)
            {
                list = list[(i + itemStart.Length)..];
                int to = list.IndexOf((byte)'<');
                parts.Add(WheelCatalog.Hash(TextOf(list[..to])));
                list = list[to..];
            }
            found.Add((start, end - start, parts.ToArray()));
        }
        return found;
    }

    /// <summary>The wheels of the mod in <paramref name="folder"/> (the one being edited when null).</summary>
    public static async Task<WheelMod> OpenAsync(Action<string>? say = null, string? folder = null)
    {
        say?.Invoke("Reading the game's wheels…");
        var m = new WheelMod { Catalog = await WheelCatalog.GetAsync(), _folder = folder };
        say?.Invoke("Reading the vehicles…");
        m._data = await VehicleData.GetAsync();
        var names = (await Vehicles.AllAsync()).GroupBy(v => Vehicles.Joaat(v.Name)).ToDictionary(g => g.Key, g => g.First().Name);
        await Task.Run(() => m.ReadFiles(names));
        return m;
    }

    private static string XmlIn(string mod) => Path.Combine(mod, Entry.Replace('/', Path.DirectorySeparatorChar)) + ".xml";

    /// <summary>The path of a recipe's list of parts in the file.</summary>
    private static string ListOf(VehicleRecipe r) => $"B411FA7E[{r.Name:X8}]/E89B8540";

    /// <summary>Whether a mod may change wheels.</summary>
    public static bool MayHave(string mod) => VehicleChanges.Any(mod) || File.Exists(XmlIn(mod));

    /// <summary>The same as long as a mod's wheels are.</summary>
    public static string StampOf(string mod) => $"{VehicleChanges.StampOf(mod)}|{(File.Exists(XmlIn(mod)) ? File.GetLastWriteTimeUtc(XmlIn(mod)).Ticks : 0)}|{ModelsStamp(mod)}";

    private static string ModelsStamp(string mod) => !Directory.Exists(ModelsIn(mod)) ? "" :
        string.Join(",", new DirectoryInfo(ModelsIn(mod)).EnumerateFiles("*.zdr").OrderBy(f => f.Name, StringComparer.Ordinal).Select(f => $"{f.Name}:{f.LastWriteTimeUtc.Ticks:x}:{f.Length}"));

    private void ReadFiles(Dictionary<uint, string> names)
    {
        foreach (var r in Stock)
            foreach (var part in r.Parts)
                if (Catalog.ModelParts.TryGetValue(part, out var model))
                {
                    if (!_usedModels.TryGetValue(model.Model, out var set)) _usedModels[model.Model] = set = new();
                    set.Add(r.Vehicle);
                }
        Imported = ReadImports(Folder);
        for (int i = 0; i < Stock.Count; i++)
        {
            if (!_of.TryGetValue(Stock[i].Vehicle, out var l)) _of[Stock[i].Vehicle] = l = new();
            l.Add(i);
        }
        var now = NowIn(Folder, VehicleChanges.Open(Folder), out _);
        foreach (var vehicle in now.Keys.Select(i => Stock[i].Vehicle).Distinct())
            if (names.TryGetValue(vehicle, out var name) && LookFrom(_of[vehicle].Select(i => (Stock[i].Parts, now.GetValueOrDefault(i) ?? Stock[i].Parts)).ToList()) is { IsStock: false } look) _read[name] = look;
        Looks = new(_read);
        _steps[0] = (Looks, "", null);
    }

    /// <summary>The lists a mod has changed, by the number of their recipe; <paramref name="xml"/>: those its XML of before 0.6.1 has.</summary>
    private Dictionary<int, uint[]> NowIn(string mod, VehicleChanges changes, out Dictionary<int, uint[]> xml)
    {
        xml = new();
        if (File.Exists(XmlIn(mod)))
        {
            var lists = ReadXml(File.ReadAllBytes(XmlIn(mod)));
            if (lists.Count == Stock.Count) // else edited beyond what this page knows
                for (int i = 0; i < lists.Count; i++) if (!lists[i].Parts.AsSpan().SequenceEqual(Stock[i].Parts)) xml[i] = lists[i].Parts;
        }
        var now = new Dictionary<int, uint[]>(xml);
        if (changes.Shared.Lists.Count + changes.Own.Lists.Count > 0)
            for (int i = 0; i < Stock.Count; i++)
                if (changes.Of(Stock[i].Vehicle).Lists.TryGetValue(ListOf(Stock[i]), out var l)) now[i] = l.Now.Select(WheelCatalog.Hash).ToArray();
        return now;
    }

    /// <summary>The vehicles that have wheels, of <paramref name="all"/>.</summary>
    public List<VehicleInfo> Take(IEnumerable<VehicleInfo> all) => all.Where(v => RimOf(v.Name) != null).ToList();

    // ---- recipes ----

    private bool IsRim(uint part) => Catalog.ModelParts.TryGetValue(part, out var m) ? !m.Tyre : _data.Rims.Contains(part);
    private bool IsTyre(uint part) => Catalog.ModelParts.TryGetValue(part, out var m) ? m.Tyre : _data.Tyres.Contains(part);
    private bool IsWheelPart(uint part) => IsRim(part) || IsTyre(part) || Catalog.SizeParts.ContainsKey(part) || Catalog.IsPaint(part);

    private static uint? First(IEnumerable<uint> parts, Func<uint, bool> of)
    {
        foreach (var p in parts) if (of(p)) return p;
        return null;
    }

    private VehicleRecipe? FirstOf(string vehicle) => _of.TryGetValue(Vehicles.Joaat(vehicle), out var l) ? Stock[l[0]] : null;

    /// <summary>In how many versions the game has a vehicle.</summary>
    public int Versions(string vehicle) => _of.TryGetValue(Vehicles.Joaat(vehicle), out var l) ? l.Count : 0;

    /// <summary>Whether the game has ride heights for a vehicle: those of its shops, for most that drive on a road.</summary>
    public bool HasHeights(string vehicle) => _data.Lifted.Contains(Vehicles.Joaat(vehicle)) && RimOf(vehicle) != null;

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

    /// <summary>The wheels as they are, with an axle's further out and taller by metres than the game has them: what a converted car asks for.
    /// Less than a centimetre is left alone.</summary>
    public WheelLook Fitted(string vehicle, IReadOnlyList<WheelStance> stance)
    {
        var look = LookOf(vehicle);
        if (FirstOf(vehicle) is not { } recipe) return look;
        for (int axle = WheelCatalog.Front; axle <= WheelCatalog.Rear && axle < stance.Count; axle++)
            foreach (var (id, more) in new[] { ("track", stance[axle].Out), ("size", stance[axle].Taller) })
            {
                var size = Catalog.Sizes.First(s => s.Id == id);
                var have = Have(recipe.Parts, size, axle);
                if (have.Fixed != null) continue;
                look = look.With(id, axle, Math.Abs(more) < 0.01 ? null : size.Nearest(axle, Math.Clamp((have.Value ?? 0) + more, size.Min, size.Max))?.Value ?? 0);
            }
        return look;
    }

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
        // the versions of a vehicle differ in what of a rim has which colour: an import's materials have the same on all
        if (look.Rim is { } mine && list.Any(IsRim) && Catalog.ModelParts.GetValueOrDefault(mine) is { } model && ImportOf(model.Model) is { Colours: true })
        {
            list = Catalog.Unpacked(list.ToArray());
            Catalog.PutPlaces(list);
        }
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
        if (File.Exists(XmlIn(Folder))) await DropXmlAsync();
        // what is changed while this is written stays unsaved
        var looks = Looks;
        var changes = VehicleChanges.Open(Folder);
        await Task.Run(() =>
        {
            Settle();
            Write(Folder, changes, Looks.Keys.Union(_read.Keys).Where(IsUnsaved));
        });
        await changes.SaveAsync();
        _saved = ReferenceEquals(looks, Looks) ? _at : -1;
        _read = new(looks);
        _again = null;
    }

    /// <summary>Whether a vehicle's wheels are changed and not saved so yet.</summary>
    public bool IsUnsaved(string vehicle) => !LookOf(vehicle).Same(_read.GetValueOrDefault(vehicle) ?? WheelLook.Stock)
        || _again != null && LookOf(vehicle).Rim is { } rim && Catalog.ModelParts.GetValueOrDefault(rim)?.Model == _again;

    /// <summary>Puts the wheels of <paramref name="vehicles"/> as they are here into the <paramref name="changes"/> of the mod <paramref name="folder"/>; the rest stays.</summary>
    private void Write(string folder, VehicleChanges changes, IEnumerable<string> vehicles)
    {
        var looks = vehicles.ToDictionary(Vehicles.Joaat, LookOf);
        if (looks.Count == 0) return;
        var now = NowIn(folder, changes, out var xml);
        for (int i = 0; i < Stock.Count; i++)
        {
            if (!looks.TryGetValue(Stock[i].Vehicle, out var look)) continue;
            var stock = Stock[i].Parts;
            // other parts that were edited elsewhere stay
            var others = (now.GetValueOrDefault(i) ?? stock).Where(p => !IsWheelPart(p)).ToList();
            var from = others.SequenceEqual(stock.Where(p => !IsWheelPart(p))) ? stock : others.Concat(stock.Where(IsWheelPart)).ToArray();
            var parts = Apply(from, look);
            var to = changes.Of(Stock[i].Vehicle);
            to.Lists.Remove(ListOf(Stock[i]));
            if (!parts.AsSpan().SequenceEqual(xml.GetValueOrDefault(i) ?? stock)) to.Lists[ListOf(Stock[i])] = (DataChanges.Hashes(stock), DataChanges.Hashes(parts));
        }
    }

    /// <summary>Puts one vehicle's wheels, with the rims and tyres from outside the game that they have, into another mod, whose
    /// <paramref name="changes"/> are saved after that.</summary>
    public async Task CopyToAsync(string folder, VehicleChanges changes, string vehicle)
    {
        await Task.Run(() =>
        {
            Write(folder, changes, new[] { vehicle });
            // a new car's wheels are its own: not those of the vehicle it was made of
            if (changes.Of(Vehicles.Joaat(vehicle)) != changes.Shared)
                foreach (int i in _of.GetValueOrDefault(Vehicles.Joaat(vehicle)) ?? new()) changes.Shared.Lists.Remove(ListOf(Stock[i]));
            var look = LookOf(vehicle);
            var mine = ModelsOf(look).Select(ImportOf).OfType<ImportedWheel>().ToList();
            if (CarWheels.SameFolder(folder, Folder)) Settle();
            if (mine.Count == 0 || CarWheels.SameFolder(folder, Folder)) return;
            foreach (var w in mine) CopyModel(w.Model, folder);
            WriteImports(folder, ReadImports(folder).Where(i => mine.All(m => m.Model != i.Model)).Concat(mine).ToList());
        });
    }

    /// <summary>
    /// The mod's XML of the whole file, as it was saved before 0.6.1, becomes a list of what it changes when that is wheels only: 130 MB
    /// that took two minutes to install. One with more in it stays, and the wheels come on top of it.
    /// </summary>
    private async Task DropXmlAsync()
    {
        var file = XmlIn(Folder);
        var stock = (await GameFiles.OpenAsync(Entry)).Stock;
        await Task.Run(() =>
        {
            var (was, now) = (File.ReadAllBytes(stock), File.ReadAllBytes(file));
            var (a, b) = (ReadXml(was), ReadXml(now));
            if (a.Count != Stock.Count || b.Count != Stock.Count) return;
            int from = 0, to = 0;
            for (int i = 0; i <= a.Count; i++)
            {
                var (x, y) = i < a.Count ? (a[i].At, b[i].At) : (was.Length, now.Length);
                if (!was.AsSpan(from..x).SequenceEqual(now.AsSpan(to..y))) return;
                if (i < a.Count) (from, to) = (a[i].At + a[i].Length, b[i].At + b[i].Length);
            }
            // an XML was never a new car's: its lists are for the vehicles themselves
            var changes = DataChanges.Read(Folder, Entry);
            _ = NowIn(Folder, VehicleChanges.Open(Folder), out var lists);
            foreach (var (i, parts) in lists)
                if (!changes.Lists.ContainsKey(ListOf(Stock[i]))) changes.Lists[ListOf(Stock[i])] = (DataChanges.Hashes(Stock[i].Parts), DataChanges.Hashes(parts));
            changes.Write(Folder, Entry);
            File.Delete(file);
            App.Log($"wheels: {file} is now a list of {changes.Lists.Count} changes");
        });
    }

    // ---- the preview ----

    /// <summary>How a vehicle's changed wheels are shown; null when nothing is changed on them.</summary>
    public ShownWheels? Shown(string vehicle) => IsChanged(vehicle) ? Preview(vehicle) : null;

    /// <summary>The vehicle's wheels as they are now, changed or not.</summary>
    public ShownWheels Preview(string vehicle)
    {
        var parts = PartsOf(vehicle).Select(DataChanges.Hash).ToList();
        var (colours, layers) = (ColorsOf(vehicle), LayersOf(vehicle));
        // the mod's own rims and tyres, where the vehicle has one
        var look = LookOf(vehicle);
        var own = ModelsOf(look).Where(m => ImportOf(m) != null).ToList();
        var from = own.Select(FolderOf).FirstOrDefault(f => f != Folder) ?? Folder;
        // they are read from one folder: a tyre of the mod goes beside a rim that waits
        foreach (var m in own.Where(m => FolderOf(m) != from && !File.Exists(Path.Combine(ModelsIn(from), m + "_mid.zdr")))) CopyModel(m, from);
        var models = own.Count > 0 && Directory.Exists(ModelsIn(from)) ? ModelsIn(from) : null;
        var key = CarWheels.KeyOf($"{string.Join(",", parts)}|{string.Join(",", colours)}|{string.Join(",", layers)}|{(models == null ? "" : models + ModelsStamp(from))}");
        return new(key, parts, models, colours, layers);
    }
}
