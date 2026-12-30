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
    /// <summary>Where its bone is: the hinge of a door, hood or trunk.</summary>
    public float[]? Origin { get; set; }
    /// <summary>Its bone's parent, a piece or not.</summary>
    public string? Parent { get; set; }
}

/// <summary>Where an add-on model (by name64) goes on its vehicle.</summary>
public sealed class SceneAttach
{
    public string Model { get; set; } = "";
    public string? Bone { get; set; }
    public float[] Place { get; set; } = new float[16];
}

/// <summary>Where one of the vehicle's lamps shines from: the place of its bone, which the game hangs the light on.</summary>
public sealed class SceneLight
{
    public string Bone { get; set; } = "";
    public float[] At { get; set; } = new float[3];
    /// <summary>The bone's whole place, with the way it is turned.</summary>
    public float[] Place { get; set; } = Array.Empty<float>();
    /// <summary>The door, hood or trunk it opens with.</summary>
    public string? Opens { get; set; }
}

/// <summary>A vehicle as a glTF with a mesh a piece.</summary>
public sealed class VehicleScene
{
    public string Glb { get; set; } = "";
    public List<ScenePiece> Pieces { get; set; } = new();
    public List<SceneAttach> Attach { get; set; } = new();
    public List<SceneLight> Lights { get; set; } = new();
    /// <summary>All of its bones: also those that nothing of the model is on.</summary>
    public List<string> Bones { get; set; } = new();
    /// <summary>The finishes its surfaces have (hex ids) and how common each is.</summary>
    public Dictionary<string, int> Surfaces { get; set; } = new();
}

/// <summary>A game car a model could go on; <see cref="Off"/> 0: the same shape.</summary>
/// <param name="OtherDoors">it has rear doors and the model has none, or the other way round</param>
public sealed record Donor(string Name, float Off, float Wheelbase, float Track, float Length, int Doors = 0, bool OtherDoors = false);

/// <summary>A part of a converted car: a glTF, the finish it should have and the piece it opens with.</summary>
/// <param name="Unit">the kind of part it belongs to, when one of the car's upgrades can stand in for that</param>
/// <param name="Loose">it only goes with that part and isn't of it, as the fenders with a bumper</param>
/// <param name="Upgrade">the number of the upgrade it is of; null: it is on the car</param>
public sealed record SplitPart(string Name, string File, string Finish, string? On, int Triangles, string? Unit = null, int? Upgrade = null, bool Loose = false);

/// <summary>An upgrade a Forza car has, or a part as Forza has it where a mod changed the car's own (<paramref name="Original"/>).</summary>
/// <param name="Slot">the game's tuning slot it belongs in, or null</param>
/// <param name="Takes">the kinds of the car's own parts that go for it</param>
/// <param name="Modified">a mod changed or added it</param>
/// <param name="Empty">there is nothing to see of it: it only takes a part off, or a mod emptied it or left its file out</param>
public sealed record ForzaUpgrade(int N, string Kind, string? Slot, long Id, string Label, List<string> Takes, bool Original, bool Modified, bool Empty = false);

/// <summary>A converted car: its parts, the lights the model has of its own, and for a Forza car its upgrades.</summary>
/// <param name="Told">all the converter found out about a Forza car's parts</param>
/// <param name="SeatsDown">how far the game car's seats have to go down for the people in them to fit under the roof, metres</param>
/// <param name="Stance">what the front and the rear wheels of the game car have to change by to be where the model's were; null: those weren't found</param>
/// <param name="Warning">the first thing about the fit that will be seen in the game, as the backend says it</param>
/// <param name="Cabin">the colour (RRGGBB) of the parts in the cabin's own, or null: it has none</param>
/// <param name="OwnWheel">the model's own wheel by itself, a .glb; null: it has none, or its rims stay behind</param>
/// <param name="OwnTyre">the tyre of that wheel comes too</param>
/// <param name="DriverAhead">how far the driver goes forward to be where the model's steering wheel is, metres</param>
public sealed record SplitCar(List<SplitPart> Parts, List<SplitLight> Lights, List<ForzaUpgrade> Upgrades, JsonNode? Told, float SeatsDown = 0, List<WheelStance>? Stance = null, string? OwnWheel = null, string? Warning = null, string? Cabin = null, bool OwnTyre = false, float DriverAhead = 0)
{
    /// <summary>How the name of <see cref="OwnWheel"/> ends: a wheel whose face is at the low end of its axle.</summary>
    public const string OwnWheelEnd = ".rim.glb";
}

/// <param name="Out">each wheel of the axle further out, metres</param>
/// <param name="Taller">more radius, metres; 0 when the model's tyres aren't known</param>
public sealed record WheelStance(double Out, double Taller);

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
    /// (linear RRGGBB; null for the game's first). <paramref name="car"/>: a converted car saved on the vehicle, in place
    /// of the game's own model. <paramref name="look"/>: its changed wheels and the upgrades it has on.
    /// </summary>
    public static async Task<string> GlbAsync(VehicleInfo vehicle, string entry, string? paint, SavedPartsMod? car = null, CarLook? look = null)
    {
        await Making.WaitAsync();
        try
        {
            var glb = await MakeAsync(vehicle, entry, paint, car, look?.Wheels);
            return look?.Upgrades is { } on ? await DressAsync(glb, vehicle, entry, car, on, Path.ChangeExtension(glb, null) + "+upgrades.glb") : glb;
        }
        finally { Making.Release(); }
    }

    /// <summary>Puts the upgrades a car has on onto its glTF <paramref name="glb"/>. Where that can't be done the car is shown all the same.</summary>
    private static async Task<string> DressAsync(string glb, VehicleInfo vehicle, string entry, SavedPartsMod? car, FittedUpgrades on, string output)
    {
        try
        {
            var plan = Path.ChangeExtension(output, ".plan.json");
            await File.WriteAllTextAsync(plan, on.Plan());
            var args = new List<string> { "vehicle-dress", "--game", S.GameFolder, glb, "--entry", entry, "--plan", plan, "--out", output };
            if (car?.PlainFileOf(entry) is { } file) args.AddRange(new[] { "--from", file });
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Fitting the upgrades of {vehicle.Name}");
            return output;
        }
        catch (Exception ex) when (ex is ToolException or IOException)
        {
            App.Log($"upgrades on {vehicle.Name}: {ex.Message}");
            return glb;
        }
    }

    /// <summary>Several tools can want the same car at once, and it is made in one place.</summary>
    private static readonly SemaphoreSlim Making = new(1);

    private static async Task<string> MakeAsync(VehicleInfo vehicle, string entry, string? paint, SavedPartsMod? car, ShownWheels? wheels)
    {
        var file = car == null ? null : car.PlainFileOf(entry) ?? throw new ToolException($"{car.Name} has no {Path.GetFileName(entry)}. Save it again in the Part Editor.");
        var raw = wheels != null ? await ConvertWheeledAsync(entry, file, car?.Name, wheels) : file == null ? await ConvertAsync(entry) : await ConvertModAsync(entry, file, car!.Name);
        var output = Path.Combine(S.WorkFolder, "vehicles", "whole", $"{Path.GetFileNameWithoutExtension(entry)}{(car == null ? "" : "@" + car.Name)}.glb");
        var args = new List<string> { "vehicle-finish", "--game", S.GameFolder, raw, "--entry", entry, "--out", output };
        if (file != null) args.AddRange(new[] { "--from", file, "--pictures", car!.Folder });
        if (paint != null) args.AddRange(new[] { "--paint", paint });
        if (wheels != null) args.AddRange(new[] { "--rims", wheels.Rims() });
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Assembling {vehicle.Name}");
        return output;
    }

    /// <summary>A mod's version of the game's model <paramref name="entry"/> as a glTF.</summary>
    private static async Task<string> ConvertModAsync(string entry, string file, string mod)
    {
        var folder = Path.Combine(S.WorkFolder, "vehicles", "converted", mod);
        var glb = Path.Combine(folder, Backend.NormalizePath(entry)) + ".glb";
        if (File.Exists(glb)) File.Delete(glb);
        var result = await Vicerpf.ConvertFromAsync(entry, file, folder);
        if (!File.Exists(glb)) throw new ToolException($"{mod}'s {Path.GetFileName(entry)} could not be converted.\n{result.Combined}");
        return glb;
    }

    /// <summary>The game's model <paramref name="entry"/>, or a mod's version of it (<paramref name="file"/>), with changed wheels.</summary>
    private static async Task<string> ConvertWheeledAsync(string entry, string? file, string? mod, ShownWheels wheels)
    {
        var folder = Path.Combine(S.WorkFolder, "vehicles", "wheeled", mod ?? "game");
        var glb = Path.Combine(folder, Backend.NormalizePath(entry)) + ".glb";
        if (File.Exists(glb)) File.Delete(glb);
        var result = await Vicerpf.ConvertWheeledAsync(entry, file, wheels.Parts, folder, wheels.Models);
        if (!File.Exists(glb)) throw new ToolException($"{Path.GetFileName(entry)} could not be converted with its new wheels.\n{result.Combined}");
        return glb;
    }

    /// <summary>The vehicle's most detailed model in pieces, kept in the work folder; <paramref name="car"/>: a converted
    /// car saved on the vehicle, in place of the game's own; <paramref name="look"/>: its changed wheels and the upgrades it has on;
    /// <paramref name="seen"/>: another of its models, as the game draws it from farther off (without the upgrades).</summary>
    public static async Task<VehicleScene> SceneAsync(VehicleInfo vehicle, string? paint = null, SavedPartsMod? car = null, CarLook? look = null, string? seen = null)
    {
        await Making.WaitAsync();
        try
        {
            var scene = await MakeSceneAsync(vehicle, paint, car, look?.Wheels, seen);
            if (seen != null || look?.Upgrades is not { } on) return scene;
            var stem = Path.ChangeExtension(scene.Glb, null);
            var glb = $"{stem}~{on.Key()}.glb";
            var newest = new[] { scene.Glb, ToolRunner.ToolPath(Core) }.Max(File.GetLastWriteTimeUtc);
            if (!File.Exists(glb) || File.GetLastWriteTimeUtc(glb) < newest)
            {
                // of what a car had on only the last is kept
                foreach (var old in Directory.EnumerateFiles(Path.GetDirectoryName(stem)!, Path.GetFileName(stem) + "~*")) try { File.Delete(old); } catch (IOException) { }
                glb = await DressAsync(scene.Glb, vehicle, vehicle.Models.First(), car, on, glb);
            }
            scene.Glb = glb;
            return scene;
        }
        finally { Making.Release(); }
    }

    private static async Task<VehicleScene> MakeSceneAsync(VehicleInfo vehicle, string? paint, SavedPartsMod? car, ShownWheels? wheels, string? seen = null)
    {
        var entry = seen ?? vehicle.Models.First();
        paint ??= car?.Paint;
        var name = $"{vehicle.Name}{(seen == null ? "" : seen == vehicle.Low ? "~far" : "~mid")}{(car == null ? "" : "@" + car.Name)}";
        var glb = Path.Combine(S.WorkFolder, "vehicles", "pieces", $"{name}{(paint == null ? "" : "-" + paint)}{(wheels == null ? "" : "+" + wheels.Key)}.glb");
        var report = glb + ".json";
        // a mod's file can come back older than the one before it: told by what it is, not by being newer
        var from = car?.PlainFileOf(entry) is { } f ? $"{f}|{File.GetLastWriteTimeUtc(f).Ticks}|{new FileInfo(f).Length}" : null;
        if (from != null && File.Exists(report) && (!File.Exists(glb + ".from") || await File.ReadAllTextAsync(glb + ".from") != from)) File.Delete(report);
        var newest = new[] { Path.Combine(S.GameFolder, entry.Split('/')[0]), ToolRunner.ToolPath(Core) }.Max(File.GetLastWriteTimeUtc);
        if (!File.Exists(glb) || !File.Exists(report) || File.GetLastWriteTimeUtc(report) < newest)
        {
            // of a car's changed wheels only the last ones are kept
            if (wheels != null && Directory.Exists(Path.GetDirectoryName(glb)))
                foreach (var old in Directory.EnumerateFiles(Path.GetDirectoryName(glb)!, name + "*+*"))
                    if (Path.GetFileName(old) is var n && (n[name.Length] is '+' or '-')) try { File.Delete(old); } catch (IOException) { }
            var whole = await MakeAsync(vehicle, entry, paint, car, wheels);
            var args = new List<string> { "part-scene", "--game", S.GameFolder, whole, "--entry", entry, "--vehicle", vehicle.Name, "--out", glb };
            if (car?.PlainFileOf(entry) is { } file) args.AddRange(new[] { "--from", file });
            var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Reading the parts of {vehicle.Name}");
            if (from != null) await File.WriteAllTextAsync(glb + ".from", from);
            await File.WriteAllTextAsync(report, node.ToJsonString());
        }
        var scene = JsonSerializer.Deserialize<VehicleScene>(await File.ReadAllTextAsync(report), Json)!;
        scene.Glb = glb;
        return scene;
    }

    /// <summary>The upgrades in the converter's report of a Forza car.</summary>
    public static List<ForzaUpgrade> UpgradesOf(JsonNode? forza) => (forza?["upgrades"].Deserialize<List<ForzaUpgrade>>(Json) ?? new()).Where(u => !u.Empty).ToList();

    /// <summary>The model of a tuning option as a glTF, with its paint in the car's colour (RRGGBB).</summary>
    public static async Task<string> PaintedAsync(string entry, string paint)
    {
        var glb = Path.Combine(S.WorkFolder, "vehicles", "options", $"{Path.GetFileNameWithoutExtension(entry)}-{paint}.glb");
        var raw = await ConvertAsync(entry);
        if (File.Exists(glb) && File.GetLastWriteTimeUtc(glb) > File.GetLastWriteTimeUtc(raw)) return glb;
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "vehicle-finish", "--game", S.GameFolder, raw, "--entry", entry, "--out", glb, "--paint", paint }), $"Painting {Path.GetFileName(entry)}");
        return glb;
    }

    /// <summary>A model file as the backend reads it for a part, as a glTF to look at.</summary>
    public static async Task<string> FilePartAsync(string file)
    {
        // the converter's own pieces are what the backend would make of them
        if (LoosePieces.IsOwn(file) || file.EndsWith(".glb", StringComparison.OrdinalIgnoreCase) && Path.GetDirectoryName(file) is { } of
            && (of.StartsWith(Path.Combine(S.WorkFolder, "parts", "cars"), StringComparison.OrdinalIgnoreCase))) return file;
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
    /// <param name="textures">With the pictures the model is drawn with, printed over its finishes.</param>
    /// <param name="finishes">The user's finish per material name ("none" leaves one out), in place of the converter's.</param>
    public static async Task<SplitCar> SplitAsync(string model, VehicleInfo donor, string fit, int turns, string name, IReadOnlyDictionary<string, string>? finishes = null, bool textures = true)
    {
        var entry = donor.Models[0];
        var args = new List<string>
        {
            "car-split", model, "--game", S.GameFolder, "--entry", entry, "--donor-glb", await ConvertAsync(entry), "--fit", fit,
            "--out", Path.Combine(S.WorkFolder, "parts", "cars", $"{name}-on-{donor.Name}-{fit}{turns}")
        };
        if (turns > 0) args.AddRange(new[] { "--yaw", turns.ToString() });
        if (finishes is { Count: > 0 }) args.AddRange(new[] { "--finishes", JsonSerializer.Serialize(finishes) });
        if (!textures) args.AddRange(new[] { "--textures", "off" });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Fitting {Path.GetFileName(model)}");
        return new(node["parts"].Deserialize<List<SplitPart>>(Json) ?? new(), node["lights"].Deserialize<List<SplitLight>>(Json) ?? new(), UpgradesOf(node["forza"]), node["forza"]?.DeepClone(), node["seats"]?["down"]?.GetValue<float>() ?? 0,
            node["fit"]?["stance"].Deserialize<List<WheelStance>>(Json), (string?)node["driver"]?["wheel"],
            (string?)(node["fit"]?["warnings"] as JsonArray)?.FirstOrDefault(), (string?)node["cabin"], DriverAhead: node["driver"]?["ahead"]?.GetValue<float>() ?? 0);
    }

    /// <summary>
    /// Each material of a car model, as the converter takes it: its triangles, the finish it gets on the game car, the
    /// one it guessed, and whether it is a wheel's (the game car keeps its own wheels). Also the finishes there are.
    /// </summary>
    /// <remarks>Of a Forza car also what of it was changed, and its upgrades.</remarks>
    public static async Task<(List<CarMaterial> Materials, List<string> Finishes, List<string> Warnings, JsonNode? Forza)> MaterialsAsync(string model, int turns)
    {
        var args = new List<string> { "car-materials", model };
        if (turns > 0) args.AddRange(new[] { "--yaw", turns.ToString() });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, args), $"Reading the materials of {Path.GetFileName(model)}");
        return (node["materials"].Deserialize<List<CarMaterial>>(Json) ?? new(), node["finishes"].Deserialize<List<string>>(Json) ?? new(),
            node["warnings"].Deserialize<List<string>>(Json) ?? new(), node["forza"]?.DeepClone());
    }

    /// <summary>Writes the models of a part plan (see <see cref="PartProject.Plan"/>) into a mod's folder. Returns what could not be done.</summary>
    public static async Task<PartsBuilt> BuildPartsAsync(JsonObject plan, string folder)
    {
        var file = Path.Combine(S.WorkFolder, "parts", "plan.json");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, plan.ToJsonString());
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Core, new[] { "part-build", "--game", S.GameFolder, "--plan", file, "--out", folder }, onStdErrLine: line =>
        {
            try { if (JsonNode.Parse(line)?["status"]?.GetValue<string>() is { } said) EditMod.Said?.Invoke(said.Replace("...", "…")); }
            catch (JsonException) { }
        }), "Building the parts");
        var entries = (node["entries"] as JsonArray ?? new()).OfType<JsonObject>().ToList();
        var notes = entries.SelectMany(e => (e["notes"] as JsonArray ?? new()).Select(n => $"{Path.GetFileName((string?)e["entry"])}: {(string?)n}")).ToList();
        // the points of light of the new lamps, by the model (its details have the same)
        var points = new Dictionary<string, JsonObject>(StringComparer.OrdinalIgnoreCase);
        foreach (var e in entries)
            if (e["points"] is JsonObject p && p.Count > 0) points[VehicleLamps.ModelOf((string)e["entry"]!)] = (JsonObject)p.DeepClone();
        return new PartsBuilt(notes, points);
    }

    /// <summary>What a failed build says of the one part that can't be read or put on, or null when something else is wrong. With
    /// <c>leaveOut</c> in the plan that part is left out and told of in the notes.</summary>
    public static string? FailedPart(Exception ex) => ex is ToolException && ex.Message.IndexOf("This part can't be built", StringComparison.Ordinal) is >= 0 and var at ? ex.Message[at..] : null;

    /// <summary>What <see cref="BuildPartsAsync"/> tells of a build: its notes, and the points of light of the new lamps
    /// of each model, by their bones (<c>{"headlight_l": [[x, y, z], ...]}</c>, in the model's space).</summary>
    public sealed record PartsBuilt(List<string> Notes, Dictionary<string, JsonObject> Points);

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
    public static async Task MakeAddOnAsync(string folder, string donor, string name, string? title = null)
    {
        if (AddOnProblem(name, donor) is { } problem) throw new ToolException(problem);
        var models = Path.Combine(S.WorkFolder, "parts", "addon-models");
        if (Directory.Exists(models)) Directory.Delete(models, true);
        Directory.CreateDirectory(models);
        // the donor's models and add-on parts (bonnets, spoilers: <donor>_<part>) that the build changed or hid become the
        // new car's, so the donor's own stay as they are
        var own = new[] { donor, donor + "_mid", donor + "_hi" };
        foreach (var f in Directory.EnumerateFiles(folder, "*.z??", SearchOption.AllDirectories).Where(f => Path.GetExtension(f).ToLowerInvariant() is ".zft" or ".zdr").ToList())
        {
            var stem = Path.GetFileNameWithoutExtension(f);
            if (own.Contains(stem, StringComparer.OrdinalIgnoreCase) || stem.StartsWith(donor + "_", StringComparison.OrdinalIgnoreCase))
                File.Move(f, Path.Combine(models, Path.GetFileName(f).ToLowerInvariant()));
        }
        var result = await Vicerpf.ModAddonAsync(folder, donor, name, models, title: title);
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
        var result = await Vicerpf.ConvertTogetherAsync(entry, folder);
        if (!File.Exists(glb) || File.GetLastWriteTimeUtc(glb) <= File.GetLastWriteTimeUtc(archive)) throw new ToolException($"{entry} could not be converted.\n{result.Combined}");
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

/// <summary>A material of a car model to convert (gta6ts-core car-materials). <paramref name="Picture"/>: it is drawn with one.</summary>
public sealed record CarMaterial(string Name, int Parts, int Triangles, string Finish, string Guess, bool Wheel, float[]? Colour, bool Picture = false);
