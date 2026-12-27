using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

// Same plan as garment-build. A saved plan points to the artist's files, never to a cached preview.
internal sealed record WatchMaps(string Atlas, string? Normal, string? Specular, string? Specular2);
internal sealed record AccessoryLayer(string? Source, int? Factor);
internal sealed record AccessoryOptions(Dictionary<string, AccessoryLayer>? Levels, bool Exact, string? Reference, bool BodySpace);
internal sealed record AccessoryPlan(string Source, string Replaces, WatchMaps? Watch, AccessoryOptions? AccessoryLod,
    double[]? Scale, double[]? Move, double Turn, int Colours = 4, string[]? Body = null, bool KeepPicture = false);
internal sealed record SlotSize(int Triangles, int Vertices);
internal sealed record AccessorySlot(string Model, int Room, Dictionary<string, SlotSize>? Levels = null, bool Specular2 = false)
{
    // Keep the complete model ID visible below the picker, including any side and variation.
    public string Label => Model.Replace("_mr1_", " ").Replace("_fr1_", " ").Replace('_', ' ');
}
internal sealed record LayerBudget(int Triangles, int TriangleCap, int Vertices, int VertexCap);
internal sealed record LayerFit(int Input, int TriangleCap, int UsedVertices, int VertexCap, int Retained, int Components, int Attempt, LayerBudget[] Buffers);
internal sealed record LayerResult(int Triangles, bool Manual, int Factor, int? ReferencePairs, LayerFit Fit);
internal sealed record AccessoryResult(string Folder, Dictionary<string, LayerResult> Levels, int Files, string[] Colours, int Prints);

internal static class Accessories
{
    public static readonly string[] Keys = ["hi0", "base0", "lo0", "base1"];
    public static readonly string[] Categories = ["Watches", "Chains & necklaces", "Pendants", "Rings", "Earrings & piercings", "Bracelets"];
    public static readonly JsonSerializerOptions Json = new(Outfits.Json) { WriteIndented = true, UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow };

    public static int Category(string name) => name.Split('_')[0] switch
    {
        var n when n.StartsWith("watch", StringComparison.Ordinal) => 0,
        var n when n.StartsWith("necklacependant", StringComparison.Ordinal) => 2,
        var n when n.StartsWith("necklace", StringComparison.Ordinal) => 1,
        var n when n.StartsWith("rings", StringComparison.Ordinal) => 3,
        var n when n.StartsWith("earrings", StringComparison.Ordinal) || n.StartsWith("piercings", StringComparison.Ordinal) => 4,
        var n when n.StartsWith("bracelet", StringComparison.Ordinal) => 5,
        _ => -1
    };

    public static async Task<(List<AccessorySlot> Slots, int Skipped)> SlotsAsync(string fit, int category)
    {
        var args = new List<string> { "garment-places", "--fit", fit };
        if (category == 0) args.Add("--watches");
        var data = await Outfits.RunAsync("Reading accessory slots", null, args.ToArray());
        var slots = new List<AccessorySlot>();
        int skipped = 0;
        if (category == 0)
        {
            foreach (var (name, slot) in data.AsObject())
            {
                if (slot?["levels"] is not JsonObject levels) { skipped++; continue; }
                slots.Add(new(name, 0, levels.Deserialize<Dictionary<string, SlotSize>>(Outfits.Json), slot["specular2"]!.GetValue<bool>()));
            }
        }
        else
        {
            foreach (var (name, count) in data["room"]!.AsObject())
                if (Category(name) == category) slots.Add(new(name, count!.GetValue<int>()));
        }
        return (slots.OrderBy(s => s.Model, StringComparer.Ordinal).ToList(), skipped);
    }

    public static async Task<AccessoryPlan> ReadAsync(string file)
    {
        var plan = JsonSerializer.Deserialize<AccessoryPlan>(await File.ReadAllTextAsync(file), Json)
            ?? throw new ToolException("Choose an accessory plan.");
        var root = Path.GetDirectoryName(file)!;
        string? Resolve(string? value) => string.IsNullOrWhiteSpace(value) ? null : Path.GetFullPath(value, root);
        var options = plan.AccessoryLod;
        if (string.IsNullOrWhiteSpace(plan.Replaces) || Category(plan.Replaces) < 0 ||
            (Category(plan.Replaces) == 0) != (plan.Watch != null) || plan.Source == null ||
            plan.Scale is { Length: not 3 } || plan.Move is { Length: not 3 } || plan.Colours is < 1 or > 8 ||
            plan.Scale?.Any(x => x <= 0) == true || (plan.Watch != null && (plan.Scale?.Any(x => x != 1) == true ||
            plan.Move?.Any(x => x != 0) == true || plan.Turn != 0 || plan.Body?.Length > 0 || plan.KeepPicture || options?.BodySpace == true)))
            throw new ToolException("This plan does not describe a supported accessory.");
        var layers = new Dictionary<string, AccessoryLayer>();
        foreach (var (key, layer) in options?.Levels ?? [])
        {
            if (!Keys.Contains(key) || layer == null || layer.Factor is < 1 or > 4) throw new ToolException($"Unsupported level or capacity for {key}.");
            layers[key] = layer with { Source = Resolve(layer.Source) };
        }
        return plan with
        {
            Source = Resolve(plan.Source) ?? throw new ToolException("The plan needs a source model."),
            Watch = plan.Watch is { } w ? new(Resolve(w.Atlas) ?? throw new ToolException("The watch needs an atlas."),
                Resolve(w.Normal), Resolve(w.Specular), Resolve(w.Specular2)) : null,
            AccessoryLod = new(layers, options?.Exact == true, Resolve(options?.Reference), options?.BodySpace == true)
        };
    }

    public static async Task<AccessoryResult> BuildAsync(AccessoryPlan plan, bool export)
    {
        var folder = Path.Combine(App.Settings.WorkFolder, "accessories", $"{DateTime.Now:yyyyMMdd-HHmmss}-{Guid.NewGuid():N}"[..25]);
        Directory.CreateDirectory(folder);
        var file = Path.Combine(folder, "plan.json");
        var levels = Path.Combine(folder, "levels");
        await File.WriteAllTextAsync(file, JsonSerializer.Serialize(plan, Json));
        var args = new List<string> { "garment-build", "--plan", file, "--preview", Path.Combine(folder, "source.glb"), "--lod-preview", levels };
        if (export) args.AddRange(["--out", Path.Combine(folder, "raw")]);
        if (export && plan.KeepPicture) args.AddRange(["--prints", Path.Combine(folder, "prints")]);
        var data = await Outfits.RunAsync("Building accessory levels", null, args.ToArray());
        var result = JsonSerializer.Deserialize<Dictionary<string, LayerResult>>(await File.ReadAllTextAsync(Path.Combine(levels, "levels.json")), Outfits.Json);
        if (result == null || result.Count == 0 || result.Keys.Any(k => Path.GetFileName(k) != k || !File.Exists(Path.Combine(levels, k + ".glb"))))
            throw new ToolException("The backend did not produce a complete set of levels.");
        int count = data["files"]!.AsArray().Count;
        if (export && count == 0) throw new ToolException("No native files were produced.");
        await File.WriteAllTextAsync(Path.Combine(folder, "result.json"), data.ToJsonString(Outfits.Json));
        return new(folder, result, count, data["colours"].Deserialize<string[]>(Outfits.Json) ?? [], data["prints"]?.AsArray().Count ?? 0);
    }
}
