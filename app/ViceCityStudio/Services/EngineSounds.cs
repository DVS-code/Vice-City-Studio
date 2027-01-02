using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A pack of an engine's recordings out of Forza Horizon 6, or (<c>GtaV</c>) the engine and exhaust of a GTA V car in one file.</summary>
public sealed record EnginePack(string Name, string File, bool GtaV = false);

/// <summary>What a car of Forza is heard with in one place.</summary>
public sealed class EngineChannel
{
    public string Name { get; init; } = "";
    /// <summary>Where the pack is; null: it isn't there.</summary>
    public string? File { get; init; }
}

/// <summary>The exhaust of a car of Forza at one of its upgrades (Stock, Street, Sport, Race).</summary>
public sealed class EngineLevel
{
    public string Level { get; init; } = "";
    public string? Name { get; init; }
    public string? File { get; init; }
}

/// <summary>What a car of Forza sounds like, and every pack there is.</summary>
public sealed class ForzaEngine
{
    public EngineChannel? Engine { get; init; }
    /// <summary>The exhaust at its most upgrade.</summary>
    public EngineChannel? Exhaust { get; init; }
    /// <summary>The exhaust at Stock, Street, Sport and Race; null when it is the same at all of them.</summary>
    public List<EngineLevel>? ExhaustLevels { get; init; }
    public List<EnginePack> Packs { get; init; } = new();
    /// <summary>The intake, where most of a turbo is heard; which of a pack's speeds is heard at one of the engine's; and its blow-off valve.</summary>
    public EngineChannel? Intake { get; init; }
    public double? Scale { get; init; }
    public string? Valve { get; init; }
    /// <summary>The kind of its turbo (SportsCar, Diesel ...).</summary>
    public string? Turbo { get; init; }
    /// <summary>The bank of its backfire (V8, I4 ...).</summary>
    public string? Backfire { get; init; }

    /// <summary>All of it, for a car to get; null when it has no engine or exhaust here.</summary>
    public EngineSound? Whole(bool vanilla) => Engine?.File == null && Exhaust?.File == null ? null
        : new(Engine?.File, Exhaust?.File, LevelFiles, Intake?.File, Scale, Valve, vanilla, BlowOff.HasTurbo(Engine?.File) ? Turbo : null);

    /// <summary>The packs of <see cref="ExhaustLevels"/>, Stock first, with <c>|</c> between them; null when one isn't there.</summary>
    public string? LevelFiles => ExhaustLevels is { Count: 4 } l && l.All(x => x.File != null) ? string.Join("|", l.Select(x => x.File)) : null;
}

/// <summary>
/// The engine sound a converted car gets: packs of Forza, or null for the game car's own. <c>ExhaustLevels</c>: the exhaust
/// at Forza's Stock, Street, Sport and Race (<c>|</c> between them), for the game's stock exhaust and its three upgrades.
/// <c>Intake</c> goes into the engine, and so does the blow-off valve, <c>Valve</c> (null: the usual one with a turbo; see <see cref="BlowOff.None"/>). <c>Vanilla</c>: Forza's own sounds, not those a sound mod changed.
/// </summary>
public sealed record EngineSound(string? Engine, string? Exhaust, string? ExhaustLevels = null, string? Intake = null, double? Scale = null, string? Valve = null, bool Vanilla = false, string? Turbo = null, double Cams = 0);

/// <summary>
/// The engine sound of a converted car (gta6ts-core, forza_sound.rs). It goes into the mod as changes of the Sound Editor,
/// where it can be changed further; <c>vcs-sources/engine-sound.json</c> has which of them it made.
/// </summary>
public static class EngineSounds
{
    /// <summary><c>Host</c>: the car whose engine the recordings went into, by the hash of its name. <c>Voice</c>: the car's sound that a new
    /// car made of <c>Car</c> has for its own, which no vehicle of the game uses; null when it sounds as <c>Car</c> does.</summary>
    private sealed record Kept(string? Engine, string? Exhaust, string Host, List<string> Keys, List<SoundSwap> Swaps, string? ExhaustLevels = null, string? Car = null, string? Voice = null, int Made = 0,
        string? Intake = null, double? Scale = null, string? Valve = null, bool Vanilla = false, string? Turbo = null, double Cams = 0)
    {
        [System.Text.Json.Serialization.JsonIgnore]
        public EngineSound Sound => new(Engine, Exhaust, ExhaustLevels, Intake, Scale, Valve, Vanilla, Turbo, Cams);
    }

    /// <summary>How the sounds are made: goes up when those of older mods have to be made again. 1: banks no larger than the game has room for (a
    /// larger one isn't heard), and the turbo without the game's filter. 2: with the intake, as loud as Forza has each part. 3: with the blow-off valve as loud as Forza has it.</summary>
    private const int Making = 3;

    /// <summary>What an engine sound made before had not: the intake that goes with the engine, and no exhaust of an engine without a turbo on one that has it.</summary>
    private static async Task<EngineSound> CompleteAsync(EngineSound s)
    {
        if (s.Engine == null || s.Intake != null || !File.Exists(s.Engine)) return s;
        var levels = s.ExhaustLevels?.Split('|');
        if (levels != null && BlowOff.HasTurbo(s.Engine))
            for (int i = 0; i < levels.Length; i++)
                if (!BlowOff.HasTurbo(levels[i])) levels[i] = levels.LastOrDefault(l => BlowOff.HasTurbo(l)) ?? levels[i];
        return s with { Intake = IntakeOf(s.Engine, (await PacksAsync(s.Vanilla)).Packs), ExhaustLevels = levels == null ? null : string.Join("|", levels) };
    }

    /// <summary>The intake that goes with an engine: the one of its name, or else of the same kind.</summary>
    public static string? IntakeOf(string engine, List<EnginePack> packs)
    {
        var name = Path.GetFileNameWithoutExtension(engine);
        if (!name.EndsWith("_Eng", StringComparison.OrdinalIgnoreCase)) return null;
        var intakes = packs.Where(p => p.Name.EndsWith("_Int", StringComparison.OrdinalIgnoreCase)).ToList();
        var words = name.Split('_');
        return (intakes.FirstOrDefault(p => p.Name.Equals(name[..^4] + "_Int", StringComparison.OrdinalIgnoreCase))
            ?? intakes.Where(p => p.Name.Split('_').ElementAtOrDefault(1) == words.ElementAtOrDefault(1))
                .MaxBy(p => p.Name.Split('_').Zip(words).Count(w => w.First.Equals(w.Second, StringComparison.OrdinalIgnoreCase))))?.File;
    }

    /// <summary>The car of Forza that a saved conversion was made of, by the name its mod got; null when it isn't one of the user's Forza.</summary>
    public static string? CarOf(string folder)
    {
        if (Forza.FindCars() is not { } cars) return null;
        var mod = Path.GetFileName(folder.TrimEnd('\\', '/'));
        return Directory.EnumerateFiles(cars, "*.zip").Where(z => ModInstaller.NameOf(Path.GetFileNameWithoutExtension(z)) is var name
            && (mod.StartsWith(name + "-on-", StringComparison.OrdinalIgnoreCase) || mod.StartsWith(name + "-as-", StringComparison.OrdinalIgnoreCase))).FirstOrDefault();
    }

    internal static List<string> From(bool vanilla, bool cars = true)
    {
        var args = new List<string>();
        if (vanilla) args.Add("--original");
        else if (Directory.Exists(App.Settings.ForzaSounds)) args.AddRange(new[] { "--packs", App.Settings.ForzaSounds });
        // a modified car needn't lie in the game's folder
        if (cars && Forza.FindCars() is { } own) args.AddRange(new[] { "--stock", own });
        return args;
    }

    /// <summary>Every engine, exhaust and intake of the user's Forza.</summary>
    public static async Task<ForzaEngine> PacksAsync(bool vanilla)
    {
        if (Forza.FindCars() is not { } cars) return new();
        var args = new List<string> { "forza-engine", Path.Combine(cars, "any.zip") };
        args.AddRange(From(vanilla));
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Looking for Forza's engines").Deserialize<ForzaEngine>(Outfits.Json)!;
    }

    private static async Task<List<string>> PlanArgsAsync(EngineSound sound, string vehicle, string output, bool valve = true)
    {
        var args = new List<string> { "forza-engine-plan", "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder, "--donor", vehicle, "--out", output };
        if (sound.Engine != null) args.AddRange(new[] { "--engine", sound.Engine });
        if (sound.Exhaust != null) args.AddRange(new[] { "--exhaust", sound.Exhaust });
        if (sound.ExhaustLevels != null) args.AddRange(new[] { "--exhaust-levels", sound.ExhaustLevels });
        if (sound.Intake != null && File.Exists(sound.Intake)) args.AddRange(new[] { "--intake", sound.Intake });
        if (sound.Scale is { } scale) args.AddRange(new[] { "--scale", scale.ToString(System.Globalization.CultureInfo.InvariantCulture) });
        if (sound.Cams > 0) args.AddRange(new[] { "--cams", sound.Cams.ToString(System.Globalization.CultureInfo.InvariantCulture) });
        if (valve && await BlowOff.FileAsync(sound) is { } blow) args.AddRange(new[] { "--valve", blow });
        args.AddRange(From(sound.Vanilla));
        return args;
    }

    private static (EngineSound Sound, EngineRecordings? Recordings)? Heard;

    /// <summary>An engine of Forza to hear on the dyno, as a car would get it.</summary>
    public static async Task<EngineRecordings?> HearAsync(EngineSound sound)
    {
        if (Heard is { } last && last.Sound == sound) return last.Recordings;
        var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"engine-{Guid.NewGuid():N}");
        try
        {
            // any car with an engine will do: only the sound files are taken
            var plan = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, await PlanArgsAsync(sound, "penumbraff", output, valve: false)), "Reading Forza's engine");
            var idles = new Dictionary<string, double>();
            foreach (var s in plan["sounds"]!.AsArray())
                if (s!["rpmFrom"]?.GetValue<double>() is { } rpm) idles.TryAdd(Path.GetFileNameWithoutExtension(s["file"]!.GetValue<string>()).Split('-')[0], rpm);
            var files = Directory.EnumerateFiles(output, "*.wav").Order(StringComparer.Ordinal).Select(f => (Role: Path.GetFileNameWithoutExtension(f).Split('-')[0], File: f))
                .Where(f => f.Role.StartsWith("engine_") || f.Role.StartsWith("exhaust_")).DistinctBy(f => f.Role).ToList();
            var heard = await Task.Run(() => EngineRecordings.Read(files, false, idles));
            // the turbo's own sounds go over the engine's, as in Forza
            if (heard != null && BlowOff.HasTurbo(sound.Engine))
            {
                var turbo = sound.Turbo ?? "SportsCar";
                var whistle = await BlowOff.WhistleOfAsync(turbo, sound.Vanilla) is { } w ? await BlowOff.WhistleAsync(w) : null;
                var valves = await BlowOff.AllAsync(sound);
                await Task.Run(() => heard.Boost(whistle, valves));
            }
            Heard = (sound, heard);
            return heard;
        }
        finally { if (Directory.Exists(output)) Directory.Delete(output, true); }
    }

    /// <summary>Gives the Forza engine in a mod another blow-off valve, or none, and its cams (0: as it comes, to 1: the choppiest idle).</summary>
    public static async Task SetUpAsync(string folder, string? valve, double cams)
    {
        if (Read(folder) is not { Car: { } vehicle } was) return;
        await PutAsync(folder, folder, folder, vehicle, PartProject.AddOnOf(Path.Combine(folder, PartProject.FileName)), was.Sound with { Valve = valve ?? BlowOff.None, Cams = cams });
    }

    /// <summary>Gives a converted car that is saved another engine of Forza. A mod that has Forza's backfire pops gets those of
    /// <paramref name="pops"/>, the car's own; one with the game's keeps them, as every car in the game has the same.</summary>
    public static async Task<string?> ChangeAsync(string folder, string vehicle, string? addOn, EngineSound sound, string? pops = null)
    {
        var said = await PutAsync(folder, folder, folder, vehicle, addOn, sound);
        // the turbo was set before: its whistle is the other car's
        var edits = new SoundEdits();
        edits.Load(folder);
        var car = VoiceOf(folder) ?? $"{Vehicles.Joaat(vehicle):x8}";
        if (sound.Turbo != null && edits.HasTune(car))
        {
            var now = edits.Tune(car);
            var tune = now with { Valve = null, Whistle = now.Whistle?.StartsWith(BlowOff.Own) == true ? now.Whistle : await BlowOff.WhistleOfAsync(sound.Turbo, sound.Vanilla) ?? now.Whistle };
            if (tune != now)
            {
                edits.Set(tune);
                await edits.SaveAsync(folder);
            }
        }
        var look = Backfire.Read(folder);
        if (pops == null || look.Pops == null) return said;
        var all = Backfire.Banks();
        var bank = new[] { sound.Vanilla ? BlowOff.Vanilla + pops : pops, pops }.FirstOrDefault(all.Contains);
        if (bank != null && bank != look.Pops) await Backfire.SaveAsync(folder, look with { Pops = bank });
        return said;
    }

    /// <summary>Takes the game's filter off the turbo of a car that gets another engine, if it has one and nothing was set of its sound. One
    /// that gets a turbo engine from Forza gets its whistle from there too.</summary>
    private static async Task ClearTurboAsync(SoundEdits edits, string car, EngineSound? sound)
    {
        if (edits.HasTune(car)) return;
        var of = await Sounds.SetUpAsync(car);
        if (of.Turbo != null && SoundEdits.HasSpare(car, of)) edits.Set(new CarTune(car, Clear: true, Whistle: await BlowOff.WhistleOfAsync(sound?.Turbo, sound?.Vanilla == true)));
    }

    /// <summary>The car's sound of its own that the mod's new car has, by its hash, or null.</summary>
    public static string? VoiceOf(string folder) => Read(folder)?.Voice;

    /// <summary>What a vehicle's sounds go by in a mod: the new car's own when the mod makes one of this vehicle, or its name's hash.</summary>
    public static string SoundsOf(string folder, string vehicle) =>
        Read(folder) is { Voice: { } voice, Car: { } car } && car.Equals(vehicle, StringComparison.OrdinalIgnoreCase) ? voice : $"{Vehicles.Joaat(vehicle):x8}";

    private static string FileOf(string folder) => Path.Combine(folder, "vcs-sources", "engine-sound.json");

    private static Kept? Read(string folder)
    {
        if (!File.Exists(FileOf(folder))) return null;
        try { return JsonSerializer.Deserialize<Kept>(File.ReadAllText(FileOf(folder)), Outfits.Json); }
        catch (JsonException ex)
        {
            ProjectFile.Damaged(FileOf(folder), ex);
            return null;
        }
    }

    /// <summary>The engine sound of a saved conversion, or null.</summary>
    public static EngineSound? Of(string folder) => Read(folder)?.Sound;

    /// <summary>What a car's zip is heard with, or a GTA V car's glTF. A sound mod's packs go before Forza's own.</summary>
    public static async Task<ForzaEngine> LookAsync(string zip, bool vanilla = false)
    {
        var args = new List<string> { "forza-engine", zip };
        args.AddRange(From(vanilla));
        if (Directory.Exists(Fivem.SoundsOf(zip))) args.AddRange(new[] { "--beside", Fivem.SoundsOf(zip) });
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Looking for the engine's sound").Deserialize<ForzaEngine>(Outfits.Json)!;
    }

    /// <summary>The cars whose engines the other mods use.</summary>
    private static HashSet<string> Taken(params string?[] but)
    {
        var skip = but.Where(b => b != null).Select(b => Path.GetFullPath(b!)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var mods = Directory.Exists(App.Settings.ProjectsFolder) ? Directory.EnumerateDirectories(App.Settings.ProjectsFolder) : Enumerable.Empty<string>();
        return mods.Where(m => !skip.Contains(Path.GetFullPath(m))).Select(Read).OfType<Kept>()
            .SelectMany(k => k.Voice == null ? new[] { k.Host } : new[] { k.Host, $"voice:{k.Voice}" }).ToHashSet();
    }

    /// <summary>
    /// Gives the mod in <paramref name="build"/> the engine sound, or takes away the one it had. <paramref name="old"/>: the
    /// folder of the mod as it was, when it is saved again. <paramref name="addOn"/>: the new car the mod makes of the vehicle, which
    /// gets a sound of its own. Returns what there is to say about it, or null.
    /// </summary>
    public static async Task<string?> PutAsync(string? old, string folder, string build, string vehicle, string? addOn, EngineSound? sound)
    {
        var was = old == null ? null : Read(old);
        if (was == null && sound == null) return null;
        Directory.CreateDirectory(Path.GetDirectoryName(FileOf(build))!);
        var edits = new SoundEdits();
        edits.Load(build);
        // as it was, with what the Sound Editor did to it since
        if (was != null && sound == was.Sound && (was.Made >= Making || was.Engine == null || !File.Exists(was.Engine)) && (edits.Changes.Count > 0 || edits.Swaps.Count > 0)
            && (addOn != null) == (was.Voice != null))   // one that became a new car, or was saved before those had their own, is made again
        {
            if (!Path.GetFullPath(old!).Equals(Path.GetFullPath(build), StringComparison.OrdinalIgnoreCase)) File.Copy(FileOf(old!), FileOf(build), true);
            if (was.Voice != null) await VoiceAsync(build, vehicle, addOn!, was.Voice);
            // saved before the pops were raised over it
            bool pops = await Backfire.OverEngineAsync(build, edits);
            if (was.Made >= Making || was.Made == 1)
            {
                if (pops) await edits.SaveAsync(build);
                return null;
            }
            if (!edits.Changes.All(Sounds.HasSource)) return "The engine sound was made by an older version: choose it again if you don't hear it.";
            await ClearTurboAsync(edits, was.Voice ?? $"{Vehicles.Joaat(vehicle):x8}", was.Sound);
            await edits.SaveAsync(build);
            await File.WriteAllTextAsync(FileOf(build), JsonSerializer.Serialize(was with { Made = Making }, Outfits.Json));
            return null;
        }
        var swaps = edits.Swaps.Where(s => was == null || !was.Swaps.Contains(s)).ToList();
        var changes = edits.Changes.Where(c => was == null || !was.Keys.Contains(c.Key)).ToList();
        string? said = null, tuned = null;
        if (sound != null)
        {
            sound = await CompleteAsync(sound);
            var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"engine-{Guid.NewGuid():N}");
            try
            {
                var args = await PlanArgsAsync(sound, vehicle, output);
                if (addOn != null) args.Add("--new-car");
                async Task<ToolResult> PlanAsync(HashSet<string> taken) =>
                    await ToolRunner.RunAsync(Vehicles.Core, taken.Count == 0 ? args : args.Concat(new[] { "--taken", string.Join(",", taken) }));
                var taken = Taken(folder, build);
                var planned = await PlanAsync(taken);
                // all are taken, its own too (by a copy of this mod): it keeps the one it has
                if (planned.ExitCode != 0 && was?.Host is { } mine && taken.Remove(mine)) planned = await PlanAsync(taken);
                var plan = ToolRunner.ParseJson(planned, "Making the engine's sound");
                var newSwaps = plan["swaps"].Deserialize<List<SoundSwap>>(Outfits.Json)!;
                var made = new List<SoundChange>();
                foreach (var s in plan["sounds"]!.AsArray())
                    made.Add(new SoundChange(s!["bank"]!.GetValue<string>(), s["id"]!.GetValue<string>())
                    {
                        Source = await Sounds.TakeAsync(s["file"]!.GetValue<string>()),
                        Title = s["title"]!.GetValue<string>(),
                        Gain = s["gain"]?.GetValue<double>() ?? 0,
                        RpmFrom = s["rpmFrom"]?.GetValue<double>(),
                        RpmTo = s["rpmTo"]?.GetValue<double>()
                    });
                var keys = made.Select(m => m.Key).ToHashSet();
                swaps = swaps.Where(s => !newSwaps.Any(n => n.Car == s.Car && n.Slot == s.Slot)).Concat(newSwaps).ToList();
                changes = changes.Where(c => !keys.Contains(c.Key)).Concat(made).ToList();
                var host = plan["host"]?.GetValue<string>();
                // an engine no car has (a spare), or the car's whose engine it took: no other mod can take it then
                var spare = plan["spare"]?.GetValue<string>();
                var voice = plan["voice"]?.GetValue<string>();
                await File.WriteAllTextAsync(FileOf(build), JsonSerializer.Serialize(new Kept(sound.Engine, sound.Exhaust, spare ?? host ?? $"{Vehicles.Joaat(vehicle):x8}", keys.ToList(), newSwaps, sound.ExhaustLevels, vehicle, voice, Making, sound.Intake, sound.Scale, sound.Valve, sound.Vanilla, sound.Turbo, sound.Cams), Outfits.Json));
                tuned = voice ?? $"{Vehicles.Joaat(vehicle):x8}";
                if (voice != null) await VoiceAsync(build, vehicle, addOn!, voice);
                else if (addOn != null) said = "Your other new cars use every sound there is for them, so the car it is built on sounds like it too.";
                if (host != null)
                {
                    var all = await Vehicles.AllAsync();
                    string Name(string hash) => all.FirstOrDefault(v => $"{Vehicles.Joaat(v.Name):x8}" == hash)?.Title ?? hash;
                    said = $"The engine sound took the place of the {Name(host)}'s, which now sounds like the {all.First(v => v.Name == vehicle).Title} did.";
                }
            }
            finally
            {
                if (Directory.Exists(output)) Directory.Delete(output, true);
            }
        }
        edits.Put(swaps, changes);
        if (tuned != null) await ClearTurboAsync(edits, tuned, sound);
        if (tuned != null) await Backfire.OverEngineAsync(build, edits);
        await edits.SaveAsync(build);
        return said;
    }

    /// <summary>Has the new car in <paramref name="build"/> sound as the car's sound <paramref name="voice"/>.</summary>
    private static async Task VoiceAsync(string build, string vehicle, string addOn, string voice)
    {
        var changes = Path.Combine(build, VehicleChanges.OwnFile.Replace('/', Path.DirectorySeparatorChar));
        var result = await Vicerpf.ModAddonAsync(build, vehicle, addOn, null, File.Exists(changes) ? changes : null, infoOnly: true, sound: $"0x{voice}");
        if (result.ExitCode != 0) throw new ToolException($"The sound of {addOn} could not be set.\n{result.Combined}");
    }
}
