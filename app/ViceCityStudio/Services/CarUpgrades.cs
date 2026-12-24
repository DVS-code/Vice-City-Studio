using System.Text.Json;
using System.Text.Json.Serialization;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>A model that is on a vehicle as an upgrade, as the Part Editor draws it (backend/src/fitted.rs, Add).</summary>
/// <param name="Glb">the file it is in, and <paramref name="Pieces"/> the meshes of it that are meant; none: all of them</param>
/// <param name="Matrix">from its own place to the one on the car</param>
/// <param name="Colour">one colour (linear, with alpha) in place of its materials, or null</param>
public sealed record FittedModel(
    [property: JsonPropertyName("name")] string Name, [property: JsonPropertyName("glb")] string Glb, [property: JsonPropertyName("pieces")] IReadOnlyList<string> Pieces,
    [property: JsonPropertyName("matrix")] float[] Matrix, [property: JsonPropertyName("colour")] float[]? Colour);

/// <summary>The upgrades a vehicle has on.</summary>
/// <param name="Worn">what each slot has on: an option's model, or an upgrade of a converted car that is in none</param>
/// <param name="Hide">the bones (joaat) that nothing is drawn on</param>
/// <param name="Paint">the colour (linear) the models have where they have the car's paint: in another paint they are in that too</param>
public sealed record FittedUpgrades(
    [property: JsonPropertyName("worn")] Dictionary<uint, string> Worn, [property: JsonPropertyName("hide")] uint[] Hide,
    [property: JsonPropertyName("add")] List<FittedModel> Add, [property: JsonPropertyName("paint")] float[]? Paint)
{
    /// <summary>The plan for gta6ts-core vehicle-dress.</summary>
    public string Plan() => JsonSerializer.Serialize(this);

    /// <summary>The same as long as the car looks the same with them.</summary>
    public string Key() => CarWheels.KeyOf(Plan() + string.Join("|", Add.Select(a => a.Glb).Distinct().Select(f => File.GetLastWriteTimeUtc(f).Ticks)));
}

/// <summary>
/// The upgrades the vehicle tools show on a car: those the Part Editor's Upgrades tab has put on it. They are kept for each car while the app runs, and
/// for a saved converted car beside the work files, until it is seen without them.
/// </summary>
public static class CarUpgrades
{
    private static readonly Dictionary<string, FittedUpgrades?> Known = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The Part Editor reading the models of what was just put on: it tells what is on once they are read.</summary>
    public static Task Reading { get; set; } = Task.CompletedTask;

    private static string NameOf(string vehicle, string? folder) => folder == null ? vehicle : $"{vehicle}@{Path.GetFileName(folder.TrimEnd('\\', '/'))}";
    private static string FileOf(string name) => Path.Combine(App.Settings.WorkFolder, "vehicles", "fitted", name + ".json");

    /// <summary>Takes down what a car has on.</summary>
    /// <param name="folder">a converted car's mod; null: the game's own vehicle</param>
    /// <param name="saved">the car is as its mod has it: it has this on the next time the app runs too</param>
    public static void Put(string vehicle, string? folder, FittedUpgrades? on, bool saved)
    {
        var name = NameOf(vehicle, folder);
        Known[name] = on;
        if (folder == null || !saved) return;
        var file = FileOf(name);
        try
        {
            if (on == null) { if (File.Exists(file)) File.Delete(file); }
            else
            {
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                File.WriteAllText(file, on.Plan());
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"upgrades on {name}: {ex.Message}"); }
    }

    /// <summary>What a car has on as far as it is known now, or null.</summary>
    public static FittedUpgrades? On(string vehicle, string? folder)
    {
        var name = NameOf(vehicle, folder);
        if (Known.TryGetValue(name, out var on)) return on;
        if (folder == null || !File.Exists(FileOf(name))) return null;
        try { on = JsonSerializer.Deserialize<FittedUpgrades>(File.ReadAllText(FileOf(name))); }
        catch (Exception ex) when (ex is IOException or JsonException) { App.Log($"upgrades on {name}: {ex.Message}"); }
        return Known[name] = on;
    }

    /// <summary>What <paramref name="vehicle"/>, or the converted car <paramref name="car"/> on it, is shown with; null: as it is.</summary>
    public static async Task<FittedUpgrades?> OfAsync(VehicleInfo vehicle, SavedPartsMod? car)
    {
        try { await Reading; }
        catch (Exception ex) { App.Log($"upgrades on {vehicle.Name}: {ex.Message}"); }
        // a model that is gone (the work folder was emptied) comes back when the Part Editor opens the car
        return On(vehicle.Name, car?.Folder) is { } on && on.Add.All(a => File.Exists(a.Glb)) ? on : null;
    }
}

/// <summary>How the vehicle tools show a car: its wheels as they were changed, and the upgrades it has on.</summary>
public sealed record CarLook(ShownWheels? Wheels, FittedUpgrades? Upgrades)
{
    /// <summary>The same as long as it looks the same.</summary>
    public string Key { get; } = $"{Wheels?.Key}~{Upgrades?.Key()}";

    public static async Task<CarLook> OfAsync(VehicleInfo vehicle, SavedPartsMod? car) =>
        new(await CarWheels.OfAsync(vehicle, car), await CarUpgrades.OfAsync(vehicle, car));
}
