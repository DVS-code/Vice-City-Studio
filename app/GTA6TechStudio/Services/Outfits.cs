using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>Someone who has outfits.</summary>
public sealed class OutfitPerson
{
    public string Name { get; init; } = "";
    public string? Label { get; init; }
    public int Outfits { get; init; }
    public string Title => Label ?? Name;
    public string Detail => Label == null ? $"{Outfits:N0} outfits" : $"{Name}, {Outfits:N0} outfits";
}

public sealed record TintOf(string Palette, int[] Rows);

/// <summary>A piece of an outfit, as the game has it.</summary>
public sealed class OutfitPiece
{
    public string Item { get; init; } = "";
    public string State { get; init; } = "";
    public string Slot { get; init; } = "";
    public string Model { get; init; } = "";
    public string Label { get; init; } = "";
    public string? Colour { get; init; }
    /// <summary>The colour of each material, when the game says them one by one.</summary>
    public List<string?>? Colours { get; init; }
}

public sealed class Outfit
{
    public string Id { get; init; } = "";
    public int Number { get; init; }
    public string Label { get; init; } = "";
    public List<OutfitPiece> Pieces { get; init; } = new();
}

public sealed class Wardrobe
{
    public string Name { get; init; } = "";
    public string Path { get; init; } = "";
    public string? Fit { get; init; }
    public List<Outfit> Outfits { get; init; } = new();
}

/// <summary>A garment in colours that someone in the game wears it in.</summary>
public sealed class GarmentLook
{
    public string Kit { get; init; } = "";
    public string Item { get; init; } = "";
    public string State { get; init; } = "";
    public string? Colour { get; init; }
    public List<string?>? Colours { get; init; }
}

public sealed class Garment
{
    public string Slot { get; init; } = "";
    public string Label { get; init; } = "";
    public string Model { get; init; } = "";
    public List<GarmentLook> Looks { get; init; } = new();
    public string Detail => Model;
}

/// <summary>A piece to wear: a look of a garment, coloured anew or not. What the backend reads, and what is kept in the mod.</summary>
public sealed record Wear
{
    public string Kit { get; init; } = "";
    public string Item { get; init; } = "";
    public string State { get; init; } = "";
    public string Slot { get; init; } = "";
    public string Model { get; init; } = "";
    public string Label { get; init; } = "";
    /// <summary>One colour for all of it.</summary>
    public string? Colour { get; init; }
    /// <summary>A colour for each material; null: as it is.</summary>
    public List<string?>? Colours { get; init; }
    /// <summary>A garment from outside the game: its model's files are in the mod.</summary>
    public bool Own { get; init; }
    public string? Garment { get; init; }
    /// <summary>The colours before any was changed here.</summary>
    public List<string?>? Stock { get; init; }
    public string? StockColour { get; init; }
}

/// <param name="Was">the item that goes; null: something is added</param>
/// <param name="Now">what comes; null: nothing</param>
public sealed record OutfitChange(string Outfit, string? Was, [property: JsonPropertyName("wear")] Wear? Now);

public sealed record PersonChanges(string Name, List<OutfitChange> Changes);

/// <summary>A garment from outside the game, and how it is fitted.</summary>
public sealed record OwnGarment
{
    public string Id { get; init; } = "";
    public string Title { get; init; } = "";
    public string Slot { get; init; } = "";
    /// <summary>The model of the game it takes the place of.</summary>
    public string Replaces { get; init; } = "";
    public List<int>? Parts { get; init; }
    public int Colours { get; init; } = 4;
    public float Size { get; init; } = 1;
    public float Width { get; init; } = 1;
    public float Depth { get; init; } = 1;
    /// <summary>Metres.</summary>
    public float Side { get; init; }
    public float Up { get; init; }
    public float Forward { get; init; }
    public float Turn { get; init; }
}

/// <summary>A mesh of a file with clothes.</summary>
public sealed class GarmentPart
{
    public int Number { get; init; }
    public string Name { get; init; } = "";
    public string Material { get; init; } = "";
    public int Triangles { get; init; }
    public string Colour { get; init; } = "#808080";
}

/// <summary>What a converted garment looks like, and where its files are.</summary>
public sealed record MadeGarment(string Preview, string Folder, List<string> Colours, bool Posed);

/// <summary>Who wears what, from gta6ts-core (wear.rs, garment.rs).</summary>
public static class Outfits
{
    private const string Exe = "gta6ts-core.exe";
    public static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase, DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, PropertyNameCaseInsensitive = true
    };

    private static List<OutfitPerson>? _people;
    private static readonly Dictionary<string, List<Garment>> Closets = new();
    private static readonly Dictionary<string, HashSet<string>> Places = new();
    private static readonly Dictionary<string, MadeGarment> Made = new();

    private static string Folder => System.IO.Path.Combine(App.Settings.WorkFolder, "outfits");

    private static async Task<JsonNode> RunAsync(string what, Action<string>? status, params string[] args)
    {
        var all = new List<string>(args) { "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder };
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, all, onStdErrLine: status == null ? null : line =>
        {
            try
            {
                var node = JsonNode.Parse(line);
                if (node?["status"]?.GetValue<string>() is { } said) status(said + "…");
                else if (node?["progress"] is JsonObject p && p["total"]?.GetValue<double>() is > 0 and var total) status($"Reading the game's files, only the first time… {100 * (p["done"]?.GetValue<double>() ?? 0) / total:0}%");
            }
            catch (Exception ex) when (ex is JsonException or InvalidOperationException)
            {
                App.Log($"outfits: {line}");
            }
        }), what);
    }

    public static async Task<List<OutfitPerson>> PeopleAsync(Action<string>? status) =>
        _people ??= (await RunAsync("Listing who has outfits", status, "outfit-characters"))["characters"].Deserialize<List<OutfitPerson>>(Json)!
            .Where(p => p.Outfits > 0).OrderBy(p => p.Label == null).ThenBy(p => p.Label ?? p.Name, StringComparer.OrdinalIgnoreCase).ToList();

    public static async Task<Wardrobe> WardrobeAsync(string name, Action<string>? status) =>
        (await RunAsync($"Reading the outfits of {name}", status, "outfit-wardrobe", name)).Deserialize<Wardrobe>(Json)!;

    /// <summary>Every garment that fits a body, in all the colours it is worn in.</summary>
    public static async Task<List<Garment>> ClosetAsync(string fit, Action<string>? status)
    {
        if (!Closets.TryGetValue(fit, out var list))
            Closets[fit] = list = (await RunAsync("Reading the clothes", status, "outfit-closet", "--fit", fit))["garments"].Deserialize<List<Garment>>(Json)!;
        return list;
    }

    /// <summary>The garments that one from outside can take the place of.</summary>
    public static async Task<List<Garment>> PlacesAsync(string fit, Action<string>? status)
    {
        var closet = await ClosetAsync(fit, status);
        if (!Places.TryGetValue(fit, out var good))
            Places[fit] = good = (await RunAsync("Looking which clothes can be replaced", status, "garment-places", "--fit", fit))["models"]!.AsArray().Select(m => m!.GetValue<string>()).ToHashSet();
        // a colour a material is only possible where the game has them too
        return closet.Where(g => good.Contains(g.Model) && g.Looks.Any(l => l.Colours != null)).ToList();
    }

    /// <summary>Someone wearing some pieces, as a GLB.</summary>
    public static async Task<string> LookAsync(string name, IEnumerable<Wear> pieces, IReadOnlyDictionary<string, string> garments, Action<string>? status)
    {
        Directory.CreateDirectory(Folder);
        var plan = System.IO.Path.Combine(Folder, $"look-{Guid.NewGuid():N}.json");
        await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(new { name, pieces, garments }, Json));
        try { return Backend.NormalizePath((await RunAsync("Dressing", status, "outfit-look", "--plan", plan))["glb"]!.GetValue<string>()); }
        finally { File.Delete(plan); }
    }

    /// <summary>The outfit files with changes in them, laid out like the game under <paramref name="output"/>.</summary>
    public static async Task<List<string>> BuildAsync(IEnumerable<PersonChanges> people, string output)
    {
        Directory.CreateDirectory(output);
        var plan = System.IO.Path.Combine(output, "plan.json");
        await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(new { people }, Json));
        return (await RunAsync("Writing the outfits", null, "outfit-build", "--plan", plan, "--out", output))["files"]!.AsArray().Select(f => f!.GetValue<string>()).ToList();
    }

    // ---------- clothes from outside the game ----------

    public static async Task<List<GarmentPart>> PartsAsync(string file) =>
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, new[] { "garment-parts", file }), "Reading the model")["parts"].Deserialize<List<GarmentPart>>(Json)!;

    private static string SourceFile(string id) => System.IO.Path.Combine(Folder, "garments", id, "source.txt");

    /// <summary>
    /// Notes where the file of a garment is. Not in the mod: it is passed on to others, and a path says more than
    /// they need to know.
    /// </summary>
    public static void SetSource(string id, string file)
    {
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(SourceFile(id))!);
        File.WriteAllText(SourceFile(id), file);
    }

    /// <summary>The file a garment is from; null when it isn't on this PC (any more).</summary>
    public static string? Source(string id)
    {
        try { return File.Exists(SourceFile(id)) && File.ReadAllText(SourceFile(id)).Trim() is var f && File.Exists(f) ? f : null; }
        catch (IOException) { return null; }
    }

    /// <summary>Converts a garment, unless that is done already.</summary>
    /// <param name="files">also the game files of it, not only how it looks</param>
    public static async Task<MadeGarment> MakeAsync(OwnGarment g, bool files, Action<string>? status = null)
    {
        var source = Source(g.Id) ?? throw new ToolException($"The file of {g.Title} isn't there any more.");
        var plan = new
        {
            source, replaces = g.Replaces, parts = g.Parts, colours = g.Colours,
            scale = new[] { g.Size * g.Width, g.Size, g.Size * g.Depth }, move = new[] { g.Side, g.Up, g.Forward }, turn = g.Turn
        };
        var text = JsonSerializer.Serialize(plan, Json);
        var core = new FileInfo(ToolRunner.ToolPath(Exe));
        var key = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes($"{text}|{new FileInfo(source).LastWriteTimeUtc.Ticks}|{core.Length}|{core.LastWriteTimeUtc.Ticks}")))[..16].ToLowerInvariant();
        if (Made.TryGetValue(key, out var made) && File.Exists(made.Preview) && (!files || Directory.Exists(made.Folder))) return made;
        var folder = System.IO.Path.Combine(Folder, "garments", g.Id);
        string at = System.IO.Path.Combine(folder, key + ".json"), preview = System.IO.Path.Combine(folder, key + ".glb"), output = System.IO.Path.Combine(folder, key);
        Directory.CreateDirectory(folder);
        await File.WriteAllTextAsync(at, text);
        var args = new List<string> { "garment-build", "--plan", at, "--preview", preview };
        if (files) args.AddRange(new[] { "--out", output });
        var node = await RunAsync($"Converting {g.Title}", status, args.ToArray());
        return Made[key] = new(preview, output, node["colours"]!.AsArray().Select(c => c!.GetValue<string>()).ToList(), node["posed"]?.GetValue<bool>() ?? false);
    }
}

/// <summary>The changes to outfits in the mod that is open, kept in outfits.json beside its files.</summary>
public sealed class OutfitEdits
{
    public const string FileName = "outfits.json";

    private sealed class Kept
    {
        public List<PersonChanges> People { get; init; } = new();
        public List<OwnGarment> Garments { get; init; } = new();
        /// <summary>The game files this made: they go when they aren't wanted any more.</summary>
        public List<string> Files { get; init; } = new();
    }

    /// <summary>Everything at one moment, for undo.</summary>
    private sealed record Moment(Dictionary<string, List<OutfitChange>> People, List<OwnGarment> Garments);

    private Moment _now = new(new(), new());
    private readonly Stack<Moment> _undo = new(), _redo = new();

    public event Action? Altered;

    public bool Unsaved { get; private set; }
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public IReadOnlyList<OwnGarment> Garments => _now.Garments;
    public IEnumerable<string> People => _now.People.Where(p => p.Value.Count > 0).Select(p => p.Key);

    public IReadOnlyList<OutfitChange> Of(string person) => _now.People.GetValueOrDefault(person) ?? (IReadOnlyList<OutfitChange>)Array.Empty<OutfitChange>();
    public IEnumerable<OutfitChange> Of(string person, string outfit) => Of(person).Where(c => c.Outfit == outfit);
    public OwnGarment? Garment(string? id) => id == null ? null : _now.Garments.FirstOrDefault(g => g.Id == id);

    /// <summary>Puts other changes in place of those to one outfit.</summary>
    /// <param name="step">false while something is dragged: that is one step to undo, not a hundred</param>
    public void Set(string person, string outfit, IEnumerable<OutfitChange> changes, bool step = true) =>
        Set(person, new Dictionary<string, IEnumerable<OutfitChange>> { [outfit] = changes }, step);

    public void Set(string person, IReadOnlyDictionary<string, IEnumerable<OutfitChange>> outfits, bool step = true)
    {
        var people = new Dictionary<string, List<OutfitChange>>(_now.People)
        {
            [person] = Of(person).Where(c => !outfits.ContainsKey(c.Outfit)).Concat(outfits.SelectMany(o => o.Value)).ToList()
        };
        Go(_now with { People = people }, step);
    }

    public void Set(OwnGarment garment, bool step = true)
    {
        var list = _now.Garments.ToList();
        int at = list.FindIndex(g => g.Id == garment.Id);
        if (at >= 0) list[at] = garment;
        else list.Add(garment);
        Go(_now with { Garments = list }, step);
    }

    /// <summary>A garment and what is worn of it, changed at once.</summary>
    public void Set(OwnGarment garment, Func<Wear, Wear> worn, bool step = true)
    {
        var people = _now.People.ToDictionary(p => p.Key, p => p.Value.Select(c => c.Now?.Garment == garment.Id ? c with { Now = worn(c.Now) } : c).ToList());
        Go(new(people, _now.Garments.Where(g => g.Id != garment.Id).Append(garment).ToList()), step);
    }

    private void Go(Moment to, bool step)
    {
        if (step)
        {
            _undo.Push(_now);
            _redo.Clear();
        }
        _now = to;
        Unsaved = true;
        Altered?.Invoke();
    }

    public void Undo() => Swap(_undo, _redo);
    public void Redo() => Swap(_redo, _undo);

    private void Swap(Stack<Moment> from, Stack<Moment> to)
    {
        if (!from.TryPop(out var was)) return;
        to.Push(_now);
        _now = was;
        Unsaved = true;
        Altered?.Invoke();
    }

    private static Kept Read(string folder)
    {
        var file = Path.Combine(folder, FileName);
        if (!File.Exists(file)) return new();
        try { return JsonSerializer.Deserialize<Kept>(File.ReadAllText(file), Outfits.Json) ?? new(); }
        catch (JsonException ex)
        {
            App.Log($"{file}: {ex.Message}");
            return new();
        }
    }

    public void Load(string folder)
    {
        var kept = Read(folder);
        _now = new(kept.People.ToDictionary(p => p.Name, p => p.Changes), kept.Garments);
        _undo.Clear();
        _redo.Clear();
        Unsaved = false;
        Altered?.Invoke();
    }

    /// <summary>Writes the outfit files, and those of clothes from outside the game, into the mod.</summary>
    public async Task SaveAsync(string folder)
    {
        var now = _now;
        var before = Read(folder);
        var people = now.People.Where(p => p.Value.Count > 0).Select(p => new PersonChanges(p.Key, p.Value)).OrderBy(p => p.Name).ToList();
        var worn = people.SelectMany(p => p.Changes).Select(c => c.Now?.Garment).Where(g => g != null).ToHashSet();
        var garments = now.Garments.Where(g => worn.Contains(g.Id)).ToList();
        var twice = garments.GroupBy(g => g.Replaces).FirstOrDefault(g => g.Count() > 1);
        if (twice != null) throw new ToolException($"{string.Join(" and ", twice.Select(g => g.Title))} take the place of the same garment. Choose another for one of them.");

        var output = Path.Combine(App.Settings.WorkFolder, "outfits", $"build-{Guid.NewGuid():N}");
        var files = new List<string>();
        try
        {
            if (people.Count > 0) files.AddRange(await Outfits.BuildAsync(people, output));
            foreach (var f in files) Copy(Path.Combine(output, Local(f)), Path.Combine(folder, Local(f)));
        }
        finally
        {
            if (Directory.Exists(output)) Directory.Delete(output, true);
        }
        foreach (var g in garments)
        {
            // made on another PC: its files are in the mod and stay as they are
            var theirs = before.Files.Where(f => Path.GetFileNameWithoutExtension(f).Split('+')[0] == g.Replaces && File.Exists(Path.Combine(folder, Local(f)))).ToList();
            if (Outfits.Source(g.Id) == null && theirs.Count > 0) { files.AddRange(theirs); continue; }
            var made = await Outfits.MakeAsync(g, files: true);
            foreach (var f in Directory.EnumerateFiles(made.Folder, "*", SearchOption.AllDirectories))
            {
                var path = Path.GetRelativePath(made.Folder, f);
                Copy(f, Path.Combine(folder, path));
                files.Add(path.Replace('\\', '/'));
            }
        }
        foreach (var old in before.Files.Except(files, StringComparer.OrdinalIgnoreCase))
            if (Path.Combine(folder, Local(old)) is var at && File.Exists(at)) File.Delete(at);

        var list = Path.Combine(folder, FileName);
        if (people.Count > 0) await File.WriteAllTextAsync(list, JsonSerializer.Serialize(new Kept { People = people, Garments = garments, Files = files }, Outfits.Json));
        else if (File.Exists(list)) File.Delete(list);
        Unsaved = !ReferenceEquals(now, _now);
    }

    private static string Local(string path) => path.Replace('/', Path.DirectorySeparatorChar);

    private static void Copy(string from, string to)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
        File.Copy(from, to, true);
    }
}
