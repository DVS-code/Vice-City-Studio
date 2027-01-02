using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>A recording in one of the game's sound banks.</summary>
public sealed class Recording
{
    /// <summary>core.vehicles.engines/xls.awc</summary>
    public string Bank { get; init; } = "";
    public string Id { get; init; } = "";
    /// <summary>engine_accel, start_up_02; null: not known.</summary>
    public string? Name { get; init; }
    public double Seconds { get; init; }
    public bool Looped { get; init; }
    public bool CanReplace { get; init; }
    /// <summary>The engine's speeds at the start and the end, for a recording of an engine going through them.</summary>
    public double? RpmFrom { get; init; }
    public double? RpmTo { get; init; }

    [JsonIgnore]
    public bool Ramp => RpmFrom != null;
    [JsonIgnore]
    public string Key => $"{Bank}/{Id}";
}

/// <summary>A car's sounds: slot → the object that is heard there.</summary>
public sealed class SoundCar
{
    public string Hash { get; init; } = "";
    /// <summary>Cars with the same one always sound the same.</summary>
    public string Collection { get; init; } = "";
    public Dictionary<string, string> Slots { get; init; } = new();
}

public sealed class SoundIndex
{
    public string Key { get; init; } = "";
    public List<SoundCar> Cars { get; init; } = new();
    /// <summary>Object → what is heard with it, as rows of <see cref="Recordings"/>.</summary>
    public Dictionary<string, List<int>> Objects { get; init; } = new();
    public List<Recording> Recordings { get; init; } = new();
}

/// <summary>A sound that was listened to: its file, and how it looks.</summary>
public sealed record SoundLook(string File, double Seconds, double[] Outline, double? RpmFrom, double? RpmTo, bool Limited);

/// <summary>What takes the place of a recording, or only makes it louder or quieter.</summary>
public sealed record SoundChange(string Bank, string Id)
{
    /// <summary>Name of the copy of the sound file in the work folder; null: the game's own recording.</summary>
    public string? Source { get; init; }
    /// <summary>What the file was called.</summary>
    public string? Title { get; init; }
    /// <summary>Decibels, on top of being as loud as the game's own.</summary>
    public double Gain { get; init; }
    public double From { get; init; }
    public double? To { get; init; }
    public double? RpmFrom { get; init; }
    public double? RpmTo { get; init; }
    /// <summary>The file stays at this speed.</summary>
    public double? Steady { get; init; }
    /// <summary>The flutter that is put on it while it is written (<see cref="CarTune.Flutter"/>): its file in the work folder, and its decibels.</summary>
    [JsonIgnore]
    public string? Flutter { get; init; }
    [JsonIgnore]
    public double FlutterGain { get; init; }

    [JsonIgnore]
    public string Key => $"{Bank}/{Id}";
    [JsonIgnore]
    public bool Nothing => Source == null && Math.Abs(Gain) < 0.01;
}

/// <summary>A car that gets another one's sound in a slot. Both by the hash of their names.</summary>
public sealed record SoundSwap(string Car, string Slot, string From);

/// <summary>Where a car's exhaust is heard from: the middle of its exhausts in the model's space, metres (y ahead, z up). The game has it at
/// the middle of every car otherwise, wherever the exhausts are (backend/src/sounds.rs, Placed).</summary>
public sealed record SoundPlace(string Car, double X, double Y, double Z);

/// <summary>What is set of a car's sound besides its recordings (gta6ts-core, sounds.rs <c>Tune</c>). <c>Turbo</c>: its turbo, in decibels over
/// the game's at its best upgrade; null: as it is. <c>Clear</c>: brought forward, to be heard over the engine. <c>Spare</c>: the unused turbo of the game that it got for its own. <c>Whistle</c>: Forza's
/// whistle it has (<see cref="BlowOff"/>); null: the game's. <c>Valve</c>: only in mods of 0.6.5's first version, where nobody heard it. <c>Cams</c>: only while it is edited, as the valve; it is in the engine sound.
/// <c>Flutter</c>: a sound file of the user's (its name in the work folder) that is heard when the car lifts off: the turbo plays it as its blow-off valve, and without a spare turbo it goes into the engine's recordings off the throttle; <c>FlutterTitle</c>: what the file was
/// called; <c>FlutterGain</c>: decibels over how loud Forza plays a blow-off valve. <c>WhistleTitle</c>: what the whistle's file was called when it is the user's (<see cref="BlowOff.Own"/>).</summary>
public sealed record CarTune(string Car, double? Turbo = null, bool Clear = false, string? Spare = null, string? Valve = null, string? Whistle = null, double Cams = 0, string? Flutter = null, string? FlutterTitle = null, double FlutterGain = 0, string? WhistleTitle = null)
{
    /// <summary>The most decibels over the game's: +12, as 0.6.5 first had it, hurt the ears. The backend holds to the same.</summary>
    public const double Loudest = 3;

    [System.Text.Json.Serialization.JsonIgnore]
    public bool Nothing => Turbo == null && !Clear && Whistle == null && Flutter == null;

    /// <summary>As it is, or as loud as can be where it was set louder than that.</summary>
    public CarTune Safe() => Turbo > Loudest ? this with { Turbo = Loudest } : this;
}

/// <summary>A car's turbo at one of its upgrades: its two volumes in decibels, which add up.</summary>
public sealed record TurboLevel(double Volume, double Own);

/// <summary>What can be set of a car's sound: its turbo (null: the game has none for it), and how many unused turbos the game has to give to cars.</summary>
/// <c>Forza</c>: how much louder a whistle from Forza is made, <c>Clear</c>: the game's own when it is to be heard over the engine; <c>Most</c>: the loudest a turbo can be (decibels).
public sealed record SoundSetUp(List<TurboLevel>? Turbo, int Spares, double Forza = 0, double Most = 0, double Clear = 0, TurboAir? Air = null)
{
    /// <summary>How loud the game plays the car's whistle with <paramref name="tune"/>, in decibels; null: the car has no turbo.</summary>
    public double? Whistle(CarTune? tune)
    {
        if (Turbo is not { Count: > 0 } t) return null;
        // all upgrades of a tuned turbo are as its last one
        if (tune == null || (tune.Turbo == null && !tune.Clear && tune.Whistle == null && tune.Flutter == null)) return t[0].Volume + t[0].Own;
        return Math.Min(t[^1].Volume + t[^1].Own + (tune.Whistle != null ? Forza : tune.Clear ? Clear : 0) + (tune.Turbo ?? 0), Most);
    }
}

/// <summary>A turbo's own sound in the game: the recording that goes round and round, and how the boost follows the engine: it comes between two speeds
/// (0 idling, 1 at the most), and so much of it comes and goes in a second (<c>ValveFall</c>: at least, with a flutter).</summary>
public sealed record TurboAir(string Bank, string Id, double From, double To, double Rise, double Fall, double ValveFall);

/// <summary>The sounds of the game's cars (gta6ts-core, sounds.rs).</summary>
public static class Sounds
{
    private static readonly JsonSerializerOptions Json = Outfits.Json;
    private static SoundIndex? _index;
    private static readonly Dictionary<string, SoundLook> Looks = new();

    private static string Folder => Path.Combine(App.Settings.WorkFolder, "sounds");
    private static string SourceFile(string source) => Path.Combine(Folder, "sources", Path.GetFileName(source));

    public static bool HasSource(SoundChange c) => c.Source == null || File.Exists(SourceFile(c.Source));

    private static async Task<JsonNode> RunAsync(string what, Action<string>? status, params string[] args)
    {
        var all = new List<string>(args) { "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder };
        return ToolRunner.ParseJson(await ToolRunner.RunAsync("gta6ts-core.exe", all, onStdErrLine: line =>
        {
            try { if (JsonNode.Parse(line)?["status"]?.GetValue<string>() is { } said) status?.Invoke(said.Replace("...", "…")); }
            catch (Exception ex) when (ex is JsonException or InvalidOperationException) { App.Log($"sounds: {line}"); }
        }), what);
    }

    public static async Task<SoundIndex> IndexAsync(Action<string>? status) =>
        _index ??= (await RunAsync("Reading the game's sounds", status, "sound-index")).Deserialize<SoundIndex>(Json)!;

    private static SoundLook Look(string file, JsonNode n) => new(file, n["seconds"]!.GetValue<double>(), n["outline"].Deserialize<double[]>(Json) ?? Array.Empty<double>(),
        n["rpmFrom"]?.GetValue<double>(), n["rpmTo"]?.GetValue<double>(), n["limited"]?.GetValue<bool>() ?? false);

    /// <summary>The game's own recording.</summary>
    public static async Task<SoundLook> OwnAsync(Recording r)
    {
        if (Looks.TryGetValue(r.Key, out var look) && File.Exists(look.File)) return look;
        var file = Path.Combine(Folder, "game", $"{Safe(r.Bank)}-{r.Id}.wav");
        return Looks[r.Key] = Look(file, await RunAsync("Reading the recording", null, "sound-wav", "--bank", r.Bank, "--id", r.Id, "--out", file));
    }

    /// <summary>The recordings a vehicle's engine is heard with in the game: the mod's in <paramref name="folder"/> (a converted car's), or the game's. Null: it has none.
    /// <paramref name="exhaust"/>: with one of the game's exhaust upgrades, 1 to 3; 0: as it comes.</summary>
    public static async Task<EngineRecordings?> EngineAsync(string vehicle, string? folder, int exhaust = 0)
    {
        var output = Path.Combine(Folder, $"engine-{Guid.NewGuid():N}");
        try
        {
            var args = new List<string> { "sound-engine", "--car", vehicle, "--out", output, "--level", $"{exhaust}" };
            if (folder != null) args.AddRange(new[] { "--mod", folder });
            var node = await RunAsync("Reading the engine's sound", null, args.ToArray());
            var parts = node["parts"]!.AsArray();
            bool changed = node["swapped"]!.GetValue<bool>() || parts.Any(p => p!["changed"]!.GetValue<bool>());
            // Forza's whistle is in the game too when the mod has it; its valve is in the recordings
            var car = folder == null ? null : EngineSounds.SoundsOf(folder, vehicle);
            var tune = car == null ? null : SoundEdits.TuneOf(folder!, car);
            var flutter = tune?.Flutter is { } own ? Source(own) : null;
            var files = new List<(string Role, string File)>();
            foreach (var p in parts)
            {
                var (role, file) = (p!["role"]!.GetValue<string>(), p["file"]!.GetValue<string>());
                // in mods of early 0.7.6, and without a spare turbo, the user's flutter is mixed into these. It is played by itself here, as the turbo does in the game
                if (flutter != null && role.EndsWith("_decel"))
                {
                    if (await WithoutFlutterAsync(folder!, p["bank"]!.GetValue<string>(), p["id"]!.GetValue<string>()) is { } plain) file = plain;
                    else flutter = null;
                }
                files.Add((role, file));
            }
            var heard = await Task.Run(() => EngineRecordings.Read(files, changed));
            if (heard != null && (car ?? (await IndexAsync(null)).Cars.FirstOrDefault(c => c.Hash == $"{Vehicles.Joaat(vehicle):x8}")?.Hash) is { } voice)
            {
                var valves = Array.Empty<string[]>();
                SoundSetUp? of = null;
                try { of = await SetUpAsync(voice); }
                catch (ToolException ex) { App.Log($"turbo of {vehicle}: {ex.Message}"); }
                if (flutter != null)
                    try { valves = new[] { new[] { await TurboAsync(flutter, true) } }; heard.Flutter = tune.Flutter; }
                    catch (ToolException ex) { App.Log($"flutter: {ex.Message}"); }
                var (whistle, air) = await WhistleAsync(of, tune);
                await Task.Run(() => heard.Boost(whistle, valves, whistle == null ? null : of?.Whistle(tune), valves.Length == 0 ? 1 : (float)Math.Pow(10, tune!.FlutterGain / 20), of?.Air, air));
            }
            return heard;
        }
        finally
        {
            if (Directory.Exists(output)) Directory.Delete(output, true);
        }
    }

    /// <summary>What goes round and round in a car's turbo: the whistle of <paramref name="tune"/>, or the game's own air (<c>Own</c>).</summary>
    internal static async Task<(string? File, bool Own)> WhistleAsync(SoundSetUp? of, CarTune? tune)
    {
        if (of?.Turbo is not { Count: > 0 }) return (null, false);
        try
        {
            if (tune?.Whistle is { } chosen) return (await BlowOff.HeardAsync(chosen), false);
            if (of.Air is not { } air) return (null, false);
            var file = Path.Combine(Folder, "game", $"{Safe(air.Bank)}-{air.Id}.wav");
            if (!File.Exists(file)) await RunAsync("Reading the turbo's sound", null, "sound-wav", "--bank", air.Bank, "--id", air.Id, "--out", file);
            return (file, true);
        }
        catch (ToolException ex) { App.Log($"whistle {tune?.Whistle}: {ex.Message}"); return (null, false); }
    }

    /// <summary>A recording as the mod would have it without the user's flutter; null: what it was made of isn't known.</summary>
    private static async Task<string?> WithoutFlutterAsync(string folder, string bank, string id)
    {
        try
        {
            var edits = new SoundEdits();
            edits.Load(folder);
            if (edits.Changes.FirstOrDefault(c => c.Bank == bank && c.Id == id) is { } change) return HasSource(change) ? (await TryAsync(change)).File : null;
            if (EngineSounds.Of(folder)?.Engine != null) return null;
            return (await IndexAsync(null)).Recordings.FirstOrDefault(r => r.Bank == bank && r.Id == id) is { } own ? (await OwnAsync(own)).File : null;
        }
        catch (ToolException ex) { App.Log($"without flutter: {ex.Message}"); return null; }
    }

    /// <summary>A sound file from outside the game, as it is.</summary>
    public static async Task<SoundLook> SourceAsync(SoundChange c)
    {
        var file = SourceFile(c.Source!);
        if (Looks.TryGetValue(file, out var look)) return look;
        return Looks[file] = Look(file, await RunAsync("Reading the sound", null, "sound-look", "--file", file));
    }

    /// <summary>What a change sounds like in the game.</summary>
    public static async Task<SoundLook> TryAsync(SoundChange c)
    {
        var plan = JsonSerializer.Serialize(Plan(c), Json);
        var name = Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(plan)))[..24];
        if (Looks.TryGetValue(name, out var look) && File.Exists(look.File)) return look;
        var folder = Path.Combine(Folder, "new");
        Directory.CreateDirectory(folder);
        var file = Path.Combine(folder, name + ".json");
        await File.WriteAllTextAsync(file, plan);
        try
        {
            var wav = Path.Combine(folder, name + ".wav");
            return Looks[name] = Look(wav, await RunAsync("Making the sound", null, "sound-try", "--plan", file, "--out", wav));
        }
        finally { File.Delete(file); }
    }

    private static string Safe(string bank) => bank.Replace('/', '-');

    private static object Plan(SoundChange c) => new
    {
        bank = c.Bank, id = c.Id, file = c.Source == null ? null : SourceFile(c.Source), gain = c.Gain, from = c.From, to = c.To, rpmFrom = c.RpmFrom, rpmTo = c.RpmTo, steady = c.Steady,
        flutter = c.Flutter == null ? null : SourceFile(c.Flutter), flutterGain = c.FlutterGain
    };

    /// <summary>Copies a sound file into the work folder, so that it stays there for later changes. Returns its name there.</summary>
    public static async Task<string> TakeAsync(string path)
    {
        if (AudioFiles.IsBank(path)) return await TakeFromBankAsync(path);
        var plain = await AudioFiles.ReadableAsync(path);
        try { return await CopyAsync(plain); }
        finally { if (plain != path) AudioFiles.Remove(plain); }
    }

    /// <summary>The sound in a bank that has just one.</summary>
    private static async Task<string> TakeFromBankAsync(string path)
    {
        var folder = Path.Combine(Folder, $"bank-{Guid.NewGuid():N}");
        try
        {
            var (_, sounds, _) = await AudioFiles.UnpackAsync(path, folder);
            if (sounds.Count > 1) throw new ToolException($"{Path.GetFileName(path)} holds {sounds.Count} sounds: ask Neon to unpack it, then choose one.");
            return await CopyAsync(sounds[0].File);
        }
        finally { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
    }

    /// <summary>A turbo's sound from a file of the work folder, as the dyno plays it before it is in a mod.</summary>
    public static async Task<string> TurboAsync(string source, bool flutter)
    {
        var to = Path.Combine(Folder, "turbo", $"{Path.GetFileNameWithoutExtension(source)}-{(flutter ? "flutter" : "whistle")}.wav");
        if (!File.Exists(to)) await RunAsync("Reading the sound", null, "sound-turbo", "--file", source, "--as", flutter ? "flutter" : "whistle", "--out", to);
        return to;
    }

    private static async Task<string> CopyAsync(string path)
    {
        await using var from = File.OpenRead(path);
        var name = Convert.ToHexString(await SHA256.HashDataAsync(from))[..16].ToLowerInvariant() + Path.GetExtension(path).ToLowerInvariant();
        var to = SourceFile(name);
        if (!File.Exists(to))
        {
            Directory.CreateDirectory(Path.GetDirectoryName(to)!);
            await Task.Run(() => File.Copy(path, to, true));
        }
        return name;
    }

    /// <summary>The recordings a car's engine has off the throttle, its exhaust's too, and how many other cars are heard with one of them.
    /// <paramref name="swaps"/>: those of the mod; the car may have another one's engine.</summary>
    public static async Task<(List<Recording> Recordings, int Others)> LiftOffAsync(string car, IEnumerable<SoundSwap> swaps)
    {
        var index = await IndexAsync(null);
        string? Engine(string of) => of.StartsWith("engine:") ? of[7..] : index.Cars.FirstOrDefault(c => c.Hash == of)?.Slots.GetValueOrDefault("engine");
        bool Off(Recording r) => r.Ramp && r.CanReplace && (r.Name != null ? r.Name.StartsWith("engine_decel") || r.Name.StartsWith("exhaust_decel") : r.RpmTo * 1.3 < r.RpmFrom);
        var mine = Engine(swaps.FirstOrDefault(s => s.Car == car && s.Slot == "engine")?.From ?? car);
        if (mine == null || !index.Objects.TryGetValue(mine, out var rows)) return (new(), 0);
        var off = rows.Where(r => Off(index.Recordings[r])).ToHashSet();
        return (off.Select(r => index.Recordings[r]).ToList(),
            index.Cars.Count(c => c.Hash != car && c.Slots.GetValueOrDefault("engine") is { } e && index.Objects.TryGetValue(e, out var its) && its.Any(off.Contains)));
    }

    public static bool HasSource(string name) => File.Exists(SourceFile(name));
    /// <summary>A sound file of the user's by its name in the work folder; null: it isn't on this PC.</summary>
    public static string? Source(string name) => HasSource(name) ? SourceFile(name) : null;

    /// <summary>What can be set of the sound of a car (by its hash).</summary>
    public static async Task<SoundSetUp> SetUpAsync(string car) =>
        (await RunAsync("Reading the car's sound", null, "sound-set-up", "--car", car)).Deserialize<SoundSetUp>(Outfits.Json)!;

    /// <summary>The changed files, laid out like the game under <paramref name="output"/>, and which spare turbo each car got.
    /// <paramref name="taken"/>: those of other mods.</summary>
    public static async Task<(List<string> Files, Dictionary<string, string> Spares)> BuildAsync(IEnumerable<SoundSwap> swaps, IEnumerable<SoundChange> sounds, IEnumerable<CarTune> tunes, double pops, IEnumerable<string> taken, IEnumerable<SoundPlace> places, string output)
    {
        Directory.CreateDirectory(output);
        var plan = Path.Combine(output, "plan.json");
        await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(new { swaps, sounds = sounds.Select(Plan), tunes = await Task.WhenAll(tunes.Select(BlowOff.PlanAsync)), pops, taken, places = places.Select(p => new { car = p.Car, exhaust = new[] { p.X, p.Y, p.Z } }) }, Json));
        var made = await RunAsync("Writing the sounds", null, "sound-build", "--plan", plan, "--out", output);
        foreach (var car in made["shared"]?.AsArray() ?? new()) App.Log($"sounds: {car} has an engine that other cars have too: its exhaust is heard from where the game has it");
        var spares = new Dictionary<string, string>();
        foreach (var t in made["tuned"]!.AsArray()) if (t!["spare"] is { } s) spares[t["car"]!.GetValue<string>()] = s.GetValue<string>();
        return (made["files"]!.AsArray().Select(f => f!.GetValue<string>()).ToList(), spares);
    }
}

/// <summary>The changes to sounds in the mod that is open, kept in sounds.json beside its files.</summary>
public sealed class SoundEdits
{
    public const string FileName = "sounds.json";

    private sealed class Kept
    {
        public List<SoundSwap> Swaps { get; init; } = new();
        public List<SoundChange> Sounds { get; init; } = new();
        public List<CarTune> Tunes { get; init; } = new();
        /// <summary>The backfire's pops, in decibels over the game's.</summary>
        public double Pops { get; init; }
        public List<SoundPlace> Places { get; init; } = new();
        /// <summary>The game files this made: they go when they aren't wanted any more.</summary>
        public List<string> Files { get; init; } = new();
    }

    private sealed record Moment(List<SoundSwap> Swaps, List<SoundChange> Sounds, List<CarTune> Tunes, double Pops);

    private List<SoundPlace> _places = new();
    /// <summary>The mod's list as it was read or written last, and what it held: another editor may have changed it since.</summary>
    private string? _text;
    private Moment _base = new(new(), new(), new(), 0);
    private Moment _now = new(new(), new(), new(), 0);
    private readonly Stack<Moment> _undo = new(), _redo = new();

    public event Action? Altered;

    public bool Unsaved { get; private set; }
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public IReadOnlyList<SoundSwap> Swaps => _now.Swaps;
    public IReadOnlyList<SoundChange> Changes => _now.Sounds;

    /// <summary>How much louder than the game's the backfire's pops of every car are, in decibels (<see cref="BackfireLook.Loud"/>).</summary>
    public double Pops
    {
        get => _now.Pops;
        set { if (value != _now.Pops) Go(_now with { Pops = value }, true); }
    }

    /// <summary>What a mod sets of a car's sound, or null.</summary>
    public static CarTune? TuneOf(string folder, string car) => Read(folder).Tunes.FirstOrDefault(t => t.Car == car);

    /// <summary>What is set of a car's sound besides its recordings.</summary>
    public CarTune Tune(string car) => _now.Tunes.FirstOrDefault(t => t.Car == car) ?? new(car);
    public bool HasTune(string car) => _now.Tunes.Any(t => t.Car == car);

    public void Set(CarTune tune)
    {
        var list = _now.Tunes.Where(t => t.Car != tune.Car).ToList();
        if (!tune.Nothing) list.Add(tune);
        if (!list.ToHashSet().SetEquals(_now.Tunes)) Go(_now with { Tunes = list }, true);
    }

    /// <summary>The spare turbos that other mods have. One that changes the same car is a version of this one, or can't be on beside it.</summary>
    private static List<string> TakenTurbos(List<CarTune> mine)
    {
        var cars = mine.Select(t => t.Car).ToHashSet();
        var mods = Directory.Exists(App.Settings.ProjectsFolder) ? Directory.EnumerateDirectories(App.Settings.ProjectsFolder) : Enumerable.Empty<string>();
        return mods.Select(Read).Where(k => !k.Tunes.Any(t => cars.Contains(t.Car))).SelectMany(k => k.Tunes).Select(t => t.Spare).OfType<string>().Distinct().ToList();
    }

    /// <summary>Whether there is an unused turbo left for a car, that no other mod has.</summary>
    public static bool HasSpare(string car, SoundSetUp of) => TakenTurbos(new() { new(car) }).Count < of.Spares;

    public string? From(string car, string slot) => _now.Swaps.FirstOrDefault(s => s.Car == car && s.Slot == slot)?.From;
    public SoundChange? Of(string key) => _now.Sounds.FirstOrDefault(s => s.Key == key);

    /// <summary>Gives a car another one's sound in some slots; null: its own again.</summary>
    public void Set(string car, IEnumerable<string> slots, string? from)
    {
        var all = slots.ToHashSet();
        var list = _now.Swaps.Where(s => s.Car != car || !all.Contains(s.Slot)).ToList();
        if (from != null && from != car) list.AddRange(all.Select(s => new SoundSwap(car, s, from)));
        if (!list.ToHashSet().SetEquals(_now.Swaps)) Go(_now with { Swaps = list }, true);
    }

    /// <param name="step">false while something is dragged: that is one step to undo, not a hundred</param>
    public void Set(SoundChange change, bool step = true)
    {
        var list = _now.Sounds.Where(s => s.Key != change.Key).ToList();
        if (!change.Nothing) list.Add(change);
        Go(_now with { Sounds = list }, step);
    }

    /// <summary>All changes at once.</summary>
    public void Put(List<SoundSwap> swaps, List<SoundChange> changes) => Go(_now with { Swaps = swaps, Sounds = changes }, true);

    public void Reset(string key)
    {
        if (Of(key) != null) Go(_now with { Sounds = _now.Sounds.Where(s => s.Key != key).ToList() }, true);
    }

    private void Go(Moment to, bool step)
    {
        if (step)
        {
            _undo.Push(_now);
            _redo.Clear();
        }
        _now = to;
        Unsaved = true;
        Altered?.Invoke();
    }

    public void Undo() => Swap(_undo, _redo);
    public void Redo() => Swap(_redo, _undo);

    private void Swap(Stack<Moment> from, Stack<Moment> to)
    {
        if (!from.TryPop(out var was)) return;
        to.Push(_now);
        _now = was;
        Unsaved = true;
        Altered?.Invoke();
    }

    private static Kept Read(string folder)
    {
        var file = Path.Combine(folder, FileName);
        if (!File.Exists(file)) return new();
        try { return JsonSerializer.Deserialize<Kept>(File.ReadAllText(file), Outfits.Json) ?? new(); }
        catch (JsonException ex)
        {
            ProjectFile.Damaged(file, ex);
            return new();
        }
    }

    private static string? TextOf(string folder) => Path.Combine(folder, FileName) is var file && File.Exists(file) ? File.ReadAllText(file) : null;
    private static Moment Of(Kept kept) => new(kept.Swaps, kept.Sounds, kept.Tunes.Select(t => t.Safe()).ToList(), kept.Pops);

    /// <summary>Takes in what other editors wrote into the mod's list since it was read: theirs, but where something was changed here.</summary>
    public void Refresh(string folder)
    {
        if (TextOf(folder) is var text && text == _text) return;
        if (!Unsaved) { Load(folder); return; }
        var kept = Read(folder);
        var theirs = Of(kept);
        var was = _base;
        Moment With(Moment m) => new(Merged(was.Swaps, m.Swaps, theirs.Swaps, s => (s.Car, s.Slot)), Merged(was.Sounds, m.Sounds, theirs.Sounds, s => s.Key),
            Merged(was.Tunes, m.Tunes, theirs.Tunes, t => t.Car), m.Pops == was.Pops ? theirs.Pops : m.Pops);
        foreach (var steps in new[] { _undo, _redo })
        {
            var all = steps.Reverse().Select(With).ToList();
            steps.Clear();
            all.ForEach(steps.Push);
        }
        _now = With(_now);
        (_base, _text, _places) = (theirs, text, kept.Places);
        Altered?.Invoke();
    }

    private static List<T> Merged<T, TKey>(List<T> was, List<T> mine, List<T> theirs, Func<T, TKey> key) where T : class where TKey : notnull
    {
        var (w, m, t) = (was.ToDictionary(key), mine.ToDictionary(key), theirs.ToDictionary(key));
        return mine.Concat(theirs).Concat(was).Select(key).Distinct().Select(k => Equals(w.GetValueOrDefault(k), m.GetValueOrDefault(k)) ? t.GetValueOrDefault(k) : m.GetValueOrDefault(k)).OfType<T>().ToList();
    }

    public void Load(string folder)
    {
        _text = TextOf(folder);
        var kept = Read(folder);
        _base = _now = Of(kept);
        _places = kept.Places;
        _undo.Clear();
        _redo.Clear();
        Unsaved = false;
        Altered?.Invoke();
    }

    /// <summary>Writes the changed banks, and the table of which car sounds how, into the mod.</summary>
    public async Task SaveAsync(string folder)
    {
        Refresh(folder);
        var now = _now;
        var before = Read(folder);
        var files = new List<string>();
        var make = new List<SoundChange>();
        foreach (var bank in now.Sounds.GroupBy(s => s.Bank))
        {
            if (bank.All(Sounds.HasSource)) { make.AddRange(bank); continue; }
            // made on another PC: the bank is in the mod and stays as it is, as long as nothing in it is changed
            var file = $"audio.rpf/sfx/{bank.Key.Replace("/", ".rpf/")}";
            if (!bank.ToHashSet().SetEquals(before.Sounds.Where(s => s.Bank == bank.Key)) || !File.Exists(Path.Combine(folder, Local(file))))
                throw new ToolException($"{bank.First(s => !Sounds.HasSource(s)).Title} isn't on this PC. Choose it again to change the sounds beside it.");
            files.Add(file);
        }
        var tunes = now.Tunes;
        foreach (var t in tunes.Where(t => t.Flutter != null))
        {
            if (!Sounds.HasSource(t.Flutter!)) throw new ToolException($"{t.FlutterTitle} isn't on this PC. Choose the flutter again.");
            // for a car that no spare turbo is left for: with one, the backend leaves these as they are
            foreach (var r in (await Sounds.LiftOffAsync(t.Car, now.Swaps)).Recordings)
            {
                if (files.Contains($"audio.rpf/sfx/{r.Bank.Replace("/", ".rpf/")}")) throw new ToolException("This car's engine sound was made on another PC. Choose it again to put a flutter on it.");
                int at = make.FindIndex(m => m.Key == r.Key);
                var with = (at < 0 ? new SoundChange(r.Bank, r.Id) : make[at]) with { Flutter = t.Flutter, FlutterGain = t.FlutterGain };
                if (at < 0) make.Add(with); else make[at] = with;
            }
        }
        if (now.Swaps.Count > 0 || make.Count > 0 || tunes.Count > 0 || now.Pops != 0 || _places.Count > 0)
        {
            var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"build-{Guid.NewGuid():N}");
            try
            {
                var (made, spares) = await Sounds.BuildAsync(now.Swaps, make, tunes, now.Pops, TakenTurbos(tunes), _places, output);
                tunes = tunes.Select(t => t with { Spare = spares.GetValueOrDefault(t.Car) }).ToList();
                foreach (var f in made)
                {
                    var to = Path.Combine(folder, Local(f));
                    Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                    File.Copy(Path.Combine(output, Local(f)), to, true);
                }
                files.AddRange(made);
            }
            finally
            {
                if (Directory.Exists(output)) Directory.Delete(output, true);
            }
        }
        foreach (var old in before.Files.Except(files, StringComparer.OrdinalIgnoreCase))
            if (Path.Combine(folder, Local(old)) is var at && File.Exists(at)) File.Delete(at);

        var list = Path.Combine(folder, FileName);
        if (files.Count > 0 || _places.Count > 0) await ProjectFile.WriteAsync(list, JsonSerializer.Serialize(new Kept { Swaps = now.Swaps, Sounds = now.Sounds, Tunes = tunes, Pops = now.Pops, Places = _places, Files = files }, Outfits.Json));
        else if (File.Exists(list)) File.Delete(list);
        Unsaved = !ReferenceEquals(now, _now);
        (_base, _text) = (now with { Tunes = tunes }, TextOf(folder));
        if (!Unsaved) _now = _base;
    }

    /// <summary>Whether a mod has a car heard from a place of its own.</summary>
    public static bool Places(string folder, string car) => Read(folder).Places.Any(p => p.Car == car);

    /// <summary>Has a car of the mod in <paramref name="folder"/> heard from where its exhausts are. Its recordings stay as they are made.</summary>
    public static async Task PlaceAsync(string folder, SoundPlace place)
    {
        var edits = new SoundEdits();
        edits.Load(folder);
        if (edits._places.Contains(place)) return;
        var kept = Read(folder);
        edits._places = kept.Places.Where(p => p.Car != place.Car).Append(place).ToList();
        var output = Path.Combine(App.Settings.WorkFolder, "sounds", $"build-{Guid.NewGuid():N}");
        try
        {
            var made = (await Sounds.BuildAsync(kept.Swaps, Array.Empty<SoundChange>(), edits._now.Tunes, kept.Pops, TakenTurbos(edits._now.Tunes), edits._places, output)).Files;
            foreach (var f in made)
            {
                var to = Path.Combine(folder, Local(f));
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                File.Copy(Path.Combine(output, Local(f)), to, true);
            }
            var now = new Kept { Swaps = kept.Swaps, Sounds = kept.Sounds, Tunes = kept.Tunes, Pops = kept.Pops, Places = edits._places, Files = kept.Files.Union(made, StringComparer.OrdinalIgnoreCase).ToList() };
            await ProjectFile.WriteAsync(Path.Combine(folder, FileName), JsonSerializer.Serialize(now, Outfits.Json));
        }
        finally
        {
            if (Directory.Exists(output)) Directory.Delete(output, true);
        }
    }

    private static string Local(string path) => path.Replace('/', Path.DirectorySeparatorChar);
}
