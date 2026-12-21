using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A pack of an engine's recordings out of Forza Horizon 6.</summary>
public sealed record EnginePack(string Name, string File);

/// <summary>What a car of Forza is heard with in one place.</summary>
public sealed class EngineChannel
{
    public string Name { get; init; } = "";
    /// <summary>Where the pack is; null: it isn't there.</summary>
    public string? File { get; init; }
}

/// <summary>What a car of Forza sounds like, and every pack there is.</summary>
public sealed class ForzaEngine
{
    public EngineChannel? Engine { get; init; }
    public EngineChannel? Exhaust { get; init; }
    public List<EnginePack> Packs { get; init; } = new();
}

/// <summary>The engine sound a converted car gets: packs of Forza, or null for the game car's own.</summary>
public sealed record EngineSound(string? Engine, string? Exhaust);

/// <summary>
/// The engine sound of a converted car (gta6ts-core, forza_sound.rs). It goes into the mod as changes of the Sound Editor,
/// where it can be changed further; <c>vcs-sources/engine-sound.json</c> has which of them it made.
/// </summary>
public static class EngineSounds
{
    /// <summary><c>Host</c>: the car whose engine the recordings went into, by the hash of its name.</summary>
    private sealed record Kept(string? Engine, string? Exhaust, string Host, List<string> Keys, List<SoundSwap> Swaps);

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
    public static EngineSound? Of(string folder) => Read(folder) is { } k ? new(k.Engine, k.Exhaust) : null;

    /// <summary>What a car's zip is heard with. A sound mod's packs go before Forza's own.</summary>
    public static async Task<ForzaEngine> LookAsync(string zip)
    {
        var args = new List<string> { "forza-engine", zip };
        if (Directory.Exists(App.Settings.ForzaSounds)) args.AddRange(new[] { "--packs", App.Settings.ForzaSounds });
        // a modified car needn't lie in the game's folder
        if (Forza.FindCars() is { } cars) args.AddRange(new[] { "--stock", cars });
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Looking for the engine's sound").Deserialize<ForzaEngine>(Outfits.Json)!;
    }

    /// <summary>The cars whose engines the other mods use.</summary>
    private static HashSet<string> Taken(params string?[] but)
    {
        var skip = but.Where(b => b != null).Select(b => Path.GetFullPath(b!)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var mods = Directory.Exists(App.Settings.ProjectsFolder) ? Directory.EnumerateDirectories(App.Settings.ProjectsFolder) : Enumerable.Empty<string>();
        return mods.Where(m => !skip.Contains(Path.GetFullPath(m))).Select(m => Read(m)?.Host).OfType<string>().ToHashSet();
    }

    /// <summary>
    /// Gives the mod in <paramref name="build"/> the engine sound, or takes away the one it had. <paramref name="old"/>: the
    /// folder of the mod as it was, when it is saved again. Returns what there is to say about it, or null.
    /// </summary>
    public static async Task<string?> PutAsync(string? old, string folder, string build, string vehicle, EngineSound? sound)
    {
        var was = old == null ? null : Read(old);
        if (was == null && sound == null) return null;
        Directory.CreateDirectory(Path.GetDirectoryName(FileOf(build))!);
        var edits = new SoundEdits();
        edits.Load(build);
        // as it was, with what the Sound Editor did to it since
        if (was != null && sound == new EngineSound(was.Engine, was.Exhaust) && (edits.Changes.Count > 0 || edits.Swaps.Count > 0))
        {
            File.Copy(FileOf(old!), FileOf(build), true);
            return null;
        }
        var swaps = edits.Swaps.Where(s => was == null || !was.Swaps.Contains(s)).ToList();
        var changes = edits.Changes.Where(c => was == null || !was.Keys.Contains(c.Key)).ToList();
        string? said = null;
        if (sound != null)
        {
            var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"engine-{Guid.NewGuid():N}");
            try
            {
                var args = new List<string> { "forza-engine-plan", "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder, "--donor", vehicle, "--out", output };
                if (sound.Engine != null) args.AddRange(new[] { "--engine", sound.Engine });
                if (sound.Exhaust != null) args.AddRange(new[] { "--exhaust", sound.Exhaust });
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
                await File.WriteAllTextAsync(FileOf(build), JsonSerializer.Serialize(new Kept(sound.Engine, sound.Exhaust, host ?? $"{Vehicles.Joaat(vehicle):x8}", keys.ToList(), newSwaps), Outfits.Json));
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
        await edits.SaveAsync(build);
        return said;
    }
}
