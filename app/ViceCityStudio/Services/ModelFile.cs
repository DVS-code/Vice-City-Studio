using System.IO.Compression;

namespace GTA6TechStudio.Services;

/// <summary>Model files as they are downloaded.</summary>
public static class ModelFile
{
    /// <summary>A model file to read: the file itself, or the one in a zip; a Forza car as a glTF.</summary>
    public static string Open(string path) => Path.GetExtension(path).Equals(".zip", StringComparison.OrdinalIgnoreCase) ? (Forza.IsCarFile(path) ? Forza.ToGlb(path) : Unpack(path)) : path;

    /// <summary>Unpacks a zip's largest model with its folder into the work folder.</summary>
    /// <summary>What to call the model of a file: its own name, or the .zip's when that says nothing ("scene" in each one of some sites).</summary>
    public static string NameOf(string path, string model)
    {
        var name = Path.GetFileNameWithoutExtension(model);
        return Path.GetExtension(path).Equals(".zip", StringComparison.OrdinalIgnoreCase) && name.ToLowerInvariant() is "scene" or "model" or "source" or "untitled" or "car" or "export" or "final"
            ? Path.GetFileNameWithoutExtension(path) : name;
    }

    private static string Unpack(string zip)
    {
        // the preview, the materials and the matches ask for the same model at once
        lock (Unpacked)
        {
            var written = File.GetLastWriteTimeUtc(zip);
            if (Unpacked.TryGetValue(zip, out var had) && had.Written == written && File.Exists(had.Model)) return had.Model;
            var model = UnpackNow(zip);
            Unpacked[zip] = (written, model);
            return model;
        }
    }

    private static readonly Dictionary<string, (DateTime Written, string Model)> Unpacked = new(StringComparer.OrdinalIgnoreCase);
    private static readonly Dictionary<(string Zip, string What), (DateTime Written, bool Is)> Looked = new();

    /// <summary>What <paramref name="look"/> says of a zip, asked once until the file changes.</summary>
    public static bool Once(string zip, string what, Func<bool> look)
    {
        var written = File.GetLastWriteTimeUtc(zip);
        lock (Looked)
        {
            if (Looked.TryGetValue((zip, what), out var known) && known.Written == written) return known.Is;
            bool now = look();
            Looked[(zip, what)] = (written, now);
            return now;
        }
    }

    private static string UnpackNow(string zip)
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
