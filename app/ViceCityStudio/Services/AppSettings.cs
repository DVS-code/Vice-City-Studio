using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <summary>Which compatibility layer runs the game: it decides where the mod loader and rebuilt archives go.</summary>
public enum RuntimeHost
{
    Darner,
    Victory,
    Custom,
    /// <summary>The VODKA port: its mods folder is beside the vodka.exe picked in Game Setup (or found).</summary>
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

    private static string DocumentsFolder { get; } = Environment.GetEnvironmentVariable("VCS_DOCUMENTS") is { Length: > 0 } own
        ? own : Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
    private static string OldDocumentsFolder => Path.Combine(DocumentsFolder, "GTA6 Tech Studio");
    private static string NewDocumentsFolder => Path.Combine(DocumentsFolder, "Vice City Studio");
    private static string OldProjectsFolder => Path.Combine(OldDocumentsFolder, "Mods");
    private static string NewProjectsFolder => Path.Combine(NewDocumentsFolder, "Mods");

    private static string SettingsFile => Path.Combine(DataFolder, "settings.json");

    /// <summary>The folder holding game_scarlett_master.exe and the .rpf archives.</summary>
    public string GameFolder { get; set; } = "";

    public RuntimeHost Host { get; set; } = RuntimeHost.Darner;

    /// <summary>Only used when <see cref="Host"/> is Custom.</summary>
    public string CustomModsFolder { get; set; } = "";

    /// <summary>The VODKA folder holding vodka.exe; its mods folder is beside that runner.</summary>
    public string VodkaFolder { get; set; } = "";

    /// <summary>Scans, previews and exports (never inside the game folder).</summary>
    public string WorkFolder { get; set; } = Path.Combine(DataFolder, "work");

    /// <summary>Where new mod folders are created.</summary>
    public string ProjectsFolder { get; set; } =
        NewProjectsFolder;

    public string LastExportFolder { get; set; } = "";

    /// <summary>The mod the File Editor and the Menu Editor save into.</summary>
    public string EditMod { get; set; } = "my-mod";

    /// <summary>The ids of the plugins that are turned on.</summary>
    public List<string> Plugins { get; set; } = new();

    /// <summary>The parts of the game (<see cref="GameIndex"/>) that are read when an editor first needs them, not when the app starts.</summary>
    public List<string> ReadLater { get; set; } = new();

    /// <summary>Where the plugins are, a folder each.</summary>
    public static string PluginsFolder { get; } = Environment.GetEnvironmentVariable("VCS_DATA") is { Length: > 0 }
        ? Path.Combine(DataFolder, "Plugins") : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "Vice City Studio", "Plugins");

    public bool ShowGrid { get; set; } = true;
    /// <summary>Whether the 3D views of cars show them rendered in a workshop.</summary>
    public bool RenderCars { get; set; }

    /// <summary>Map Editor: own models take over props the maps place, instead of being add-ons (for hosts without Vice City Studio's mod loader).</summary>
    public bool OwnModelsTakeOverProps { get; set; }

    /// <summary>Installed mods are full copies of the game's archives, not only what is new in them (<see cref="Vicerpf.Small"/>).</summary>
    public bool FullCopies { get; set; }

    /// <summary>The Claude that a new chat with Neon uses; empty for the best.</summary>
    public string NeonModel { get; set; } = "";

    /// <summary>The accent colour as #RRGGBB; empty for Windows' own.</summary>
    public string AccentColor { get; set; } = "";

    /// <summary>The cars folder of Forza Horizon 6, when it was picked by hand.</summary>
    public string ForzaFolder { get; set; } = "";
    /// <summary>A folder with other engine sound packs of Forza Horizon 6.</summary>
    public string ForzaSounds { get; set; } = "";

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

    private string VodkaHome()
    {
        // The folder picked in Game Setup first: VODKA loads mods beside its own exe (and from LARP_MODS_DIR), and
        // reads no VODKA_HOME, so that variable is only a fallback for setups that set it themselves.
        if (!string.IsNullOrWhiteSpace(VodkaFolder)) return VodkaFolder.Trim().Trim('"');
        var home = Environment.GetEnvironmentVariable("VODKA_HOME");
        if (!string.IsNullOrWhiteSpace(home)) return home.Trim().Trim('"');
        // Some portable VODKA installs keep the runner beside the game.
        if (File.Exists(Path.Combine(GameFolder, "vodka.exe"))) return GameFolder;
        // AmericasLauncher builds VODKA from source and runs it from there.
        if (LauncherVodka() is { } built) return built;
        return Path.Combine(LocalAppData, "VODKA");
    }

    /// <summary>
    /// The folder of the vodka.exe AmericasLauncher built and runs (sources\&lt;runner&gt;\target\release); null when
    /// there is none, or more than one to choose from.
    /// </summary>
    public static string? LauncherVodka()
    {
        try
        {
            var sources = Path.Combine(LocalAppData, "AmericasLauncher", "sources");
            if (!Directory.Exists(sources)) return null;
            var found = Directory.EnumerateDirectories(sources).Select(d => Path.Combine(d, "target", "release"))
                .Where(d => File.Exists(Path.Combine(d, "vodka.exe"))).Take(2).ToList();
            return found.Count == 1 ? found[0] : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>Whether the configured VODKA folder is the folder VODKA itself runs from.</summary>
    public bool VodkaFolderValid => Host == RuntimeHost.Vodka && File.Exists(Path.Combine(VodkaHome(), "vodka.exe"));

    public string VodkaExe => Path.Combine(VodkaHome(), "vodka.exe");

    public string? ModsFolderError => Host switch
    {
        RuntimeHost.Vodka when !VodkaFolderValid => "Choose the VODKA folder containing vodka.exe in Game Setup.",
        RuntimeHost.Custom when !Path.IsPathFullyQualified(CustomModsFolder) => "Choose an absolute mods folder in Game Setup.",
        _ => null
    };

    private static string VictoryHome()
    {
        var home = Environment.GetEnvironmentVariable("VICTORY_HOME");
        return string.IsNullOrWhiteSpace(home) ? Path.Combine(LocalAppData, "victory") : home;
    }

    /// <summary>A file's text; one that another program has open for a moment (a backup, a virus scan) is waited for.</summary>
    private static string ReadPatiently(string file)
    {
        for (int i = 0; ; i++)
            try { return File.ReadAllText(file); }
            catch (IOException) when (i < 10) { Thread.Sleep(100); }
    }

    public static AppSettings Load()
    {
        try
        {
            AppSettings? settings = null;
            bool cameFromOldSettings = false;
            if (File.Exists(SettingsFile))
                settings = JsonSerializer.Deserialize<AppSettings>(ReadPatiently(SettingsFile));
            else if (File.Exists(OldSettingsFile))
            {
                settings = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(OldSettingsFile));
                cameFromOldSettings = settings != null;
            }
            if (settings == null) return new AppSettings();

            bool moved = settings.MoveOldDocumentsFolder();
            if (cameFromOldSettings || moved) settings.Save();
            return settings;
        }
        catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException)
        {
            // a damaged settings file starts over with the defaults, and stays beside the new one
            try { if (File.Exists(SettingsFile)) File.Copy(SettingsFile, SettingsFile + ".bad", true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        return new AppSettings();
    }

    /// <summary>Moves the old default Documents folder into the current one without overwriting anything.</summary>
    private bool MoveOldDocumentsFolder()
    {
        bool oldDefault = SamePath(ProjectsFolder, OldProjectsFolder);
        bool oldRoot = SamePath(ProjectsFolder, OldDocumentsFolder);
        bool newDefault = SamePath(ProjectsFolder, NewProjectsFolder);
        if (!oldDefault && !oldRoot && !newDefault) return false;

        if (!Directory.Exists(OldDocumentsFolder))
        {
            if (!oldDefault && !oldRoot) return false;
            ProjectsFolder = oldRoot ? NewDocumentsFolder : NewProjectsFolder;
            return true;
        }

        if (!TryMoveOrMerge(OldDocumentsFolder, NewDocumentsFolder)) return false;
        ProjectsFolder = oldRoot ? NewDocumentsFolder : NewProjectsFolder;
        return true;
    }

    private static bool TryMoveOrMerge(string source, string destination)
    {
        try
        {
            if (!Directory.Exists(destination))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(destination)!);
                Directory.Move(source, destination);
                return true;
            }
            return Merge(source, destination);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            App.Log($"folder migration: {ex.Message}");
            return false;
        }
    }

    private static bool Merge(string source, string destination)
    {
        bool complete = true;
        foreach (var entry in Directory.EnumerateFileSystemEntries(source))
        {
            var target = Path.Combine(destination, Path.GetFileName(entry));
            try
            {
                if (Directory.Exists(entry))
                {
                    if (File.Exists(target)) { complete = false; continue; }
                    if (!Directory.Exists(target)) Directory.Move(entry, target);
                    else if (!Merge(entry, target)) complete = false;
                }
                else if (Directory.Exists(target)) complete = false;
                else if (!File.Exists(target))
                {
                    Directory.CreateDirectory(destination);
                    File.Move(entry, target);
                }
                else if (SameFile(entry, target)) File.Delete(entry);
                else complete = false;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                App.Log($"folder migration: {ex.Message}");
                complete = false;
            }
        }

        if (complete && !Directory.EnumerateFileSystemEntries(source).Any()) Directory.Delete(source);
        return complete && !Directory.Exists(source);
    }

    private static bool SameFile(string first, string second)
    {
        var a = new FileInfo(first);
        var b = new FileInfo(second);
        if (a.Length != b.Length) return false;
        using var x = a.OpenRead();
        using var y = b.OpenRead();
        int left, right;
        do
        {
            left = x.ReadByte();
            right = y.ReadByte();
            if (left != right) return false;
        }
        while (left >= 0);
        return true;
    }

    private static bool SamePath(string first, string second) =>
        string.Equals(Path.GetFullPath(first).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar),
            Path.GetFullPath(second).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar), StringComparison.OrdinalIgnoreCase);

    private static readonly object Saving = new();

    public void Save()
    {
        lock (Saving)
        {
            Directory.CreateDirectory(DataFolder);
            // a file cut short would start over with the defaults
            File.WriteAllText(SettingsFile + ".new", JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true }));
            File.Move(SettingsFile + ".new", SettingsFile, true);
        }
    }
}
