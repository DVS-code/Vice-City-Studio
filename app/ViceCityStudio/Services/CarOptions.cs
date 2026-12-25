using System.Numerics;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>A model of a tuning option, and where the vehicle has it.</summary>
/// <param name="Hides">the bones the game doesn't draw what is on while it is fitted</param>
public sealed record OptionModel(uint Element, string Name, string Entry, Matrix4x4 Place, uint[] Hides);

/// <summary>A part the game can fit to a vehicle in its tuning shops, as a spoiler: one model, or one a side.</summary>
public sealed record CarOption(uint Part, uint Slot, IReadOnlyList<OptionModel> Models, string Label)
{
    /// <summary>The model new parts go into.</summary>
    public string Key => Models[0].Name;
    public bool Has(string? model) => model != null && Models.Any(m => m.Name == model);
}

/// <summary>
/// The tuning options of a vehicle: of the kit its recipes name (<see cref="VehicleData.Options"/>), those that are models of their own.
/// Each hangs on a bone of the vehicle and names the bones it hides; a bone that hangs on a hidden one is drawn all the same.
/// </summary>
public static class CarOptions
{
    /// <summary>A place parts go into: the game's slot, the name shown, and the kind of part of a converted car that goes there (backend/src/forza_parts.rs).</summary>
    public sealed record Slot(uint Id, string Name, string? Kind);

    private const uint Canards = 0xB32AEA33;

    private static Slot Of(string slot, string name, string? kind = null) => new(Vehicles.Joaat(slot), name, kind);

    public static readonly Slot[] Slots =
    {
        Of("bonnet", "Hood", "bonnet"), Of("bumper_f", "Front bumper", "bumper_f"), Of("bumper_r", "Rear bumper", "bumper_r"), Of("skirt_splitter", "Side skirts", "skirts"),
        Of("spoiler", "Spoiler", "spoiler"), Of("splitter", "Front splitter"), new(Canards, "Canards", null), Of("diffuser", "Diffuser"), Of("exhaust", "Exhaust"),
        Of("interior_rollcage", "Roll cage", "rollcage"), Of("roof", "Roof"), Of("roof_scoops", "Roof scoop"), new(0xFF4FB4A6, "Roof attachments", null), Of("wing_l", "Left fender"), Of("wing_r", "Right fender"),
        Of("boot", "Trunk"), Of("intakes", "Intakes"), Of("induction", "Induction"), Of("sidesteps", "Side steps"), Of("bullbars", "Bull bar"), Of("towing", "Towing")
    };
    public static readonly Slot Other = new(0, "Other parts", null);

    public static Slot SlotOf(uint id) => Slots.FirstOrDefault(s => s.Id == id) ?? Other;

    /// <summary>The slot a converted car's upgrade goes into, by the name the converter gives it.</summary>
    public static uint SlotNamed(string name) => name == "canards" ? Canards : Vehicles.Joaat(name);

    /// <summary>The vehicle's options in the order of <see cref="Slots"/>. The wrecked versions the game swaps in after a crash are not among them.</summary>
    public static async Task<List<CarOption>> OfAsync(VehicleInfo vehicle, VehicleScene scene)
    {
        var data = await VehicleData.GetAsync();
        if (!data.Options.TryGetValue(Vehicles.Joaat(vehicle.Name), out var all)) return new();
        var entries = vehicle.Parts.GroupBy(VehiclePart.Stem).ToDictionary(g => g.Key, g => g.First());
        var names = (await Vehicles.HashesAsync(entries.Keys.ToList())).GroupBy(n => n.Value, StringComparer.OrdinalIgnoreCase)
            .ToDictionary(g => g.Key, g => g.First().Key, StringComparer.OrdinalIgnoreCase);
        var places = scene.Attach.Where(a => a.Place.Length == 16).GroupBy(a => a.Model, StringComparer.OrdinalIgnoreCase)
            .ToDictionary(g => g.Key, g => PartProject.Matrix(g.First().Place), StringComparer.OrdinalIgnoreCase);
        var list = new List<CarOption>();
        var chassis = Vehicles.Joaat("chassis");
        foreach (var slot in all.Where(o => o.Slot != chassis).GroupBy(o => SlotOf(o.Slot)).OrderBy(g => Array.IndexOf(Slots, g.Key) is var i and >= 0 ? i : Slots.Length))
        {
            int n = 0;
            foreach (var o in slot)
            {
                var models = o.Models.Where(m => names.ContainsKey(m.Model) && places.ContainsKey(m.Model))
                    .Select(m => new OptionModel(m.Name, names[m.Model], entries[names[m.Model]], places[m.Model], m.Hides)).ToList();
                if (models.Count == 0 || models.Any(m => m.Name.Contains("_dmg_")) || list.Any(x => x.Key == models[0].Name)) continue;
                list.Add(new(o.Part, slot.Key.Id, models, slot.Key == Other ? Named(models[0].Name, vehicle.Name) : $"{slot.Key.Name} {++n}"));
            }
        }
        return list;
    }

    private static string Named(string model, string vehicle)
    {
        var own = model.StartsWith(vehicle + "_") ? model[(vehicle.Length + 1)..] : model;
        return own.Length == 0 ? model : char.ToUpperInvariant(own[0]) + own[1..].Replace('_', ' ');
    }

    /// <summary>What the kinds of a converted car's parts are called.</summary>
    public static string KindName(string kind) => kind == "kit" ? "Body kit" : Slots.FirstOrDefault(s => s.Kind == kind)?.Name ?? PartNames.Friendly(kind);

    /// <summary>What a piece of a converted car is called: where it is and what it is made of, "Front bumper: black plastic".</summary>
    public static string NameOf(SplitPart p)
    {
        if (p.Finish == "gauges") return "Working gauges";
        var where = p.Unit != null && !p.Loose ? KindName(p.Unit) : p.On == null ? "Body" : PartNames.Friendly(p.On.Replace("_mesh", ""));
        if (p.On != null && p.Unit != null && !p.Loose && p.On.StartsWith("door")) where = PartNames.Friendly(p.On);
        var finish = p.Finish is "glass" or "livery" ? p.Finish : PartFinishes.Named(p.Finish).Name.ToLowerInvariant();
        return $"{where}: {finish}{(p.Loose ? $" (goes with the {KindName(p.Unit!).ToLowerInvariant()})" : "")}";
    }

    /// <summary>A Forza upgrade by its kind and what tells it from the others: "Hood C", "Body kit 3".</summary>
    public static string NameOf(ForzaUpgrade u)
    {
        var kind = u.Slot != null && SlotOf(SlotNamed(u.Slot)) is var slot && slot != Other ? slot.Name : KindName(u.Kind);
        if (u.Original) return $"Forza's own {kind.ToLowerInvariant()}";
        if (u.Kind is not ("bonnet" or "kit") && u.Takes.Contains("bonnet")) kind += " and hood";   // the mod's kit is in one file
        var own = u.Label.Replace("__slod", "");
        foreach (var stem in new[] { "hood", "bumperf", "bumperr", "bumper", "skirtl", "skirtr", "skirt", "wing", "spoiler", "rollcage", "splitter", "diffuser", "canards", "canard", "exhaust", "fenders", "fender" })
            if (own.Equals(stem, StringComparison.OrdinalIgnoreCase)) { own = ""; break; }
            else if (own.StartsWith(stem + "_", StringComparison.OrdinalIgnoreCase)) { own = own[(stem.Length + 1)..]; break; }
        own = own.Replace('_', ' ').Trim();
        if (own.Length > 0) own = own.Length <= 2 ? own.ToUpperInvariant() : own;
        // Forza's body kits are the hundreds of their ids
        if (u.Kind == "kit" && !u.Modified) own = (u.Id % 1000 / 100).ToString();
        return $"{kind} {own}".Trim() + (u.Modified ? " (mod)" : "");
    }

    // ---- in a mod ----

    private const string Items = "B411FA7E", Hidden = "2B490AB7";

    /// <summary>A bone by its name, or its number where that isn't known.</summary>
    public static uint BoneOf(string bone) => bone.StartsWith("0x") ? Convert.ToUInt32(bone[2..], 16) : Vehicles.Joaat(bone);

    /// <summary>
    /// Takes the options of these kinds out of what the game's versions of the vehicle come with: most have a shop's spoiler or hood on, which would
    /// be there instead of the part that was made the car's own. A shop still has them. The other kinds are as in the game again.
    /// </summary>
    public static async Task WriteFittedAsync(VehicleChanges changes, string vehicle, IReadOnlySet<string> own)
    {
        const string kit = "E89B8540";
        var data = await VehicleData.GetAsync();
        var id = Vehicles.Joaat(vehicle);
        if (!data.Options.TryGetValue(id, out var all)) return;
        var kinds = all.Where(o => SlotOf(o.Slot).Kind != null).DistinctBy(o => o.Part).ToDictionary(o => o.Part, o => SlotOf(o.Slot).Kind!);
        var to = changes.Of(id);
        foreach (var r in data.Recipes.Where(r => r.Vehicle == id))
        {
            var at = $"{Items}[{r.Name:X8}]/{kit}";
            bool had = to.Lists.TryGetValue(at, out var list);
            var now = had ? list.Now.Select(h => Convert.ToUInt32(h[2..], 16)).ToList() : r.Parts.ToList();
            now.RemoveAll(p => kinds.TryGetValue(p, out var k) && own.Contains(k));
            now.AddRange(r.Parts.Where(p => kinds.TryGetValue(p, out var k) && !own.Contains(k) && !now.Contains(p)));
            to.Lists.Remove(at);
            if (!now.ToHashSet().SetEquals(r.Parts)) to.Lists[at] = (DataChanges.Hashes(r.Parts), DataChanges.Hashes(now));
        }
    }

    /// <summary>
    /// Puts into a mod what its options hide, in place of what it had; <paramref name="changes"/> are saved after that.
    /// </summary>
    /// <param name="hides">the bones an option hides, or null for those it does in the game</param>
    /// <param name="used">the bones a converted car has its own parts on: what is none of the <paramref name="options"/> (as the wrecked parts a crash
    /// puts on) must not hide those</param>
    public static async Task WriteAsync(VehicleChanges changes, string vehicle, IReadOnlyList<CarOption> options,
        Func<CarOption, IReadOnlyList<string>?> hides, IReadOnlySet<string> used)
    {
        foreach (var c in new[] { changes.Shared, changes.Own })
            foreach (var l in c.Lists.Keys.Where(k => k.EndsWith("/" + Hidden)).ToList()) c.Lists.Remove(l);
        var to = new Dictionary<uint, uint[]>();
        foreach (var o in options)
        {
            if (hides(o) is not { } bones) continue;
            var own = bones.Select(BoneOf).ToHashSet();
            if (own.SetEquals(o.Models.SelectMany(m => m.Hides))) continue;
            // the first model has them all
            for (int i = 0; i < o.Models.Count; i++) to[o.Models[i].Element] = i == 0 ? own.ToArray() : Array.Empty<uint>();
        }
        if (to.Count == 0 && used.Count == 0) return;
        var data = await VehicleData.GetAsync();
        var id = Vehicles.Joaat(vehicle);
        if (!data.Options.TryGetValue(id, out var all)) return;
        var taken = used.Select(Vehicles.Joaat).ToHashSet();
        var known = options.SelectMany(o => o.Models).Select(m => m.Element).ToHashSet();
        foreach (var e in all.SelectMany(o => o.Models).DistinctBy(m => m.Name).Where(m => !m.Common))
        {
            var now = to.TryGetValue(e.Name, out var own) ? own : !known.Contains(e.Name) && e.Hides.Any(taken.Contains) ? Array.Empty<uint>() : null;
            if (now != null && !now.ToHashSet().SetEquals(e.Hides)) changes.Of(id).Lists[$"{Items}[{e.Name:X8}]/{Hidden}"] = (DataChanges.Hashes(e.Hides), DataChanges.Hashes(now));
        }
    }
}
