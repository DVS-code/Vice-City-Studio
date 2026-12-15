namespace GTA6TechStudio.Services;

/// <summary>Finds a GTA VI (Xbox Series build) install: a folder with game_scarlett_master.exe and packs.rpf.</summary>
public static class GameDetection
{
    private static readonly string[] CommonRoots =
    {
        @"Games\GTA6\GTA6", @"Games\GTA6", @"GTA6\GTA6", @"GTA6", @"Games\GTA VI", @"GTA VI", @"XboxGames\GTA6"
    };

    public static string? FindInstall()
    {
        foreach (var drive in DriveInfo.GetDrives())
        {
            if (drive.DriveType is not (DriveType.Fixed or DriveType.Removable) || !drive.IsReady) continue;
            foreach (var root in CommonRoots)
            {
                var candidate = Path.Combine(drive.RootDirectory.FullName, root);
                if (IsInstall(candidate)) return candidate;
            }
        }
        return null;
    }

    public static bool IsInstall(string folder) =>
        Directory.Exists(folder)
        && File.Exists(Path.Combine(folder, "game_scarlett_master.exe"))
        && File.Exists(Path.Combine(folder, "packs.rpf"));

    /// <summary>Which compatibility layer sits beside the game, if any.</summary>
    public static RuntimeHost? DetectHost(string folder)
    {
        if (File.Exists(Path.Combine(folder, "darner.exe"))) return RuntimeHost.Darner;
        if (File.Exists(Path.Combine(folder, "victory.exe"))) return RuntimeHost.Victory;
        if (File.Exists(Path.Combine(folder, "vodka.exe"))) return RuntimeHost.Vodka;
        return null;
    }
}
