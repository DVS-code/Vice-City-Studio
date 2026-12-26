using System.Text.Json;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>
/// A picture laid on a car: in one view of it (left, right, top, front, back) or on both sides or both ends at once.
/// <see cref="X"/> and <see cref="Y"/> place its middle across and down the car's box in that view, 0 to 1 (on the
/// sides X counts from the nose); <see cref="Size"/> is its width in metres. Cover stretches it over the whole box.
/// The backend's <c>livery-compose</c> and <c>livery-build</c> read these fields (backend/src/livery.rs, Layer).
/// </summary>
public sealed record LiveryLayer
{
    public string Id { get; init; } = Guid.NewGuid().ToString("N")[..12];
    public string File { get; init; } = "";
    /// <summary>The picture's own file name, as the user picked it (<see cref="File"/> is the mod's copy).</summary>
    public string Title { get; init; } = "";
    public string View { get; init; } = "sides";
    public bool Cover { get; init; }
    public bool Enabled { get; init; } = true;
    public bool Mirror { get; init; }
    public float Size { get; init; } = 1;
    public float X { get; init; } = 0.5f;
    public float Y { get; init; } = 0.5f;
    public float Turn { get; init; }
    public float Strength { get; init; } = 1;

    /// <summary>Of a picture painted on the template (<see cref="Whole"/>): where each view's paint is on it, in shares of its width and height.</summary>
    public float[][]? Sheet { get; init; }

    /// <summary>The view of a picture that is the whole layout, painted on the template.</summary>
    public const string Whole = "sheet";

    public static readonly (string Key, string Title)[] Views =
    {
        ("sides", "Both sides"), ("left", "Left side"), ("right", "Right side"), ("top", "Top"),
        ("front", "Front"), ("back", "Back"), ("ends", "Front and back"), (Whole, "Whole car (template)"),
    };

    [JsonIgnore]
    public string Name => Title.Length > 0 ? Title : System.IO.Path.GetFileName(File);

    [JsonIgnore]
    public string Where => $"{Views.FirstOrDefault(v => v.Key == View).Title ?? View}{(View == Whole ? "" : Cover ? ", covers it" : $", {Size:0.##} m wide")}{(Enabled ? "" : ", hidden")}";
}

/// <summary>
/// A car's livery in a mod: its picture layers, and the store texture its picture goes into once built (kept so a
/// rebuild reuses it). Saved as <c>liveries/&lt;vehicle&gt;.json</c>, or <c>&lt;vehicle&gt;@&lt;look&gt;.json</c> in the place of a shop livery,
/// with the pictures copied to <c>liveries/assets</c>.
/// </summary>
public sealed class LiveryProject
{
    public const int CurrentVersion = 2;
    public int Version { get; init; } = CurrentVersion;
    public string Vehicle { get; init; } = "";
    /// <summary>The shop livery it takes the place of (<see cref="ShopLivery.Look"/>); null: it is printed on every car of the model.</summary>
    public string? Look { get; init; }
    public List<LiveryLayer> Layers { get; init; } = new();
    /// <summary>The pictures go on the windows' glass too.</summary>
    public bool Windows { get; set; }
    /// <summary>The store texture the picture goes into (16 hex digits) and its store, once built.</summary>
    public string? Texture { get; set; }
    public string? Store { get; set; }
    /// <summary>The same of a shop livery's mask, which says where the picture shows.</summary>
    public string? Mask { get; set; }
    public string? MaskStore { get; set; }
    /// <summary>The look of the car's that shows it in the paint of a converted car's models, once built that way.</summary>
    public string? InPaint { get; set; }
    /// <summary>The files the last build wrote, relative to the mod's folder.</summary>
    public List<string> Built { get; set; } = new();

    public static string FileOf(string folder, string vehicle, string? look = null) => Path.Combine(folder, "liveries", $"{vehicle}{(look == null ? "" : "@" + look)}.json");

    public static async Task<LiveryProject> LoadAsync(string folder, string vehicle, string? look = null)
    {
        var file = FileOf(folder, vehicle, look);
        if (!File.Exists(file)) return new() { Vehicle = vehicle, Look = look };
        try
        {
            var project = JsonSerializer.Deserialize<LiveryProject>(await File.ReadAllTextAsync(file), Options) ?? new();
            if (project.Vehicle != vehicle || project.Look != look) return new() { Vehicle = vehicle, Look = look };
            if (project.Version < 2)
            {
                // version 1 was a draft (a material slot, no build): its pictures go on both sides, in the middle
                var layers = project.Layers.Select(l => l with { View = "sides", X = 0.5f, Y = 0.5f, Size = 1 }).ToList();
                return new() { Vehicle = vehicle, Layers = layers };
            }
            return project;
        }
        catch (JsonException ex)
        {
            App.Log($"livery: {file}: {ex.Message}");
            return new() { Vehicle = vehicle, Look = look };
        }
    }

    /// <summary>A layer's picture as a full path (saved ones are relative to the mod's folder).</summary>
    public static string PathOf(string folder, LiveryLayer layer) =>
        Path.IsPathFullyQualified(layer.File) ? layer.File : Path.GetFullPath(Path.Combine(folder, layer.File.Replace('/', Path.DirectorySeparatorChar)));

    public async Task SaveAsync(string folder)
    {
        var file = FileOf(folder, Vehicle, Look);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        var assets = Path.Combine(folder, "liveries", "assets");
        Directory.CreateDirectory(assets);
        var layers = new List<LiveryLayer>();
        foreach (var layer in Layers)
        {
            var full = PathOf(folder, layer);
            var target = Path.Combine(assets, layer.Id + Path.GetExtension(full));
            if (!Path.GetFullPath(full).Equals(Path.GetFullPath(target), StringComparison.OrdinalIgnoreCase) && File.Exists(full))
                File.Copy(full, target, overwrite: true);
            layers.Add(layer with { File = File.Exists(target) ? Path.GetRelativePath(folder, target).Replace('\\', '/') : layer.File });
        }
        Layers.Clear();
        Layers.AddRange(layers);
        // pictures of layers no longer in the livery
        var kept = layers.Select(l => Path.GetFileNameWithoutExtension(l.File)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        foreach (var old in Directory.EnumerateFiles(assets))
            if (!kept.Contains(Path.GetFileNameWithoutExtension(old)) && !InUseByOther(folder, old)) File.Delete(old);
        await File.WriteAllTextAsync(file, JsonSerializer.Serialize(this, Options));
    }

    /// <summary>Whether another livery in the mod uses this picture.</summary>
    private bool InUseByOther(string folder, string picture)
    {
        var name = Path.GetFileName(picture);
        var own = Path.GetFileName(FileOf(folder, Vehicle, Look));
        foreach (var other in Directory.EnumerateFiles(Path.Combine(folder, "liveries"), "*.json"))
        {
            if (Path.GetFileName(other).Equals(own, StringComparison.OrdinalIgnoreCase)) continue;
            try { if (File.ReadAllText(other).Contains(name, StringComparison.OrdinalIgnoreCase)) return true; }
            catch (IOException) { return true; }
        }
        return false;
    }

    /// <summary>Every livery of a mod's folder.</summary>
    public static IEnumerable<LiveryProject> AllIn(string folder)
    {
        var dir = Path.Combine(folder, "liveries");
        if (!Directory.Exists(dir)) yield break;
        foreach (var file in Directory.EnumerateFiles(dir, "*.json"))
        {
            LiveryProject? p = null;
            try { p = JsonSerializer.Deserialize<LiveryProject>(File.ReadAllText(file), Options); }
            catch (Exception ex) when (ex is JsonException or IOException) { }
            if (p != null) yield return p;
        }
    }

    private static readonly JsonSerializerOptions Options = new(JsonSerializerDefaults.Web) { WriteIndented = true };
}
