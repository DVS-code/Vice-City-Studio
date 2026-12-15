namespace GTA6TechStudio.Services;

/// <summary>What every page that makes a mod does with its folder: manifest and check, then install.</summary>
public static class ModInstaller
{
    public static bool IsValidName(string name) => name.Length > 0 && name.All(c => char.IsLetterOrDigit(c) || c is '-' or '_');

    /// <summary>A name for a mod made of any text.</summary>
    public static string NameOf(string text) => string.Concat(text.Select(c => char.IsLetterOrDigit(c) && c < 128 ? c : '-')).Trim('-');

    public static string FolderOf(string name) => Path.Combine(App.Settings.ProjectsFolder, name);

    /// <summary>Writes the manifest of a filled mod folder and checks it. Null when good, else what is wrong.</summary>
    public static async Task<string?> PackageAsync(string folder, string name, Action<string>? log = null)
    {
        if (!ModActions.HasGameFiles(folder) && ModActions.Any(folder)) return null;
        var init = await Vicerpf.ModInitAsync(folder, name, log);
        if (!init.Ok) return init.Combined;
        var check = await Vicerpf.ModCheckAsync(folder, log);
        return check.Ok ? null : check.Combined;
    }

    /// <summary>Installs a mod folder, and the mod loader with it when it is not there yet. Null when done, else what went wrong.</summary>
    public static async Task<string?> InstallAsync(string folder, Action<string>? log = null)
    {
        if (!Vicerpf.LoaderInstalled)
        {
            if (!await App.ConfirmAsync("Install the mod loader too?", $"Mods need it to load. It goes into {App.Settings.ModsFolder}.", "Install loader"))
                return "Not installed: the mod loader is missing.";
            log?.Invoke($"Mod loader: {Vicerpf.InstallLoader()}");
        }
        if (NoRoom(folder) is { } wrong) return wrong;
        var result = await Vicerpf.ModInstallAsync(folder, log);
        return result.Ok ? null : result.Combined;
    }

    /// <summary>Each changed archive is written anew, whole, into the mods folder. What to say when that doesn't fit.</summary>
    private static string? NoRoom(string folder)
    {
        try
        {
            long need = Directory.EnumerateDirectories(folder, "*.rpf").Select(d => new FileInfo(Path.Combine(App.Settings.GameFolder, Path.GetFileName(d)))).Where(f => f.Exists).Sum(f => f.Length);
            var drive = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(App.Settings.ModsFolder))!);
            if (need == 0 || drive.AvailableFreeSpace > need + (1L << 30)) return null;
            return $"Error: {drive.Name} needs {Math.Ceiling(need / 1e9) + 1:0} GB of free space, and has {drive.AvailableFreeSpace / 1e9:0}. The game's archives with changes in them are copied there.";
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        {
            App.Log($"free space: {ex.Message}");
            return null;
        }
    }
}
