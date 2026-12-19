namespace GTA6TechStudio.Services;

/// <summary>A mod saved in the Part Editor: its folder, the vehicle it changes and whether it is a converted car.</summary>
public sealed record SavedPartsMod(string Folder, string Vehicle, bool Converted, DateTime Saved)
{
    public string Name => Path.GetFileName(Folder);

    /// <summary>For a list: what it is and when it was saved.</summary>
    public string Detail => $"{(Converted ? "Converted car" : "Parts mod")} on the {Vehicle} · saved {Saved.ToLocalTime():d MMM yyyy, HH:mm}";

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
    public static List<SavedPartsMod> All()
    {
        var list = new List<SavedPartsMod>();
        var root = App.Settings.ProjectsFolder;
        if (!Directory.Exists(root)) return list;
        foreach (var folder in Directory.EnumerateDirectories(root))
        {
            var file = Path.Combine(folder, PartProject.FileName);
            if (!File.Exists(file)) continue;
            try
            {
                var (vehicle, _, parts) = PartProject.Read(file);
                bool converted = parts.Any(p => p.Whole && p.Source is { FromGame: false });
                list.Add(new SavedPartsMod(folder, vehicle, converted, File.GetLastWriteTimeUtc(file)));
            }
            catch (Exception ex)
            {
                App.Log($"saved parts mod {folder}: {ex.Message}");
            }
        }
        return list.OrderByDescending(m => m.Saved).ToList();
    }

    public static List<SavedPartsMod> Conversions() => All().Where(m => m.Converted).ToList();
}
