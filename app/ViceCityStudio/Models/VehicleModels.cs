using System.Text.Json.Serialization;

namespace GTA6TechStudio.Models;

/// <summary>A vehicle of the game (gta6ts-core vehicles): its models by detail and its add-on parts, as entry paths.</summary>
public sealed class VehicleInfo
{
    public string Name { get; set; } = "";
    public string Class { get; set; } = "";
    public string? High { get; set; }
    public string? Medium { get; set; }
    public string? Low { get; set; }
    public List<string> Parts { get; set; } = new();
    /// <summary>The same that are plain models (an air filter, badges): another body goes without them.</summary>
    public List<string> Loose { get; set; } = new();

    /// <summary>Its models, the most detailed first.</summary>
    [JsonIgnore]
    public IReadOnlyList<string> Models => new[] { High, Medium, Low }.OfType<string>().ToList();

    /// <summary>The name the game shows.</summary>
    [JsonIgnore]
    public string? Display { get; set; }

    [JsonIgnore]
    public string Title => Display ?? Name;

    [JsonIgnore]
    public string Subtitle => $"{Name} · {ClassLabel}";

    /// <summary>In the archives the Car Converter takes donors from.</summary>
    [JsonIgnore]
    public bool IsCar => Class.StartsWith("cars_") || Class is "vans" or "police" or "security" or "bus" or "trucks";

    /// <summary>cars_sport-classic: "Sport classic".</summary>
    [JsonIgnore]
    public string ClassLabel
    {
        get
        {
            string text = Class switch
            {
                "flyers" => "aircraft",
                "bicycles-scooters-mobility" => "bicycles and scooters",
                "no_category" => "other",
                _ when Class.StartsWith("cars_") => Class[5..],
                _ when Class.StartsWith("boats_") => "boat, " + Class[6..],
                _ => Class
            };
            text = text.Replace('-', ' ').Replace('_', ' ');
            return text.Length == 0 ? "" : char.ToUpperInvariant(text[0]) + text[1..];
        }
    }

    /// <summary>The filter group this vehicle is in (the Vehicle Browser's list has the same texts).</summary>
    [JsonIgnore]
    public string Group => Class switch
    {
        _ when Class.StartsWith("cars_") => "Cars",
        _ when Class.StartsWith("boats_") => "Boats",
        "motorbikes" or "quads" or "bicycles-scooters-mobility" => "Bikes and quads",
        "flyers" => "Aircraft",
        "vans" or "trucks" or "bus" or "trailers" => "Vans, trucks, buses, trailers",
        "police" or "ambulance" or "fire" or "military" or "security" or "coastguard" => "Emergency and military",
        _ => "Other"
    };

    [JsonIgnore]
    public string Glyph => Group switch
    {
        "Boats" => "",
        "Aircraft" => "",
        "Vans, trucks, buses, trailers" => "",
        _ => ""
    };
}

/// <summary>An add-on part of a vehicle: <c>thrax_bonnet_01_hi.zft</c> is thrax's "bonnet 01".</summary>
public sealed class VehiclePart
{
    public string Entry { get; init; } = "";
    public string Label { get; init; } = "";

    /// <summary>".../thrax_bonnet_01_hi.zft" of thrax: "bonnet 01".</summary>
    public static string LabelOf(VehicleInfo vehicle, string entry)
    {
        var name = Stem(entry);
        return name.Length > vehicle.Name.Length ? name[(vehicle.Name.Length + 1)..].Replace('_', ' ') : name;
    }

    /// <summary>The model's name without its detail ending.</summary>
    public static string Stem(string entry)
    {
        var name = Path.GetFileNameWithoutExtension(entry);
        foreach (var end in new[] { "_hi", "_mid" })
            if (name.EndsWith(end)) return name[..^end.Length];
        return name;
    }
}
