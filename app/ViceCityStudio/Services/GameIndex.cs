using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>
/// Reads the game ahead (gta6ts-core index, backend/src/index.rs): the scans of the archives and the lists made from
/// them, which the Character, Outfit and Map editors otherwise build the first time they open. It runs in the
/// background when the app starts and the game's archives changed since the last run (path, size and time of each,
/// kept in the work folder's index/ready.json), at a low priority, and can be stopped. A page that needs a part
/// waits for it while it is being built (that part goes first) instead of building the same files beside it; when
/// it is not running, or was stopped, or failed, the pages read what they need themselves, as before.
/// </summary>
public static class GameIndex
{
    private const string Exe = "gta6ts-core.exe";
    /// <summary>Raised when the index builds more or other files, so that it runs again.</summary>
    private const int Version = 1;
    public const string People = "people", Map = "map";

    private static readonly (string Part, string[] Archives)[] Parts =
    {
        (People, new[] { "packs.rpf", "textures.rpf", "data.rpf" }),
        (Map, new[] { "levels.rpf", "common.rpf" }),
    };

    /// <summary>The backend's commands that build or read what a part builds.</summary>
    private static string? PartOf(IReadOnlyList<string> args)
    {
        if (args.Count == 0) return null;
        var command = args[0];
        if (command is "characters" or "character-parts" or "character-glb" || command.StartsWith("outfit-") || command.StartsWith("garment-"))
            return People;
        if (command is "map-serve" or "map-donors") return Map;
        // the commands that scan the archive they are given
        if (command is "scan" or "details" or "texture-png" or "save-textures" or "model-glb" or "save-model" or "raw" or "text"
            || (command == "toc" && args.Contains("--match-scan")))
            foreach (var (part, archives) in Parts)
                if (args.Any(a => archives.Contains(a.Replace('\\', '/'), StringComparer.OrdinalIgnoreCase))) return part;
        return null;
    }

    private static readonly object Gate = new();
    private static readonly List<string> Queue = new();
    private static readonly Dictionary<string, TaskCompletionSource> Done = new();
    /// <summary>The parts a page waits for.</summary>
    private static readonly HashSet<string> Wanted = new();
    private static Process? _process;
    private static Task? _run;
    private static string _game = "", _work = "";
    private static bool _again;
    private static long _raised;

    /// <summary>The part being built, null when none is.</summary>
    public static string? Part { get; private set; }
    public static string Text { get; private set; } = "";
    /// <summary>0 to 100 when known.</summary>
    public static int? Share { get; private set; }
    public static bool Stopping { get; private set; }
    /// <summary>Why the last run failed, if it did.</summary>
    public static string? Problem { get; private set; }
    public static bool Running { get { lock (Gate) return _run != null; } }
    /// <summary>Raised on a background thread.</summary>
    public static event Action? Changed;

    private static string ReadyFile(string work) => Path.Combine(work, "index", "ready.json");

    /// <summary>What a part was built from: each archive's path, size and time, and the index's version.</summary>
    public static string Stamp(string game, string part)
    {
        var sb = new StringBuilder($"v{Version}|{Path.GetFullPath(game).TrimEnd('\\', '/').ToLowerInvariant()}");
        foreach (var name in Parts.First(p => p.Part == part).Archives)
        {
            var file = new FileInfo(Path.Combine(game, name));
            sb.Append(file.Exists ? $"|{name}:{file.Length}:{new DateTimeOffset(file.LastWriteTimeUtc).ToUnixTimeSeconds()}" : $"|{name}:none");
        }
        return sb.ToString();
    }

    private static Dictionary<string, string> Ready(string work)
    {
        try { return JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(ReadyFile(work))) ?? new(); }
        catch (Exception ex) when (ex is IOException or JsonException or UnauthorizedAccessException) { return new(); }
    }

    private static void MarkReady(string work, string part, string stamp)
    {
        var ready = Ready(work);
        ready[part] = stamp;
        Directory.CreateDirectory(Path.GetDirectoryName(ReadyFile(work))!);
        File.WriteAllText(ReadyFile(work), JsonSerializer.Serialize(ready, new JsonSerializerOptions { WriteIndented = true }));
    }

    /// <summary>The parts to read ahead whose files are missing or older than the game's archives.</summary>
    public static List<string> Needed(string game, string work)
    {
        var ready = Ready(work);
        return Parts.Select(p => p.Part).Where(p => !App.Settings.ReadLater.Contains(p) && (!ready.TryGetValue(p, out var s) || s != Stamp(game, p))).ToList();
    }

    /// <summary>Starts reading what is needed, unless it runs already or nothing is.</summary>
    public static void Start()
    {
        lock (Gate)
        {
            if (_run != null)
            {
                // other folders: stop, and start again with these
                if (!SameFolders()) { _again = true; StopLocked(); }
                return;
            }
            if (!App.Settings.GameFolderValid || !ToolRunner.Exists(Exe)) return;
            (_game, _work) = (App.Settings.GameFolder, App.Settings.WorkFolder);
            List<string> need;
            try { need = Needed(_game, _work); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { App.Log($"index: {ex.Message}"); return; }
            if (need.Count == 0) return;
            Queue.Clear();
            Queue.AddRange(need);
            Done.Clear();
            Wanted.Clear();
            foreach (var p in need) Done[p] = new(TaskCreationOptions.RunContinuationsAsynchronously);
            (Problem, Stopping, Part, Text, Share) = (null, false, null, "Starting", null);
            _run = Task.Run(RunAllAsync);
        }
        Raise(true);
    }

    private static bool SameFolders() =>
        string.Equals(_game, App.Settings.GameFolder, StringComparison.OrdinalIgnoreCase) && string.Equals(_work, App.Settings.WorkFolder, StringComparison.OrdinalIgnoreCase);

    /// <summary>Stops it: at once while an archive is being scanned, otherwise once the step under way is done.</summary>
    public static void Stop()
    {
        lock (Gate)
        {
            _again = false;
            StopLocked();
        }
        Raise(true);
    }

    private static void StopLocked()
    {
        if (_run == null) return;
        Stopping = true;
        Queue.Clear();
        try
        {
            _process?.StandardInput.WriteLine("stop");
            _process?.StandardInput.Flush();
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or ObjectDisposedException) { }
    }

    /// <summary>
    /// Waits while the part that this backend command uses is being built (it goes first then), showing how far it is
    /// as lines of the backend's own kinds, `status` and `progress`. Returns at once when nothing is being built.
    /// </summary>
    public static Task BeforeAsync(IReadOnlyList<string> args, Action<string>? stderr) =>
        PartOf(args) is { } part ? WaitAsync(part, stderr == null ? null : text =>
        {
            stderr(new JsonObject { ["status"] = text }.ToJsonString());
            if (Share is { } share)
                stderr(new JsonObject { ["progress"] = new JsonObject { ["phase"] = "index", ["done"] = share, ["total"] = 100 } }.ToJsonString());
        }) : Task.CompletedTask;

    /// <summary>Waits while <paramref name="part"/> is being built, telling <paramref name="status"/> (on a background thread) how far.</summary>
    public static async Task WaitAsync(string part, Action<string>? status = null)
    {
        Task wait;
        lock (Gate)
        {
            if (_run == null || !Done.TryGetValue(part, out var done) || done.Task.IsCompleted) return;
            Wanted.Add(part);
            if (Part != part && Queue.Remove(part)) Queue.Insert(0, part);
            if (Part == part) Hurry();
            wait = done.Task;
        }
        void Show() => status?.Invoke(Says(part));
        Changed += Show;
        try
        {
            Show();
            await wait;
        }
        finally
        {
            Changed -= Show;
        }
    }

    /// <summary>What a page waiting for <paramref name="part"/> shows.</summary>
    public static string Says(string part)
    {
        lock (Gate)
        {
            if (Part != part) return "Waiting for the game to be read ahead";
            return $"Reading the game ahead, only the first time: {Text}" + (Share is { } s ? $", {s}%" : "");
        }
    }

    private static void Hurry()
    {
        try { if (_process is { HasExited: false }) _process.PriorityClass = ProcessPriorityClass.Normal; }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
    }

    private static async Task RunAllAsync()
    {
        try
        {
            while (true)
            {
                string part;
                lock (Gate)
                {
                    if (Queue.Count == 0 || Stopping) break;
                    part = Queue[0];
                    Queue.RemoveAt(0);
                    (Part, Text, Share) = (part, "Starting", null);
                }
                Raise(true);
                // taken before: archives that change meanwhile make it run again next time
                var stamp = Stamp(_game, part);
                var watch = Stopwatch.StartNew();
                var (code, said) = await RunPartAsync(part);
                App.Log($"index: {part} ended with {code} after {watch.Elapsed.TotalSeconds:0} s: {said}");
                if (code == 0) MarkReady(_work, part, stamp);
                else if (!Stopping) Problem = ErrorOf(said) ?? $"the backend ended with {code}";
                lock (Gate) Done[part].TrySetResult();
            }
        }
        catch (Exception ex)
        {
            App.Log($"index: {ex}");
            Problem = ex.Message;
        }
        finally
        {
            bool again;
            lock (Gate)
            {
                foreach (var d in Done.Values) d.TrySetResult();
                (_run, _process, Part, Share) = (null, null, null, null);
                Queue.Clear();
                again = _again;
                _again = false;
            }
            Raise(true);
            if (again) Start();
        }
    }

    private static string? ErrorOf(string stdout)
    {
        try { return JsonNode.Parse(stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries).LastOrDefault() ?? "")?["error"]?.GetValue<string>(); }
        catch (JsonException) { return null; }
    }

    private static async Task<(int Code, string Said)> RunPartAsync(string part)
    {
        var start = new ProcessStartInfo(ToolRunner.ToolPath(Exe))
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
            WorkingDirectory = ToolRunner.ToolsFolder,
        };
        foreach (var a in new[] { "index", "--game", _game, "--work", _work, "--parts", part }) start.ArgumentList.Add(a);
        var stdout = new StringBuilder();
        using var process = new Process { StartInfo = start };
        process.OutputDataReceived += (_, e) => { if (e.Data != null) lock (stdout) stdout.AppendLine(e.Data); };
        process.ErrorDataReceived += (_, e) =>
        {
            if (e.Data is not { Length: > 0 } line) return;
            try
            {
                if (JsonNode.Parse(line)?["index"] is JsonObject said)
                {
                    bool step;
                    lock (Gate)
                    {
                        var text = said["text"]?.GetValue<string>() ?? Text;
                        step = text != Text;
                        (Text, Share) = (text, said["share"] is JsonValue v ? (int?)v.GetValue<ulong>() : null);
                    }
                    // a new step is always shown; only the percentages in between may be skipped
                    Raise(step);
                    return;
                }
            }
            catch (Exception ex) when (ex is JsonException or InvalidOperationException or FormatException) { }
            App.Log($"index: {line}");
        };
        lock (Gate)
        {
            if (Stopping) return (3, "");
            process.Start();
            _process = process;
        }
        try
        {
            // below the app and the pages, unless a page waits for it
            bool wanted;
            lock (Gate) wanted = Wanted.Contains(part);
            process.PriorityClass = wanted ? ProcessPriorityClass.Normal : ProcessPriorityClass.BelowNormal;
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        await process.WaitForExitAsync();
        process.WaitForExit();
        lock (Gate) _process = null;
        lock (stdout) return (process.ExitCode, stdout.ToString().Trim());
    }

    private static void Raise(bool always)
    {
        // progress lines come often: at most five times a second
        var now = Environment.TickCount64;
        if (!always && now - Interlocked.Read(ref _raised) < 200) return;
        Interlocked.Exchange(ref _raised, now);
        try { Changed?.Invoke(); }
        catch (Exception ex) { App.Log($"index: {ex.Message}"); }
    }
}
