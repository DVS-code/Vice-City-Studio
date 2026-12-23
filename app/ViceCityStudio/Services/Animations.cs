using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A clip of one of the game's clip dictionaries.</summary>
public sealed class GameClip
{
    /// <summary>What it goes by: its short name, or the whole one where a dictionary has several of that name.</summary>
    public string Name { get; set; } = "";
    public string Label { get; set; } = "";
    /// <summary>The dictionary a script asks for it by.</summary>
    public string Group { get; set; } = "";
    /// <summary>For a clip the mod adds: the clip it is made from.</summary>
    public string? From { get; set; }
    public double? Seconds { get; set; }
    public bool RootMotion { get; set; }
    /// <summary>Why it can't be changed, if it can't.</summary>
    public string? CannotChange { get; set; }

    public string Length => From != null ? "new" : Seconds is { } s ? s.ToString("0.00", CultureInfo.CurrentCulture) + " s" : "";
}

/// <summary>A clip dictionary, with the short names of its clips between spaces.</summary>
public sealed record ClipGroup(string Name, string Clips);

/// <summary>A clip that is changed often, by what it is in the game.</summary>
public sealed record KnownClip(string Title, string Dictionary, string Clip, bool Lucia = false)
{
    private const string Him = "gameplay@locomotion@male_character@jason@normal@standing@", Her = "gameplay@locomotion@female_character@lucia@normal@standing@";
    private const string MegaHim = "mega_male_character@jason@normal@standing@", MegaHer = "mega_female_character@lucia@normal@standing@";

    // which of the thousands play when he stands, walks and runs was seen in the game (KNOWLEDGE.md, "Animations")
    public static readonly KnownClip[] All =
    {
        new("Jason stands", MegaHim + "idle", Him + "idle@stance_left/idle"),
        new("Jason walks", MegaHim + "pa@walk@neutral", Him + "walk@stance_neutral/move"),
        new("Jason runs", MegaHim + "pa@run@neutral", Him + "run@stance_neutral/move"),
        new("Jason sprints", MegaHim + "pa@sprint@neutral", Him + "sprint@stance_neutral/move"),
        new("Jason dances", "mega_male_character@jason@special@dance@solo", "idle"),
        new("Lucia stands", MegaHer + "idle", Her + "idle@stance_left/idle", true),
        new("Lucia walks", MegaHer + "pa@walk@neutral", Her + "walk@stance_neutral/move", true),
        new("Lucia runs", MegaHer + "pa@run@neutral", Her + "run@stance_neutral/move", true),
        new("Lucia sprints", MegaHer + "pa@sprint@neutral", Her + "sprint@stance_neutral/move", true),
        new("Lucia dances", "mega_female_character@lucia@special@dance@solo", "gameplay@locomotion@female_character@lucia@special@dance@rock@solo@standing@idle@stance_neutral/idle", true),
        new("Hands up", "gameplay@locomotion@male_type@arrest@handsup@unarmed@normal", "loop"),
    };
}

/// <summary>An animation from a file that takes a clip's place.</summary>
/// <param name="Bones">which of the game's bones each of the file's is</param>
public sealed record ClipImport(string File, string Animation, double Seconds, Dictionary<string, string> Bones, bool Female)
{
    public string Title => Path.GetFileName(File);
}

/// <summary>How far a bone is turned (and the body moved) from where the movement has it, at one time. The turn is in the bone's own axes, the way in
/// its parent's.</summary>
/// <param name="At">seconds of the clip or of the imported animation, as <see cref="ClipChange.Start"/></param>
/// <param name="Turn">x, y, z, w</param>
public sealed record PoseKey(string Bone, double At, float[] Turn, float[] Move);

/// <summary>What is changed on one clip. Seconds are the clip's, or the imported animation's.</summary>
public sealed record ClipChange(string Dictionary, string Clip)
{
    /// <summary>The clip is a new one, made from this one of the dictionary.</summary>
    public string? From { get; init; }
    public bool Mirror { get; init; }
    public bool Reverse { get; init; }
    /// <summary>It was made on Lucia.</summary>
    public bool Female { get; init; }
    public IReadOnlyList<PoseKey> Pose { get; init; } = Array.Empty<PoseKey>();
    public double? Start { get; init; }
    public double? End { get; init; }
    public double Speed { get; init; } = 1;
    public double LoopBlend { get; init; }
    public bool InPlace { get; init; }
    public ClipImport? Import { get; init; }

    [System.Text.Json.Serialization.JsonIgnore]
    public bool Empty => Start == null && End == null && Speed == 1 && LoopBlend == 0 && !InPlace && Import == null && From == null && !Mirror && !Reverse && Pose.Count == 0;
    public bool Is(string dictionary, string clip) => Dictionary == dictionary && Clip == clip;
}

/// <summary>The animations of a file from outside the game, and which of the game's bones its bones are.</summary>
public sealed record AnimationFile(string File, List<(string Name, double Seconds)> Animations, Dictionary<string, string> Bones);

/// <summary>The clip dictionaries of anim.rpf, by the backend (backend/src/anim.rs, motion.rs).</summary>
public static class Animations
{
    private const string Exe = "gta6ts-core.exe";
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };
    private static List<ClipGroup>? _groups;

    private static AppSettings S => App.Settings;

    private static async Task<JsonNode> RunAsync(string what, string command, IEnumerable<string> args, bool game = true, IProgress<ScanProgress>? progress = null)
    {
        var all = new List<string> { command };
        if (game) all.AddRange(new[] { "--game", S.GameFolder, "--work", S.WorkFolder });
        all.AddRange(args);
        return ToolRunner.ParseJson(await ToolRunner.RunAsync(Exe, all, onStdErrLine: Backend.ProgressSink(progress)), what);
    }

    /// <summary>All clip dictionaries that have clips. The first time reads anim.rpf, which takes a while.</summary>
    public static async Task<List<ClipGroup>> DictionariesAsync(IProgress<ScanProgress>? progress)
    {
        if (_groups != null) return _groups;
        var node = await RunAsync("Listing the animations", "anim-dicts", new[] { "--limit", "1000000" }, progress: progress);
        return _groups = node["dictionaries"]!.AsArray().Select(d => new ClipGroup(d!["name"]!.GetValue<string>(), d["clips"]!.GetValue<string>())).OrderBy(g => g.Name, StringComparer.Ordinal).ToList();
    }

    public static async Task<List<GameClip>> ClipsAsync(string dictionary) =>
        (await RunAsync($"Reading {dictionary}", "anim-clips", new[] { dictionary }))["clips"].Deserialize<List<GameClip>>(Json) ?? new();

    /// <summary>A character doing a clip as it is changed, as a GLB. Returns the clip's length.</summary>
    public static async Task<double> GlbAsync(string dictionary, string clip, ClipChange? change, string character, bool overGround, string output)
    {
        var plan = change is { Empty: false } ? await PlanAsync(dictionary, new[] { change }) : null;
        try
        {
            var args = new List<string> { dictionary, clip, "--character", character, "--out", output };
            if (overGround) args.Add("--root-motion");
            if (plan != null) args.AddRange(new[] { "--plan", plan });
            Directory.CreateDirectory(Path.GetDirectoryName(output)!);
            return (await RunAsync($"Showing {clip}", "anim-glb", args))["seconds"]!.GetValue<double>();
        }
        finally { if (plan != null) File.Delete(plan); }
    }

    /// <summary>Writes a changed dictionary into a folder laid out like the game; returns its path there.</summary>
    public static async Task<string> BuildAsync(string dictionary, IEnumerable<ClipChange> changes, string folder)
    {
        var plan = await PlanAsync(dictionary, changes);
        try { return (await RunAsync($"Writing {dictionary}", "anim-build", new[] { "--plan", plan, "--out", folder }))["entry"]!.GetValue<string>(); }
        finally { File.Delete(plan); }
    }

    private static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);

    private static async Task<string> PlanAsync(string dictionary, IEnumerable<ClipChange> changes)
    {
        var clips = new JsonArray();
        foreach (var c in changes)
        {
            var clip = new JsonObject { ["clip"] = c.Clip, ["start"] = c.Start, ["end"] = c.End, ["speed"] = c.Speed, ["loopBlend"] = c.LoopBlend, ["inPlace"] = c.InPlace,
                ["from"] = c.From, ["mirror"] = c.Mirror, ["reverse"] = c.Reverse, ["female"] = c.Female, ["pose"] = JsonSerializer.SerializeToNode(c.Pose, Web) };
            if (c.Import is { } i)
                clip["import"] = new JsonObject { ["file"] = i.File, ["animation"] = i.Animation, ["bones"] = JsonSerializer.SerializeToNode(i.Bones), ["female"] = i.Female };
            clips.Add(clip);
        }
        var file = Path.Combine(S.WorkFolder, "animations", $"plan-{Guid.NewGuid():N}.json");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        await File.WriteAllTextAsync(file, new JsonObject { ["dictionary"] = dictionary, ["clips"] = clips }.ToJsonString());
        return file;
    }

    /// <summary>What a .glb, .gltf or .fbx file has to offer.</summary>
    public static async Task<AnimationFile> OpenAsync(string file)
    {
        var node = await RunAsync($"Reading {Path.GetFileName(file)}", "anim-file", new[] { file }, game: false);
        var bones = new Dictionary<string, string>();
        foreach (var name in node["bones"]!.AsArray().Select(b => b!.GetValue<string>()).Where(n => n.Length > 0 && !n.StartsWith("SKEL_")))
            if (CharacterConverter.Gta6Bone(CharacterConverter.Canonical(name)) is { } bone) bones[name] = bone;
        return new(file, node["animations"]!.AsArray().Select(a => (a!["name"]!.GetValue<string>(), a["seconds"]!.GetValue<double>())).ToList(), bones);
    }
}

/// <summary>The clips a mod changes. Kept in its animations.json; the files imported into them in its animations folder.</summary>
public sealed class AnimationEdits
{
    public const string FileName = "animations.json";
    public const string Folder = "animations";
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };

    private sealed record Kept(List<ClipChange> Changes, List<string> Files);

    private List<ClipChange> _now = new();
    private readonly Stack<List<ClipChange>> _undo = new(), _redo = new();

    public IReadOnlyList<ClipChange> Changes => _now;
    public bool Unsaved { get; private set; }
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;

    public ClipChange Of(string dictionary, string clip) => _now.Find(c => c.Is(dictionary, clip)) ?? new(dictionary, clip);

    public void Set(ClipChange change)
    {
        if (Of(change.Dictionary, change.Clip) != change) Set(new[] { change });
    }

    /// <summary>Several clips in one step.</summary>
    public void Set(IReadOnlyList<ClipChange> changes)
    {
        _undo.Push(_now);
        _redo.Clear();
        _now = _now.Where(c => !changes.Any(n => c.Is(n.Dictionary, n.Clip))).Concat(changes.Where(c => !c.Empty)).ToList();
        Unsaved = true;
    }

    public void Undo() => Step(_undo, _redo);
    public void Redo() => Step(_redo, _undo);

    private void Step(Stack<List<ClipChange>> from, Stack<List<ClipChange>> to)
    {
        if (from.Count == 0) return;
        to.Push(_now);
        _now = from.Pop();
        Unsaved = true;
    }

    private static Kept Read(string folder)
    {
        var file = Path.Combine(folder, FileName);
        if (File.Exists(file))
        {
            try { if (JsonSerializer.Deserialize<Kept>(File.ReadAllText(file), Json) is { Changes: not null, Files: not null } kept) return kept; }
            catch (JsonException ex) { App.Log($"{file}: {ex.Message}"); }
        }
        return new(new(), new());
    }

    public void Load(string folder)
    {
        _undo.Clear();
        _redo.Clear();
        _now = Read(folder).Changes.Select(c => c.Import is { } i ? c with { Import = i with { File = Path.GetFullPath(Path.Combine(folder, i.File)) } } : c).ToList();
        Unsaved = false;
    }

    /// <summary>Writes the changed dictionaries and the project into the mod, and takes away what it no longer has.</summary>
    public async Task SaveAsync(string folder)
    {
        var now = _now;
        var before = Read(folder);
        var output = Path.Combine(App.Settings.WorkFolder, "animations", $"build-{Guid.NewGuid():N}");
        var files = new List<string>();
        try
        {
            foreach (var one in now.GroupBy(c => c.Dictionary)) files.Add(await Animations.BuildAsync(one.Key, one, output));
            foreach (var f in files) Copy(Path.Combine(output, f), Path.Combine(folder, f));
        }
        finally { if (Directory.Exists(output)) Directory.Delete(output, true); }

        // the imported files go along, so that the mod can be changed on another PC too
        var kept = new List<ClipChange>();
        var here = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var c in now)
        {
            if (c.Import is not { } i) { kept.Add(c); continue; }
            if (!here.TryGetValue(i.File, out var name))
            {
                name = Folder + "/" + Path.GetFileName(i.File);
                for (int n = 2; here.ContainsValue(name); n++) name = $"{Folder}/{Path.GetFileNameWithoutExtension(i.File)}-{n}{Path.GetExtension(i.File)}";
                here[i.File] = name;
            }
            kept.Add(c with { Import = i with { File = name } });
        }
        // first beside, as a file may be going to the place of another
        foreach (var (from, name) in here) Copy(from, Path.Combine(folder, name) + ".new");
        foreach (var name in here.Values) File.Move(Path.Combine(folder, name) + ".new", Path.Combine(folder, name), true);
        files.AddRange(here.Values);

        foreach (var old in before.Files.Except(files, StringComparer.OrdinalIgnoreCase)) Remove(folder, old);
        var project = Path.Combine(folder, FileName);
        if (kept.Count > 0) await File.WriteAllTextAsync(project, JsonSerializer.Serialize(new Kept(kept, files), Json));
        else if (File.Exists(project)) File.Delete(project);
        if (_now != now) return;   // changed meanwhile
        // the steps back may still name the files where they came from
        _now = now.Select(c => c.Import is { } i ? c with { Import = i with { File = Path.GetFullPath(Path.Combine(folder, here[i.File])) } } : c).ToList();
        Unsaved = false;
    }

    private static void Copy(string from, string to)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
        File.Copy(from, to, true);
    }

    /// <summary>Deletes a file written before, and the folders it leaves empty.</summary>
    private static void Remove(string folder, string file)
    {
        var root = Path.GetFullPath(folder);
        var at = Path.GetFullPath(Path.Combine(root, file));
        if (!at.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) return;
        if (File.Exists(at)) File.Delete(at);
        for (var d = Path.GetDirectoryName(at)!; d.Length > root.Length && Directory.Exists(d) && !Directory.EnumerateFileSystemEntries(d).Any(); d = Path.GetDirectoryName(d)!) Directory.Delete(d);
    }
}
