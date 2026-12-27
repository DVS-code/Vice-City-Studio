using System.IO.Compression;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace GTA6TechStudio.Services;

/// <summary>A car of the user's Forza Horizon 6: its zip in the game's media\Cars folder.</summary>
public sealed class ForzaCar
{
    public string Path { get; init; } = "";
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
}

/// <summary>A garment of the user's Forza Horizon 6.</summary>
public sealed class ForzaGarment
{
    public string Path { get; init; } = "";
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
    /// <summary>What it is, as the Outfit Editor sorts clothes.</summary>
    public string Category { get; init; } = "";
    /// <summary>Whom it is made for: M, F, N, or nothing.</summary>
    public char Body { get; init; }
}

/// <summary>Cars out of Forza Horizon 6. The game's files are only read; gta6ts-core forza-car makes a glTF of one.</summary>
public static partial class Forza
{
    private const string CarsInGame = @"media\Cars";

    /// <summary>Raised whenever the converter changes, so cars it made before are made again.</summary>
    private const int Version = 13;

    /// <summary>Cars whose steering wheel stays on the right; the cabin of any other with it there is mirrored, as the game has no such car.</summary>
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, bool> OnTheRight = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The folder of Forza's sounds: the game's own (<c>media\Audio</c>), or where sound mods go (<c>mediapc\audio</c>, or the folder that
    /// was picked); null when it isn't there.</summary>
    public static string? SoundsFolder(bool vanilla)
    {
        if (!vanilla && App.Settings.ForzaSounds is { Length: > 0 } own && Directory.Exists(Path.Combine(own, "FMODBanks"))) return own;
        if (Backfire.ForzaRoot() is not { } root) return null;
        var at = vanilla ? Path.Combine(root, "media", "Audio") : Path.Combine(root, "mediapc", "audio");
        return Directory.Exists(at) ? at : null;
    }

    /// <summary>Whether there are sounds of a mod to choose besides Forza's own.</summary>
    public static bool HasModdedSounds => SoundsFolder(false) != null && SoundsFolder(true) != null;

    /// <summary>The folder of the blow-off valves and backfires.</summary>
    public static string? Banks(bool vanilla) => (SoundsFolder(vanilla) ?? SoundsFolder(!vanilla)) is { } at && Directory.Exists(Path.Combine(at, "FMODBanks")) ? Path.Combine(at, "FMODBanks") : null;

    public static bool KeepsSide(string zip) => OnTheRight.ContainsKey(zip);

    public static void KeepSide(string zip, bool keep)
    {
        if (keep) OnTheRight[zip] = true;
        else OnTheRight.TryRemove(zip, out _);
    }

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, bool> ShutLamps = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Whether a car's pop-up headlights stay down.</summary>
    public static bool LampsShut(string zip) => ShutLamps.ContainsKey(zip);

    public static void ShutTheLamps(string zip, bool shut)
    {
        if (shut) ShutLamps[zip] = true;
        else ShutLamps.TryRemove(zip, out _);
    }

    private static readonly Dictionary<string, string> Makers = new(StringComparer.OrdinalIgnoreCase)
    {
        ["343"] = "Halo", ["AC"] = "AlumiCraft", ["ACU"] = "Acura", ["AH"] = "Austin-Healey", ["ALF"] = "Alfa Romeo", ["APO"] = "Apollo", ["ARI"] = "Ariel",
        ["AST"] = "Aston Martin", ["AUD"] = "Audi", ["AZM"] = "Autozam", ["BEN"] = "Bentley", ["BUI"] = "Buick", ["CAD"] = "Cadillac", ["CAN"] = "Can-Am",
        ["CHE"] = "Chevrolet", ["CHR"] = "Chrysler", ["CIT"] = "Citroën", ["DAT"] = "Datsun", ["DEL"] = "DeLorean", ["DET"] = "De Tomaso", ["DOD"] = "Dodge",
        ["EUN"] = "Eunos", ["EXO"] = "Exomotive", ["FER"] = "Ferrari", ["FIA"] = "Fiat", ["FOR"] = "Ford", ["FUN"] = "Funco", ["GIN"] = "Ginetta",
        ["HEN"] = "Hennessey", ["HOL"] = "Holden", ["HON"] = "Honda", ["HYU"] = "Hyundai", ["JAG"] = "Jaguar", ["JEE"] = "Jeep", ["JIM"] = "Jimco",
        ["KOE"] = "Koenigsegg", ["LAM"] = "Lamborghini", ["LAN"] = "Lancia", ["LEX"] = "Lexus", ["LIN"] = "Lincoln", ["LOT"] = "Lotus", ["LR"] = "Land Rover",
        ["LUC"] = "Lucid", ["MAS"] = "Maserati", ["MAZ"] = "Mazda", ["MCL"] = "McLaren", ["MER"] = "Mercedes-Benz", ["MEY"] = "Meyers", ["MIN"] = "MINI",
        ["MIT"] = "Mitsubishi", ["NIS"] = "Nissan", ["NOB"] = "Noble", ["OPE"] = "Opel", ["PAG"] = "Pagani", ["PEE"] = "Peel", ["PEN"] = "Penhall",
        ["PEU"] = "Peugeot", ["PG"] = "Playground", ["PLY"] = "Plymouth", ["POL"] = "Polaris", ["PON"] = "Pontiac", ["POR"] = "Porsche", ["RAD"] = "Radical",
        ["REL"] = "Reliant", ["REN"] = "Renault", ["RIM"] = "Rimac", ["RIV"] = "Rivian", ["RJ"] = "RJ Anderson", ["SAL"] = "Saleen", ["SHE"] = "Shelby",
        ["SIE"] = "Sierra Cars", ["SUB"] = "Subaru", ["SUN"] = "Sunbeam", ["TOY"] = "Toyota", ["ULT"] = "Ultima", ["VAU"] = "Vauxhall", ["VIP"] = "Dodge",
        ["VOL"] = "Volvo", ["VW"] = "Volkswagen", ["WUL"] = "Wuling", ["ZEN"] = "Zenvo"
    };

    /// <summary>The cars folder of the user's Forza Horizon 6, or of what was picked: the game's folder, media or Cars.</summary>
    public static string? CarsFolder(string picked)
    {
        if (string.IsNullOrWhiteSpace(picked)) return null;
        return new[] { picked, Path.Combine(picked, "Cars"), Path.Combine(picked, CarsInGame), Path.Combine(picked, "Content", CarsInGame) }
            .FirstOrDefault(f => Directory.Exists(f) && Directory.EnumerateFiles(f, "*_*.zip").Any());
    }

    /// <summary>Looks for the game where Steam and the Xbox app put it.</summary>
    public static string? FindCars()
    {
        var roots = new List<string>();
        foreach (var (key, name) in new[] { (@"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath"), (@"HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath") })
        {
            if (Registry.GetValue(key, name, null) is not string steam) continue;
            roots.Add(steam);
            try
            {
                roots.AddRange(LibraryPath().Matches(File.ReadAllText(Path.Combine(steam, "steamapps", "libraryfolders.vdf"))).Select(m => m.Groups[1].Value.Replace(@"\\", @"\")));
            }
            catch (IOException)
            {
                // no libraries besides Steam's own folder
            }
        }
        return roots.Select(r => Path.Combine(r, "steamapps", "common", "ForzaHorizon6"))
            .Concat(DriveInfo.GetDrives().Where(d => d.DriveType == DriveType.Fixed && d.IsReady).Select(d => Path.Combine(d.RootDirectory.FullName, "XboxGames", "Forza Horizon 6")))
            .Select(r => CarsFolder(Path.GetFullPath(r))).FirstOrDefault(f => f != null);
    }

    public static List<ForzaCar> Cars(string folder) => Directory.EnumerateFiles(folder, "*_*.zip")
        .Where(f => !Path.GetFileName(f).StartsWith("NUL_", StringComparison.OrdinalIgnoreCase))
        .Select(f => new ForzaCar { Path = f, Title = Title(Path.GetFileNameWithoutExtension(f)), Detail = Path.GetFileNameWithoutExtension(f) })
        .OrderBy(c => c.Title, StringComparer.CurrentCultureIgnoreCase).ToList();

    /// <summary>
    /// The wheels to take from: the aftermarket rims (<c>_library/scene/wheels</c> beside the cars), then the cars' own,
    /// each a zip with a <c>*_WheelLF.modelbin</c> (a car's is looked for only when it is picked).
    /// </summary>
    public static List<ForzaCar> Wheels(string folder)
    {
        var library = Path.Combine(folder, "_library", "scene", "wheels");
        var rims = Directory.Exists(library)
            ? Directory.EnumerateFiles(library, "*.zip").Select(f => Path.GetFileNameWithoutExtension(f))
                .Select(n => (n, words: n.Split('_', 2)))
                .Select(x => new ForzaCar { Path = Path.Combine(library, x.n + ".zip"), Title = x.words.Length == 2 ? $"{x.words[0]} {Humps().Replace(x.words[1], " ").Replace('_', ' ')}" : x.n, Detail = $"Rim · {x.n}" })
                .OrderBy(c => c.Title, StringComparer.CurrentCultureIgnoreCase)
            : Enumerable.Empty<ForzaCar>();
        return rims.Concat(Cars(folder).Select(c => new ForzaCar { Path = c.Path, Title = c.Title, Detail = $"The car's own wheel · {c.Detail}" })).ToList();
    }

    /// <summary>A file once at a time: the preview and the list of game cars ask for the same car at once.</summary>
    private static object Reading(string zip) => Files.GetOrAdd(zip, _ => new());
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, object> Files = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The left front wheel in a rim's or a car's zip as a glTF in the work folder, its face at +x. Not for the UI thread.</summary>
    public static string WheelToGlb(string zip)
    {
        lock (Reading(zip)) return ReadWheel(zip);
    }

    private static string ReadWheel(string zip)
    {
        var glb = Path.Combine(App.Settings.WorkFolder, "parts", "files", "forza-wheels", Mark(new FileInfo(zip)) + ".glb");
        if (File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        ToolRunner.ParseJson(Task.Run(() => ToolRunner.RunAsync(Vehicles.Core, new[] { "forza-wheel", zip, "--out", part })).GetAwaiter().GetResult(), $"Reading {Path.GetFileName(zip)}");
        File.Move(part, glb, overwrite: true);
        return glb;
    }

    private static readonly (string Folder, string Category)[] Clothes =
    {
        ("UpperBodyLayer1", "Tops"), ("UpperBodyLayer2", "Jackets and coats"), ("LowerBody", "Trousers and skirts"), ("Footwear", "Shoes"), ("Outfit", "Full outfits"), ("hat", "Hats"), ("Hands", "Gloves"), ("Accessories", "")
    };

    /// <summary>What an accessory is, by its name.</summary>
    private static string Accessory(string name) => name.StartsWith("Glasses", StringComparison.OrdinalIgnoreCase) ? "Glasses" : name.StartsWith("Face_Mask", StringComparison.OrdinalIgnoreCase) ? "Masks and scarves"
        : name.StartsWith("Bracelet", StringComparison.OrdinalIgnoreCase) || name.StartsWith("WristBand", StringComparison.OrdinalIgnoreCase) ? "Jewellery" : "";

    /// <summary>The clothes of the game whose cars are in <paramref name="cars"/>.</summary>
    public static List<ForzaGarment> Garments(string cars)
    {
        var root = Path.Combine(Path.GetDirectoryName(cars.TrimEnd('\\', '/')) ?? "", "Cinematic_Assets", "Characters", "Garments");
        return Clothes.Where(c => Directory.Exists(Path.Combine(root, c.Folder)))
            .SelectMany(c => Directory.EnumerateFiles(Path.Combine(root, c.Folder), "*.zip").Select(f => (c.Category, File: f, Name: Path.GetFileNameWithoutExtension(f))))
            .Select(x => x.Category.Length > 0 ? x : (Category: Accessory(x.Name), x.File, x.Name)).Where(x => x.Category.Length > 0)
            // simpler ones of the same, for other drivers and for the driver's seat
            .Where(x => !x.Name.EndsWith("_AI", StringComparison.OrdinalIgnoreCase) && !x.Name.EndsWith("_Driver", StringComparison.OrdinalIgnoreCase))
            .Select(x =>
            {
                var words = x.Name.Split('_').ToList();
                var body = words.Count > 1 && words[^1] is "M" or "F" or "N" ? words[^1][0] : ' ';
                if (body != ' ') words.RemoveAt(words.Count - 1);
                while (words.Count > 1 && words[0].ToUpperInvariant() is "GARMENT" or "OUTER" or "UPPER" or "LOWER" or "FOOTWEAR" or "OUTFIT" or "HEADGEAR" or "HAT") words.RemoveAt(0);
                return new ForzaGarment { Path = x.File, Title = Humps().Replace(string.Join(" ", words), " "), Detail = x.Name, Category = x.Category, Body = body };
            })
            .OrderBy(g => g.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
    }

    /// <summary>"TOY_SupraRZ_98" as "Toyota Supra RZ 1998".</summary>
    public static string Title(string file)
    {
        var words = file.Split('_').ToList();
        var maker = Makers.GetValueOrDefault(words[0], words[0].ToUpperInvariant());
        words.RemoveAt(0);
        var year = "";
        if (words.Count > 1 && words[^1].Length == 2 && int.TryParse(words[^1], out int y))
        {
            year = $" {(y > 26 ? 1900 : 2000) + y}";
            words.RemoveAt(words.Count - 1);
        }
        // race cars have their number first
        var number = words.Count > 1 && words[0].All(char.IsDigit) ? words[0] : null;
        if (number != null) words.RemoveAt(0);
        var name = Humps().Replace(string.Join(" ", words), " ");
        return $"{maker} {name}{(number == null || number == "00" ? "" : $" #{number}")}{year}";
    }

    private static readonly Dictionary<string, (DateTime Written, bool Car)> KnownZips = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Whether a file is a car of Forza's, wherever it lies; false for what can't be read.</summary>
    public static bool IsCarFile(string path)
    {
        if (!Path.GetExtension(path).Equals(".zip", StringComparison.OrdinalIgnoreCase) || !File.Exists(path)) return false;
        var written = File.GetLastWriteTimeUtc(path);
        lock (KnownZips)
        {
            if (KnownZips.TryGetValue(path, out var known) && known.Written == written) return known.Car;
            bool car;
            try { car = IsCar(path); }
            catch (Exception ex) when (ex is IOException or InvalidDataException or UnauthorizedAccessException) { car = false; }
            KnownZips[path] = (written, car);
            return car;
        }
    }

    /// <summary>Tells a zip from another of its name, also one changed without getting longer.</summary>
    private static string Mark(FileInfo zip) => $"{Path.GetFileNameWithoutExtension(zip.Name)}-{zip.Length:x}-{zip.LastWriteTimeUtc.Ticks:x}-{Version}";

    /// <summary>Whether a zip is a car of Forza's, or has the zip of one in it, as mods are shared (backend/src/forza_parts.rs, open).</summary>
    public static bool IsCar(string zip)
    {
        using var archive = ZipFile.OpenRead(zip);
        if (HasScene(archive)) return true;
        foreach (var x in archive.Entries.Where(x => x.FullName.EndsWith(".zip", StringComparison.OrdinalIgnoreCase) && x.Length < int.MaxValue))
        {
            using var copy = new MemoryStream((int)x.Length);
            using (var from = x.Open()) from.CopyTo(copy);
            try
            {
                using var inner = new ZipArchive(copy);
                if (HasScene(inner)) return true;
            }
            catch (InvalidDataException) { }
        }
        return false;
    }

    private static bool HasScene(ZipArchive archive) => archive.Entries.Any(x => x.FullName.EndsWith(".carbin", StringComparison.OrdinalIgnoreCase));

    /// <summary>The car in a zip as a glTF in the work folder. Not for the UI thread.</summary>
    public static string ToGlb(string zip)
    {
        lock (Reading(zip)) return ReadCar(zip);
    }

    private static string ReadCar(string zip)
    {
        var (keep, shut) = (KeepsSide(zip), LampsShut(zip));
        var glb = Path.Combine(App.Settings.WorkFolder, "parts", "files", "forza", Mark(new FileInfo(zip)) + (keep ? "-right" : "") + (shut ? "-shut" : ""), Path.GetFileNameWithoutExtension(zip) + ".glb");
        if (File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        // the game's own version of the car shows what a modified one has otherwise
        var args = new List<string> { "forza-car", zip, "--out", part };
        if (FindCars() is { } stock) args.AddRange(new[] { "--stock", stock });
        if (keep) args.Add("--keep-side");
        if (shut) args.Add("--lamps-shut");
        var node = ToolRunner.ParseJson(Task.Run(() => ToolRunner.RunAsync(Vehicles.Core, args)).GetAwaiter().GetResult(), $"Reading {Path.GetFileName(zip)}");
        foreach (var skipped in node["skipped"]?.AsArray() ?? new()) App.Log($"forza: {Path.GetFileName(zip)}: {skipped}");
        File.Move(part, glb, overwrite: true);
        return glb;
    }

    [GeneratedRegex("\"path\"\\s+\"([^\"]+)\"")]
    private static partial Regex LibraryPath();

    [GeneratedRegex("(?<=[a-z])(?=[A-Z0-9])|(?<=[0-9])(?=[A-Z][a-z])|(?<=[A-Z]{2})(?=[A-Z][a-z])")]
    private static partial Regex Humps();
}
