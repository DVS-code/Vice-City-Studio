namespace GTA6TechStudio.Services;

/// <summary>A mod saved in the Part Editor: its folder, the vehicle it changes and whether it is a converted car.</summary>
/// <param name="Paint">the paint it was saved with (linear RRGGBB), or null for the game's first</param>
/// <param name="AddOn">the model name of the new car it makes of the vehicle, or null when it changes the vehicle itself</param>
public sealed record SavedPartsMod(string Folder, string Vehicle, bool Converted, DateTime Saved, string? Paint = null, string? AddOn = null)
{
    public string Name => Path.GetFileName(Folder);

    /// <summary>For a list: what it is and when it was saved.</summary>
    public string Detail => $"{(Converted ? "Converted car" : "Parts mod")} on the {Vehicle}{(AddOn == null ? "" : $", a new car named {AddOn}")} · saved {Saved.ToLocalTime():d MMM yyyy, HH:mm}";

    /// <summary>The mod's own file for one of the vehicle's models (<paramref name="entry"/>, of the game), or null when it has none.</summary>
    public string? FileOf(string entry)
    {
        int at = entry.LastIndexOf('/') + 1;
        var name = entry[at..];
        if (AddOn != null && name.StartsWith(Vehicle, StringComparison.OrdinalIgnoreCase)) name = AddOn + name[Vehicle.Length..];
        var file = Path.Combine(Folder, (entry[..at] + name).Replace('/', Path.DirectorySeparatorChar));
        return File.Exists(file) ? file : null;
    }

    /// <summary>Where a file is kept as it was before a livery was printed on it.</summary>
    public string BaseOf(string file) => Path.Combine(Folder, "vcs-sources", "livery-base", Path.GetRelativePath(Folder, file));

    /// <summary>As <see cref="FileOf"/>, without the Livery Editor's livery.</summary>
    public string? PlainFileOf(string entry) => FileOf(entry) is not { } file ? null : File.Exists(BaseOf(file)) ? BaseOf(file) : file;

    /// <summary>
    /// The finest model of the vehicle the mod holds (<c>levels.rpf/…/bogan_hi.zft</c>), as an entry of the game; null
    /// when it holds none.
    /// </summary>
    public string? ModelEntry()
    {
        string? best = null;
        int rank = int.MaxValue;
        foreach (var file in Directory.EnumerateFiles(Folder, Vehicle + "*.zft", SearchOption.AllDirectories))
        {
            var name = Path.GetFileNameWithoutExtension(file);
            int r = name.Equals(Vehicle + "_hi", StringComparison.OrdinalIgnoreCase) ? 0 : name.Equals(Vehicle, StringComparison.OrdinalIgnoreCase) ? 1 : -1;
            if (r < 0 || r >= rank) continue;
            rank = r;
            best = Path.GetRelativePath(Folder, file).Replace('\\', '/');
        }
        return best;
    }
}

/// <summary>The mods saved in the Part Editor (each has <see cref="PartProject.FileName"/>), the newest first.</summary>
public static class SavedPartsMods
{
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, SavedPartsMod> Known = new(StringComparer.OrdinalIgnoreCase);

    public static List<SavedPartsMod> All()
    {
        var list = new List<SavedPartsMod>();
        var root = App.Settings.ProjectsFolder;
        if (!Directory.Exists(root)) return list;
        foreach (var folder in Directory.EnumerateDirectories(root))
            if (Read(folder) is { } mod) list.Add(mod);
        return list.OrderByDescending(m => m.Saved).ToList();
    }

    /// <summary>The parts mod in a folder; null when it is none, or can't be read.</summary>
    public static SavedPartsMod? Read(string folder)
    {
        var file = Path.Combine(folder, PartProject.FileName);
        if (!File.Exists(file)) return null;
        var written = File.GetLastWriteTimeUtc(file);
        if (Known.TryGetValue(folder, out var known) && known.Saved == written) return known;
        try
        {
            var (vehicle, paint, parts, _) = PartProject.Read(file);
            bool converted = parts.Any(p => p.Whole && p.Source is { FromGame: false });
            return Known[folder] = new SavedPartsMod(folder, vehicle, converted, written, paint, PartProject.AddOnOf(file));
        }
        catch (Exception ex)
        {
            App.Log($"saved parts mod {folder}: {ex.Message}");
            return null;
        }
    }

    public static List<SavedPartsMod> Conversions() => All().Where(m => m.Converted).ToList();
}
