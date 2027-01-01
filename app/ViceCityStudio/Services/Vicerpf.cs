using System.Text.Json;
using System.Text.Json.Nodes;
using System.Security.Cryptography;
using GTA6TechStudio.Models;

namespace GTA6TechStudio.Services;

/// <summary>
/// vicerpf (MIT, github.com/0x000NULL/vicerpf): opens RPF9 archives through their real table of contents with the
/// keys of the user's own executable, converts entries (models to glTF, textures to PNG) and builds mods that the
/// mod loader serves to the game in place of the stock archives.
/// </summary>
public static class Vicerpf
{
    public const string Exe = "vicerpf.exe";
    public const string LoaderDll = "vicerpf_mods.dll";
    /// <summary>The functions of the game for Lua scripts (gamelink/); the loader loads it when a mod has scripts.</summary>
    public const string GameLinkDll = "vcs_gamelink.dll";

    private static AppSettings S => App.Settings;

    private static List<string> WithExe(params string[] args)
    {
        var list = new List<string> { "--exe", S.GameExe };
        list.AddRange(args);
        return list;
    }

    /// <summary>
    /// Whether mods are installed small: the archives in the mods folder hold only what is not in the game's own, and the mod loader reads
    /// the two as one (modloader/small.cpp). Not with a loader that can't (one of another program, or an old one the running game holds),
    /// nor on a drive without sparse files. No loader yet: the one that comes will be this app's.
    /// </summary>
    public static bool Small
    {
        get
        {
            if (S.FullCopies || S.ModsFolderError != null) return false;
            try
            {
                var loader = Path.Combine(S.ModsFolder, LoaderDll);
                if (File.Exists(loader) && File.ReadAllBytes(loader).AsSpan().IndexOf(System.Text.Encoding.Unicode.GetBytes(":vcsmap")) < 0) return false;
                return new DriveInfo(Path.GetPathRoot(Path.GetFullPath(S.ModsFolder))!).DriveFormat is "NTFS" or "ReFS";
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
            {
                App.Log($"small installs: {ex.Message}");
                return false;
            }
        }
    }

    /// <summary>The room the installed mods' archives really take, in bytes: Windows shows small ones at their full size. Null: there are none.</summary>
    public static ulong? Room
    {
        get
        {
            try
            {
                var folder = new DirectoryInfo(Path.Combine(S.ModsFolder, "rpf"));
                if (S.ModsFolderError != null || !folder.Exists) return null;
                ulong all = 0;
                foreach (var file in folder.EnumerateFiles("*", SearchOption.AllDirectories))
                {
                    uint low = GetCompressedFileSizeW(file.FullName, out uint high);
                    // all ones is an error, or a size that ends so
                    all += low == uint.MaxValue && System.Runtime.InteropServices.Marshal.GetLastWin32Error() != 0 ? (ulong)file.Length : (ulong)high << 32 | low;
                }
                return all > 0 ? all : null;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { return null; }
        }
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
    private static extern uint GetCompressedFileSizeW(string file, out uint high);

    /// <summary>A command that writes the installed archives: the loader is brought up to date first, as it decides how they are written.</summary>
    private static List<string> Changing(params string[] args)
    {
        RefreshLoader();
        var list = WithExe(args);
        if (Small) list.Insert(2, "--small");
        return list;
    }

    /// <summary>The entries of an archive (or a nested archive, by path), with names where the name list has them.</summary>
    public static async Task<List<ArchiveItem>> ListAsync(string path, bool recursive, CancellationToken cancel = default)
    {
        var args = WithExe("--json", "ls", "-l");
        if (recursive) args.Add("-r");
        args.Add(path);
        var result = await ToolRunner.RunAsync(Exe, args, S.GameFolder, cancel: cancel);
        if (!result.Ok && string.IsNullOrWhiteSpace(result.StdOut))
            throw new ToolException($"vicerpf could not list {path}.\n{result.StdErr}");
        return ToolRunner.ParseJsonLines(result.StdOut).Select(ArchiveItem.FromJson).ToList();
    }

    /// <summary>Converts one entry (a model to glTF, a texture dictionary to PNGs, ...) into <paramref name="outFolder"/>.</summary>
    public static Task<ToolResult> ConvertAsync(string entryPath, string outFolder, Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("convert", entryPath, "-o", outFolder), S.GameFolder, log, log);

    private sealed record Wanted(string Entry, string Out, TaskCompletionSource<ToolResult> Done);
    private static readonly List<Wanted> Waiting = new();
    private static readonly Dictionary<(string, string), Task<ToolResult>> Converting = new();

    /// <summary>
    /// <see cref="ConvertAsync"/> for the small files of the game: those asked for at about the same time are converted in one
    /// run, as most of a second goes into starting one. The result is the whole run's: look whether the file is there.
    /// </summary>
    public static Task<ToolResult> ConvertTogetherAsync(string entryPath, string outFolder)
    {
        lock (Waiting)
        {
            // the same file asked for twice is written once
            if (Converting.TryGetValue((entryPath, outFolder), out var going)) return going;
            var one = new Wanted(entryPath, outFolder, new(TaskCreationOptions.RunContinuationsAsynchronously));
            Converting[(entryPath, outFolder)] = one.Done.Task;
            Waiting.Add(one);
            if (Waiting.Count == 1) _ = Task.Run(ConvertWaitingAsync);
            return one.Done.Task;
        }
    }

    private static async Task ConvertWaitingAsync()
    {
        await Task.Delay(15);
        List<Wanted> all;
        lock (Waiting)
        {
            all = Waiting.ToList();
            Waiting.Clear();
        }
        // a command line holds 32,767 characters
        await Task.WhenAll(all.GroupBy(w => w.Out).SelectMany(g => g.Chunk(80)).Select(async some =>
        {
            ToolResult? result = null;
            Exception? wrong = null;
            try
            {
                var args = WithExe("convert", some[0].Entry, "-o", some[0].Out);
                foreach (var w in some.Skip(1)) args.AddRange(new[] { "--and", w.Entry });
                result = await ToolRunner.RunAsync(Exe, args, S.GameFolder);
            }
            catch (Exception ex) { wrong = ex; }
            lock (Waiting) foreach (var w in some) Converting.Remove((w.Entry, w.Out));
            foreach (var w in some)
                if (result != null) w.Done.SetResult(result); else w.Done.SetException(wrong!);
        }));
    }

    /// <summary>Converts one texture to DDS, with all its levels and its own format.</summary>
    public static Task<ToolResult> ConvertDdsAsync(string entryPath, string outFolder) =>
        ToolRunner.RunAsync(Exe, WithExe("convert", "--dds", entryPath, "-o", outFolder), S.GameFolder);

    /// <summary>
    /// Converts a mod's version of an entry: its contents come from <paramref name="file"/> (a <c>VCSVIRT</c> tag after them
    /// included), the rest (its name, the textures it uses) from the game's archive.
    /// </summary>
    public static Task<ToolResult> ConvertFromAsync(string entryPath, string file, string outFolder) =>
        ToolRunner.RunAsync(Exe, WithExe("convert", entryPath, "--from", file, "-o", outFolder), S.GameFolder);

    /// <summary>Converts only the wheels of a vehicle's model, as a recipe of these parts has them.</summary>
    /// <param name="models">a folder of rims and tyres read in place of the game's (a mod's)</param>
    public static Task<ToolResult> WheelsAsync(string entryPath, IEnumerable<string> parts, string outFolder, string? models = null)
    {
        var args = WithExe("convert", entryPath, "--wheels", string.Join(",", parts), "-o", outFolder);
        if (models != null) args.AddRange(new[] { "--wheel-models", models });
        return ToolRunner.RunAsync(Exe, args, S.GameFolder);
    }

    /// <summary>Converts a vehicle's model with the wheels a recipe of these parts has; <paramref name="file"/>: a mod's version of it.</summary>
    public static Task<ToolResult> ConvertWheeledAsync(string entryPath, string? file, IEnumerable<string> parts, string outFolder, string? models = null)
    {
        var args = WithExe("convert", entryPath, "--wheels", string.Join(",", parts), "--with-vehicle", "-o", outFolder);
        if (models != null) args.AddRange(new[] { "--wheel-models", models });
        if (file != null) args.AddRange(new[] { "--from", file });
        return ToolRunner.RunAsync(Exe, args, S.GameFolder);
    }

    /// <summary>Writes what VehicleData reads: the recipes, lamps and lights of all vehicles.</summary>
    public static Task<ToolResult> VehiclesAsync(string game, string json) =>
        ToolRunner.RunAsync(Exe, WithExe("vehicles", game, "-o", json), S.GameFolder);

    /// <summary>Writes what WindowStickers reads, and the stickers' pictures (PNG).</summary>
    public static Task<ToolResult> StickersAsync(string game, string json, string pictures) =>
        ToolRunner.RunAsync(Exe, WithExe("stickers", game, "-o", json, "--pictures", pictures), S.GameFolder);

    /// <summary>Writes what ShopLiveries reads.</summary>
    public static Task<ToolResult> LiveriesAsync(string game, string vehicle, string json) =>
        ToolRunner.RunAsync(Exe, WithExe("liveries", game, vehicle, "-o", json), S.GameFolder);

    /// <summary>Joins a ped's parts into one rigged glTF on the bones of <paramref name="skeleton"/>.</summary>
    public static Task<ToolResult> ConvertJoinAsync(string archive, IEnumerable<string> patterns, string skeleton, string outFolder,
        Action<string>? log = null)
    {
        var args = WithExe("convert", archive, "-o", outFolder, "--skeleton", skeleton);
        foreach (var pattern in patterns)
        {
            args.Add("--join");
            args.Add(pattern);
        }
        return ToolRunner.RunAsync(Exe, args, S.GameFolder, log, log);
    }

    /// <summary>Extracts entries (decoded) into <paramref name="outFolder"/>, at their own paths.</summary>
    public static Task<ToolResult> ExtractAsync(string path, string outFolder, string pattern = "*", Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("extract", path, "-o", outFolder, "-p", pattern), S.GameFolder, log, log);

    /// <summary>Gives vicerpf the name list that comes with the app, unless this PC has one.</summary>
    public static void BringNames()
    {
        var own = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "vicerpf", "names.txt");
        var bundled = Path.Combine(AppContext.BaseDirectory, "data", "names.txt");
        if (File.Exists(own) || !File.Exists(bundled)) return;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(own)!);
            File.Copy(bundled, own);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"names: {ex.Message}"); }
    }

    private static Task<ToolResult>? _names;
    private static Action<string>? _namesLog;
    public static bool BuildingNames => _names is { IsCompleted: false };

    /// <summary>Builds the list of names; asked again while it does, it goes on with the one it is at, and tells <paramref name="log"/> from there.</summary>
    public static Task<ToolResult> BuildNamesAsync(Action<string>? log = null)
    {
        _namesLog = log;
        if (_names is { IsCompleted: false } going) return going;
        void Say(string line) => _namesLog?.Invoke(line);
        return _names = ToolRunner.RunAsync(Exe, WithExe("names", "build", S.GameFolder), S.GameFolder, Say, Say);
    }

    public static Task<ToolResult> NameStatsAsync() =>
        ToolRunner.RunAsync(Exe, WithExe("names", "stats", S.GameFolder), S.GameFolder);

    // ---- mods ----

    public static Task<ToolResult> ModInitAsync(string modFolder, string name, Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("mod", "init", modFolder, "--name", name, "--game", S.GameFolder), S.GameFolder, Tidy(log), Tidy(log));

    /// <summary>vicerpf <c>mod addon</c>: an add-on car <paramref name="name"/>, a copy of <paramref name="donor"/>, written into
    /// <paramref name="modFolder"/>; <paramref name="models"/>: built models of the donor to use in place of its own. <paramref name="sound"/>: the car whose sound it has (0x...).
    /// <paramref name="title"/>: its name in the game, the maker first.</summary>
    public static Task<ToolResult> ModAddonAsync(string modFolder, string donor, string name, string? models, string? changes = null, bool infoOnly = false, string? sound = null, string? title = null, Action<string>? log = null)
    {
        var args = WithExe("mod", "addon", S.GameFolder, "--like", donor, "--name", name, "-o", modFolder);
        if (models != null) args.AddRange(new[] { "--models", models });
        if (changes != null) args.AddRange(new[] { "--changes", changes });
        if (infoOnly) args.Add("--info-only");
        if (sound != null) args.AddRange(new[] { "--sound", sound });
        if (title != null)
        {
            var words = title.Split(' ', 2, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            args.AddRange(new[] { "--title", words[^1] });
            if (words.Length > 1) args.AddRange(new[] { "--maker", words[0] });
        }
        return ToolRunner.RunAsync(Exe, args, S.GameFolder, Tidy(log), Tidy(log));
    }

    /// <summary>The mods that passed the check, each with what it was then: installing one that was just saved doesn't check it all over again.</summary>
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, (string As, ToolResult Said)> Passed = new(StringComparer.OrdinalIgnoreCase);

    public static async Task<ToolResult> ModCheckAsync(string modFolder, Action<string>? log = null)
    {
        var now = await Task.Run(() => AsItIs(modFolder));
        if (now != null && Passed.TryGetValue(modFolder, out var passed) && passed.As == now) return passed.Said;
        var result = await ToolRunner.RunAsync(Exe, WithExe("mod", "check", S.GameFolder, modFolder, "--mods", S.ModsFolder), S.GameFolder, Tidy(log), Tidy(log));
        if (now != null && result.Ok) Passed[modFolder] = (now, result);
        return result;
    }

    /// <summary>All that the check goes by: the mod's files, the installed mods and the game. Null when it can't be told.</summary>
    private static string? AsItIs(string modFolder)
    {
        static string Of(FileInfo f) => $"{f.FullName}|{(f.Exists ? $"{f.Length}|{f.LastWriteTimeUtc.Ticks}" : "-")}\n";
        try
        {
            var manifest = Path.Combine(modFolder, "vicerpf-mod.json");
            var text = new System.Text.StringBuilder(File.Exists(manifest) ? File.ReadAllText(manifest) : "-");
            // the list of files is written anew each time, mostly with the same in it
            foreach (var f in new DirectoryInfo(modFolder).EnumerateFiles("*", SearchOption.AllDirectories).Where(f => !f.FullName.Equals(manifest, StringComparison.OrdinalIgnoreCase)).OrderBy(f => f.FullName, StringComparer.Ordinal)) text.Append(Of(f));
            text.Append(Of(new(Path.Combine(S.ModsFolder, "vicerpf", "mods.json"))));
            foreach (var f in new DirectoryInfo(S.GameFolder).EnumerateFiles().OrderBy(f => f.FullName, StringComparer.Ordinal)) text.Append(Of(f));
            return text.ToString();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { return null; }
    }

    private static int _changing;
    /// <summary>The installed archives are being changed: the app isn't closed meanwhile without asking.</summary>
    public static bool Installing => _changing > 0;

    private static async Task<ToolResult> ChangeAsync(List<string> args, string folder, Action<string>? error, Action<string>? output)
    {
        Interlocked.Increment(ref _changing);
        try { return await ToolRunner.RunAsync(Exe, args, folder, error, output); }
        finally { Interlocked.Decrement(ref _changing); }
    }

    public static async Task<ToolResult> ModInstallAsync(string modFolder, Action<string>? log = null)
    {
        if (S.ModsFolderError is { } error) return new ToolResult(1, "", error);
        // before anything is built: the scripts would be refused at the end
        if (ModActions.Refused(modFolder) is { } refused) return new ToolResult(1, "", refused);
        RefreshLoader();
        // a mod can be scripts alone
        if (ModActions.HasGameFiles(modFolder) || !ModActions.Any(modFolder))
        {
            // Reinstalling the exact package is common after opening a project to check it. Avoid asking vicerpf to
            // rebuild every archive when the installed package, manifest and game build are byte-for-byte unchanged.
            // Any sidecar actions, changed bytes, changed order/version, or an unknown game build falls through to the
            // normal atomic install path.
            if ((!ModActions.Any(modFolder) || ModActions.OnlyCarAsInstalled(modFolder)) && await Task.Run(() => SameInstalledPackage(modFolder)))
                return new ToolResult(0, "already installed; nothing changed", "");
            var result = await ChangeAsync(Changing("mod", "install", S.GameFolder, modFolder, "--mods", S.ModsFolder), S.GameFolder, Tidy(log), Tidy(log));
            if (!result.Ok) return result;
            if (ModActions.HasGameFiles(modFolder) && !DeployedFilesPresent())
                return new ToolResult(1, result.StdOut, $"vicerpf reported success, but no deployed archive is present in {Path.Combine(S.ModsFolder, "rpf")}. The selected host is {S.Host} and its mods folder is {S.ModsFolder}.");
            // the archives are in the game by now, whatever becomes of the scripts
            return Own(() => ModActions.Install(modFolder)) is { } scripts ? scripts with { StdErr = ModInstaller.WithoutScripts + scripts.StdErr } : result;
        }
        // it may have had files for the game before
        if (await UninstallFilesAsync(ModActions.NameOf(modFolder), log) is { Ok: false } left) return left;
        return Own(() => ModActions.Install(modFolder)) ?? new ToolResult(0, "", "");
    }

    /// <summary>Takes a mod's archives out of the game; null when it has none there.</summary>
    private static async Task<ToolResult?> UninstallFilesAsync(string name, Action<string>? log)
    {
        var list = Path.Combine(S.ModsFolder, "vicerpf", "mods.json");
        if (!File.Exists(list) || JsonNode.Parse(File.ReadAllText(list))?["mods"]?.AsArray().Any(m => string.Equals(m?["name"]?.GetValue<string>(), name, StringComparison.OrdinalIgnoreCase)) != true) return null;
        return await ChangeAsync(Changing("mod", "uninstall", S.GameFolder, name, "--mods", S.ModsFolder), S.GameFolder, log, log);
    }

    /// <summary>What vicerpf writes from the same mods, as it says in mods.json (<c>WRITER</c> in third_party/vicerpf/src/mods.rs; the two go up
    /// together). Archives of a lower one are built again: up to 1, the game crashed on records added to its data files; up to 5, cars turned the shade around them black.</summary>
    private const int Writer = 6;

    private static bool OfThisWriter(JsonObject state) => state["writer"]?.GetValue<int>() >= Writer;

    /// <summary>Whether the installed mods were built by an older vicerpf, so building them again may put something right.</summary>
    public static bool BuiltByOlder()
    {
        try
        {
            var file = Path.Combine(S.ModsFolder, "vicerpf", "mods.json");
            return File.Exists(file) && JsonNode.Parse(File.ReadAllText(file))?.AsObject() is { } state && state["mods"]?.AsArray().Count > 0
                // the game was updated since: its archives with the mods in them are of the version before
                && (!OfThisWriter(state) || state["built_for"]?.GetValue<string>() is { Length: > 0 } built && GameBuild() is { } now && built != now);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException or FormatException)
        {
            App.Log($"installed mods: {ex.Message}");
            return false;
        }
    }

    private static bool SameInstalledPackage(string source)
    {
        try
        {
            var manifestPath = Path.Combine(source, "vicerpf-mod.json");
            if (!File.Exists(manifestPath)) return false;
            var manifest = JsonNode.Parse(File.ReadAllText(manifestPath))?.AsObject();
            if (manifest == null) return false;
            var name = manifest?["name"]?.GetValue<string>();
            if (string.IsNullOrWhiteSpace(name)) return false;

            var statePath = Path.Combine(S.ModsFolder, "vicerpf", "mods.json");
            var state = File.Exists(statePath) ? JsonNode.Parse(File.ReadAllText(statePath))?.AsObject() : null;
            if (state?["built_for"]?.GetValue<string>() is not { Length: > 0 } built || GameBuild() is not { } current || built != current || !OfThisWriter(state))
                return false;
            var installed = state["mods"]?.AsArray().FirstOrDefault(m => string.Equals(m?["name"]?.GetValue<string>(), name, StringComparison.OrdinalIgnoreCase))?.AsObject();
            if (installed == null || !JsonNode.DeepEquals(manifest, installed) || ModActions.IsInstalled(name) && !ModActions.OnlyCarAsInstalled(source)) return false;

            var package = Path.Combine(S.ModsFolder, "vicerpf", "packages", name);
            if (!Directory.Exists(package)) return false;
            if (!DeployedFilesPresent(state)) return false;
            // the game's own archives were repaired or changed since: what was built on them doesn't fit any more
            foreach (var (rel, stamp) in state["game_archives"]?.AsObject() ?? new JsonObject())
                if (new FileInfo(Path.Combine(S.GameFolder, rel.Replace('/', Path.DirectorySeparatorChar))) is var own
                    && (!own.Exists || stamp?.GetValue<string>() != $"{own.Length}:{(own.LastWriteTimeUtc - DateTime.UnixEpoch).Ticks * 100}")) return false;
            foreach (var file in manifest!["files"]?.AsArray().Select(x => x?.GetValue<string>()).Where(x => x != null) ?? Enumerable.Empty<string>())
            {
                var from = Path.Combine(source, file!);
                var there = Path.Combine(package, file!);
                if (!File.Exists(from) || !File.Exists(there) || !SameBytes(from, there)) return false;
            }
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException or FormatException)
        {
            App.Log($"mod no-op check: {ex.Message}");
            return false;
        }
    }

    private static bool DeployedFilesPresent(JsonObject? state = null)
    {
        try
        {
            state ??= JsonNode.Parse(File.ReadAllText(Path.Combine(S.ModsFolder, "vicerpf", "mods.json")))?.AsObject();
            var deployed = state?["deployed"]?.AsArray();
            if (deployed == null || deployed.Count == 0) return false;
            var root = Path.GetFullPath(Path.Combine(S.ModsFolder, "rpf"));
            var prefix = root.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar) + Path.DirectorySeparatorChar;
            foreach (var item in deployed)
            {
                var relative = item?.GetValue<string>();
                if (string.IsNullOrWhiteSpace(relative)) return false;
                var file = Path.GetFullPath(Path.Combine(root, relative.Replace('/', Path.DirectorySeparatorChar)));
                if (!file.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) || !File.Exists(file)) return false;
            }
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException or FormatException)
        {
            App.Log($"mod deployment check: {ex.Message}");
            return false;
        }
    }

    private static bool SameBytes(string a, string b)
    {
        var left = new FileInfo(a);
        var right = new FileInfo(b);
        if (left.Length != right.Length) return false;
        using var sha = SHA256.Create();
        using var one = File.OpenRead(a);
        using var two = File.OpenRead(b);
        return sha.ComputeHash(one).AsSpan().SequenceEqual(sha.ComputeHash(two));
    }

    /// <summary>The game's version, from its manifest (1.0.2.1, say).</summary>
    public static string? GameBuild()
    {
        var file = Path.Combine(S.GameFolder, "appxmanifest.xml");
        if (!File.Exists(file)) return null;
        try
        {
            var root = System.Xml.Linq.XDocument.Load(file).Root;
            return root?.Element(root.Name.Namespace + "Identity")?.Attribute("Version")?.Value;
        }
        catch (System.Xml.XmlException) { return null; }
    }

    private static ToolResult? Own(Action work)
    {
        try { work(); return null; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return new ToolResult(1, "", ex.Message); }
    }

    /// <summary>vicerpf says of the app's own files in a mod's folder that they are left out of the mod. So they should be.</summary>
    private static Action<string>? Tidy(Action<string>? log) =>
        log == null ? null : line =>
        {
            if (!line.Contains(PartProject.FileName, StringComparison.OrdinalIgnoreCase) && !(line.Contains("left out") && (line.Contains($"\\{World.MapEdits.FileName}:") || line.Contains($"\\{World.LayerEdits.FileName}:"))) && !(line.Contains("left out") && line.Contains($"\\{ModActions.Folder}\\"))) log(line);
        };

    public static async Task<ToolResult> ModUninstallAsync(string name, Action<string>? log = null)
    {
        if (S.ModsFolderError is { } error) return new ToolResult(1, "", error);
        if (await UninstallFilesAsync(name, log) is { Ok: false } left) return left;
        return Own(() => ModActions.Uninstall(name)) ?? new ToolResult(0, "removed", "");
    }

    public static Task<ToolResult> ModListAsync() =>
        ToolRunner.RunAsync(Exe, WithExe("--json", "mod", "list", "--game", S.GameFolder, "--mods", S.ModsFolder), S.GameFolder);

    public static Task<ToolResult> ModRedeployAsync(Action<string>? log = null) =>
        S.ModsFolderError is { } error ? Task.FromResult(new ToolResult(1, "", error)) :
        ChangeAsync(Changing("mod", "redeploy", S.GameFolder, "--mods", S.ModsFolder), S.GameFolder, log, log);

    public static Task<ToolResult> ModReadsAsync() =>
        ToolRunner.RunAsync(Exe, WithExe("mod", "reads", S.GameFolder, "--mods", S.ModsFolder), S.GameFolder);

    /// <summary>
    /// Copies the mod loader into the host's mods folder. The bundled DLL is the Darner-aware build of vicerpf's
    /// loader (it also recognises the title image of Darner and Larp), so it is copied by the app rather than by vicerpf.
    /// Darner has no mods folder of its own: it gets <see cref="DarnerStarter"/> beside darner.exe, which loads the
    /// loader when darner.exe starts (shown working in game on 2026-12-11, FINDINGS-2026-12-11-continued.md).
    /// </summary>
    public static string InstallLoader()
    {
        if (S.ModsFolderError is { } error) throw new ToolException(error);
        var source = ToolRunner.ToolPath(LoaderDll);
        if (!File.Exists(source)) throw new ToolException($"{LoaderDll} is missing from {ToolRunner.ToolsFolder}.");
        Directory.CreateDirectory(S.ModsFolder);
        var target = Path.Combine(S.ModsFolder, LoaderDll);
        File.Copy(source, target, overwrite: true);
        if (S.Host == RuntimeHost.Darner)
        {
            var starter = ToolRunner.ToolPath(DarnerStarter);
            if (!File.Exists(starter)) throw new ToolException($"{DarnerStarter} is missing from {ToolRunner.ToolsFolder}.");
            // another mod's winmm.dll isn't overwritten
            if (File.Exists(DarnerStarterPath) && !IsOurStarter(File.ReadAllBytes(DarnerStarterPath)))
                throw new ToolException($"{DarnerStarterPath} belongs to another mod. Remove it, or move it away, then try again.");
            File.Copy(starter, DarnerStarterPath, overwrite: true);
            return $"{target} and {DarnerStarterPath}";
        }
        return target;
    }

    /// <summary>The winmm.dll stand-in (modloader/proxy) that starts the loader with darner.exe.</summary>
    public const string DarnerStarter = "winmm.dll";

    public static string DarnerStarterPath => Path.Combine(S.GameFolder, DarnerStarter);

    private static bool IsOurStarter(byte[] dll) => dll.AsSpan().IndexOf(System.Text.Encoding.Unicode.GetBytes(LoaderDll)) >= 0;

    public static bool LoaderInstalled =>
        (S.Host != RuntimeHost.Vodka || S.VodkaFolderValid) &&
        File.Exists(Path.Combine(S.ModsFolder, LoaderDll)) && (S.Host != RuntimeHost.Darner || File.Exists(DarnerStarterPath));

    /// <summary>
    /// Puts the app's loader in place of an older one of its own: an update of the app has to reach the mods folder too.
    /// Nothing happens while the game runs, which holds the file.
    /// </summary>
    public static void RefreshLoader()
    {
        if (S.ModsFolderError != null) return;
        try
        {
            string source = ToolRunner.ToolPath(LoaderDll), target = Path.Combine(S.ModsFolder, LoaderDll);
            if (!File.Exists(source) || !File.Exists(target)) return;
            byte[] ours = File.ReadAllBytes(source), there = File.ReadAllBytes(target);
            // "host open" is only in this app's builds of the loader
            if (there.AsSpan().IndexOf(System.Text.Encoding.Unicode.GetBytes("host open")) < 0) return;
            if (!there.AsSpan().SequenceEqual(ours))
            {
                File.Copy(source, target, overwrite: true);
                App.Log($"mod loader updated: {target}");
            }
            if (S.Host == RuntimeHost.Darner && File.Exists(DarnerStarterPath) && ToolRunner.ToolPath(DarnerStarter) is var starter && File.Exists(starter))
            {
                byte[] installed = File.ReadAllBytes(DarnerStarterPath), bundled = File.ReadAllBytes(starter);
                if (IsOurStarter(installed) && !installed.AsSpan().SequenceEqual(bundled))
                {
                    File.Copy(starter, DarnerStarterPath, overwrite: true);
                    App.Log($"mod loader updated: {DarnerStarterPath}");
                }
            }
            if (Directory.Exists(Path.Combine(S.ModsFolder, ModActions.Folder))) BringGameLink();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { App.Log($"mod loader not updated: {ex.Message}"); }
    }

    public static void BringGameLink()
    {
        string source = ToolRunner.ToolPath(GameLinkDll), target = Path.Combine(S.ModsFolder, ModActions.Folder, GameLinkDll);
        if (!File.Exists(source) || File.Exists(target) && File.ReadAllBytes(target).AsSpan().SequenceEqual(File.ReadAllBytes(source))) return;
        File.Copy(source, target, overwrite: true);
    }

    public static string LoaderLog => Path.Combine(S.ModsFolder, "vicerpf_mods.log");
}
