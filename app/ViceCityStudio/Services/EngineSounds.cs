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

    /// <summary>The packs of <see cref="ExhaustLevels"/>, Stock first, with <c>|</c> between them; null when one isn't there.</summary>
    public string? LevelFiles => ExhaustLevels is { Count: 4 } l && l.All(x => x.File != null) ? string.Join("|", l.Select(x => x.File)) : null;
}

/// <summary>
/// The engine sound a converted car gets: packs of Forza, or null for the game car's own. <c>ExhaustLevels</c>: the exhaust
/// at Forza's Stock, Street, Sport and Race (<c>|</c> between them), for the game's stock exhaust and its three upgrades.
/// </summary>
public sealed record EngineSound(string? Engine, string? Exhaust, string? ExhaustLevels = null);

/// <summary>
/// The engine sound of a converted car (gta6ts-core, forza_sound.rs). It goes into the mod as changes of the Sound Editor,
/// where it can be changed further; <c>vcs-sources/engine-sound.json</c> has which of them it made.
/// </summary>
public static class EngineSounds
{
    /// <summary><c>Host</c>: the car whose engine the recordings went into, by the hash of its name. <c>Voice</c>: the car's sound that a new
    /// car made of <c>Car</c> has for its own, which no vehicle of the game uses; null when it sounds as <c>Car</c> does.</summary>
    private sealed record Kept(string? Engine, string? Exhaust, string Host, List<string> Keys, List<SoundSwap> Swaps, string? ExhaustLevels = null, string? Car = null, string? Voice = null, int Made = 0);

    /// <summary>How the sounds are made: goes up when those of older mods have to be made again. 1: banks no larger than the game has room for (a
    /// larger one isn't heard), and the turbo without the game's filter.</summary>
    private const int Making = 1;

    /// <summary>Takes the game's filter off the turbo of a car that gets another engine, if it has one and nothing was set of its sound.</summary>
    private static async Task ClearTurboAsync(SoundEdits edits, string car)
    {
        if (edits.HasTune(car)) return;
        var of = await Sounds.SetUpAsync(car);
        if (of.Turbo != null && SoundEdits.HasSpare(car, of)) edits.Set(new CarTune(car, Clear: true));
    }

    /// <summary>The car's sound of its own that the mod's new car has, by its hash, or null.</summary>
    public static string? VoiceOf(string folder) => Read(folder)?.Voice;

    private static string FileOf(string folder) => Path.Combine(folder, "vcs-sources", "engine-sound.json");

    private static Kept? Read(string folder)
    {
        if (!File.Exists(FileOf(folder))) return null;
        try { return JsonSerializer.Deserialize<Kept>(File.ReadAllText(FileOf(folder)), Outfits.Json); }
        catch (JsonException ex)
        {
            App.Log($"{FileOf(folder)}: {ex.Message}");
            return null;
        }
    }

    /// <summary>The engine sound of a saved conversion, or null.</summary>
    public static EngineSound? Of(string folder) => Read(folder) is { } k ? new(k.Engine, k.Exhaust, k.ExhaustLevels) : null;

    /// <summary>What a car's zip is heard with, or a GTA V car's glTF. A sound mod's packs go before Forza's own.</summary>
    public static async Task<ForzaEngine> LookAsync(string zip)
    {
        var args = new List<string> { "forza-engine", zip };
        if (Directory.Exists(App.Settings.ForzaSounds)) args.AddRange(new[] { "--packs", App.Settings.ForzaSounds });
        // a modified car needn't lie in the game's folder
        if (Forza.FindCars() is { } cars) args.AddRange(new[] { "--stock", cars });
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
        if (was != null && sound == new EngineSound(was.Engine, was.Exhaust, was.ExhaustLevels) && (edits.Changes.Count > 0 || edits.Swaps.Count > 0)
            && (addOn != null) == (was.Voice != null))   // one that became a new car, or was saved before those had their own, is made again
        {
            File.Copy(FileOf(old!), FileOf(build), true);
            if (was.Voice != null) await VoiceAsync(build, vehicle, addOn!, was.Voice);
            if (was.Made >= Making) return null;
            if (!edits.Changes.All(Sounds.HasSource)) return "The engine sound was made by an older version: choose it again if you don't hear it.";
            await ClearTurboAsync(edits, was.Voice ?? $"{Vehicles.Joaat(vehicle):x8}");
            await edits.SaveAsync(build);
            await File.WriteAllTextAsync(FileOf(build), JsonSerializer.Serialize(was with { Made = Making }, Outfits.Json));
            return null;
        }
        var swaps = edits.Swaps.Where(s => was == null || !was.Swaps.Contains(s)).ToList();
        var changes = edits.Changes.Where(c => was == null || !was.Keys.Contains(c.Key)).ToList();
        string? said = null, tuned = null;
        if (sound != null)
        {
            var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"engine-{Guid.NewGuid():N}");
            try
            {
                var args = new List<string> { "forza-engine-plan", "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder, "--donor", vehicle, "--out", output };
                if (sound.Engine != null) args.AddRange(new[] { "--engine", sound.Engine });
                if (sound.Exhaust != null) args.AddRange(new[] { "--exhaust", sound.Exhaust });
                if (sound.ExhaustLevels != null) args.AddRange(new[] { "--exhaust-levels", sound.ExhaustLevels });
                if (addOn != null) args.Add("--new-car");
                if (Taken(folder, build) is { Count: > 0 } taken) args.AddRange(new[] { "--taken", string.Join(",", taken) });
                var plan = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Making the engine's sound");
                var newSwaps = plan["swaps"].Deserialize<List<SoundSwap>>(Outfits.Json)!;
                var made = new List<SoundChange>();
                foreach (var s in plan["sounds"]!.AsArray())
                    made.Add(new SoundChange(s!["bank"]!.GetValue<string>(), s["id"]!.GetValue<string>())
                    {
                        Source = await Sounds.TakeAsync(s["file"]!.GetValue<string>()),
                        Title = s["title"]!.GetValue<string>(),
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
                await File.WriteAllTextAsync(FileOf(build), JsonSerializer.Serialize(new Kept(sound.Engine, sound.Exhaust, spare ?? host ?? $"{Vehicles.Joaat(vehicle):x8}", keys.ToList(), newSwaps, sound.ExhaustLevels, vehicle, voice, Making), Outfits.Json));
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
        if (tuned != null) await ClearTurboAsync(edits, tuned);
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
