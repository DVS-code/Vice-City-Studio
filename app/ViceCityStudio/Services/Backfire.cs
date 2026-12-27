using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>
/// How the backfire looks and sounds in a mod. The flame is the game's effect <c>veh_exhaust_backfire</c> in its vehicle
/// effects (<see cref="Entry"/>), written with another colour and size (gta6ts-core <c>backfire-build</c>). The pops are
/// recordings the engines share; Forza Horizon 6's backfire sounds take their place through the Sound Editor's list of
/// changes, as the engine sound import does. Both are the same for every car.
/// </summary>
/// <param name="Colour">The flame's colour (0..1 each); null: the game's orange.</param>
/// <param name="Size">The flame's size against the game's.</param>
/// <param name="Life">How long the flame burns against the game's tenth of a second.</param>
/// <param name="Pops">The Forza backfire bank the pops come from (<c>V8</c>); null: the game's own.</param>
/// <param name="Kind">Which pops: <c>both</c>, <c>bangs</c> or <c>crackles</c>.</param>
/// <param name="Loud">How much louder than the game's the pops of every car are, in decibels. The game turns them down until the engine covers them.
/// Null: nobody chose, so Forza's pops and a converted car's own engine make them <see cref="Usual"/>.</param>
/// <param name="Keys">The sounds the pops changed (as the Sound Editor knows them), so they go back when the pops do.</param>
public sealed record BackfireLook(double[]? Colour, double Size, string? Pops, string Kind, List<string>? Keys = null, double? Loud = null, double Life = 1)
{
    public static readonly BackfireLook Stock = new(null, 1, null, "both");

    /// <summary>The loudest there is (the backend holds to the same), and what Forza's pops are given when they are picked: with it they stand out over a converted engine.</summary>
    public const double Loudest = 12, Usual = 8;

    public bool SameAs(BackfireLook o) =>
        (Colour == null ? o.Colour == null : o.Colour != null && Colour.SequenceEqual(o.Colour)) && Math.Abs(Size - o.Size) < 0.001 && Math.Abs(Life - o.Life) < 0.001 && Pops == o.Pops && (Pops == null || Kind == o.Kind) && Loud == o.Loud;

    /// <summary>The decibels the pops are louder than the game's.</summary>
    [System.Text.Json.Serialization.JsonIgnore] public double Over => Loud ?? 0;

    [System.Text.Json.Serialization.JsonIgnore] public bool IsStock => FlameIsStock && Pops == null && Over == 0;


    [System.Text.Json.Serialization.JsonIgnore] public bool FlameIsStock => Colour == null && Math.Abs(Size - 1) < 0.001 && Math.Abs(Life - 1) < 0.001;
}

public static class Backfire
{
    public const string FileName = "backfire.json";
    public const string Entry = "data.rpf/data/effects/ptfx/fxlists.rpf/veh_core.zpt";
    /// <summary>The game's flame, as the light it casts (ptxu_Light).</summary>
    public static readonly double[] GameOrange = { 1.0, 0.46, 0.3 };

    private static string Local(string entry) => entry.Replace('/', Path.DirectorySeparatorChar);

    public static BackfireLook Read(string folder)
    {
        var file = Path.Combine(folder, FileName);
        if (!File.Exists(file)) return BackfireLook.Stock;
        try { return JsonSerializer.Deserialize<BackfireLook>(File.ReadAllText(file), Outfits.Json) ?? BackfireLook.Stock; }
        catch (JsonException ex)
        {
            App.Log($"{file}: {ex.Message}");
            return BackfireLook.Stock;
        }
    }

    /// <summary>Forza Horizon 6's folder (the one with mediapc), from the cars folder picked in Settings or found.</summary>
    public static string? ForzaRoot()
    {
        var cars = Forza.CarsFolder(App.Settings.ForzaFolder) ?? Forza.FindCars();
        for (var at = cars; at != null; at = Path.GetDirectoryName(at))
            if (Directory.Exists(Path.Combine(at, "mediapc", "audio", "FMODBanks")) || Directory.Exists(Path.Combine(at, "media", "Audio", "FMODBanks"))) return at;
        return null;
    }

    /// <summary>The names of Forza's backfire banks (V8, I4, Rotary ...).
    /// Where a sound mod changed them, its own come first and Forza's after them (<see cref="BlowOff.Vanilla"/> before the name).</summary>
    public static List<string> Banks()
    {
        IEnumerable<string> In(bool vanilla) => Forza.Banks(vanilla) is not { } at ? Enumerable.Empty<string>() : Directory.EnumerateFiles(at, "Backfire_*.assets.bank")
            .Select(f => Path.GetFileName(f)["Backfire_".Length..^".assets.bank".Length]).OrderBy(n => n, StringComparer.OrdinalIgnoreCase);
        return Forza.HasModdedSounds ? In(false).Concat(In(true).Select(n => BlowOff.Vanilla + n)).ToList() : In(true).ToList();
    }

    private static string SoundsFolder => Path.Combine(App.Settings.WorkFolder, "backfire", "forza");

    /// <summary>The sounds of a Forza backfire bank as WAV files (made once, then kept in the work folder).</summary>
    public static async Task<List<string>> SoundsAsync(string bank)
    {
        var dir = Path.Combine(SoundsFolder, bank);
        if (!Directory.Exists(dir) || !Directory.EnumerateFiles(dir, "*.wav").Any())
        {
            bool vanilla = bank.StartsWith(BlowOff.Vanilla) || !Forza.HasModdedSounds;
            var (plain, to) = (bank.StartsWith(BlowOff.Vanilla) ? bank[BlowOff.Vanilla.Length..] : bank, Path.Combine(SoundsFolder, "read"));
            var root = ForzaRoot() ?? throw new ToolException("Forza Horizon 6 wasn't found: pick its folder in Settings.");
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "backfire-forza", "--forza", root, "--folder", Forza.Banks(vanilla) ?? "", "--bank", plain, "--out", to }), "Reading Forza's backfire sounds");
            if (Directory.Exists(dir)) Directory.Delete(dir, true);
            Directory.CreateDirectory(SoundsFolder);
            Directory.Move(Path.Combine(to, plain), dir);
        }
        return Directory.EnumerateFiles(dir, "*.wav").OrderBy(f => f, StringComparer.OrdinalIgnoreCase).ToList();
    }

    /// <summary>A car with an engine sound of its own, which is louder than the game's, gets pops that are heard over it, unless their volume was
    /// chosen. Tells whether <paramref name="edits"/>, the sounds of the mod in <paramref name="folder"/>, changed: they are still to be saved then.</summary>
    public static async Task<bool> OverEngineAsync(string folder, SoundEdits edits)
    {
        var look = Read(folder);
        if (look.Loud != null) return false;
        edits.Pops = BackfireLook.Usual;
        await File.WriteAllTextAsync(Path.Combine(folder, FileName), JsonSerializer.Serialize(look with { Loud = BackfireLook.Usual }, Outfits.Json));
        return true;
    }

    /// <summary>Writes the backfire into the mod in <paramref name="folder"/>: the flame's file, and the pops among its sounds.</summary>
    public static async Task SaveAsync(string folder, BackfireLook look)
    {
        var was = Read(folder);
        if (look.Pops != null) look = look with { Loud = look.Loud ?? BackfireLook.Usual };
        var flame = Path.Combine(folder, Local(Entry));
        if (look.FlameIsStock)
        {
            if (File.Exists(flame)) File.Delete(flame);
        }
        else
        {
            var json = JsonSerializer.Serialize(new { colour = look.Colour, size = look.Size, life = look.Life });
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "backfire-build", "--game", App.Settings.GameFolder, "--look", json, "--out", folder }), "Writing the backfire's flame");
        }
        var keys = was.Keys ?? new();
        bool pops = look.Pops != was.Pops || look.Kind != was.Kind || (look.Pops != null && keys.Count == 0);
        if (pops || look.Over != was.Over)
        {
            var edits = new SoundEdits();
            edits.Load(folder);
            var changes = edits.Changes.Where(c => !pops || !keys.Contains(c.Key)).ToList();
            if (pops) keys = new();
            if (pops && look.Pops != null)
            {
                var from = Path.Combine(SoundsFolder, look.Pops);
                await SoundsAsync(look.Pops);
                var plan = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "backfire-pops", "--from", from, "--kind", look.Kind }), "Choosing the pops");
                foreach (var s in plan["sounds"]!.AsArray())
                {
                    var file = s!["file"]!.GetValue<string>();
                    var c = new SoundChange(s["bank"]!.GetValue<string>(), s["id"]!.GetValue<string>())
                    {
                        Source = await Sounds.TakeAsync(file),
                        Gain = s["gain"]?.GetValue<double>() ?? 0,
                        Title = $"Backfire pop: Forza {look.Pops}, {Path.GetFileNameWithoutExtension(file)}"
                    };
                    changes.RemoveAll(o => o.Key == c.Key);
                    changes.Add(c);
                    keys.Add(c.Key);
                }
            }
            if (pops) edits.Put(edits.Swaps.ToList(), changes);
            edits.Pops = look.Over;
            await edits.SaveAsync(folder);
        }
        var file2 = Path.Combine(folder, FileName);
        if (look.SameAs(BackfireLook.Stock)) { if (File.Exists(file2)) File.Delete(file2); }
        else
        {
            Directory.CreateDirectory(folder);
            await File.WriteAllTextAsync(file2, JsonSerializer.Serialize(look with { Keys = keys }, Outfits.Json));
        }
    }
}
