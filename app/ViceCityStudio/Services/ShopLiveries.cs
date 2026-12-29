using System.Globalization;
using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <summary>A livery the tuning shops sell for a car.</summary>
/// <param name="Look">what the car's data calls it (8 hex digits)</param>
/// <param name="Kind">the kind of part it is: <c>picture</c>, or <c>design</c> with colours of the buyer's choice</param>
/// <param name="Masks">its two masks: where its picture shows, by the kind of part</param>
/// <param name="Was">the values of its look a livery of one's own changes, as the game has them</param>
/// <param name="Tones">the colours of its 32 designs, in up to three tones (RRGGBB)</param>
public sealed record ShopLivery(string Part, string Look, string Kind, string? Name, bool Sold, string[] Masks, string Picture, Dictionary<string, string> Was, string?[][] Tones)
{
    /// <summary>Where a look's values are in the car's data.</summary>
    public static string At(string look) => $"B411FA7E[{look}]/";

    private const string All = "4294967295", None = "0000000000000000";
    /// <summary>The game's mask of a livery without one.</summary>
    private const string Plain = "790e7ae74f998cd9";

    /// <summary>
    /// Whether a picture of one's own shows in its place. Stripes and other designs without a picture of theirs stay without one
    /// (Twin Stripe on the '90 Elegy, tried on 2026-12-24).
    /// </summary>
    public bool TakesPicture => Kind == "design" ? Picture != None : Masks[0] != None && Masks[0] != Plain;

    /// <summary>
    /// The changes that make it show <paramref name="picture"/> where <paramref name="mask"/> has it, and the car's paint elsewhere:
    /// every design of the mask is the paint and takes the picture (tried in the game on 2026-12-24, KNOWLEDGE.md).
    /// </summary>
    public IEnumerable<(string At, (string Was, string Now) Value)> With(string picture, string mask)
    {
        bool design = Kind == "design";
        var now = new (string Member, string Value)[]
        {
            ("4363C5D0", design ? None : Bytes(mask)), ("8AA8268C", design ? Bytes(mask) : None), ("5985B36D", Bytes(picture)),
            ("3B97F9DA", All), ("0CA3D8DD", All), ("825BDF52", "0"), ("75C34D79", "0"), ("C8972740", "0"),
        };
        foreach (var (member, value) in now)
            if (Was.TryGetValue(member, out var was) && was != value) yield return (At(Look) + member, (was, value));
    }

    /// <summary>A texture's key as its bytes are in the data.</summary>
    private static string Bytes(string key) => Convert.ToHexString(BitConverter.GetBytes(ulong.Parse(key, NumberStyles.HexNumber, CultureInfo.InvariantCulture))).ToLowerInvariant();
}

/// <summary>The liveries with a picture that the game's tuning shops sell for each car (vicerpf <c>liveries</c>), by the names the shops show.</summary>
public static class ShopLiveries
{
    public static string EntryOf(string vehicle) => $"packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/{vehicle}/vehicleinfostr.zmt";

    private sealed record Listed(List<ShopLivery> Liveries);

    /// <summary>Those of one car that the shops sell and that take a picture.</summary>
    public static async Task<List<ShopLivery>> OfAsync(string vehicle) => (await SoldAsync(vehicle)).Where(l => l.TakesPicture).ToList();

    /// <summary>Those of one car that the shops sell, by name.</summary>
    public static async Task<List<ShopLivery>> SoldAsync(string vehicle) =>
        (await AllAsync(vehicle)).Where(l => l.Sold && l.Name != null).DistinctBy(l => l.Look).OrderBy(l => l.Name, StringComparer.CurrentCultureIgnoreCase).ToList();

    /// <summary>All of one car, read again when the game or vicerpf is newer.</summary>
    public static async Task<List<ShopLivery>> AllAsync(string vehicle)
    {
        var game = App.Settings.GameFolder;
        var file = Path.Combine(App.Settings.WorkFolder, "liveries", "shop", $"{vehicle}.json");
        var newest = new[] { Path.Combine(game, "packs.rpf"), Path.Combine(game, "data.rpf"), ToolRunner.ToolPath(Vicerpf.Exe) }.Max(File.GetLastWriteTimeUtc);
        if (!File.Exists(file) || File.GetLastWriteTimeUtc(file) < newest)
        {
            // of its own: the same car can be opened again before the first read is done
            var part = $"{file}.{Guid.NewGuid():N}.part";
            var result = await Vicerpf.LiveriesAsync(game, vehicle, part);
            if (!result.Ok || !File.Exists(part)) throw new ToolException($"The shops' liveries could not be read.\n{result.Combined}");
            File.Move(part, file, true);
        }
        return JsonSerializer.Deserialize<Listed>(await File.ReadAllBytesAsync(file), new JsonSerializerOptions(JsonSerializerDefaults.Web))?.Liveries ?? new();
    }
}
