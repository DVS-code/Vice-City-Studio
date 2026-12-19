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
    private const int Version = 1;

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

    /// <summary>The left front wheel in a rim's or a car's zip as a glTF in the work folder, its face at +x. Not for the UI thread.</summary>
    public static string WheelToGlb(string zip)
    {
        var info = new FileInfo(zip);
        var glb = Path.Combine(App.Settings.WorkFolder, "parts", "files", "forza-wheels", $"{Path.GetFileNameWithoutExtension(zip)}-{info.Length:x}-{Version}.glb");
        if (File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        ToolRunner.ParseJson(Task.Run(() => ToolRunner.RunAsync(Vehicles.Core, new[] { "forza-wheel", zip, "--out", part })).GetAwaiter().GetResult(), $"Reading {Path.GetFileName(zip)}");
        File.Move(part, glb, overwrite: true);
        return glb;
    }

    private static readonly (string Folder, string Category)[] Clothes =
    {
        ("UpperBodyLayer1", "Tops"), ("UpperBodyLayer2", "Jackets and coats"), ("LowerBody", "Trousers and skirts"), ("Footwear", "Shoes"), ("Outfit", "Full outfits"), ("hat", "Hats"), ("Hands", "Gloves")
    };

    /// <summary>The clothes of the game whose cars are in <paramref name="cars"/>.</summary>
    public static List<ForzaGarment> Garments(string cars)
    {
        var root = Path.Combine(Path.GetDirectoryName(cars.TrimEnd('\\', '/')) ?? "", "Cinematic_Assets", "Characters", "Garments");
        return Clothes.Where(c => Directory.Exists(Path.Combine(root, c.Folder)))
            .SelectMany(c => Directory.EnumerateFiles(Path.Combine(root, c.Folder), "*.zip").Select(f => (c.Category, File: f, Name: Path.GetFileNameWithoutExtension(f))))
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

    /// <summary>Whether a zip is a car of Forza's.</summary>
    public static bool IsCar(string zip)
    {
        using var archive = ZipFile.OpenRead(zip);
        return archive.Entries.Any(x => x.FullName.EndsWith(".carbin", StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>The car in a zip as a glTF in the work folder. Not for the UI thread.</summary>
    public static string ToGlb(string zip)
    {
        var info = new FileInfo(zip);
        var glb = Path.Combine(App.Settings.WorkFolder, "parts", "files", "forza", $"{Path.GetFileNameWithoutExtension(zip)}-{info.Length:x}-{Version}", Path.GetFileNameWithoutExtension(zip) + ".glb");
        if (File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        var node = ToolRunner.ParseJson(Task.Run(() => ToolRunner.RunAsync(Vehicles.Core, new[] { "forza-car", zip, "--out", part })).GetAwaiter().GetResult(), $"Reading {Path.GetFileName(zip)}");
        foreach (var skipped in node["skipped"]?.AsArray() ?? new()) App.Log($"forza: {Path.GetFileName(zip)}: {skipped}");
        File.Move(part, glb, overwrite: true);
        return glb;
    }

    [GeneratedRegex("\"path\"\\s+\"([^\"]+)\"")]
    private static partial Regex LibraryPath();

    [GeneratedRegex("(?<=[a-z])(?=[A-Z0-9])|(?<=[0-9])(?=[A-Z][a-z])|(?<=[A-Z]{2})(?=[A-Z][a-z])")]
    private static partial Regex Humps();
}
