using System.Text.Json.Nodes;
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

    /// <summary>Converts only the wheels of a vehicle's model, as a recipe of these parts has them.</summary>
    public static Task<ToolResult> WheelsAsync(string entryPath, IEnumerable<string> parts, string outFolder) =>
        ToolRunner.RunAsync(Exe, WithExe("convert", entryPath, "--wheels", string.Join(",", parts), "-o", outFolder), S.GameFolder);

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

    public static Task<ToolResult> BuildNamesAsync(Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("names", "build", S.GameFolder), S.GameFolder, log, log);

    public static Task<ToolResult> NameStatsAsync() =>
        ToolRunner.RunAsync(Exe, WithExe("names", "stats", S.GameFolder), S.GameFolder);

    // ---- mods ----

    public static Task<ToolResult> ModInitAsync(string modFolder, string name, Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("mod", "init", modFolder, "--name", name, "--game", S.GameFolder), S.GameFolder, Tidy(log), Tidy(log));

    public static Task<ToolResult> ModCheckAsync(string modFolder, Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("mod", "check", S.GameFolder, modFolder, "--mods", S.ModsFolder), S.GameFolder, Tidy(log), Tidy(log));

    public static async Task<ToolResult> ModInstallAsync(string modFolder, Action<string>? log = null)
    {
        RefreshLoader();
        // a mod can be scripts alone
        if (ModActions.HasGameFiles(modFolder) || !ModActions.Any(modFolder))
        {
            var result = await ToolRunner.RunAsync(Exe, WithExe("mod", "install", S.GameFolder, modFolder, "--mods", S.ModsFolder), S.GameFolder, Tidy(log), Tidy(log));
            if (!result.Ok) return result;
            return Own(() => ModActions.Install(modFolder)) ?? result;
        }
        return Own(() => ModActions.Install(modFolder)) ?? new ToolResult(0, "", "");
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
            if (!line.Contains(PartProject.FileName, StringComparison.OrdinalIgnoreCase) && !(line.Contains("left out") && line.Contains($"\\{World.MapEdits.FileName}:")) && !(line.Contains("left out") && line.Contains($"\\{ModActions.Folder}\\"))) log(line);
        };

    public static async Task<ToolResult> ModUninstallAsync(string name, Action<string>? log = null)
    {
        if (Own(() => ModActions.Uninstall(name)) is { } failed) return failed;
        var list = Path.Combine(S.ModsFolder, "vicerpf", "mods.json");
        if (!File.Exists(list) || !File.ReadAllText(list).Contains($"\"{name}\"")) return new ToolResult(0, "", "");
        return await ToolRunner.RunAsync(Exe, WithExe("mod", "uninstall", S.GameFolder, name, "--mods", S.ModsFolder), S.GameFolder, log, log);
    }

    public static Task<ToolResult> ModListAsync() =>
        ToolRunner.RunAsync(Exe, WithExe("--json", "mod", "list", "--game", S.GameFolder, "--mods", S.ModsFolder), S.GameFolder);

    public static Task<ToolResult> ModRedeployAsync(Action<string>? log = null) =>
        ToolRunner.RunAsync(Exe, WithExe("mod", "redeploy", S.GameFolder, "--mods", S.ModsFolder), S.GameFolder, log, log);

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
            if (File.Exists(DarnerStarterPath) && File.ReadAllBytes(DarnerStarterPath).AsSpan().IndexOf(System.Text.Encoding.Unicode.GetBytes(LoaderDll)) < 0)
                throw new ToolException($"{DarnerStarterPath} belongs to another mod. Remove it, or move it away, then try again.");
            File.Copy(starter, DarnerStarterPath, overwrite: true);
            return $"{target} and {DarnerStarterPath}";
        }
        return target;
    }

    /// <summary>The winmm.dll stand-in (modloader/proxy) that starts the loader with darner.exe.</summary>
    public const string DarnerStarter = "winmm.dll";

    public static string DarnerStarterPath => Path.Combine(S.GameFolder, DarnerStarter);

    public static bool LoaderInstalled =>
        File.Exists(Path.Combine(S.ModsFolder, LoaderDll)) && (S.Host != RuntimeHost.Darner || File.Exists(DarnerStarterPath));

    /// <summary>
    /// Puts the app's loader in place of an older one of its own: an update of the app has to reach the mods folder too.
    /// Nothing happens while the game runs, which holds the file.
    /// </summary>
    public static void RefreshLoader()
    {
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
