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
    /// <summary>The file's own picture lies over its front and back, instead of only its colours. Off in mods made before 0.6.5.</summary>
    public bool KeepPicture { get; init; }
    public float Size { get; init; } = 1;
    public float Width { get; init; } = 1;
    public float Depth { get; init; } = 1;
    /// <summary>Metres.</summary>
    public float Side { get; init; }
    public float Up { get; init; }
    public float Forward { get; init; }
    public float Turn { get; init; }
    /// <summary>Pictures printed on its front or back, the first underneath (decor.rs).</summary>
    public List<GarmentPicture> Pictures { get; init; } = new();
    /// <summary>The pictures as they were made when the mod was saved, for a PC without the garment's file.</summary>
    public List<GarmentSheet>? Prints { get; init; }
    /// <summary>
    /// A garment of the game (<see cref="Replaces"/>) with pictures on it: no model is made, and only the piece worn gets them.
    /// </summary>
    public bool InPlace { get; init; }
    /// <summary>What it hides whole of who wears it, when that is known: head, hands, feet (garment.rs).</summary>
    public List<string>? Covers { get; init; }
    /// <summary>The regions of the bodies' layers it hides, for the game to leave them out (garment.rs, <c>hidden</c>).</summary>
    public JsonArray? Hides { get; init; }
}

/// <summary>A picture layer in a garment project, in centimetres where noted.</summary>
public sealed record GarmentPicture
{
    public string Id { get; init; } = Guid.NewGuid().ToString("N")[..12];
    public string File { get; init; } = "";
    public string Side { get; init; } = "Front";
    public string Mode { get; init; } = "Logo";
    public float[]? UvMatrix { get; init; }
    public string? UvNormal { get; init; }
    public bool Enabled { get; init; } = true;
    public bool Mirror { get; init; }
    public float SizeCm { get; init; } = 10;
    public float LeftCm { get; init; }
    public float UpCm { get; init; }
    public float Turn { get; init; }
    public float Strength { get; init; } = 1;
}

/// <summary>The pictures of one side of a garment as one, and how the garment's UVs lie on it (decor.rs <c>Sheet</c>).</summary>
public sealed record GarmentSheet(string Side, float[] Matrix, string Picture)
{
    /// <summary>A picture of its folds and where it shines, laid the same way (decor.rs, <c>Sheet::relief</c>).</summary>
    public string? Relief { get; init; }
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
public sealed record MadeGarment(string Preview, string Folder, List<string> Colours, bool Posed, List<GarmentSheet> Prints, string? Layout = null, List<string>? Covers = null, JsonArray? Hides = null);

/// <summary>Who wears what, from gta6ts-core (wear.rs, garment.rs).</summary>
public static class Outfits
{
    private const string Exe = "gta6ts-core.exe";
    public static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase, DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, PropertyNameCaseInsensitive = true
    };

    private static List<OutfitPerson>? _people;
    private static readonly Dictionary<string, Task<List<Garment>>> Closets = new();
    private static readonly Dictionary<string, Dictionary<string, int>> Places = new();
    private static readonly Dictionary<string, MadeGarment> Made = new();

    private static string Folder => System.IO.Path.Combine(App.Settings.WorkFolder, "outfits");

    internal static async Task<JsonNode> RunAsync(string what, Action<string>? status, params string[] args)
    {
        var all = new List<string>(args) { "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder };
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, all, onStdErrLine: status == null ? null : line =>
        {
            try
            {
                var node = JsonNode.Parse(line);
                if (node?["status"]?.GetValue<string>() is { } said) status(said + "…");
                // "index": the game being read ahead, which its status line says already
                else if (node?["progress"] is JsonObject p && p["phase"]?.GetValue<string>() != "index" && p["total"]?.GetValue<double>() is > 0 and var total) status($"Reading the game's files, only the first time… {100 * (p["done"]?.GetValue<double>() ?? 0) / total:0}%");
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
        // two that want it at once wait for the same reading
        if (!Closets.TryGetValue(fit, out var reading)) Closets[fit] = reading = Read();
        try { return await reading; }
        catch { Closets.Remove(fit); throw; }

        async Task<List<Garment>> Read() => (await RunAsync("Reading the clothes", status, "outfit-closet", "--fit", fit))["garments"].Deserialize<List<Garment>>(Json)!;
    }

    /// <summary>The garments that one from outside can take the place of.</summary>
    public static async Task<List<Garment>> PlacesAsync(string fit, Action<string>? status)
    {
        var closet = await ClosetAsync(fit, status);
        if (!Places.TryGetValue(fit, out var good))
        {
            var node = await RunAsync("Looking which clothes can be replaced", status, "garment-places", "--fit", fit);
            var room = node["room"] as JsonObject;
            Places[fit] = good = node["models"]!.AsArray().Select(m => m!.GetValue<string>()).Distinct()
                .ToDictionary(m => m, m => room?[m]?.GetValue<int>() ?? 0);
        }
        // a colour a material is only possible where the game has them too
        return closet.Where(g => good.ContainsKey(g.Model) && g.Looks.Any(l => l.Colours != null)).ToList();
    }

    /// <summary>
    /// The triangles a garment from outside can have in place of this one, at its top level: the game makes room
    /// for no more than the stock garment's, so the more there is, the more of the garment is kept.
    /// </summary>
    public static int Room(string fit, string model) => Places.TryGetValue(fit, out var good) && good.TryGetValue(model, out var room) ? room : 0;

    /// <summary>Someone wearing some pieces of outfit <paramref name="outfit"/>, as a GLB.</summary>
    public static async Task<string> LookAsync(string name, string outfit, IEnumerable<Wear> pieces, IReadOnlyDictionary<string, string> garments, IReadOnlyDictionary<string, List<GarmentSheet>> prints, Action<string>? status)
    {
        Directory.CreateDirectory(Folder);
        var plan = System.IO.Path.Combine(Folder, $"look-{Guid.NewGuid():N}.json");
        await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(new { name, outfit, pieces, garments, prints }, Json));
        try { return Backend.NormalizePath((await RunAsync("Dressing", status, "outfit-look", "--plan", plan))["glb"]!.GetValue<string>()); }
        finally { File.Delete(plan); }
    }

    /// <summary>The outfit files with changes in them, laid out like the game under <paramref name="output"/>.</summary>
    public static async Task<List<string>> BuildAsync(IEnumerable<PersonChanges> people, IReadOnlyDictionary<string, List<GarmentSheet>> prints, IReadOnlyDictionary<string, JsonArray> hides, string output)
    {
        Directory.CreateDirectory(output);
        var plan = System.IO.Path.Combine(output, "plan.json");
        await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(new { people, prints, hides }, Json));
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

    /// Import only picture layers. Do not accept model changes, paths outside the recipe folder or caller-supplied IDs.
    public static async Task<List<GarmentPicture>> ReadPrintsAsync(OwnGarment g, string file)
    {
        var recipe = JsonSerializer.Deserialize<OwnGarment>(await File.ReadAllTextAsync(file), Json);
        if (!g.InPlace || recipe is not { InPlace: true, Pictures.Count: > 0 } ||
            !string.Equals(recipe.Replaces, g.Replaces, StringComparison.OrdinalIgnoreCase))
            throw new ToolException($"Choose an in-place print plan for {g.Replaces}.");
        var from = Path.GetDirectoryName(file)!;
        var to = Path.Combine(Folder, "garments", g.Id, "pictures");
        Directory.CreateDirectory(to);
        string Keep(string name)
        {
            if (string.IsNullOrWhiteSpace(name) || name != Path.GetFileName(name) || name.Contains(':') ||
                !name.EndsWith(".png", StringComparison.OrdinalIgnoreCase))
                throw new ToolException("Use PNG file names next to the plan.");
            var path = Path.Combine(from, name);
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                throw new ToolException("Use local PNG files, not links.");
            var target = Path.Combine(to, Guid.NewGuid().ToString("N") + ".png");
            File.Copy(path, target);
            return target;
        }
        return recipe.Pictures.Select(p => p with
        {
            Id = Guid.NewGuid().ToString("N")[..12], File = Keep(p.File),
            UvNormal = p.UvNormal == null ? null : Keep(p.UvNormal)
        }).ToList();
    }

    /// <summary>Converts a garment, unless that is done already.</summary>
    /// <param name="files">also the game files of it, not only how it looks; one of the game's has none</param>
    /// <param name="worn">the piece it is worn as: the colours of one of the game's, for the flat picture of it</param>
    public static async Task<MadeGarment> MakeAsync(OwnGarment g, bool files, Action<string>? status = null, Wear? worn = null)
    {
        files &= !g.InPlace;
        var source = g.InPlace ? null : Source(g.Id) ?? throw new ToolException($"The file of {g.Title} isn't there any more.");
        var shown = !g.InPlace || worn == null ? null : Enumerable.Range(0, Math.Max(1, worn.Stock?.Count ?? 0))
            .Select(i => worn.Colours?.ElementAtOrDefault(i) ?? worn.Colour ?? worn.Stock?.ElementAtOrDefault(i) ?? worn.StockColour ?? "#808080").ToList();
        foreach (var p in g.Pictures.Where(p => p.Enabled && p.UvMatrix != null))
            if (!File.Exists(p.File) || p.UvNormal != null && !File.Exists(p.UvNormal))
                throw new ToolException($"Missing {p.Side} sheet or normal.");
        var pictures = g.Pictures.Where(p => p.Enabled && File.Exists(p.File)).ToList();
        var plan = new
        {
            source, replaces = g.Replaces, parts = g.Parts, colours = g.Colours, pictures, inPlace = g.InPlace, keepPicture = g.KeepPicture, shown,
            scale = new[] { g.Size * g.Width, g.Size, g.Size * g.Depth }, move = new[] { g.Side, g.Up, g.Forward }, turn = g.Turn,
            whole = g.Slot == "full" ? true : (bool?)null
        };
        var text = JsonSerializer.Serialize(plan, Json);
        var core = new FileInfo(ToolRunner.ToolPath(Exe));
        var key = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes($"{text}|{(source == null ? 0 : new FileInfo(source).LastWriteTimeUtc.Ticks)}|{string.Join(",", pictures.Select(p => new FileInfo(p.File).LastWriteTimeUtc.Ticks + ":" + (p.UvNormal == null ? 0 : new FileInfo(p.UvNormal).LastWriteTimeUtc.Ticks)))}|{core.Length}|{core.LastWriteTimeUtc.Ticks}")))[..16].ToLowerInvariant();
        bool Done(out MadeGarment m) => Made.TryGetValue(key, out m!) && (!files || m.Hides != null) && (g.InPlace || File.Exists(m.Preview)) && m.Prints.All(p => File.Exists(p.Picture) && (p.Relief == null || File.Exists(p.Relief))) && (!files || Directory.Exists(m.Folder));
        if (Done(out var made)) return made;
        // the view and the layout ask at once when a garment is opened: two builds wrote the same files (os error 32)
        while (true)
        {
            Task<MadeGarment>? running;
            lock (Making) Making.TryGetValue(key, out running);
            if (running == null) break;
            try { await running; }
            catch (Exception) { /* this one tries for itself */ }
            if (Done(out made)) return made;
        }
        var build = BuildAsync(g, files, status, text, key, pictures.Count > 0 || g.KeepPicture);
        lock (Making) Making[key] = build;
        try { return await build; }
        finally { lock (Making) if (Making.TryGetValue(key, out var b) && b == build) Making.Remove(key); }
    }

    /// <summary>Garments being converted, by their key: one build each at a time.</summary>
    private static readonly Dictionary<string, Task<MadeGarment>> Making = new();

    private static async Task<MadeGarment> BuildAsync(OwnGarment g, bool files, Action<string>? status, string text, string key, bool pictures)
    {
        var folder = System.IO.Path.Combine(Folder, "garments", g.Id);
        string at = System.IO.Path.Combine(folder, key + ".json"), preview = System.IO.Path.Combine(folder, key + ".glb"), output = System.IO.Path.Combine(folder, key);
        var layout = pictures ? System.IO.Path.Combine(folder, key + "-layout.png") : null;
        Directory.CreateDirectory(folder);
        await File.WriteAllTextAsync(at, text);
        var args = new List<string> { "garment-build", "--plan", at, "--preview", preview };
        if (files) args.AddRange(new[] { "--out", output });
        if (layout != null) args.AddRange(new[] { "--layout", layout, "--prints", output + "-prints" });
        var node = await RunAsync(g.InPlace ? $"Printing on {g.Title}" : $"Converting {g.Title}", status, args.ToArray());
        return Made[key] = new(preview, output, node["colours"]!.AsArray().Select(c => c!.GetValue<string>()).ToList(), node["posed"]?.GetValue<bool>() ?? false, node["prints"].Deserialize<List<GarmentSheet>>(Json) ?? new(), layout, node["covers"].Deserialize<List<string>>(Json) is { Count: > 0 } covers ? covers : null, node["hides"]?.DeepClone() as JsonArray);
    }

    /// <summary>
    /// A copy of a picture for a garment, as a PNG at most 1024 pixels a side (garment.rs reads PNG only), kept with the
    /// garments being made: the picture chosen can then move or change.
    /// </summary>
    public static async Task<string> KeepPictureAsync(string garment, string file)
    {
        var (w, h) = await Pictures.SizeAsync(file);
        var k = Math.Min(1.0, 1024.0 / Math.Max(w, h));
        var to = System.IO.Path.Combine(Folder, "garments", garment, "pictures", Guid.NewGuid().ToString("N")[..12] + ".png");
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(to)!);
        await Pictures.FitAsync(file, to, Math.Max(1u, (uint)Math.Round(w * k)), Math.Max(1u, (uint)Math.Round(h * k)));
        return to;
    }
}

/// <summary>The changes to outfits in the mod that is open, kept in outfits.json beside its files.</summary>
public sealed class OutfitEdits
{
    public const string FileName = "outfits.json";
    private static readonly Dictionary<string, OutfitEdits> Projects = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>One edit/undo state per project so Character Editor handoffs cannot replace unsaved outfit edits.</summary>
    public static OutfitEdits ForProject(string folder)
    {
        var key = Path.GetFullPath(folder);
        if (!Projects.TryGetValue(key, out var edits))
        {
            edits = new OutfitEdits();
            edits.Load(key);
            Projects[key] = edits;
        }
        return edits;
    }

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

    /// <summary>
    /// The garment of one's own worn in some outfit that takes the place of this model. One worn nowhere (after Reset or
    /// Take off) is kept for undo, but isn't saved, so it takes no place.
    /// </summary>
    public OwnGarment? Replacing(string model) => _now.Garments.FirstOrDefault(g => !g.InPlace && g.Replaces == model && IsWorn(g));

    /// <summary>The garment of the game worn in some outfit with pictures made for its own shape, so no other can take its place.</summary>
    public OwnGarment? Printed(string model) => _now.Garments.FirstOrDefault(g => g.InPlace && g.Replaces == model && IsWorn(g));

    private bool IsWorn(OwnGarment g) => _now.People.Values.Any(l => l.Any(c => c.Now?.Garment == g.Id));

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
        // pictures are kept in the mod beside outfits.json
        string Here(string file) => Path.IsPathFullyQualified(file) ? file : Path.GetFullPath(Path.Combine(folder, file));
        var garments = kept.Garments.Select(g => g with
        {
            Pictures = g.Pictures.Select(p => p with { File = Here(p.File), UvNormal = p.UvNormal == null ? null : Here(p.UvNormal) }).ToList(), Prints = g.Prints?.Select(p => p with { Picture = Here(p.Picture), Relief = p.Relief == null ? null : Here(p.Relief) }).ToList()
        }).ToList();
        _now = new(kept.People.ToDictionary(p => p.Name, p => p.Changes), garments);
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
        // any number can be one of the game's with pictures, but not while another takes its place
        var twice = garments.GroupBy(g => g.Replaces).FirstOrDefault(g => g.Count() > 1 && g.Any(x => !x.InPlace));
        if (twice != null) throw new ToolException($"{string.Join(" and ", twice.Select(g => g.Title))} take the place of the same garment. Choose another for one of them.");

        var output = Path.Combine(App.Settings.WorkFolder, "outfits", $"build-{Guid.NewGuid():N}");
        try { await WriteAsync(folder, output, before, people, garments); }
        finally
        {
            if (Directory.Exists(output)) Directory.Delete(output, true);
        }
        Unsaved = !ReferenceEquals(now, _now);
    }

    private static async Task WriteAsync(string folder, string output, Kept before, List<PersonChanges> people, List<OwnGarment> garments)
    {
        var files = new List<string>();
        var savedGarments = new List<OwnGarment>();
        // copied once everything is made: one garment that can't be must not leave the mod half changed
        var copies = new List<(string From, string To)>();
        void Copy(string from, string to) => copies.Add((from, to));

        var prints = new Dictionary<string, List<GarmentSheet>>();
        foreach (var g in garments) prints[g.Id] = await PrintsAsync(g);
        var hides = new Dictionary<string, JsonArray>();
        foreach (var g in garments.Where(g => !g.InPlace))
            if ((Theirs(g).Count > 0 ? g.Hides : (await Outfits.MakeAsync(g, files: true)).Hides) is { } regions) hides[g.Id] = regions;
        if (people.Count > 0) files.AddRange(await Outfits.BuildAsync(people, prints, hides, output));
        foreach (var f in files) Copy(Path.Combine(output, Local(f)), Path.Combine(folder, Local(f)));
        foreach (var g in garments)
        {
            if (Theirs(g) is { Count: > 0 } theirs)
            {
                files.AddRange(theirs);
                // its pictures stay where they are in the mod, named from it
                var kept = g.Pictures.Select(p => Path.IsPathFullyQualified(p.File) && Path.GetRelativePath(folder, p.File) is var r && !r.StartsWith("..") && !Path.IsPathRooted(r) ? p with { File = r.Replace('\\', '/') } : p).ToList();
                files.AddRange(kept.Where(p => !Path.IsPathRooted(p.File)).Select(p => p.File));
                savedGarments.Add(g with { Pictures = kept.Where(p => !Path.IsPathRooted(p.File)).ToList(), Prints = Keep(g, g.Prints) });
                continue;
            }
            var made = await Outfits.MakeAsync(g, files: true);
            foreach (var f in g.InPlace ? Array.Empty<string>() : Directory.EnumerateFiles(made.Folder, "*", SearchOption.AllDirectories))
            {
                var path = Path.GetRelativePath(made.Folder, f);
                Copy(f, Path.Combine(folder, path));
                files.Add(path.Replace('\\', '/'));
            }
            var pictures = new List<GarmentPicture>();
            foreach (var picture in g.Pictures)
            {
                if (Path.IsPathFullyQualified(picture.File) && File.Exists(picture.File))
                {
                    var target = Path.Combine(folder, "pictures", g.Id, picture.Id + Path.GetExtension(picture.File));
                    Copy(picture.File, target);
                    var relative = Path.GetRelativePath(folder, target).Replace('\\', '/');
                    files.Add(relative);
                    string? normal = null;
                    if (picture.UvNormal != null)
                    {
                        var xy = Path.Combine(folder, "pictures", g.Id, picture.Id + "-xy.png");
                        Copy(picture.UvNormal, xy);
                        normal = Path.GetRelativePath(folder, xy).Replace('\\', '/');
                        files.Add(normal);
                    }
                    pictures.Add(picture with { File = relative, UvNormal = normal });
                }
                // a picture that is gone isn't named, with where it was on this PC
                else if (!Path.IsPathRooted(picture.File)) pictures.Add(picture);
            }
            savedGarments.Add(g with { Pictures = pictures, Prints = g.InPlace ? null : Keep(g, made.Prints), Hides = made.Hides });
        }

        // the files of a garment made on another PC: they are in the mod and stay as they are
        List<string> Theirs(OwnGarment g) => g.InPlace || Outfits.Source(g.Id) != null ? new()
            : before.Files.Where(f => Path.GetFileNameWithoutExtension(f).Split('+')[0] == g.Replaces && File.Exists(Path.Combine(folder, Local(f)))).ToList();

        // the sheets of a garment, copied into the mod and named from it
        List<GarmentSheet>? Keep(OwnGarment g, List<GarmentSheet>? sheets) => sheets?.Where(p => File.Exists(p.Picture)).Select(p =>
        {
            var relative = $"pictures/{g.Id}/print-{p.Side.ToLowerInvariant()}.png";
            Copy(p.Picture, Path.Combine(folder, Local(relative)));
            files.Add(relative);
            if (p.Relief == null || !File.Exists(p.Relief)) return p with { Picture = relative, Relief = null };
            var relief = $"pictures/{g.Id}/print-{p.Side.ToLowerInvariant()}-relief.png";
            Copy(p.Relief, Path.Combine(folder, Local(relief)));
            files.Add(relief);
            return p with { Picture = relative, Relief = relief };
        }).ToList();
        await Task.Run(() => copies.ForEach(c => CopyFile(c.From, c.To)));
        foreach (var old in before.Files.Except(files, StringComparer.OrdinalIgnoreCase))
            if (Path.Combine(folder, Local(old)) is var at && File.Exists(at)) File.Delete(at);

        var list = Path.Combine(folder, FileName);
        if (people.Count > 0) await ProjectFile.WriteAsync(list, JsonSerializer.Serialize(new Kept { People = people, Garments = savedGarments, Files = files }, Outfits.Json));
        else if (File.Exists(list)) File.Delete(list);
    }

    /// <summary>What is printed on a garment; on a PC without its file, what was when the mod was saved.</summary>
    private static async Task<List<GarmentSheet>> PrintsAsync(OwnGarment g) =>
        !g.InPlace && Outfits.Source(g.Id) == null ? g.Prints?.Where(p => File.Exists(p.Picture)).ToList() ?? new() : (await Outfits.MakeAsync(g, files: !g.InPlace)).Prints;

    private static string Local(string path) => path.Replace('/', Path.DirectorySeparatorChar);

    private static void CopyFile(string from, string to)
    {
        if (string.Equals(Path.GetFullPath(from), Path.GetFullPath(to), StringComparison.OrdinalIgnoreCase)) return;
        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
        File.Copy(from, to, true);
    }
}
