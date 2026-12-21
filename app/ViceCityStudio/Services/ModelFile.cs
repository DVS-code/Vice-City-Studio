using System.IO.Compression;

namespace GTA6TechStudio.Services;

/// <summary>Model files as they are downloaded.</summary>
public static class ModelFile
{
    /// <summary>A model file to read: the file itself, or the one in a zip; a Forza car as a glTF.</summary>
    public static string Open(string path) => Path.GetExtension(path).Equals(".zip", StringComparison.OrdinalIgnoreCase) ? (Forza.IsCarFile(path) ? Forza.ToGlb(path) : Unpack(path)) : path;

    /// <summary>Unpacks a zip's largest model with its folder into the work folder.</summary>
    private static string Unpack(string zip)
    {
        var info = new FileInfo(zip);
        var folder = Path.Combine(App.Settings.WorkFolder, "parts", "files", $"{Path.GetFileNameWithoutExtension(zip)}-{info.Length:x}");
        using var archive = ZipFile.OpenRead(zip);
        var model = archive.Entries.Where(x => Path.GetExtension(x.FullName).ToLowerInvariant() is ".glb" or ".gltf" or ".obj").MaxBy(x => x.Length)
            ?? throw new InvalidDataException("There is no .glb, .gltf or .obj in it.");
        // a glTF's .bin files; pictures aren't used
        foreach (var x in archive.Entries.Where(x => x == model || Path.GetExtension(x.FullName).ToLowerInvariant() is ".bin"))
        {
            var target = Path.GetFullPath(Path.Combine(folder, x.FullName));
            if (!target.StartsWith(Path.GetFullPath(folder) + Path.DirectorySeparatorChar)) continue;   // a name that leads out of the folder
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            x.ExtractToFile(target, overwrite: true);
        }
        return Path.GetFullPath(Path.Combine(folder, model.FullName));
    }
}
