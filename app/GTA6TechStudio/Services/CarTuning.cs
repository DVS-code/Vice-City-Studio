using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <param name="Torque">N·m (as the game's peak torque is read)</param>
public sealed record DynoPoint(float Rpm, float Horsepower, float Torque);

/// <summary>
/// One tune of a vehicle: what is changed from the game's handling (<see cref="Handling"/>). The torque is a share of the game's peak torque, so a
/// tune made before a game update follows the new number. Upgrades are only for the dyno: the game's own shop fits them.
/// </summary>
public sealed record TuneDraft
{
    /// <summary>× the game's peak torque.</summary>
    public float TorqueScale { get; init; } = 1;
    public float FinalDrive { get; init; }
    /// <summary>The forward gears, first gear first.</summary>
    public float[] Ratios { get; init; } = Array.Empty<float>();
    /// <summary>The level (0: the first) of each kind of upgrade put on, by <see cref="UpgradeSlot.Kind"/>.</summary>
    public Dictionary<string, int> Upgrades { get; init; } = new();

    /// <summary>A draft of the numbers the mod has now.</summary>
    public static TuneDraft Of(VehicleHandling h) => new()
    {
        TorqueScale = h.Game.PeakTorque > 0 ? h.Values.PeakTorque / h.Game.PeakTorque : 1,
        FinalDrive = h.Values.FinalDrive,
        Ratios = h.Values.Ratios.ToArray()
    };

    /// <summary>Made for this vehicle's gearbox (an old slot, or another vehicle's, isn't).</summary>
    public bool Fits(VehicleHandling h) => FinalDrive > 0 && Ratios.Length == h.Game.Ratios.Length;

    /// <summary>The handling this draft writes: the game's curve, the torque and the gearing changed.</summary>
    public HandlingValues Values(VehicleHandling h) => h.Values with
    {
        PeakTorque = MathF.Round(h.Game.PeakTorque * TorqueScale, 1),
        FinalDrive = MathF.Round(FinalDrive, 3),
        Ratios = Ratios.Select(r => MathF.Round(r, 3)).ToArray()
    };

    public bool SameAs(TuneDraft o) => TorqueScale == o.TorqueScale && FinalDrive == o.FinalDrive && Ratios.SequenceEqual(o.Ratios)
        && Upgrades.Count == o.Upgrades.Count && Upgrades.All(u => o.Upgrades.TryGetValue(u.Key, out var l) && l == u.Value);
}

public sealed record TuneSlot(string Name, TuneDraft Draft, List<DynoPoint> Pull);

public sealed class TuneProject
{
    /// <summary>2: drafts are changes to the game's handling (1 had made-up baseline numbers).</summary>
    public const int CurrentVersion = 2;
    public int Version { get; init; } = CurrentVersion;
    public string Vehicle { get; init; } = "";
    public List<TuneSlot> Slots { get; init; } = new();

    public static async Task<TuneProject> LoadAsync(string folder, string vehicle)
    {
        var file = Path.Combine(folder, "tuning", $"{vehicle}.json");
        if (!File.Exists(file)) return new() { Vehicle = vehicle };
        try
        {
            var project = JsonSerializer.Deserialize<TuneProject>(await File.ReadAllTextAsync(file), Json) ?? new();
            if (project.Vehicle != vehicle) return new() { Vehicle = vehicle };
            // runs of version 1 are kept to compare against; their drafts don't fit (TuneDraft.Fits)
            return project.Version >= CurrentVersion ? project
                : new() { Vehicle = vehicle, Slots = project.Slots.Select(s => s with { Name = s.Name + " (old draft)", Draft = new TuneDraft { FinalDrive = 0 } }).ToList() };
        }
        catch (JsonException ex)
        {
            App.Log($"tuning: {file}: {ex.Message}");
            return new() { Vehicle = vehicle };
        }
    }

    public async Task SaveAsync(string folder)
    {
        var file = Path.Combine(folder, "tuning", $"{Vehicle}.json");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, JsonSerializer.Serialize(this, Json));
    }

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };
}

/// <summary>A dyno pull worked out from the game's handling numbers: no physics of the game (drag, grip, slip, shifting) is simulated.</summary>
public static class DynoCurves
{
    private const float WattsPerHorsepower = 745.7f;

    /// <summary>The upgrades of <paramref name="draft"/> found in <paramref name="slots"/>.</summary>
    public static IEnumerable<UpgradeLevel> Fitted(TuneDraft draft, IEnumerable<UpgradeSlot> slots) =>
        slots.Where(s => draft.Upgrades.TryGetValue(s.Kind, out int l) && l >= 0 && l < s.Levels.Count).Select(s => s.Levels[draft.Upgrades[s.Kind]]);

    /// <summary>A field's number with the upgrades' modifiers of it applied, as they are read (<see cref="HandlingModifier"/>).</summary>
    public static float WithUpgrades(float value, uint field, IEnumerable<UpgradeLevel> upgrades) =>
        upgrades.SelectMany(u => u.Modifiers).Where(m => m.Field == field).OrderBy(m => m.Kind == 0 ? 0 : 1).Aggregate(value, (v, m) => m.Apply(v));

    public static float PeakTorque(VehicleHandling h, TuneDraft draft, IEnumerable<UpgradeLevel> upgrades) =>
        WithUpgrades(h.Game.PeakTorque * draft.TorqueScale, HandlingModifier.PeakTorque, upgrades);

    /// <summary>The torque share at an engine speed, between the curve's points.</summary>
    public static float Fraction(IReadOnlyList<TorquePoint> curve, float rpm)
    {
        if (curve.Count == 0) return 0;
        if (rpm <= curve[0].Rpm) return curve[0].Fraction;
        for (int i = 1; i < curve.Count; i++)
            if (rpm <= curve[i].Rpm)
            {
                var (a, b) = (curve[i - 1], curve[i]);
                return b.Rpm <= a.Rpm ? b.Fraction : a.Fraction + (b.Fraction - a.Fraction) * (rpm - a.Rpm) / (b.Rpm - a.Rpm);
            }
        return curve[^1].Fraction;
    }

    /// <summary>The engine speeds the curve covers: from its first point above standstill to its last.</summary>
    public static (float From, float To) Range(IReadOnlyList<TorquePoint> curve)
    {
        if (curve.Count == 0) return (0, 0);
        float to = curve.Max(p => p.Rpm);
        float from = curve.Where(p => p.Rpm > 0).Select(p => p.Rpm).DefaultIfEmpty(0).Min();
        return (Math.Min(from, to), to);
    }

    public static List<DynoPoint> Sample(VehicleHandling h, TuneDraft draft, IEnumerable<UpgradeLevel> upgrades, int count = 64)
    {
        count = Math.Clamp(count, 4, 256);
        var curve = h.Values.Curve;
        var (from, to) = Range(curve);
        float peak = PeakTorque(h, draft, upgrades);
        var result = new List<DynoPoint>(count);
        if (to <= 0) return result;
        for (int i = 0; i < count; i++)
        {
            float rpm = from + (to - from) * i / (count - 1);
            float torque = peak * Fraction(curve, rpm);
            float hp = torque * rpm * 2 * MathF.PI / 60 / WattsPerHorsepower;
            result.Add(new DynoPoint(rpm, hp, torque));
        }
        return result;
    }

    /// <summary>Road speed (km/h) in each gear at the end of the torque curve, on tyres of <paramref name="tyreRadius"/> metres, without slip.</summary>
    public static List<float> GearSpeeds(VehicleHandling h, TuneDraft draft, float tyreRadius)
    {
        float rpm = Range(h.Values.Curve).To;
        return draft.Ratios.Select(r => r <= 0 || draft.FinalDrive <= 0 ? 0f : rpm * 2 * MathF.PI * tyreRadius / 60 / (r * draft.FinalDrive) * 3.6f).ToList();
    }
}
