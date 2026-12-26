namespace GTA6TechStudio.Services;

/// <summary>
/// A surface a part can have: what its paint, metal or cloth is made of in the game. The vehicles' own surfaces are numbers
/// in their vertex colours (KNOWLEDGE.md "Surfaces of the vehicles"); each detail level of the vehicle takes the first of
/// <paramref name="Ids"/> it has.
/// </summary>
/// <param name="Key">as the converter calls it (car_convert.rs <c>FINISHES</c>)</param>
/// <param name="Name">as the app calls it</param>
/// <param name="Colour">near what it looks like in the game, as RRGGBB</param>
public sealed record PartFinish(string Key, string Name, int Colour, params string[] Ids)
{
    /// <summary>What is kept in a part and given to the backend.</summary>
    public string Value { get; } = "#" + string.Join(',', Ids);
}

/// <summary>The finishes there are for the parts of vehicles and converted cars, in one place for every page.</summary>
public static class PartFinishes
{
    // Most end in the plastics every vehicle has; the rest are made where the vehicle has none. 2e to 37 follow the colour of the vehicle's
    // own trim (a stock Zion's is tan), which a converted car's cabin must not: its leather, cloth and carpet are the black ones no trim reaches.
    // The metals and the engine's paint are those that stay whole: 13 and a8 flake to bare white and 0f, 11 and 17 turn blotchy in a worn
    // colour scheme, which the game picks at random (KNOWLEDGE.md "Which surfaces wear").
    public static readonly PartFinish[] All =
    {
        new("paint", "Body paint", 0xBF1F1A, "00"),
        new("plastic", "Black plastic", 0x171717, "07", "09", "0a"),
        new("softtrim", "Soft plastic", 0x242426, "2d", "2c"),
        new("metal", "Metal", 0x8F9196, "5b", "a6", "27"),
        new("chrome", "Chrome", 0xCDD1D6, "0b", "39", "0c"),
        new("darkmetal", "Dark metal", 0x3A3B3E, "1f", "18", "10"),
        new("enginemetal", "Engine metal", 0x7C7E82, "10", "16", "98"),
        new("enginepaint", "Engine paint", 0x1E1F22, "a7"),
        new("rubber", "Rubber", 0x0D0D0D, "1e", "09", "07"),
        new("leather", "Leather", 0x1E1D1C, "2d", "b6"),
        new("fabric", "Fabric", 0x1C1C1E, "25"),
        new("carpet", "Carpet", 0x161617, "25", "50"),
        new("trimleather", "Leather in the vehicle's trim colour", 0x8C7558, "2e", "2f", "30", "37", "2d"),
        new("trimcarpet", "Carpet in the vehicle's trim colour", 0x6E5C46, "31", "32", "33", "34", "2d"),
        new("copper", "Copper", 0x8A5638, "1d"),
        new("cabin", "Leather in the car's own colour", 0x8C7558, "2f")
    };

    /// <summary>What finishes were when a mod was saved by an earlier version: the same parts get today's.</summary>
    private static readonly Dictionary<string, string> Earlier = new()
    {
        ["#2e,2f,30,37,2d,2c,09"] = "leather",
        ["#36,34,31,2e,2d,09"] = "fabric",
        ["#31,32,33,34,2d,09"] = "carpet",
        ["#2d,2c,28,29,09,07,0a"] = "softtrim",
        // until 0.6.9
        ["#17,0f,1f,11,09,07"] = "metal",
        ["#0b,11,39,0c,17,0f"] = "chrome",
        ["#1f,18,10,17,0f,09"] = "darkmetal",
        ["#98,16,10,0f,17,1f,09"] = "enginemetal",
        ["#13,a8,0a,09,07"] = "enginepaint",
        // one number, before 0.6.1
        ["#17"] = "metal",
        ["#98"] = "enginemetal",
        ["#13"] = "enginepaint"
    };

    private static readonly Dictionary<string, PartFinish> ByKey = All.ToDictionary(f => f.Key, StringComparer.OrdinalIgnoreCase);

    /// <summary>The finish the converter gave a part; plastic for one this version doesn't know.</summary>
    public static PartFinish Named(string key) => ByKey.GetValueOrDefault(key) ?? ByKey["plastic"];

    /// <summary>The finish a part has (<see cref="PartFinish.Value"/>, or one number as mods saved before 0.6.1 have it); null when it isn't one of these.</summary>
    public static PartFinish? Of(string? value)
    {
        if (value is not ['#', ..]) return null;
        if (Earlier.TryGetValue(value, out var key)) return ByKey[key];
        return All.FirstOrDefault(f => f.Value == value) ?? All.FirstOrDefault(f => f.Ids[0] == value[1..]) ?? All.FirstOrDefault(f => f.Ids.Contains(value[1..]));
    }

    /// <summary>Whether a vehicle has a surface of its own for a finish, not only the plastic it falls back on.</summary>
    public static bool Has(PartFinish finish, IReadOnlyDictionary<string, int> surfaces) =>
        !finish.Ids.Contains("07") && !finish.Ids.Contains("09") && !finish.Ids.Contains("0a") || finish.Ids.TakeWhile(id => finish.Key is "plastic" || id is not ("07" or "09" or "0a")).Any(surfaces.ContainsKey);
}
