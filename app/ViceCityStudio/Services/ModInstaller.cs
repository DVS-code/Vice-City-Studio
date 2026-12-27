namespace GTA6TechStudio.Services;

/// <summary>What every page that makes a mod does with its folder: manifest and check, then install.</summary>
public static class ModInstaller
{
    public static bool IsValidName(string name) => name.Length > 0 && name.All(c => char.IsLetterOrDigit(c) || c is '-' or '_');

    /// <summary>A name for a mod made of any text.</summary>
    public static string NameOf(string text) => string.Concat(text.Select(c => char.IsLetterOrDigit(c) && c < 128 ? c : '-')).Trim('-');

    public static string FolderOf(string name) => Path.Combine(App.Settings.ProjectsFolder, name);

    /// <summary>The folder in the projects folder that an installed mod was made in. Null: there is none, or more than one could be it.</summary>
    public static string? ProjectOf(string installed)
    {
        var root = App.Settings.ProjectsFolder;
        if (!Directory.Exists(root)) return null;
        bool Same(string? name) => string.Equals(name, installed, StringComparison.OrdinalIgnoreCase);
        var found = Directory.EnumerateDirectories(root)
            .Where(d => (File.Exists(Path.Combine(d, "vicerpf-mod.json")) || ModActions.Any(d)) && Same(ModActions.NameOf(d))).ToList();
        return found.FirstOrDefault(d => Same(Path.GetFileName(d))) ?? (found.Count == 1 ? found[0] : null);
    }

    /// <summary>Whether an installed mod adds a car to the game: a save with that car parked in it may not load once the mod is gone.</summary>
    public static bool AddsCar(string name)
    {
        try
        {
            var mods = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(Path.Combine(App.Settings.ModsFolder, "vicerpf", "mods.json")))?["mods"]?.AsArray();
            return mods?.FirstOrDefault(m => m?["name"]?.GetValue<string>() == name)?["files"]?.AsArray()
                .Any(f => f?.GetValue<string>().EndsWith("/vehiclecontent.zmt.vcsadd", StringComparison.OrdinalIgnoreCase) == true) ?? false;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Text.Json.JsonException or InvalidOperationException) { return false; }
    }

    /// <summary>What to say before a mod that adds a car is taken out, or nothing.</summary>
    public static string ParkedNote(string name) => AddsCar(name) ? "\n\nIf its car is parked in one of your saves, move it out in the game first, or that save may not load." : "";

    /// <summary>Uninstalls a mod and then deletes its folder for good. Null when done, else what went wrong.</summary>
    public static async Task<string?> RemoveAsync(string name, Action<string>? log = null)
    {
        string? wrong = null;
        try
        {
            await EditMod.RunAsync(async () =>
            {
                if (ProjectOf(name) is not { } folder) { wrong = $"{name} was not removed: its folder isn't in {App.Settings.ProjectsFolder}."; return; }
                var result = await Vicerpf.ModUninstallAsync(name, log);
                if (!result.Ok) { wrong = "Uninstall failed: nothing was changed, and the mod's folder is still there."; log?.Invoke(result.Combined); return; }
                try { await Task.Run(() => Delete(folder)); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
                {
                    wrong = $"{name} is uninstalled, but its folder could not be deleted, perhaps because a program has it open. Close that program, then delete the folder in File Explorer: {folder}";
                    log?.Invoke(ex.Message);
                    return;
                }
                log?.Invoke($"Deleted {folder}");
                await EditMod.GoneAsync(folder);
            });
        }
        catch (ToolException ex) { return ex.Message; }
        return wrong;
    }

    /// <summary>Deletes a mod's folder. It is renamed first: that fails while a file in it is in use, and then it is still whole.</summary>
    private static void Delete(string folder)
    {
        var aside = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(folder))!, $".deleting-{Guid.NewGuid():N}");
        Directory.Move(folder, aside);
        Writable(new DirectoryInfo(aside));

        // a link's own files are somewhere else, and stay (files kept by OneDrive are no links, though they are reparse points)
        static void Writable(DirectoryInfo folder)
        {
            if (folder.LinkTarget != null) return;
            foreach (var f in folder.EnumerateFileSystemInfos())
            {
                if (f.LinkTarget == null && f.Attributes.HasFlag(FileAttributes.ReadOnly)) f.Attributes &= ~FileAttributes.ReadOnly;
                if (f is DirectoryInfo d) Writable(d);
            }
        }
        Directory.Delete(aside, true);
    }

    /// <summary>Writes the manifest of a filled mod folder and checks it. Null when good, else what is wrong.</summary>
    public static async Task<string?> PackageAsync(string folder, string name, Action<string>? log = null)
    {
        if (!ModActions.HasGameFiles(folder) && ModActions.Any(folder)) return null;
        var init = await Vicerpf.ModInitAsync(folder, name, log);
        if (!init.Ok) return init.Combined;
        var check = await Vicerpf.ModCheckAsync(folder, log);
        return check.Ok ? null : check.Combined;
    }

    /// <summary>How the message begins when a mod's files are in the game and its scripts are not.</summary>
    public const string WithoutScripts = "The mod is in the game, but its scripts could not be copied: ";

    /// <summary>The title for what <see cref="InstallAsync"/> says went wrong.</summary>
    public static string Failed(string wrong, string title = "Not installed") => wrong.StartsWith(WithoutScripts, StringComparison.Ordinal) ? "Installed without its scripts" : title;

    /// <summary>Installs a mod folder, and the mod loader with it when it is not there yet. Null when done, else what went wrong.</summary>
    public static async Task<string?> InstallAsync(string folder, Action<string>? log = null)
    {
        log?.Invoke($"Installing for {App.Settings.Host}: {App.Settings.ModsFolder}");
        if (App.Settings.ModsFolderError is { } problem) return problem;
        if (!Vicerpf.LoaderInstalled)
        {
            if (!await App.ConfirmAsync("Install the mod loader too?", $"Mods need it to load. It goes into {App.Settings.ModsFolder}.", "Install loader"))
                return "Not installed: the mod loader is missing.";
            log?.Invoke($"Mod loader: {Vicerpf.InstallLoader()}");
        }
        Vicerpf.RefreshLoader();
        bool small = Vicerpf.Small;
        if (NoRoom(folder, small) is { } wrong) return wrong;
        // the first mod of an archive has the archive copied out of the game first: minutes for the large ones (a 0.5 GB one took
        // 2 s), where later installs take seconds
        var fresh = small ? new List<string>() : Directory.EnumerateDirectories(folder, "*.rpf").Select(Path.GetFileName).OfType<string>()
            .Where(n => !File.Exists(Path.Combine(App.Settings.ModsFolder, "rpf", n)))
            .Where(n => new FileInfo(Path.Combine(App.Settings.GameFolder, n)) is { Exists: true, Length: > 1L << 30 }).ToList();
        if (fresh.Count > 0 && log is { } said)
        {
            var first = $"The first install of {string.Join(", ", fresh)} copies {(fresh.Count == 1 ? "it" : "them")} from the game, which takes a few minutes.";
            log = line => said($"{first}\n{line}");
            said(first);
        }
        if (await Task.Run(() => Unlisted(folder)) is { } missed)
        {
            App.Log($"install: {folder}: {missed} is only in the mod or only in its list of files; the list is made again");
            if (await PackageAsync(folder, ModActions.NameOf(folder), log) is { } bad) return bad;
        }
        var result = await Vicerpf.ModInstallAsync(folder, log);
        return result.Ok ? null : result.Combined;
    }

    /// <summary>Makes sure a mod's list of files is there and complete, and that the mod passes the check. Null when good, else what is wrong.</summary>
    public static async Task<string?> ReadyAsync(string folder, Action<string>? log = null)
    {
        if (!ModActions.HasGameFiles(folder)) return ModActions.Any(folder) ? null : "There is no mod in this folder.";
        if (!File.Exists(Path.Combine(folder, "vicerpf-mod.json")) || await Task.Run(() => Unlisted(folder)) != null)
            return await PackageAsync(folder, ModActions.NameOf(folder), log);
        var check = await Vicerpf.ModCheckAsync(folder, log);
        return check.Ok ? null : check.Combined;
    }

    /// <summary>A file for the game that is in a mod made here but not in its list of files, which is all that gets installed: an editor put it
    /// there after the mod was saved (a rim or tyre from outside the game). Or one in the list that an editor took away since (a sound). Null when there is none.</summary>
    private static string? Unlisted(string folder)
    {
        var manifest = Path.Combine(folder, "vicerpf-mod.json");
        if (!CarWheels.SameFolder(Path.GetDirectoryName(Path.GetFullPath(folder)) ?? "", App.Settings.ProjectsFolder) || !File.Exists(manifest)) return null;
        try
        {
            var listed = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(manifest))?["files"]?.AsArray().Select(f => f?.GetValue<string>()).OfType<string>().ToHashSet(StringComparer.OrdinalIgnoreCase);
            return listed == null ? null : Directory.EnumerateDirectories(folder, "*.rpf")
                .SelectMany(d => Directory.EnumerateFiles(d, "*", SearchOption.AllDirectories)).Select(f => Path.GetRelativePath(folder, f).Replace('\\', '/')).FirstOrDefault(f => !listed.Contains(f))
                    ?? listed.FirstOrDefault(f => !File.Exists(Path.Combine(folder, f.Replace('/', Path.DirectorySeparatorChar))));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Text.Json.JsonException or InvalidOperationException)
        {
            App.Log($"list of files of {folder}: {ex.Message}");
            return null;
        }
    }

    /// <summary>A changed archive is written anew, whole, into the mods folder the first time; one already there is
    /// patched in place (vicerpf writes only what changed, at its end), so only archives not there yet count.
    /// A <paramref name="small"/> install takes about what the mod's own files do. What to say when they don't fit.</summary>
    private static string? NoRoom(string folder, bool small)
    {
        try
        {
            var rpf = Path.Combine(App.Settings.ModsFolder, "rpf");
            long need = small ? 2 * new DirectoryInfo(folder).EnumerateFiles("*", SearchOption.AllDirectories).Sum(f => f.Length)
                : Directory.EnumerateDirectories(folder, "*.rpf").Select(Path.GetFileName)
                .Where(n => !File.Exists(Path.Combine(rpf, n!)))
                .Select(n => new FileInfo(Path.Combine(App.Settings.GameFolder, n!))).Where(f => f.Exists).Sum(f => f.Length);
            // what an install that was cut off left there goes when the next one starts
            if (!small && need > 0 && Directory.Exists(rpf)) need -= new DirectoryInfo(rpf).EnumerateFiles("*.partial", SearchOption.AllDirectories).Sum(f => f.Length);
            var drive = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(App.Settings.ModsFolder))!);
            if (need <= 0 || drive.AvailableFreeSpace > need + (1L << 30)) return null;
            return $"Error: {drive.Name} needs {Math.Ceiling(need / 1e9) + 1:0} GB of free space, and has {drive.AvailableFreeSpace / 1e9:0}.{(small ? "" : " The game's archives with changes in them are copied there.")}";
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        {
            App.Log($"free space: {ex.Message}");
            return null;
        }
    }
}
