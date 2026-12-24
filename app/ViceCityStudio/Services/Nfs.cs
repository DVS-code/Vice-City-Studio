using System.IO.Compression;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A car in a pack of Need for Speed models: its name in the files, and one to show.</summary>
public sealed record NfsCar(string Name, string Title);

/// <summary>
/// Cars of Need for Speed Unbound from the packs of exported models people share, one .fbx a part: gta6ts-core nfs-car
/// makes a glTF of one. The pack is read where it is, never unpacked.
/// </summary>
public static class Nfs
{
    /// <summary>Raised whenever the converter changes, so cars it made before are made again.</summary>
    private const int Version = 2;

    /// <summary>Whether a file is a pack: a .zip with such parts, or with .zip files and no model of its own; or an .fbx, which stands for its folder.</summary>
    public static bool IsPack(string path)
    {
        if (!File.Exists(path)) return false;
        switch (Path.GetExtension(path).ToLowerInvariant())
        {
            case ".fbx": return true;
            case ".zip": return ModelFile.Once(path, "nfs", () => IsZipPack(path));
            default: return false;
        }
    }

    private static bool IsZipPack(string path)
    {
        try
        {
            using var zip = ZipFile.OpenRead(path);
            bool inner = false;
            foreach (var x in zip.Entries)
                switch (Path.GetExtension(x.FullName).ToLowerInvariant())
                {
                    case ".fbx" when IsPart(x.Name): return true;
                    case ".zip": inner = true; break;
                    case ".glb" or ".gltf" or ".obj" or ".carbin" or ".yft" or ".rpf": return false;
                }
            return inner;
        }
        catch (Exception ex) when (ex is InvalidDataException or IOException or UnauthorizedAccessException) { return false; }
    }

    private static bool IsPart(string file) =>
        file.StartsWith("car_", StringComparison.OrdinalIgnoreCase) && file.EndsWith("_mesh.fbx", StringComparison.OrdinalIgnoreCase);

    public static async Task<List<NfsCar>> CarsAsync(string path)
    {
        if (Path.GetExtension(path).Equals(".fbx", StringComparison.OrdinalIgnoreCase) && !IsPart(Path.GetFileName(path)))
            throw new InvalidDataException("Only the .fbx parts of Need for Speed cars are read (car_..._mesh.fbx). Save other models as .glb, in Blender for example.");
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "nfs-cars", path }), $"Reading {Path.GetFileName(path)}");
        var cars = (node["cars"]?.AsArray() ?? new()).OfType<JsonObject>().Select(c => new NfsCar((string)c["name"]!, (string)c["title"]!)).OrderBy(c => c.Title, StringComparer.CurrentCultureIgnoreCase).ToList();
        if (cars.Count == 0) throw new InvalidDataException("There is no whole car in it, only parts.");
        return cars;
    }

    /// <summary>A car as a glTF in the work folder.</summary>
    public static async Task<string> ToGlbAsync(string pack, NfsCar car)
    {
        // a folder's parts can change one by one: made again each time
        bool loose = Path.GetExtension(pack).Equals(".fbx", StringComparison.OrdinalIgnoreCase);
        var from = loose ? "folder" : $"{Path.GetFileNameWithoutExtension(pack)}-{new FileInfo(pack).Length:x}-{Version}";
        var glb = Path.Combine(App.Settings.WorkFolder, "parts", "files", "nfs", from, car.Name + ".glb");
        if (!loose && File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "nfs-car", pack, car.Name, "--out", part }), $"Reading {car.Title}");
        foreach (var skipped in node["skipped"]?.AsArray() ?? new()) App.Log($"nfs: {car.Name}: {skipped}");
        File.Move(part, glb, overwrite: true);
        return glb;
    }
}
