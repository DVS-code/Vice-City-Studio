using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>A piece of a vehicle's model: what moves with one bone. Bounds in metres, front towards -z.</summary>
public sealed class ScenePiece
{
    public string Name { get; set; } = "";
    public bool Wheel { get; set; }
    public int Triangles { get; set; }
    public float[] Min { get; set; } = new float[3];
    public float[] Max { get; set; } = new float[3];
    /// <summary>The piece it hangs on (a window on its door).</summary>
    public string? On { get; set; }
}

/// <summary>Where an add-on model (by name64) goes on its vehicle.</summary>
public sealed class SceneAttach
{
    public string Model { get; set; } = "";
    public string? Bone { get; set; }
    public float[] Place { get; set; } = new float[16];
}

/// <summary>A vehicle as a glTF with a mesh a piece.</summary>
public sealed class VehicleScene
{
    public string Glb { get; set; } = "";
    public List<ScenePiece> Pieces { get; set; } = new();
    public List<SceneAttach> Attach { get; set; } = new();
    /// <summary>The finishes its surfaces have (hex ids) and how common each is.</summary>
    public Dictionary<string, int> Surfaces { get; set; } = new();
}

/// <summary>A game car a model could go on; <see cref="Off"/> 0: the same shape.</summary>
public sealed record Donor(string Name, float Off, float Wheelbase, float Track, float Length);

/// <summary>A part of a converted car: a glTF, the finish it should have and the piece it opens with.</summary>
public sealed record SplitPart(string Name, string File, string Finish, string? On, int Triangles);

/// <summary>
/// The game's vehicles as whole models: vicerpf converts the main model with its rims and tyres, gta6ts-core lists
/// the vehicles and their paints and makes the result fit to look at (vehicle-finish).
/// </summary>
public static class Vehicles
{
    internal const string Core = "gta6ts-core.exe";
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };
    private static AppSettings S => App.Settings;

    private static Task<List<VehicleInfo>>? _all;

    /// <summary>The list, read once; <paramref name="again"/> reads it anew.</summary>
    public static Task<List<VehicleInfo>> AllAsync(bool again = false)
    {
        if (again || _all == null || _all.IsFaulted || _all is { IsCompletedSuccessfully: true, Result.Count: 0 }) _all = ListAsync();
        return _all;
    }

    private static async Task<List<VehicleInfo>> ListAsync()
    {
        var labels = Task.Run(LoadLabels);
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "vehicles", "--game", S.GameFolder }), "Listing vehicles");
        var list = node["vehicles"].Deserialize<List<VehicleInfo>>(Json) ?? new();
        var names = await labels;
        foreach (var v in list) v.Display = names.GetValueOrDefault(Joaat(v.Name));
        // "'55 Stanier" is under S, beside the other Staniers.
        return list.OrderBy(v => v.Title.Length > 4 && v.Title[0] == '\'' && v.Title[3] == ' ' ? v.Title[4..] : v.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
    }

    /// <summary>The paints of the vehicle's versions in the game, linear RRGGBB, the first one first.</summary>
    public static async Task<List<string>> PaintsAsync(string name)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "vehicle-paints", "--game", S.GameFolder, name }), $"Reading the paints of {name}");
        return node["paints"].Deserialize<List<string>>(Json) ?? new();
    }

    /// <summary>
    /// The whole vehicle as one GLB: the model <paramref name="entry"/> with its wheels, in <paramref name="paint"/>
    /// (linear RRGGBB; null for the game's first).
    /// </summary>
    public static async Task<string> GlbAsync(VehicleInfo vehicle, string entry, string? paint)
    {
        var raw = await ConvertAsync(entry);
        var output = Path.Combine(S.WorkFolder, "vehicles", "whole", $"{Path.GetFileNameWithoutExtension(entry)}.glb");
        var args = new List<string> { "vehicle-finish", "--game", S.GameFolder, raw, "--entry", entry, "--out", output };
        if (paint != null) args.AddRange(new[] { "--paint", paint });
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Assembling {vehicle.Name}");
        return output;
    }

    /// <summary>The vehicle's most detailed model in pieces, kept in the work folder.</summary>
    public static async Task<VehicleScene> SceneAsync(VehicleInfo vehicle, string? paint = null)
    {
        var entry = vehicle.Models.First();
        var glb = Path.Combine(S.WorkFolder, "vehicles", "pieces", $"{vehicle.Name}{(paint == null ? "" : "-" + paint)}.glb");
        var report = glb + ".json";
        var newest = new[] { Path.Combine(S.GameFolder, entry.Split('/')[0]), ToolRunner.ToolPath(Core) }.Max(File.GetLastWriteTimeUtc);
        if (!File.Exists(glb) || !File.Exists(report) || File.GetLastWriteTimeUtc(report) < newest)
        {
            var whole = await GlbAsync(vehicle, entry, paint);
            var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core,
                new[] { "part-scene", "--game", S.GameFolder, whole, "--entry", entry, "--vehicle", vehicle.Name, "--out", glb }), $"Reading the parts of {vehicle.Name}");
            await File.WriteAllTextAsync(report, node.ToJsonString());
        }
        var scene = JsonSerializer.Deserialize<VehicleScene>(await File.ReadAllTextAsync(report), Json)!;
        scene.Glb = glb;
        return scene;
    }

    /// <summary>A model file as the backend reads it for a part, as a glTF to look at.</summary>
    public static async Task<string> FilePartAsync(string file)
    {
        var glb = Path.Combine(S.WorkFolder, "parts", "seen", $"{Path.GetFileNameWithoutExtension(file)}-{Joaat(file):x8}.glb");
        if (File.Exists(glb) && File.GetLastWriteTimeUtc(glb) > File.GetLastWriteTimeUtc(file)) return glb;
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "part-source", "--game", S.GameFolder, file, "--out", glb }), $"Opening {Path.GetFileName(file)}");
        return glb;
    }

    /// <summary>The game's cars, the ones shaped most like the model first.</summary>
    public static async Task<List<Donor>> DonorsAsync(string model)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "car-donors", model, "--game", S.GameFolder }), "Comparing the cars");
        return node["donors"].Deserialize<List<Donor>>(Json) ?? new();
    }

    /// <summary>Fits a car model onto a vehicle and sorts it into parts, kept as <paramref name="name"/> in the work folder.</summary>
    /// <param name="finishes">The user's finish per material name ("none" leaves one out), in place of the converter's.</param>
    public static async Task<List<SplitPart>> SplitAsync(string model, VehicleInfo donor, string fit, int turns, string name, IReadOnlyDictionary<string, string>? finishes = null)
    {
        var entry = donor.Models[0];
        var args = new List<string>
        {
            "car-split", model, "--game", S.GameFolder, "--entry", entry, "--donor-glb", await ConvertAsync(entry), "--fit", fit,
            "--out", Path.Combine(S.WorkFolder, "parts", "cars", $"{name}-on-{donor.Name}-{fit}{turns}")
        };
        if (turns > 0) args.AddRange(new[] { "--yaw", turns.ToString() });
        if (finishes is { Count: > 0 }) args.AddRange(new[] { "--finishes", JsonSerializer.Serialize(finishes) });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Fitting {Path.GetFileName(model)}");
        return node["parts"].Deserialize<List<SplitPart>>(Json) ?? new();
    }

    /// <summary>
    /// Each material of a car model, as the converter takes it: its triangles, the finish it gets on the game car, the
    /// one it guessed, and whether it is a wheel's (the game car keeps its own wheels). Also the finishes there are.
    /// </summary>
    public static async Task<(List<CarMaterial> Materials, List<string> Finishes, List<string> Warnings)> MaterialsAsync(string model, int turns)
    {
        var args = new List<string> { "car-materials", model };
        if (turns > 0) args.AddRange(new[] { "--yaw", turns.ToString() });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Reading the materials of {Path.GetFileName(model)}");
        return (node["materials"].Deserialize<List<CarMaterial>>(Json) ?? new(), node["finishes"].Deserialize<List<string>>(Json) ?? new(),
            node["warnings"].Deserialize<List<string>>(Json) ?? new());
    }

    /// <summary>Writes the models of a part plan (see <see cref="PartProject.Plan"/>) into a mod's folder. Returns what could not be done.</summary>
    public static async Task<List<string>> BuildPartsAsync(JsonObject plan, string folder)
    {
        var file = Path.Combine(S.WorkFolder, "parts", "plan.json");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "part-build", "--game", S.GameFolder, "--plan", file, "--out", folder }), "Building the parts");
        return (node["entries"] as JsonArray ?? new()).SelectMany(e => (e?["notes"] as JsonArray ?? new())
            .Select(n => $"{Path.GetFileName((string?)e!["entry"])}: {(string?)n}")).ToList();
    }

    /// <summary>What is wrong with <paramref name="name"/> as the model name of an add-on car copied from
    /// <paramref name="donor"/> (vicerpf <c>mod addon</c> has the same rules), or null. The name is written over the
    /// donor's in its vehicleinfo, so it can't be longer.</summary>
    public static string? AddOnProblem(string name, string donor)
    {
        if (name.Length == 0) return "Give the new car a model name: you spawn it by that name.";
        if (!System.Text.RegularExpressions.Regex.IsMatch(name, "^[a-z][a-z0-9_]*$")) return "Use lower-case letters, digits and _, starting with a letter.";
        if (name.Length > donor.Length) return $"At most {donor.Length} letters, as many as the {donor}'s model name has.";
        if (name.EndsWith("_hi") || name.EndsWith("_mid")) return "_hi and _mid are the endings of a model's other details.";
        if (name == donor) return $"That is the {donor}'s own name.";
        return null;
    }

    /// <summary>Makes a built mod (<see cref="BuildPartsAsync"/>'s folder) a new car named <paramref name="name"/> in
    /// place of a change to <paramref name="donor"/>: its built models of the donor become the new car's, which vicerpf
    /// <c>mod addon</c> writes with the donor's data copied under the new name (KNOWLEDGE.md, "Add-on cars").</summary>
    public static async Task MakeAddOnAsync(string folder, string donor, string name)
    {
        if (AddOnProblem(name, donor) is { } problem) throw new ToolException(problem);
        var models = Path.Combine(S.WorkFolder, "parts", "addon-models");
        if (Directory.Exists(models)) Directory.Delete(models, true);
        Directory.CreateDirectory(models);
        // the donor's models and add-on parts (bonnets, spoilers: <donor>_<part>) that the build changed or hid become the
        // new car's, so the donor's own stay as they are
        var own = new[] { donor, donor + "_mid", donor + "_hi" };
        foreach (var f in Directory.EnumerateFiles(folder, "*.zft", SearchOption.AllDirectories).ToList())
        {
            var stem = Path.GetFileNameWithoutExtension(f);
            if (own.Contains(stem, StringComparer.OrdinalIgnoreCase) || stem.StartsWith(donor + "_", StringComparison.OrdinalIgnoreCase))
                File.Move(f, Path.Combine(models, Path.GetFileName(f).ToLowerInvariant()));
        }
        var result = await Vicerpf.ModAddonAsync(folder, donor, name, models);
        if (result.ExitCode != 0) throw new ToolException($"The new car could not be made.\n{result.Combined}");
        Directory.Delete(models, true);
    }

    /// <summary>name64 of each name, as a scene's <see cref="SceneAttach.Model"/> has them.</summary>
    public static async Task<Dictionary<string, string>> HashesAsync(IReadOnlyList<string> names)
    {
        if (names.Count == 0) return new();
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, names.Prepend("name-hash")), "Looking the parts up");
        return names.Zip(node["hashes"].Deserialize<List<string>>() ?? new()).GroupBy(p => p.First).ToDictionary(g => g.Key, g => g.First().Second);
    }

    /// <summary>vicerpf's glTF of one entry, kept in the work folder until the game's archive is newer.</summary>
    public static async Task<string> ConvertAsync(string entry)
    {
        var folder = Path.Combine(S.WorkFolder, "vehicles", "models");
        var glb = Path.Combine(folder, Backend.NormalizePath(entry)) + ".glb";
        var archive = Path.Combine(S.GameFolder, entry.Split('/')[0]);
        if (File.Exists(glb) && File.GetLastWriteTimeUtc(glb) > File.GetLastWriteTimeUtc(archive)) return glb;
        if (File.Exists(glb)) File.Delete(glb);
        var result = await Vicerpf.ConvertAsync(entry, folder);
        if (!File.Exists(glb)) throw new ToolException($"{entry} could not be converted.\n{result.Combined}");
        return glb;
    }

    /// <summary>In-game names by the joaat of the model's name, from the save tool's vehicle data (Save Garage's, see its notice).</summary>
    private static Dictionary<uint, string> LoadLabels()
    {
        var names = new Dictionary<uint, string>();
        try
        {
            var path = Path.Combine(ToolRunner.ToolsFolder, "savetool", "gta6save", "data", "vehicles.json");
            var root = JsonNode.Parse(File.ReadAllText(path));
            foreach (var key in new[] { "models", "unavailable" })
                foreach (var m in root?[key] as JsonArray ?? new JsonArray())
                    if (m?["model"] is JsonNode hash && m["label"] is JsonNode label)
                        names.TryAdd((uint)hash.GetValue<long>(), label.GetValue<string>());
        }
        catch (Exception ex)
        {
            App.Log($"vehicles: names not read: {ex.Message}");   // the list then shows the model names
        }
        return names;
    }

    public static uint Joaat(string text)
    {
        uint h = 0;
        foreach (byte c in Encoding.UTF8.GetBytes(text.ToLowerInvariant()))
        {
            h += c;
            h += h << 10;
            h ^= h >> 6;
        }
        h += h << 3;
        h ^= h >> 11;
        return h + (h << 15);
    }
}

/// <summary>A material of a car model to convert (gta6ts-core car-materials).</summary>
public sealed record CarMaterial(string Name, int Parts, int Triangles, string Finish, string Guess, bool Wheel, float[]? Colour);
