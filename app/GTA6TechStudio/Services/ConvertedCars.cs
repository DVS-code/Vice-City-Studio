using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>
/// Which model the vehicle tools show of a vehicle: a converted car saved on it in the Part Editor, or the game's own.
/// The newest conversion is taken until the user picks; what they pick in one tool holds in the others.
/// </summary>
public static class ConvertedCars
{
    private static readonly Dictionary<string, string> Picked = new(StringComparer.OrdinalIgnoreCase);   // vehicle -> the mod's folder, "" for the game's own

    /// <summary>The vehicle last opened in one of the vehicle tools (its game name): another one opens with it.</summary>
    public static string? Vehicle { get; set; }

    /// <summary>The vehicle a converted car is on in the Part Editor that was not saved yet, or null.</summary>
    public static string? Unsaved { get; set; }

    /// <summary>The conversions saved on a vehicle, the newest first.</summary>
    public static Task<List<SavedPartsMod>> OfAsync(VehicleInfo vehicle) =>
        Task.Run(() => SavedPartsMods.Conversions().Where(c => c.Vehicle == vehicle.Name && vehicle.Models.Count > 0 && c.FileOf(vehicle.Models[0]) != null).ToList());

    /// <summary>The one of <paramref name="cars"/> to show, or null for the game's own model.</summary>
    public static SavedPartsMod? Shown(string vehicle, IReadOnlyList<SavedPartsMod> cars) =>
        !Picked.TryGetValue(vehicle, out var folder) ? cars.FirstOrDefault() : folder.Length == 0 ? null : cars.FirstOrDefault(c => c.Folder == folder) ?? cars.FirstOrDefault();

    public static void Pick(string vehicle, SavedPartsMod? car) => Picked[vehicle] = car?.Folder ?? "";

    /// <summary>A conversion just saved is the one to show.</summary>
    public static void Pick(string vehicle, string folder) => Picked[vehicle] = folder;
}
