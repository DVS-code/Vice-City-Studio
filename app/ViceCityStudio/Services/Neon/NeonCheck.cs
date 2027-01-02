using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services.Neon;

/// <summary>
/// Looks over all that a mod goes through on its way into the game: the folders, the loader, what was saved and installed, the game's last run.
/// It only reads. What is surely wrong comes first, with what to do; the rest are facts to reason from.
/// </summary>
public static class NeonCheck
{
    private static AppSettings S => App.Settings;
    private static readonly string LocalData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    private static string When(DateTime t) => $"{t:yyyy-MM-dd HH:mm:ss}";

    /// <param name="Loaded">whether the loader got to the game's files, and didn't only register</param>
    private sealed record LastRun(DateTime At, string Version, string Program, bool Loaded, int Reads, List<string> Bad, List<string> Scripts);

    /// <param name="about">one mod to look at closely; null for all</param>
    public static async Task<string> RunAsync(string? about)
    {
        // what the pages know is asked here, on their own thread
        var unsaved = EditMod.Open.Values.Select(o => o()).OfType<string>().Distinct().ToList();
        var open = EditMod.Name;
        string listed = "", reads = "";
        if (S.ModsFolderError == null && S.GameFolderValid)
        {
            var list = Vicerpf.ModListAsync();
            // takes some 20 seconds after a long game, and only tells something of mods that were there then
            FileInfo log = new(Vicerpf.LoaderLog), state = new(Path.Combine(S.ModsFolder, "vicerpf", "mods.json"));
            var read = log.Exists && state.Exists && state.LastWriteTime <= log.LastWriteTime ? Vicerpf.ModReadsAsync() : null;
            listed = (await list).StdOut;
            if (read != null) reads = (await read).StdOut;
        }
        return await Task.Run(() => Look(about, unsaved, open, listed, reads));
    }

    private static string Look(string? about, List<string> unsaved, string open, string listed, string reads)
    {
        List<string> wrong = new(), facts = new();
        void Try(string what, Action look)
        {
            try { look(); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException or FormatException or ArgumentException or System.ComponentModel.Win32Exception)
            {
                facts.Add($"Not looked at: {what} ({ex.Message})");
            }
        }
        var mods = S.ModsFolderError == null ? S.ModsFolder : "";
        LastRun? run = null;
        var state = new JsonObject();
        var stateFile = Path.Combine(mods, "vicerpf", "mods.json");
        DateTime? installedAt = null;

        facts.Add($"Vice City Studio {typeof(App).Assembly.GetName().Version?.ToString(3)}; game {Vicerpf.GameBuild() ?? "of unknown version"}; runs the game with {S.Host}; mods folder: {(mods.Length > 0 ? mods : "none")}");
        if (!S.GameFolderValid) wrong.Add($"The game's folder isn't set or isn't whole: {(S.GameFolder.Length > 0 ? S.GameFolder : "none")}. Choose the folder with game_scarlett_master.exe and packs.rpf in Game Setup.");

        Try("the mods folder", () => Folder(mods, wrong, facts));
        if (mods.Length > 0)
        {
            Try("the loader", () => Loader(mods, wrong, facts));
            Try("the loader's log", () => run = ReadLog(Vicerpf.LoaderLog));
            Try("the installed mods", () =>
            {
                if (!File.Exists(stateFile)) return;
                state = JsonNode.Parse(File.ReadAllText(stateFile))!.AsObject();
                installedAt = File.GetLastWriteTime(stateFile);
            });
            Try("the last run", () => Run(run, installedAt, state["mods"]?.AsArray().Count > 0, wrong, facts));
            Try("other programs for the game", () => Others(mods, run, wrong, facts));
            Try("the drive", () =>
            {
                var drive = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(mods))!);
                facts.Add($"Drive of the mods folder: {drive.DriveFormat}, {NeonFiles.Size(drive.AvailableFreeSpace)} free; new installs are {(Vicerpf.Small ? "small" : "full copies")}");
                if (drive.AvailableFreeSpace < 2L << 30) wrong.Add($"{drive.Name} has only {NeonFiles.Size(drive.AvailableFreeSpace)} free: installs may fail.");
            });
            Try("the game's archives", () => Archives(state, wrong));
            if (Vicerpf.BuiltByOlder()) wrong.Add("The installed mods were built by an older version of the app, or for another version of the game. Press Redeploy in the Mod Manager.");
            Try("the crashes", () => Crash(mods, run, facts));
        }
        if (unsaved.Count > 0) wrong.Add($"Not saved yet: {string.Join("; ", unsaved)}. Only what is saved and then installed is in the game.");
        Try("the mods", () => Mods(about, open, state, mods, run, installedAt, listed, reads, wrong, facts));
        Try("the app's log", () =>
        {
            var bad = NeonReport.Tail(App.LogPath, 400_000).Split('\n').Where(l => Regex.IsMatch(l, @"^\d{4}-\d\d-\d\d .*(error|failed|exception|could not|couldn't|denied)", RegexOptions.IgnoreCase) && !l.Contains(" neon: ")).TakeLast(8).Select(l => "  " + Short(l.Trim(), 260)).ToList();
            facts.Add(bad.Count > 0 ? "Last errors in the app's log:\n" + string.Join("\n", bad) : "No errors in the last part of the app's log");
        });

        var text = new StringBuilder("FOUND WRONG\n");
        if (wrong.Count == 0) text.Append("Nothing. The way into the game looks fine, so the cause is in the mod itself, in what the game does, or not seen from here.\n");
        for (int i = 0; i < wrong.Count; i++) text.Append($"{i + 1}. {wrong[i]}\n");
        text.Append("\nFACTS\n");
        foreach (var f in facts) text.Append($"- {f}\n");
        return text.ToString();
    }

    private static string Short(string s, int most) => s.Length > most ? s[..most] + "…" : s;

    // ---------- folders ----------

    private static void Folder(string mods, List<string> wrong, List<string> facts)
    {
        if (S.ModsFolderError is { } error)
        {
            var note = S.Host == RuntimeHost.Vodka && S.VodkaFolder is { Length: > 0 } v && Directory.Exists(v) && Directory.EnumerateFiles(v, "vodka*.exe").Any()
                ? $" That folder holds VODKA Continued, which has no vodka.exe: choose Custom folder instead and pick {Path.Combine(v, "mods")}." : "";
            wrong.Add($"No mods folder is set: {error}{note}");
            return;
        }
        if (!Directory.Exists(mods)) { wrong.Add($"The mods folder isn't there: {mods}. Nothing is installed in it. Check the program in Game Setup."); return; }
        var inner = Path.Combine(mods, "mods");
        if (S.Host == RuntimeHost.Custom && Directory.Exists(inner) && Directory.EnumerateFiles(mods, "*.exe").Concat(Directory.Exists(Path.Combine(mods, "bin")) ? Directory.EnumerateFiles(Path.Combine(mods, "bin"), "*.exe") : Array.Empty<string>()).Any())
            wrong.Add($"The custom folder is the program's own folder, not its mods folder: mods and the loader go where the program doesn't look. Pick {inner} in Game Setup, press Install mod loader, and install the mods again.");
        var others = Directory.EnumerateFiles(mods, "*.dll").Concat(Directory.EnumerateFiles(mods, "*.asi")).Select(Path.GetFileName).Where(n => n != Vicerpf.LoaderDll).ToList();
        if (others.Count > 0) facts.Add($"DLL mods of others in the mods folder: {string.Join(", ", others.Take(12))}");
    }

    private static void Loader(string mods, List<string> wrong, List<string> facts)
    {
        var there = Path.Combine(mods, Vicerpf.LoaderDll);
        if (!File.Exists(there)) { wrong.Add($"The mod loader isn't in {mods}, so no mod can work. Press Install mod loader in Game Setup."); return; }
        if (S.Host == RuntimeHost.Darner && !File.Exists(Vicerpf.DarnerStarterPath)) wrong.Add("The winmm.dll that starts the loader with Darner is missing from the game's folder. Press Install mod loader in Game Setup.");
        byte[] installed = File.ReadAllBytes(there), ours = File.ReadAllBytes(ToolRunner.ToolPath(Vicerpf.LoaderDll));
        if (installed.AsSpan().SequenceEqual(ours)) facts.Add("The mod loader is there and is the one of this version");
        else if (installed.AsSpan().IndexOf(Encoding.Unicode.GetBytes("host open")) < 0) wrong.Add("The mod loader in the mods folder is one of another program. Press Install mod loader in Game Setup to put this app's there.");
        else wrong.Add("The mod loader in the mods folder is not the one of this version. Close the game and press Install mod loader in Game Setup.");
    }

    /// <summary>The mods folders programs for the game are known to use, apart from the one that is set.</summary>
    private static List<string> Known(string mods)
    {
        var all = new List<string?> { Path.Combine(LocalData, "darner", "mods"), Path.Combine(LocalData, "victory", "mods"), Path.Combine(LocalData, "larp", "mods"), Path.Combine(LocalData, "VODKA", "mods"),
            AppSettings.LauncherVodka() is { } l ? Path.Combine(l, "mods") : null, S.VodkaFolder is { Length: > 0 } v ? Path.Combine(v, "mods") : null, S.CustomModsFolder,
            Path.Combine(mods, "mods"), Directory.Exists(mods) && Path.GetFileName(Path.TrimEndingDirectorySeparator(mods)) != "mods" ? null : Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(mods)) is { } up ? Path.Combine(up, "bin", "mods") : null };
        return all.Where(f => !string.IsNullOrWhiteSpace(f) && Path.IsPathFullyQualified(f) && Directory.Exists(f)).Select(f => Path.TrimEndingDirectorySeparator(Path.GetFullPath(f!)))
            .Where(f => !f.Equals(Path.TrimEndingDirectorySeparator(Path.GetFullPath(mods)), StringComparison.OrdinalIgnoreCase)).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
    }

    private static void Others(string mods, LastRun? run, List<string> wrong, List<string> facts)
    {
        foreach (var other in Known(mods))
        {
            var log = new FileInfo(Path.Combine(other, "vicerpf_mods.log"));
            var list = Path.Combine(other, "vicerpf", "mods.json");
            int count = File.Exists(list) ? JsonNode.Parse(File.ReadAllText(list))?["mods"]?.AsArray().Count ?? 0 : 0;
            if (!log.Exists && count == 0) continue;
            facts.Add($"Another program's mods folder: {other}, {count} mods{(log.Exists ? $", last started {When(log.LastWriteTime)}" : ", never started with our loader")}");
            if (log.Exists && (run == null || log.LastWriteTime > run.At.AddMinutes(1)))
                wrong.Add($"The game was last started from another program than the one set here: {other} has the newer loader log ({When(log.LastWriteTime)}{(run == null ? "; the one set here has none" : $", against {When(run.At)}")}). Mods installed into {mods} don't show there. Start the game with the program set here, or change it in Game Setup and install the mods there.");
        }
        foreach (var p in Process.GetProcesses())
            using (p)
            {
                if (!Regex.IsMatch(p.ProcessName, "^(darner|larp|vodka|victory|game_scarlett)", RegexOptions.IgnoreCase) || p.ProcessName.Contains("launcher", StringComparison.OrdinalIgnoreCase)) continue;
                string? exe = null;
                try { exe = p.MainModule?.FileName; } catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { }
                facts.Add($"Running now: {exe ?? p.ProcessName}. The game has to be closed to install, and started again to see changes");
                var root = Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(Path.GetFullPath(mods)));
                if (exe != null && S.Host is RuntimeHost.Custom or RuntimeHost.Vodka && root != null && !exe!.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) && Known(mods).FirstOrDefault(k => Path.GetDirectoryName(k) is { } r && exe.StartsWith(r + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) is { } its)
                    wrong.Add($"The game runs from {exe}, whose mods are in {its}, while this app installs into {mods}.");
            }
    }

    // ---------- the last run ----------

    private static LastRun? ReadLog(string file)
    {
        if (!File.Exists(file)) return null;
        using var s = new StreamReader(new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete));
        string version = "", program = "";
        bool loaded = false;
        int reads = 0;
        List<string> bad = new(), scripts = new();
        bool ring = false;
        while (s.ReadLine() is { } line)
        {
            if (line.StartsWith("read ", StringComparison.Ordinal) && !line.Contains("FAILED")) { reads++; continue; }
            if (Regex.Match(line, @"version (\d+), in (.+)$") is { Success: true } head && version.Length == 0) (version, program) = (head.Groups[1].Value, head.Groups[2].Value);
            if (line.StartsWith("hooks of file reads") || line.StartsWith("title image at")) loaded = true;
            if (line.StartsWith("an I/O ring was refused"))
            {
                if (!ring) bad.Add(line + " (a program that needs one, such as CNF, quits at once, with exit code 3. The loader of 0.7.6 and later serves them: press Install mod loader in Game Setup)");
                ring = true;
            }
            else if (Regex.IsMatch(line, @"FAILED|not used|has changed since|refused|did not open|not loaded|can't be served|another version of the game|wasn't (read|found)|not found in this version") && bad.Count < 12) bad.Add(Short(line, 260));
            else if (line.StartsWith("script") && scripts.Count < 12) scripts.Add(Short(line, 200));
        }
        return new(File.GetLastWriteTime(file), version, program, loaded, reads, bad, scripts);
    }

    private static void Run(LastRun? run, DateTime? installedAt, bool any, List<string> wrong, List<string> facts)
    {
        if (run == null)
        {
            facts.Add("The loader has written no log in this mods folder: the game was never started with it");
            if (any) wrong.Add("Mods are installed, but the game was never started from the program this mods folder belongs to. Start it with that one, or check the program in Game Setup.");
            return;
        }
        facts.Add($"Last run with the loader: {When(run.At)} (when its log last grew), loader version {run.Version}, in {run.Program}, {run.Reads} reads of changed archives logged");
        if (!run.Loaded) wrong.Add("In the last run the loader started but never got to the game's files: the game was started in a way it doesn't know, or stopped right away. Worth a report with the log.");
        if (run.Bad.Count > 0) wrong.Add("The loader's log of the last run has trouble in it:\n   " + string.Join("\n   ", run.Bad));
        if (run.Scripts.Count > 0) facts.Add("Scripts in the last run:\n  " + string.Join("\n  ", run.Scripts));
        if (installedAt > run.At) wrong.Add($"Mods were installed or removed at {When(installedAt.Value)}, after the game last ran ({When(run.At)}). The game has to be started again before that shows.");
    }

    private static void Archives(JsonObject state, List<string> wrong)
    {
        var changed = (state["game_archives"]?.AsObject() ?? new()).Where(a => new FileInfo(Path.Combine(S.GameFolder, a.Key.Replace('/', Path.DirectorySeparatorChar))) is var f
            && (!f.Exists || (string?)a.Value != $"{f.Length}:{(f.LastWriteTimeUtc - DateTime.UnixEpoch).Ticks * 100}")).Select(a => a.Key).ToList();
        if (changed.Count > 0) wrong.Add($"The game's own files were updated or repaired since the mods were installed ({string.Join(", ", changed)}), so the loader leaves the changed ones out. Press Redeploy in the Mod Manager.");
        var gone = (state["deployed"]?.AsArray() ?? new()).Select(d => (string)d!).Where(d => !File.Exists(Path.Combine(S.ModsFolder, "rpf", d.Replace('/', Path.DirectorySeparatorChar)))).ToList();
        if (gone.Count > 0) wrong.Add($"Installed archives are missing from the mods folder: {string.Join(", ", gone)}. Press Redeploy in the Mod Manager.");
    }

    /// <summary>The last crash that the program for the game wrote down, where it keeps such a log (larp and VODKA Continued do).</summary>
    private static void Crash(string mods, LastRun? run, List<string> facts)
    {
        var root = Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(mods));
        if (root == null || !Directory.Exists(Path.Combine(root, "data"))) return;
        var file = Directory.EnumerateDirectories(Path.Combine(root, "data")).Select(d => Path.Combine(d, "crashes.log")).Where(File.Exists).OrderByDescending(File.GetLastWriteTime).FirstOrDefault();
        if (file == null) return;
        var text = NeonReport.Tail(file, 200_000).ReplaceLineEndings("\n");
        int at = text.LastIndexOf("unix time ", StringComparison.Ordinal);
        if (at < 0) return;
        var lines = text[at..].Split('\n');
        var time = Regex.Match(lines[0], @"unix time (\d+)") is { Success: true } m ? DateTimeOffset.FromUnixTimeSeconds(long.Parse(m.Groups[1].Value)).LocalDateTime : File.GetLastWriteTime(file);
        var what = lines.Skip(1).Where(l => l.Contains("exception", StringComparison.OrdinalIgnoreCase) || Regex.IsMatch(l, @"^\s*#\d+ ")).Take(6).Select(l => "  " + l.Trim());
        facts.Add($"Last crash written down: {When(time)}{(run != null ? time > run.At.AddMinutes(-2) ? ", in the last run" : ", before the last run" : "")} (from {file})\n{string.Join("\n", what)}");
    }

    // ---------- the mods ----------

    /// <summary>What a mod holds, by the places of its files.</summary>
    private static string Holds(IReadOnlyCollection<string> files)
    {
        var some = new List<string>();
        var models = files.Where(f => Regex.IsMatch(f, @"/vehicles_(cars|bikes|boats|air|other|trucks|\w+)\w*\.rpf/[^/]+\.zft$") && !f.Contains("/vehicles_wheels.rpf/")).Select(f => Path.GetFileNameWithoutExtension(f).Split('_')[0]).GroupBy(n => n).Select(g => $"{g.Key} ({g.Count()} files)").ToList();
        if (models.Count > 0) some.Add($"models of vehicles: {string.Join(", ", models.Take(8))}");
        void Count(string what, string pattern) { int n = files.Count(f => Regex.IsMatch(f, pattern)); if (n > 0) some.Add($"{what} ({n})"); }
        Count("rims and tyres", "/vehicles_wheels\\.rpf/");
        Count("engine and other sounds", "^audio\\.rpf/");
        Count("handling", "vehiclehandling");
        Count("vehicle data, such as lights and colours", "/vehicle_metadata\\.rpf/");
        Count("new textures", "\\.ttpf/");
        Count("effects", "/ptfx/");
        Count("map", "/(map|interiors)/");
        Count("people and clothes", "/(peds|characters|player)[^/]*");
        Count("menus and texts", "/data/(ui|lang)/");
        return some.Count > 0 ? string.Join("; ", some) : $"{files.Count} files: {string.Join(", ", files.Take(3))}";
    }

    private static List<string> FilesOf(JsonNode? mod) => mod?["files"]?.AsArray().Select(f => (string)f!).ToList() ?? new();

    private static void Mods(string? about, string open, JsonObject state, string mods, LastRun? run, DateTime? installedAt, string listed, string reads, List<string> wrong, List<string> facts)
    {
        var installed = state["mods"]?.AsArray().Where(m => m != null).ToDictionary(m => (string)m!["name"]!, m => m!, StringComparer.OrdinalIgnoreCase) ?? new();
        var scripted = mods.Length > 0 && Directory.Exists(Path.Combine(mods, ModActions.Folder)) ? Directory.GetDirectories(Path.Combine(mods, ModActions.Folder)).Select(d => Path.GetFileName(d)!).ToList() : new();
        var projects = Directory.Exists(S.ProjectsFolder) ? Directory.GetDirectories(S.ProjectsFolder).Select(d => Path.GetFileName(d)!).ToList() : new();
        facts.Add($"Open mod: {open}{(projects.Contains(open, StringComparer.OrdinalIgnoreCase) ? "" : " (nothing saved in it yet)")}");

        // which changed entries the game took
        var taken = reads.Split('\n').Select(l => l.Trim()).Where(l => l.StartsWith("changed, read: ")).Select(l => l[15..]).ToHashSet(StringComparer.OrdinalIgnoreCase);
        bool fresh = run != null && installedAt <= run.At;
        static string Entry(string file) => Regex.Replace(file, @"(\.vcsadd|\.xml|\.json|\.wav|\.opus)$|/[^/]+\.(png|dds|opus|wav)$", "");

        if (about != null && !installed.ContainsKey(about) && !scripted.Contains(about, StringComparer.OrdinalIgnoreCase))
            wrong.Add(projects.Contains(about, StringComparer.OrdinalIgnoreCase) ? $"{about} is saved but not installed{(mods.Length > 0 ? $" in {mods}" : "")}. Press Install in game, with the game closed."
                : $"There is no mod named {about}, neither saved nor installed. Saved: {string.Join(", ", projects.Take(40))}. Installed: {string.Join(", ", installed.Keys)}");

        int order = 0;
        foreach (var (name, mod) in installed)
        {
            order++;
            if (about != null && !name.Equals(about, StringComparison.OrdinalIgnoreCase)) continue;
            var files = FilesOf(mod);
            int used = files.Select(Entry).Distinct().Count(taken.Contains);
            facts.Add($"Installed, {order}: {name}: {Holds(files)}{(fresh ? $"; the game read {used} of its changed files in the last run" : "")}");
            if (fresh && used == 0 && files.Any(f => !f.Contains(".ttpf/")) && about != null) facts.Add($"The game read nothing of {name} in the last run: its car, place or clothes weren't near or used, or another mod wins");
            if (ModInstaller.ProjectOf(name) is { } project) Compare(name, project, Path.Combine(mods, "vicerpf", "packages", name), files, wrong);
        }
        if (installed.Count == 0 && mods.Length > 0) facts.Add("No mods are installed in this mods folder");
        if (scripted.Count > 0) facts.Add($"Mods with scripts or buttons: {string.Join(", ", scripted)}");
        if (about != null && projects.Contains(about, StringComparer.OrdinalIgnoreCase)) Project(Path.Combine(S.ProjectsFolder, about), wrong, facts);
        else if (projects.Except(installed.Keys, StringComparer.OrdinalIgnoreCase).Except(scripted, StringComparer.OrdinalIgnoreCase).ToList() is { Count: > 0 } idle) facts.Add($"Saved, but not installed here: {string.Join(", ", idle.Take(30))}{(idle.Count > 30 ? " …" : "")}");

        // files of two mods where only one can win
        var clashes = listed.Split('\n').Where(l => l.Contains("\"conflict\"")).Select(l => JsonNode.Parse(l)!).Where(c => !((string?)c["outcome"] ?? "").Contains("merge"))
            .Select(c => (File: (string)c["conflict"]!, Mods: string.Join(" and ", c["mods"]!.AsArray().Select(m => (string)m!)), Wins: (string?)c["wins"])).Where(c => about == null || c.Mods.Contains(about, StringComparison.OrdinalIgnoreCase));
        foreach (var g in clashes.GroupBy(c => (c.Mods, c.Wins)))
            wrong.Add($"{g.Key.Mods} change the same {g.Count()} files, so only {g.Key.Wins} shows there, such as {string.Join(", ", g.Take(3).Select(c => c.File[(c.File.LastIndexOf('/') + 1)..]))}. If these are two cars made from the same game car, keep one installed, or make one of them as a new car.");
    }

    /// <summary>Whether what is installed is what was last saved.</summary>
    private static void Compare(string name, string project, string package, List<string> files, List<string> wrong)
    {
        if (!Directory.Exists(package)) return;
        var manifest = Path.Combine(project, "vicerpf-mod.json");
        var saved = File.Exists(manifest) ? FilesOf(JsonNode.Parse(File.ReadAllText(manifest))) : files;
        var other = saved.Union(files).Where(f =>
        {
            FileInfo a = new(Path.Combine(project, f.Replace('/', '\\'))), b = new(Path.Combine(package, f.Replace('/', '\\')));
            return a.Exists != b.Exists || a.Exists && (a.Length != b.Length || a.LastWriteTimeUtc != b.LastWriteTimeUtc && !File.ReadAllBytes(a.FullName).AsSpan().SequenceEqual(File.ReadAllBytes(b.FullName)));
        }).ToList();
        if (other.Count > 0) wrong.Add($"{name} was changed after it was installed: {other.Count} files differ, such as {string.Join(", ", other.Take(3).Select(f => f[(f.LastIndexOf('/') + 1)..]))}. The game still has the older one. Press Install in game again.");
    }

    private static void Project(string folder, List<string> wrong, List<string> facts)
    {
        var name = Path.GetFileName(folder);
        var manifest = Path.Combine(folder, "vicerpf-mod.json");
        var files = File.Exists(manifest) ? FilesOf(JsonNode.Parse(File.ReadAllText(manifest))) : Directory.EnumerateDirectories(folder, "*.rpf").SelectMany(d => Directory.EnumerateFiles(d, "*", SearchOption.AllDirectories)).Select(f => Path.GetRelativePath(folder, f).Replace('\\', '/')).ToList();
        var car = Path.Combine(folder, PartProject.FileName);
        bool body = files.Any(f => f.EndsWith(".zft") && f.Contains("/vehicles_")), bits = files.Any(f => f.Contains("/vehicles_wheels.rpf/")) || File.Exists(Path.Combine(folder, "sounds.json")) || File.Exists(Path.Combine(folder, "backfire.json"));
        facts.Add($"{name} as saved: {(files.Count > 0 ? Holds(files) : "no files for the game")}{(File.Exists(car) ? $"; its car was last saved in the Part Editor {When(File.GetLastWriteTime(car))}" : "; no car from the Part Editor or Car Converter is in it")}");
        if (files.Count == 0 && !ModActions.Any(folder)) wrong.Add($"{name} holds nothing for the game yet. {(Directory.Exists(Path.Combine(folder, "liveries")) ? "Its livery has to be built first: Build into mod in the Livery Editor." : "Save something into it first.")}");
        if (bits && !body) wrong.Add($"{name} holds wheels, sounds or flames, but no car body. If a converted car was meant to be in it, that car was never saved: open or convert it again, press Save mod in the Part Editor, then Install in game.");
        var gone = files.Where(f => !File.Exists(Path.Combine(folder, f.Replace('/', '\\')))).ToList();
        if (gone.Count > 0) wrong.Add($"{gone.Count} files of {name} are missing from its folder, such as {gone[0]}. Open the mod and save it again.");
    }
}
