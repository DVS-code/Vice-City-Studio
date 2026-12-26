using System.Text;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>What a button of a menu does, when it isn't something of the game's own: kind is url, run or lua.</summary>
public sealed record ModAction(string Name, string Kind, string Value);

/// <summary>
/// The part of a mod that isn't a game file: what its buttons do, and its Lua scripts. It lies in the mod's folder "vcs"
/// and goes to mods\vcs\&lt;mod&gt;, where the mod loader reads it (modloader/scripts.cpp).
/// </summary>
public static class ModActions
{
    public const string Folder = "vcs";
    private const string List = "actions.txt";
    private const string Cars = "cars.txt";

    public static string In(string modFolder) => Path.Combine(modFolder, Folder);
    public static string ScriptsIn(string modFolder) => Path.Combine(modFolder, Folder, "scripts");
    private static string Installed(string mod) => Path.Combine(App.Settings.ModsFolder, Folder, mod);

    public static bool Any(string modFolder) => Directory.Exists(In(modFolder)) && Directory.EnumerateFiles(In(modFolder), "*", SearchOption.AllDirectories).Any();

    /// <summary>Whether the mod changes files of the game, besides what is here.</summary>
    public static bool HasGameFiles(string modFolder) => Directory.Exists(modFolder)
        && Directory.EnumerateDirectories(modFolder).Any(d => !IsProjectDirectory(Path.GetFileName(d)) && Directory.EnumerateFiles(d, "*", SearchOption.AllDirectories).Any());

    internal static bool IsProjectDirectory(string name) => name.ToLowerInvariant() is Folder or "tuning" or "liveries" or "pictures" or "vcs-sources" or FaceSkins.Folder or AnimationEdits.Folder;

    public static List<ModAction> Read(string modFolder)
    {
        var file = Path.Combine(In(modFolder), List);
        if (!File.Exists(file)) return new();
        return File.ReadAllLines(file).Select(l => l.Split('\t', 3)).Where(p => p.Length == 3).Select(p => new ModAction(p[0], p[1], p[2])).ToList();
    }

    public static void Write(string modFolder, IEnumerable<ModAction> actions)
    {
        var file = Path.Combine(In(modFolder), List);
        var lines = actions.Select(a => $"{a.Name}\t{a.Kind}\t{a.Value.ReplaceLineEndings(" ")}").ToList();
        if (lines.Count == 0) { if (File.Exists(file)) File.Delete(file); return; }
        Directory.CreateDirectory(In(modFolder));
        File.WriteAllLines(file, lines, new UTF8Encoding(false));
    }

    /// <summary>Notes which of the game's vehicles the mod's new car is made of: scripts put it in the world with that one's lamps and
    /// other fittings (donorOf in modloader/scripts.cpp). Without a new car the note goes.</summary>
    public static void WriteCar(string modFolder, string? car, string donor)
    {
        var file = Path.Combine(In(modFolder), Cars);
        if (car != null)
        {
            Directory.CreateDirectory(In(modFolder));
            File.WriteAllText(file, $"{car}\t{donor}\n", new UTF8Encoding(false));
        }
        else if (File.Exists(file))
        {
            File.Delete(file);
            if (!Any(modFolder)) Directory.Delete(In(modFolder), true);
        }
    }

    /// <summary>Whether the note about its new car is all a mod has here, and it is installed as it is.</summary>
    public static bool OnlyCarAsInstalled(string modFolder)
    {
        static string[] Files(string folder) => Directory.Exists(folder) ? Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories).ToArray() : Array.Empty<string>();
        var to = Installed(NameOf(modFolder));
        return Files(In(modFolder)) is [var mine] && Path.GetFileName(mine) == Cars && Files(to) is [var there] && Path.GetFileName(there) == Cars
            && File.ReadAllText(mine) == File.ReadAllText(there);
    }

    public static List<string> Scripts(string modFolder)
    {
        var folder = ScriptsIn(modFolder);
        return Directory.Exists(folder) ? Directory.EnumerateFiles(folder, "*.lua").Select(f => Path.GetFileName(f)!).OrderBy(f => f, StringComparer.OrdinalIgnoreCase).ToList() : new();
    }

    /// <summary>The name a mod is installed under.</summary>
    public static string NameOf(string modFolder)
    {
        try
        {
            if (HasGameFiles(modFolder) && JsonNode.Parse(File.ReadAllText(Path.Combine(modFolder, "vicerpf-mod.json")))?["name"]?.GetValue<string>() is { Length: > 0 } name) return name;
        }
        catch (Exception ex) when (ex is IOException or System.Text.Json.JsonException or InvalidOperationException) { }
        return new DirectoryInfo(modFolder).Name;
    }

    /// <summary>Why a mod's scripts can't be installed whatever happens, or null.</summary>
    public static string? Refused(string modFolder) =>
        Any(modFolder) && NameOf(modFolder) is var name && !ModInstaller.IsValidName(name) ? $"\"{name}\" has scripts, and a mod with scripts needs a name of letters, numbers, - or _." : null;

    /// <summary>Brings the mod's actions and scripts to the mod loader, in place of those it had; what its scripts saved stays.</summary>
    public static void Install(string modFolder)
    {
        var name = NameOf(modFolder);
        if (!ModInstaller.IsValidName(name))
        {
            if (Refused(modFolder) is { } refused) throw new IOException(refused);
            return;
        }
        var to = Installed(name);
        if (Directory.Exists(Path.Combine(to, "scripts"))) Directory.Delete(Path.Combine(to, "scripts"), true);
        foreach (var old in new[] { List, Cars }.Select(f => Path.Combine(to, f)).Where(File.Exists)) File.Delete(old);
        if (!Any(modFolder))
        {
            if (Directory.Exists(to) && !Directory.EnumerateFileSystemEntries(to).Any()) Directory.Delete(to);
            return;
        }
        Directory.CreateDirectory(to);
        // the running game holds it, and then has it already
        try { Vicerpf.BringGameLink(); }
        catch (IOException ex) { App.Log($"{Vicerpf.GameLinkDll}: {ex.Message}"); }
        foreach (var f in new[] { List, Cars }.Where(f => File.Exists(Path.Combine(In(modFolder), f)))) File.Copy(Path.Combine(In(modFolder), f), Path.Combine(to, f));
        foreach (var script in Directory.Exists(ScriptsIn(modFolder)) ? Directory.EnumerateFiles(ScriptsIn(modFolder), "*.lua", SearchOption.AllDirectories) : Array.Empty<string>())
        {
            var file = Path.Combine(to, "scripts", Path.GetRelativePath(ScriptsIn(modFolder), script));
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            File.Copy(script, file);
        }
    }

    /// <summary>An installed mod's scripts are read each time they start: a saved change goes to them at once, also while the game runs.</summary>
    public static void Refresh(string modFolder)
    {
        if (!App.Settings.GameFolderValid || !IsInstalled(NameOf(modFolder))) return;
        try { Install(modFolder); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"scripts not brought over: {ex.Message}"); }
    }

    public static bool IsInstalled(string mod) => App.Settings.ModsFolderError == null && ModInstaller.IsValidName(mod) && Directory.Exists(Installed(mod));

    public static void Uninstall(string mod)
    {
        if (IsInstalled(mod)) Directory.Delete(Installed(mod), true);
    }

    /// <summary>The installed mods that have actions or scripts.</summary>
    public static List<(string Name, int Actions, int Scripts)> AllInstalled()
    {
        var folder = Path.Combine(App.Settings.ModsFolder, Folder);
        if (!Directory.Exists(folder)) return new();
        return Directory.EnumerateDirectories(folder).Select(d => (Path.GetFileName(d),
            File.Exists(Path.Combine(d, List)) ? File.ReadLines(Path.Combine(d, List)).Count(l => l.Contains('\t')) : 0,
            Directory.Exists(Path.Combine(d, "scripts")) ? Directory.EnumerateFiles(Path.Combine(d, "scripts"), "*.lua").Count() : 0)).ToList();
    }

    /// <summary>What a mod does on this PC besides changing the game, for the one who installs it. Null when nothing.</summary>
    public static string? Says(string modFolder)
    {
        var lines = Read(modFolder).Where(a => a.Kind is "run" or "url").Select(a => a.Kind == "run" ? $"A button starts {a.Value}" : $"A button opens {a.Value}").Distinct().ToList();
        var scripts = Scripts(modFolder);
        if (scripts.Count > 0) lines.Add($"It runs scripts in the game: {string.Join(", ", scripts)}");
        return lines.Count == 0 ? null : string.Join("\n", lines);
    }
}
