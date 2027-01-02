using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>
/// The blow-off valves of the user's Forza Horizon 6 (banks <c>BOV_*</c>; gta6ts-core <c>blow-off-forza</c>), heard when a car with an engine of
/// Forza lifts off (<see cref="EngineSound.Valve"/>), and the whistles of its turbos (<see cref="CarTune.Whistle"/>). Forza's files are only read; what is taken from them is kept in the work folder.
/// </summary>
public static partial class BlowOff
{
    /// <summary>What a turbo car from Forza gets at first.</summary>
    public const string Usual = "Street";

    private static string Folder => Path.Combine(App.Settings.WorkFolder, "sounds", "blow-off");
    private static List<string>? _names, _whistles;
    /// <summary>What a name of Forza's own starts with, where a sound mod has changed them.</summary>
    internal const string Vanilla = "vanilla-";

    /// <summary>What a whistle's name starts with when it is a file of the user's; the file's name in the work folder follows.</summary>
    internal const string Own = "own:";

    /// <summary>The names of Forza's valves; none without Forza.</summary>
    public static async Task<IReadOnlyList<string>> NamesAsync()
    {
        if (_names != null) return _names;
        if (Backfire.ForzaRoot() is not { } forza) return Array.Empty<string>();
        try
        {
            var all = new List<string>();
            foreach (var vanilla in Forza.HasModdedSounds ? new[] { false, true } : new[] { true })
            {
                if (Forza.Banks(vanilla) is not { } folder) continue;
                var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "blow-off-forza", "--forza", forza, "--folder", folder }), "Reading Forza's blow-off valves");
                all.AddRange(node["banks"]!.AsArray().Select(b => (vanilla && Forza.HasModdedSounds ? Vanilla : "") + Plainly(b!.GetValue<string>())).Distinct());
            }
            return _names = all;
        }
        catch (ToolException ex)
        {
            App.Log($"blow-off valves: {ex.Message}");
            return Array.Empty<string>();
        }
    }

    /// <summary>The kinds of turbo Forza has (<c>Turbo_Turbine_SportsCar_Tbo</c>: SportsCar); none without Forza.</summary>
    public static async Task<IReadOnlyList<string>> WhistlesAsync()
    {
        if (_whistles != null) return _whistles;
        if (Forza.FindCars() is not { } cars) return Array.Empty<string>();
        try
        {
            var all = new List<string>();
            foreach (var vanilla in Forza.HasModdedSounds ? new[] { false, true } : new[] { true })
            {
                var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "turbo-forza", "--cars", cars }.Concat(EngineSounds.From(vanilla, false))), "Reading Forza's turbos");
                all.AddRange(node["turbos"]!.AsArray().Select(b => (vanilla && Forza.HasModdedSounds ? Vanilla : "") + b!.GetValue<string>()));
            }
            return _whistles = all;
        }
        catch (ToolException ex)
        {
            App.Log($"turbos: {ex.Message}");
            return Array.Empty<string>();
        }
    }

    /// <summary>The whistle a car has in Forza when it is there; null: the game's.</summary>
    internal static async Task<string?> WhistleOfAsync(string? name, bool vanilla)
    {
        if (name == null) return null;
        var all = await WhistlesAsync();
        return (vanilla ? new[] { Vanilla + name, name } : new[] { name }).FirstOrDefault(all.Contains);
    }

    /// <summary>A valve is there three times, for little boost to a lot (<c>Street_Small</c>, <c>_Medium</c>, <c>_Large</c>): all of them by one name.</summary>
    private static string Plainly(string bank) => Sizes.Aggregate(bank, (n, s) => n.EndsWith(s) ? n[..^s.Length] : n);
    private static readonly string[] Sizes = { "_Small", "_Medium", "_Large" };

    /// <summary>What an engine without a valve has for its name.</summary>
    public const string None = "";

    /// <summary>The valve of an engine: the one it names, or a usual one when it has a turbo; null for none.</summary>
    internal static async Task<string?> OfAsync(EngineSound sound) =>
        sound.Valve == None || (sound.Valve == null && !HasTurbo(sound.Engine)) || sound.Engine == null ? null : await OfAsync(sound.Valve, sound.Vanilla);

    /// <summary>The sound of an engine's valve; null for none.</summary>
    internal static async Task<string?> FileAsync(EngineSound sound) => await OfAsync(sound) is { } name ? (await FilesAsync(name))[^1].FirstOrDefault() : null;

    /// <summary>The sounds of an engine's valve, for little boost to a lot; none without one.</summary>
    internal static async Task<IReadOnlyList<string[]>> AllAsync(EngineSound sound) => await OfAsync(sound) is { } name ? await FilesAsync(name) : Array.Empty<string[]>();

    private static async Task<string?> OfAsync(string? name, bool vanilla)
    {
        var all = await NamesAsync();
        return new[] { name == null ? null : Plainly(name), Usual }.OfType<string>().SelectMany(n => vanilla ? new[] { Vanilla + n, n } : new[] { n }).FirstOrDefault(all.Contains);
    }

    /// <summary><c>SportsCarStreet_Medium</c> as "Modded: Sports car street, medium".</summary>
    public static string Title(string name)
    {
        if (name.StartsWith(Vanilla)) return $"Vanilla: {Plain(name[Vanilla.Length..])}";
        return $"{(Forza.HasModdedSounds ? "Modded" : "Forza")}: {Plain(name)}";
    }

    private static string Plain(string name)
    {
        var words = Humps().Replace(name.Split('_')[0], " ").Split(' ').Select((w, i) => i == 0 || w.Length > 1 && w.All(char.IsUpper) ? w : w.ToLowerInvariant());
        return string.Join(" ", words) + (name.Split('_') is { Length: > 1 } p ? $", {p[1].ToLowerInvariant()}" : "");
    }

    /// <summary>A car's tune for the backend: its whistle and its flutter by their sound files.</summary>
    internal static async Task<object> PlanAsync(CarTune t) => new
    {
        car = t.Car, turbo = t.Turbo, clear = t.Clear, spare = t.Spare, whistle = t.Whistle == null ? null : await WhistleAsync(t.Whistle),
        flutter = t.Flutter == null ? null : Sounds.Source(t.Flutter) ?? throw new ToolException($"{t.FlutterTitle} isn't on this PC. Choose the flutter again."), flutterGain = t.FlutterGain
    };

    /// <summary>A whistle for the dyno, a plain .wav: the user's own the way the game gets it.</summary>
    internal static async Task<string> HeardAsync(string name) => await WhistleAsync(name) is var file && name.StartsWith(Own) ? await Sounds.TurboAsync(file, false) : file;

    internal static async Task<string> WhistleAsync(string name)
    {
        if (name.StartsWith(Own)) return Sounds.Source(name[Own.Length..]) ?? throw new ToolException("The turbo's own whistle isn't on this PC. Choose its file again.");
        // versions before 0.7.6 kept stock whistles as modded ones: theirs had other names
        bool vanilla = name.StartsWith(Vanilla) || !Forza.HasModdedSounds;
        var file = Path.Combine(Folder, "whistles", (vanilla ? "stock-" : "modded-") + (name.StartsWith(Vanilla) ? name[Vanilla.Length..] : name) + ".wav");
        if (File.Exists(file)) return file;
        if (Forza.FindCars() is not { } cars) throw new ToolException("The turbo has a whistle from Forza Horizon 6, which isn't on this PC. Choose the game's.");
        var args = new[] { "turbo-forza", "--cars", cars, "--kind", name.StartsWith(Vanilla) ? name[Vanilla.Length..] : name, "--out", file }.Concat(EngineSounds.From(vanilla, false));
        ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Reading Forza's turbo");
        return file;
    }

    /// <summary>A valve's sound files, for little boost to a lot.</summary>
    private static async Task<string[][]> FilesAsync(string name)
    {
        bool vanilla = name.StartsWith(Vanilla) || !Forza.HasModdedSounds;
        var (plain, at) = (name.StartsWith(Vanilla) ? name[Vanilla.Length..] : name, Path.Combine(Folder, vanilla ? "vanilla" : "modded"));
        var all = new List<string[]>();
        foreach (var bank in Sizes.Select(s => plain + s).Append(plain))
        {
            string[] Files() => Directory.Exists(Path.Combine(at, bank)) ? Directory.EnumerateFiles(Path.Combine(at, bank), "*.wav").Order(StringComparer.Ordinal).ToArray() : Array.Empty<string>();
            if (Files() is { Length: > 0 } had) { all.Add(had); continue; }
            if (Backfire.ForzaRoot() is not { } forza || Forza.Banks(vanilla) is not { } folder) throw new ToolException("The car has a blow-off valve from Forza Horizon 6, which isn't on this PC. Choose none.");
            // a few have one size
            if (!File.Exists(Path.Combine(folder, $"BOV_{bank}.assets.bank"))) continue;
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "blow-off-forza", "--forza", forza, "--folder", folder, "--bank", bank, "--out", at }), "Reading Forza's blow-off valve");
            if (Files() is { Length: > 0 } made) all.Add(made);
        }
        return all.Count > 0 ? all.ToArray() : throw new ToolException($"Forza has no blow-off valve named {plain}. Choose another.");
    }

    /// <summary>Whether a Forza engine has a turbo, by its name: <c>G_I4TC_Asian_Sport_1_Eng</c>, <c>G_V6TTM_...</c>.</summary>
    public static bool HasTurbo(string? engine) => engine != null && Turbo().IsMatch(Path.GetFileName(engine));

    [GeneratedRegex("(?<=[a-z])(?=[A-Z])")]
    private static partial Regex Humps();

    [GeneratedRegex(@"^\w_[A-Z]+\d*T")]
    private static partial Regex Turbo();
}
