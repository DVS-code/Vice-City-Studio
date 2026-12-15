using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <summary>Which compatibility layer runs the game: it decides where the mod loader and rebuilt archives go.</summary>
public enum RuntimeHost
{
    Darner,
    Victory,
    Custom,
    /// <summary>The VODKA port: its mods folder is %LOCALAPPDATA%\VODKA\mods (VODKA_HOME moves it).</summary>
    Vodka
}

/// <summary>The app's settings, kept as JSON in %LOCALAPPDATA%\Vice City Studio\settings.json.</summary>
public sealed class AppSettings
{
    public static string DataFolder { get; } = Environment.GetEnvironmentVariable("VCS_DATA") is { Length: > 0 } own
        ? own : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Vice City Studio");

    /// <summary>Where the settings were while the app was called GTA6 Tech Studio.</summary>
    private static string OldSettingsFile { get; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "GTA6 Tech Studio", "settings.json");

    private static string SettingsFile => Path.Combine(DataFolder, "settings.json");

    /// <summary>The folder holding game_scarlett_master.exe and the .rpf archives.</summary>
    public string GameFolder { get; set; } = "";

    public RuntimeHost Host { get; set; } = RuntimeHost.Darner;

    /// <summary>Only used when <see cref="Host"/> is Custom.</summary>
    public string CustomModsFolder { get; set; } = "";

    /// <summary>Scans, previews and exports (never inside the game folder).</summary>
    public string WorkFolder { get; set; } = Path.Combine(DataFolder, "work");

    /// <summary>Where new mod folders are created.</summary>
    public string ProjectsFolder { get; set; } =
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "Vice City Studio", "Mods");

    public string LastExportFolder { get; set; } = "";

    /// <summary>The mod the File Editor and the Menu Editor save into.</summary>
    public string EditMod { get; set; } = "my-mod";

    /// <summary>The ids of the plugins that are turned on.</summary>
    public List<string> Plugins { get; set; } = new();

    /// <summary>Where the plugins are, a folder each.</summary>
    public static string PluginsFolder { get; } = Environment.GetEnvironmentVariable("VCS_DATA") is { Length: > 0 }
        ? Path.Combine(DataFolder, "Plugins") : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "Vice City Studio", "Plugins");

    public bool ShowGrid { get; set; } = true;

    /// <summary>The accent colour as #RRGGBB; empty for Windows' own.</summary>
    public string AccentColor { get; set; } = "";

    /// <summary>The cars folder of Forza Horizon 6, when it was picked by hand.</summary>
    public string ForzaFolder { get; set; } = "";

    /// <summary>The Save Editor's platform: pc, ps5 or xbox; empty until one was picked.</summary>
    public string SavePlatform { get; set; } = "";

    public string GameExe => Path.Combine(GameFolder, "game_scarlett_master.exe");

    public bool GameFolderValid =>
        !string.IsNullOrWhiteSpace(GameFolder) && File.Exists(GameExe) && File.Exists(Path.Combine(GameFolder, "packs.rpf"));

    /// <summary>The folder the compatibility layer loads mod DLLs from; rebuilt archives go into its rpf\ subfolder.</summary>
    public string ModsFolder => Host switch
    {
        RuntimeHost.Darner => Path.Combine(DarnerHome(), "mods"),
        RuntimeHost.Victory => Path.Combine(VictoryHome(), "mods"),
        RuntimeHost.Vodka => Path.Combine(VodkaHome(), "mods"),
        _ => CustomModsFolder
    };

    private static string LocalAppData => Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);

    private static string DarnerHome()
    {
        var home = Environment.GetEnvironmentVariable("DARNER_HOME");
        return string.IsNullOrWhiteSpace(home) ? Path.Combine(LocalAppData, "darner") : home;
    }

    private static string VodkaHome()
    {
        var home = Environment.GetEnvironmentVariable("VODKA_HOME");
        return string.IsNullOrWhiteSpace(home) ? Path.Combine(LocalAppData, "VODKA") : home;
    }

    private static string VictoryHome()
    {
        var home = Environment.GetEnvironmentVariable("VICTORY_HOME");
        return string.IsNullOrWhiteSpace(home) ? Path.Combine(LocalAppData, "victory") : home;
    }

    public static AppSettings Load()
    {
        try
        {
            if (File.Exists(SettingsFile))
                return JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(SettingsFile)) ?? new AppSettings();
            if (File.Exists(OldSettingsFile) && JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(OldSettingsFile)) is { } old)
            {
                // The first start under the new name: the old cache and mods folders stay in use where they are.
                old.Save();
                return old;
            }
        }
        catch
        {
            // A damaged settings file starts over with the defaults.
        }
        return new AppSettings();
    }

    public void Save()
    {
        Directory.CreateDirectory(DataFolder);
        File.WriteAllText(SettingsFile, JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true }));
    }
}
