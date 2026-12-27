using System.Globalization;
using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>What is changed of the light one lamp of a vehicle shines: its colour (six hex digits, or null for the game's) and factors of what it has in the game.</summary>
public sealed record LampTune(string? Colour = null, double Power = 1, double Reach = 1, double Width = 1)
{
    public static readonly LampTune Stock = new();
    [JsonIgnore] public bool IsStock => this == Stock;

    public static string Hex(double r, double g, double b)
    {
        static int Byte(double v) => (int)Math.Round(Math.Clamp(v, 0, 1) * 255);
        return $"{Byte(r):X2}{Byte(g):X2}{Byte(b):X2}";
    }

    /// <summary>A colour as three parts of 1.</summary>
    public static float[] Parts(string hex) => Enumerable.Range(0, 3).Select(i => Convert.ToByte(hex.Substring(2 * i, 2), 16) / 255f).ToArray();
}

/// <summary>A light of a model from outside the game, where it shines from on the fitted car (gta6ts-core car-split).</summary>
/// <param name="Colour">the brightest part is 1; null: the model doesn't say</param>
public sealed record SplitLight(string Kind, float[] At, float[] To, float[]? Colour, int Count)
{
    [JsonIgnore] public Vector3 Place => new(At[0], At[1], At[2]);
}

/// <summary>What the game hangs on a lamp's bone: the way it shines there (a turn of the bone's own, in the game's axes), and its light.</summary>
/// <param name="Low">a headlight's low beam: lamps are named by what they do, on every car alike</param>
public sealed record LampLight(Quaternion Turn, LightValues Light, bool Low = false);

/// <summary>The lamps of one vehicle: which bones light up and with what, and the changes to them.</summary>
public sealed class VehicleLamps
{
    /// <summary>A kind of lamp by its bones' names. <paramref name="Outside"/>: on the body, which a converted car brings its own of.</summary>
    public sealed record Kind(string Id, string Name, bool Outside, params string[] Bones)
    {
        /// <summary>No lamp, but another thing the game puts on a bone by its name: it has a place and a way, and no light.</summary>
        public bool IsPlace { get; init; }
    }

    public static readonly Kind[] Kinds =
    {
        new("highbeam", "High beams", true, "headlight_hi"),
        new("headlight", "Headlights", true, "headlight"),
        new("drlight", "Daytime lights", true, "drlight"),
        new("foglight", "Fog lights", true, "foglight"),
        new("indicator", "Indicators", true, "indicator"),
        new("marker", "Side markers", true, "marker"),
        new("taillight", "Tail lights", true, "taillight"),
        new("brakelight", "Brake lights", true, "brakelight"),
        new("reversinglight", "Reversing lights", true, "reversinglight"),
        new("platelight", "Number plate", true, "platelight"),
        new("extra", "Light bars and signals", true, "auxlight", "roof_auxlight", "navlight", "strobelight", "landinglight", "searchlight", "siren"),
        new("neon", "Neon", false, "neon"),
        new("cabin", "Cabin", false, "interiorlight", "int_", "doorlight"),
        new("dash", "Dashboard", false, "dashglow", "screenglow", "shiftlight"),
        new("boot", "Trunk", false, "bootlight"),
        new("exhaust", "Exhausts", true, "exhaust") { IsPlace = true },
        new("plate", "License plates", true, "plate_") { IsPlace = true },
        new("overheat", "Engine smoke", true, "overheat") { IsPlace = true },
        new("engine", "Engine sound", true, "engine") { IsPlace = true }
    };
    private static readonly Kind Other = new("other", "Other lights", false);

    public static Kind KindOf(string bone) => Kinds.FirstOrDefault(k => k.Bones.Any(b => bone.StartsWith(b, StringComparison.OrdinalIgnoreCase))) ?? Other;
    public static string NameOf(string kind) => Kinds.FirstOrDefault(k => k.Id == kind)?.Name ?? Other.Name;

    private readonly Dictionary<uint, LampLight[]> _of = new();
    /// <summary>The names of the left and the right low beam (futo and comet7: 11,000; the other two, 27,000 and 31,000, are the high beams).</summary>
    private static readonly HashSet<uint> LowBeams = new() { 0x5D4B97DB, 0xA00944D4 };

    /// <summary>Vehicles that have the same light record: what is changed here they get too.</summary>
    public IReadOnlyList<string> Also { get; private init; } = Array.Empty<string>();

    /// <summary>The light a bone shines with, the strongest of several, or null when the game hangs none on it.</summary>
    public LampLight? Of(string bone) => _of.GetValueOrDefault(Vehicles.Joaat(bone))?[0];

    /// <summary>All the lights a bone shines with, the strongest first: a headlight's high beam and its low one.</summary>
    public IReadOnlyList<LampLight> All(string bone) => _of.GetValueOrDefault(Vehicles.Joaat(bone)) ?? Array.Empty<LampLight>();

    public static async Task<VehicleLamps> GetAsync(string vehicle)
    {
        var data = await VehicleData.GetAsync();
        var records = data.Cars.GetValueOrDefault(Vehicles.Joaat(vehicle)) ?? Array.Empty<LightRecord>();
        var others = records.SelectMany(r => r.Also).ToHashSet();
        var lamps = new VehicleLamps
        {
            Also = others.Count == 0 ? Array.Empty<string>() : (await Vehicles.AllAsync()).Where(v => others.Contains(Vehicles.Joaat(v.Name))).Select(v => v.Title).Order().ToList()
        };
        foreach (var bone in records.SelectMany(r => r.Groups).Distinct().Select(g => data.Groups.GetValueOrDefault(g)).OfType<LampGroup>().SelectMany(g => g.Lamps).GroupBy(l => l.Bone))
        {
            var lights = bone.SelectMany(l => (data.Models.TryGetValue(l.Model, out var m) ? m.Lights.GetValueOrDefault(l.Light)?.Lights : null ?? Array.Empty<LightValues>()) is { } of
                    ? of.Select(v => new LampLight(l.Turn.Length == 4 ? new Quaternion(l.Turn[0], l.Turn[1], l.Turn[2], l.Turn[3]) : Quaternion.Identity, v, LowBeams.Contains(l.Name))) : Array.Empty<LampLight>())
                .OrderByDescending(l => l.Light.Power * l.Light.Reach).ToArray();
            if (lights.Length > 0) lamps._of[bone.Key] = lights;
        }
        return lamps;
    }

    // ---- in a mod ----

    private const string Items = "B411FA7E", LampList = "804FDCA7", LightOf = "066532DD", GroupList = "DD466DFE";
    private const string Models = "018A3B1B", Lights = "10579DF2", Colour = "5BDC13E3", Reach = "CC6806E8", Inner = "455C3938", Outer = "F8D9E344";

    /// <summary>
    /// Puts the changed lights of a vehicle's lamps into a mod, in place of those it had; <paramref name="changes"/> are saved after that. The game's lights are shared by many vehicles: the changed
    /// ones are copies under names of their own, in copies of their groups, which only this vehicle's light record names.
    /// </summary>
    /// <param name="owner">the new car the mod makes of the vehicle, or the vehicle</param>
    public static async Task WriteAsync(string folder, VehicleChanges changes, string vehicle, string owner, IReadOnlyDictionary<string, LampTune> tunes)
    {
        var (common, models) = (DataChanges.Read(folder, VehicleData.Common), DataChanges.Read(folder, CarLights.Entry));
        bool had = !common.IsEmpty || !models.IsEmpty;
        foreach (var c in new[] { changes.Shared, changes.Own, common })
        {
            had |= c.Copies.RemoveAll(x => x.Values.Keys.Any(k => k.StartsWith(LampList + "["))) > 0;
            foreach (var l in c.Lists.Keys.Where(k => k.EndsWith("/" + GroupList)).ToList()) had |= c.Lists.Remove(l);
        }
        models.Copies.RemoveAll(x => x.In.StartsWith(Models + "["));
        var of = tunes.Where(t => !t.Value.IsStock).ToDictionary(t => Vehicles.Joaat(t.Key), t => t.Value);
        if (of.Count > 0)
        {
            var data = await VehicleData.GetAsync();
            var made = new Dictionary<uint, uint>();   // groups
            foreach (var record in data.Cars.GetValueOrDefault(Vehicles.Joaat(vehicle)) ?? Array.Empty<LightRecord>())
            {
                foreach (var group in record.Groups.Distinct().Select(g => data.Groups.GetValueOrDefault(g)).OfType<LampGroup>().Where(g => !made.ContainsKey(g.Name)))
                {
                    var lit = new SortedDictionary<string, string>(StringComparer.Ordinal);
                    for (int i = 0; i < group.Lamps.Length; i++)
                        if (of.TryGetValue(group.Lamps[i].Bone, out var tune) && LightFor(data, models, owner, group.Lamps[i], tune) is { } light)
                            lit[$"{LampList}[#{i}]/{LightOf}"] = DataChanges.Hash(light);
                    if (lit.Count == 0) continue;
                    var name = made[group.Name] = Vehicles.Joaat($"vcs_lamps_{owner}_{group.Name:x8}");
                    (group.Common ? common : changes.Shared).Copies.Add(new(Items, $"{group.Name:X8}", $"{name:X8}", lit, new(StringComparer.Ordinal)));
                }
                if (record.Groups.Any(made.ContainsKey))
                    (record.Common ? common : changes.Of(Vehicles.Joaat(vehicle))).Lists[$"{Items}[{record.Name:X8}]/{GroupList}"] =
                        (DataChanges.Hashes(record.Groups), DataChanges.Hashes(record.Groups.Select(g => made.GetValueOrDefault(g, g))));
            }
        }
        if (!had && of.Count == 0) return;
        await Task.Run(() =>
        {
            common.Write(folder, VehicleData.Common);
            models.Write(folder, CarLights.Entry);
        });
    }

    /// <summary>
    /// Takes the points of light that the game draws on the lamps of a vehicle out of its class list, for the models of
    /// it in a mod (its upgrades have some of their own). They are where the bulbs of the game's car were, whatever its
    /// models look like now: on another body they would shine beside its lamps, or in mid-air.
    /// </summary>
    /// <param name="owner">the new car the mod makes of the vehicle, or the vehicle</param>
    /// <param name="vehicle">the vehicle</param>
    /// <param name="own">the points of light of the new lamps, by the vehicle's model (<see cref="Vehicles.PartsBuilt"/>):
    /// the models get those in place of the old ones</param>
    public static void PutOutOldPoints(string folder, string owner, string? vehicle = null, IReadOnlyDictionary<string, JsonObject>? own = null)
    {
        if (Directory.EnumerateFiles(folder, $"{owner}*.zft", SearchOption.AllDirectories)
            .FirstOrDefault(f => ModelOf(f).Equals(owner, StringComparison.OrdinalIgnoreCase)) is not { } main) return;
        var archive = Path.GetDirectoryName(main)!;
        var file = Path.Combine(archive, Path.GetFileNameWithoutExtension(archive) + ".zmt.vcsadd");
        // a new car is in the list by the same file
        var list = File.Exists(file) ? JsonNode.Parse(File.ReadAllText(file))!.AsObject() : new JsonObject();
        var models = Directory.EnumerateFiles(archive, "*.zft").Select(f => ModelOf(f).ToLowerInvariant()).Distinct().Order(StringComparer.Ordinal).ToList();
        list["unlit"] = new JsonArray(models.Select(m => (JsonNode)m).ToArray());
        // a new car's models are named as the vehicle's were, with its name in front (vicerpf mod addon)
        var lit = new JsonObject();
        foreach (var (model, points) in own ?? new Dictionary<string, JsonObject>())
        {
            var named = vehicle != null && !owner.Equals(vehicle, StringComparison.OrdinalIgnoreCase) && model.StartsWith(vehicle, StringComparison.OrdinalIgnoreCase)
                ? owner + model[vehicle.Length..] : model;
            if (models.Contains(named.ToLowerInvariant())) lit[named.ToLowerInvariant()] = points.DeepClone();
        }
        if (lit.Count > 0) list["lit"] = lit;
        else list.Remove("lit");
        File.WriteAllText(file, list.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
    }

    /// <summary>The model a file of it is: zion2 of zion2_hi.zft.</summary>
    public static string ModelOf(string f)
    {
        var name = Path.GetFileNameWithoutExtension(f.Replace('\\', '/').Split('/')[^1]);
        foreach (var end in new[] { "_hi", "_mid" })
            if (name.EndsWith(end, StringComparison.OrdinalIgnoreCase)) return name[..^end.Length];
        return name;
    }

    /// <summary>The name of a lamp's light as it was changed, made the first time.</summary>
    private static uint? LightFor(VehicleData data, DataChanges models, string owner, VehicleLamp lamp, LampTune tune)
    {
        if (!data.Models.TryGetValue(lamp.Model, out var model) || !model.Lights.TryGetValue(lamp.Light, out var light) || light.Lights.Length == 0) return null;
        static string N(double v) => v.ToString("0.######", CultureInfo.InvariantCulture);
        var name = Vehicles.Joaat($"vcs_light_{owner}_{lamp.Model}_{lamp.Light:x8}_{tune.Colour}_{N(tune.Power)}_{N(tune.Reach)}_{N(tune.Width)}".ToLowerInvariant());
        if (models.Copies.Any(c => c.As == $"{name:X8}")) return name;
        var values = new SortedDictionary<string, string>(StringComparer.Ordinal);
        for (int i = 0; i < light.Lights.Length; i++)
        {
            var l = light.Lights[i];
            string At(string field) => $"{Lights}[#{i}]/{field}";
            if (tune.Colour is { } c)
                for (int k = 0; k < 3; k++) values[At($"{Colour}[#{k}]")] = Convert.ToByte(c.Substring(2 * k, 2), 16).ToString(CultureInfo.InvariantCulture);
            if (tune.Power != 1) values[At("intensity")] = N(l.Power * tune.Power);
            if (tune.Reach != 1) values[At(Reach)] = N(l.Reach * tune.Reach);
            if (tune.Width != 1) (values[At(Inner)], values[At(Outer)]) = (N(Math.Min(l.Inner * tune.Width, 90)), N(Math.Min(l.Outer * tune.Width, 90)));
        }
        models.Copies.Add(new($"{Models}[{model.Name:X8}]/Extensions[#{light.Extension}]/{Lights}", $"{lamp.Light:X8}", $"{name:X8}", values, new(StringComparer.Ordinal)));
        return name;
    }
}

/// <summary>Where each lamp of a vehicle goes when a converted car is put on it.</summary>
public static class LampFitting
{
    /// <summary>A lamp of the vehicle: its bone, and where it shines from in the game.</summary>
    public sealed record Lamp(string Bone, Vector3 At);

    /// <summary>What becomes of it: where it shines from, or <paramref name="Off"/>; the colour the model's has.</summary>
    /// <param name="Own">from a light the model has, not the middle of a lamp's glass or a lamp of another kind</param>
    public sealed record Place(Vector3 At, bool Off, float[]? Colour, bool Own);

    /// <summary>Which of the model's lamps stands in for one of a kind that it hasn't got: what the game needs lights for.</summary>
    private static string[] Instead(string kind, bool front) => kind switch
    {
        "headlight" => new[] { "highbeam" },
        "highbeam" => new[] { "headlight" },
        "taillight" => new[] { "brakelight" },
        "brakelight" => new[] { "taillight" },
        "indicator" => front ? new[] { "marker", "drlight", "headlight" } : new[] { "taillight", "brakelight" },
        "reversinglight" => new[] { "taillight", "brakelight" },
        _ => Array.Empty<string>()
    };

    private static int Side(float x) => MathF.Abs(x) < 0.12f ? 0 : MathF.Sign(x);

    /// <param name="lights">the model's own lights</param>
    /// <param name="glass">the middle of the glass that lights up with a lamp, by the lamp's bone</param>
    /// <returns>empty when the model has neither: the vehicle's lamps then stay as they are</returns>
    public static Dictionary<string, Place> Fit(IReadOnlyList<Lamp> lamps, IReadOnlyList<SplitLight> lights, IReadOnlyDictionary<string, Vector3> glass)
    {
        var to = new Dictionary<string, Place>();
        if (lights.Count == 0 && glass.Count == 0) return to;
        // the front is at -z; a lamp at the side, half way, is at neither end
        static int End(float z, float length) => MathF.Abs(z) < length * 0.3f ? 0 : MathF.Sign(z);
        float half = MathF.Max(lamps.Select(l => MathF.Abs(l.At.Z)).DefaultIfEmpty(2).Max(), 1);
        // the ones between the axles are often on the front wing (indicator_lm): not those of the front, which would then go without
        int EndOf(Lamp l) => l.Bone.EndsWith("_lm", StringComparison.OrdinalIgnoreCase) || l.Bone.EndsWith("_rm", StringComparison.OrdinalIgnoreCase) ? 0 : End(l.At.Z, half);
        var model = lights.Select(l => (l.Kind, At: l.Place, l.Colour, l.Count, Own: true)).ToList();
        foreach (var (bone, at) in glass)
        {
            var kind = VehicleLamps.KindOf(bone).Id;
            if (!model.Any(m => m.Kind == kind && Side(m.At.X) == Side(at.X) && End(m.At.Z, half) == End(at.Z, half))) model.Add((kind, at, null, 1, false));
        }
        var used = new HashSet<int>();
        // the ones with glass first: that lights up with them
        foreach (var lamp in lamps.OrderBy(l => glass.ContainsKey(l.Bone) ? 0 : 1).ThenBy(l => l.Bone.Length).ThenBy(l => l.Bone, StringComparer.Ordinal))
        {
            var kind = VehicleLamps.KindOf(lamp.Bone);
            // the cabin's are the vehicle's, and a number plate's light goes with the plate (Places)
            if (!kind.Outside || kind.IsPlace || kind.Id == "platelight") continue;
            int side = Side(lamp.At.X), end = EndOf(lamp);
            (int Index, bool Same)? Find(string of, bool again)
            {
                var all = model.Select((m, i) => (m, i)).Where(x => x.m.Kind == of && Side(x.m.At.X) == side && End(x.m.At.Z, half) == end && (again || !used.Contains(x.i))).ToList();
                return all.Count == 0 ? null : (all.OrderByDescending(x => x.m.Own).ThenByDescending(x => x.m.Count).ThenBy(x => Vector3.Distance(x.m.At, lamp.At)).First().i, of == kind.Id);
            }
            // a second lamp of a kind has no need of a stand-in
            bool first = !to.Any(t => !t.Value.Off && VehicleLamps.KindOf(t.Key).Id == kind.Id && lamps.First(l => l.Bone == t.Key) is var o && Side(o.At.X) == side && EndOf(o) == end);
            var found = Find(kind.Id, false) ?? (kind.Id == "drlight" ? Find("marker", false) : null);
            if (found == null && first && side != 0)
                foreach (var k in Instead(kind.Id, lamp.At.Z < 0))
                    if ((found = Find(k, true)) != null) break;
            if (found is { } f)
            {
                if (f.Same) used.Add(f.Index);
                var m = model[f.Index];
                to[lamp.Bone] = new(m.At, false, f.Same ? m.Colour : null, m.Own);
            }
            else if (glass.TryGetValue(lamp.Bone, out var own)) to[lamp.Bone] = new(own, false, null, false);
            else to[lamp.Bone] = new(lamp.At, true, null, false);
        }
        return to;
    }

    // ---- what isn't a lamp ----

    /// <summary>An exhaust's end, a number plate or the engine's smoke: its bone, where it is, and the way it blows or looks.</summary>
    public sealed record Spot(string Bone, Vector3 At, Vector3 Way);

    /// <summary>Where it goes: the turn takes it from the way it has to the model's.</summary>
    public sealed record SpotPlace(Vector3 At, Quaternion Turn, bool Off);

    private static Quaternion Between(Vector3 from, Vector3 to)
    {
        (from, to) = (Vector3.Normalize(from), Vector3.Normalize(to));
        float along = Vector3.Dot(from, to);
        // the model's bones are seldom turned just so: a few degrees are not worth a turn, and one the other way round is no answer
        if (along > 0.99f || along < -0.5f) return Quaternion.Identity;
        return Quaternion.CreateFromAxisAngle(Vector3.Normalize(Vector3.Cross(from, to)), MathF.Acos(along));
    }

    private static SpotPlace At(Spot spot, SplitLight model) => new(model.Place, model.To is { Length: 3 } t && new Vector3(t[0], t[1], t[2]) is var to && to.Length() > 0.1f ? Between(spot.Way, to) : Quaternion.Identity, false);

    /// <summary>
    /// The vehicle's exhausts, number plates and engine smoke at the model's. Exhausts it has too many of are switched off, and of a model's
    /// many tips those furthest apart are taken. What the model doesn't tell isn't in the answer: it stays, but for a number plate at the
    /// front of a model that has one at the back only.
    /// </summary>
    public static Dictionary<string, SpotPlace> Places(IReadOnlyList<Spot> spots, IReadOnlyList<SplitLight> model)
    {
        var to = new Dictionary<string, SpotPlace>();
        List<SplitLight> Of(string kind) => model.Where(m => m.Kind == kind && m.At.Length == 3).ToList();
        List<Spot> Own(string kind) => spots.Where(s => VehicleLamps.KindOf(s.Bone).Id == kind).OrderBy(s => s.Bone.Length).ThenBy(s => s.Bone, StringComparer.Ordinal).ToList();

        var (tips, pipes) = (Of("exhaust").OrderBy(t => t.At[0]).ThenBy(t => t.At[1]).ToList(), Own("exhaust"));
        if (tips.Count > pipes.Count && pipes.Count > 0)
            tips = pipes.Count == 1 ? new() { tips.MinBy(t => Vector3.Distance(t.Place, pipes[0].At))! }
                : Enumerable.Range(0, pipes.Count).Select(i => tips[(int)MathF.Round(i * (tips.Count - 1f) / (pipes.Count - 1))]).ToList();
        if (tips.Count > 0)
        {
            // each takes the nearest on its own side, the first pipe first; what is left over goes to whoever is free
            foreach (bool across in new[] { false, true })
                foreach (var pipe in pipes.Where(p => !to.ContainsKey(p.Bone)))
                    if (tips.Where(t => across || Side(t.At[0]) == Side(pipe.At.X)).MinBy(t => Vector3.Distance(t.Place, pipe.At)) is { } tip)
                    {
                        to[pipe.Bone] = At(pipe, tip);
                        tips.Remove(tip);
                    }
            foreach (var pipe in pipes.Where(p => !to.ContainsKey(p.Bone))) to[pipe.Bone] = new(pipe.At, Quaternion.Identity, true);
        }

        // the front is at -z
        var plates = Of("plate");
        if (plates.Count > 0)
            foreach (var plate in Own("plate"))
                to[plate.Bone] = plates.Where(p => (p.At[2] < 0) == (plate.At.Z < 0)).MinBy(p => Vector3.Distance(p.Place, plate.At)) is { } at ? At(plate, at)
                    : new(plate.At, Quaternion.Identity, plate.At.Z < 0);

        if (Of("overheat") is { Count: > 0 } smoke)
            foreach (var spot in Own("overheat"))
            {
                // the model tells one place, a game vehicle has one on either side of it; and it may tell the engine's, deep down, where the
                // game has the top of it
                var at = smoke.MinBy(s => Vector3.Distance(s.Place, spot.At))!.Place;
                to[spot.Bone] = new(new(MathF.Abs(at.X) < 0.12f ? at.X + spot.At.X : at.X, MathF.Max(at.Y, spot.At.Y), at.Z), Quaternion.Identity, false);
            }
        // the engine is heard from there: a Corvette's in front, whatever car it is built on
        if (Of("engine") is { Count: > 0 } engine)
            foreach (var spot in Own("engine")) to[spot.Bone] = new(engine[0].Place, Quaternion.Identity, false);
        return to;
    }
}
