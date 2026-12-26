using System.IO.Compression;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A car in a FiveM pack.</summary>
public sealed record FivemCar(string Name, string File, int Liveries, string? Problem);

/// <summary>A pack's cars, unpacked into <paramref name="Folder"/> until <see cref="Dispose"/>.</summary>
public sealed record FivemPack(string Path, string Folder, bool Unpacked, List<FivemCar> Cars) : IDisposable
{
    public void Dispose()
    {
        if (!Unpacked) return;
        try { Directory.Delete(Folder, recursive: true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"fivem: {Folder} stays: {ex.Message}"); }
    }
}

/// <summary>
/// Add-on cars of GTA V, as they are made for FiveM: gta6ts-core fivem-car makes a glTF of one. Only a pack's models,
/// textures, sounds and list of colours are unpacked; nothing in it is ever run.
/// </summary>
public static class Fivem
{
    /// <summary>Raised whenever the converter changes, so cars it made before are made again.</summary>
    private const int Version = 6;

    private static string Root => Path.Combine(App.Settings.WorkFolder, "parts", "files", "fivem");

    /// <summary>Whether a file is a pack or a car of one. A .zip is when it has a .yft in it, or an .rpf to say no to.</summary>
    public static bool IsPack(string path)
    {
        if (!File.Exists(path)) return false;
        switch (Path.GetExtension(path).ToLowerInvariant())
        {
            case ".rar" or ".7z" or ".yft": return true;
            case ".zip": return ModelFile.Once(path, "fivem", () => IsZipPack(path));
            default: return false;
        }
    }

    private static bool IsZipPack(string path)
    {
        try
        {
            using var zip = ZipFile.OpenRead(path);
            return zip.Entries.Any(x => Path.GetExtension(x.FullName).ToLowerInvariant() is ".yft" or ".rpf");
        }
        catch (Exception ex) when (ex is InvalidDataException or IOException or UnauthorizedAccessException) { return false; }
    }

    /// <summary>Opens a pack and lists its cars; a .yft is read where it is.</summary>
    public static async Task<FivemPack> OpenAsync(string path)
    {
        if (Path.GetExtension(path).Equals(".yft", StringComparison.OrdinalIgnoreCase)) return new(path, Path.GetDirectoryName(path)!, false, await CarsAsync(path));
        var folder = Path.Combine(Root, "unpacked", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        var pack = new FivemPack(path, folder, true, new());
        try
        {
            // Windows' own tar reads .zip, .7z and .rar; it doesn't write outside the folder
            var tar = Path.Combine(Environment.SystemDirectory, "tar.exe");
            var found = await ToolRunner.RunAsync(tar, new[] { "-xf", path, "-C", folder, "--include", "*.[yY][fF][tT]", "--include", "*.[yY][tT][dD]", "--include", "*.[aA][wW][cC]", "--include", "*[cC]ar[vV]ariations*.[mM][eE][tT][aA]", "--include", "*[cC]ar[cC]ols*.[mM][eE][tT][aA]" });
            if (!Directory.EnumerateFiles(folder, "*.yft", SearchOption.AllDirectories).Any())
            {
                App.Log($"fivem: {path}: {found.Combined}");
                var list = await ToolRunner.RunAsync(tar, new[] { "-tf", path });   // tar also fails when nothing in it is asked for
                throw new InvalidDataException(!list.Ok ? "Windows could not unpack it. Unpack it yourself and choose the car's .yft file."
                    : list.StdOut.Contains(".rpf", StringComparison.OrdinalIgnoreCase) ? "Its car is inside an .rpf, for GTA V's story mode. Use the FiveM version of the car, which has .yft and .ytd files."
                    : "There is no car (.yft) in it.");
            }
            return pack with { Cars = await CarsAsync(folder) };
        }
        catch
        {
            pack.Dispose();
            throw;
        }
    }

    private static async Task<List<FivemCar>> CarsAsync(string path)
    {
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "fivem-cars", path }), $"Reading {Path.GetFileName(path)}");
        var cars = (node["cars"]?.AsArray() ?? new()).OfType<JsonObject>()
            .Select(c => new FivemCar((string)c["name"]!, (string)c["file"]!, (int)c["liveries"]!, (string?)c["problem"])).ToList();
        if (cars.Count == 0) throw new InvalidDataException("There is no car with wheels in it.");
        if (cars.All(c => c.Problem != null)) throw new InvalidDataException(cars[0].Problem);
        return cars;
    }

    /// <summary>A car as a glTF in the work folder. <paramref name="livery"/>: which one to print on it, from 1; 0 for none.</summary>
    public static async Task<string> ToGlbAsync(FivemPack pack, FivemCar car, int livery)
    {
        var glb = Path.Combine(Root, $"{Path.GetFileNameWithoutExtension(pack.Path)}-{new FileInfo(pack.Path).Length:x}-{Version}", livery > 0 ? $"livery{livery}" : "plain", car.Name + ".glb");
        if (File.Exists(glb)) return glb;
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        var part = glb + ".part";
        var args = new List<string> { "fivem-car", car.File, "--out", part };
        if (livery > 0) args.AddRange(new[] { "--livery", livery.ToString() });
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), $"Reading {car.Name}");
        foreach (var skipped in node["skipped"]?.AsArray() ?? new()) App.Log($"fivem: {car.Name}: {skipped}");
        await Task.Run(() => KeepSounds(pack, SoundsOf(glb)));
        File.Move(part, glb, overwrite: true);
        return glb;
    }

    /// <summary>Where the engine sounds that came with a car are kept.</summary>
    public static string SoundsOf(string glb) => Path.Combine(Path.GetDirectoryName(glb)!, "sounds");

    /// <summary>The pack's banks of sounds (.awc). A car's .yft picked by itself lies in the pack's "stream" folder, the sounds beside that.</summary>
    private static void KeepSounds(FivemPack pack, string to)
    {
        var from = pack.Folder;
        if (!pack.Unpacked)
        {
            var at = new DirectoryInfo(from);
            for (int i = 0; i < 4 && at != null && !at.Name.Equals("stream", StringComparison.OrdinalIgnoreCase); i++) at = at.Parent;
            if (at?.Parent == null) return;
            from = at.Parent.FullName;
        }
        try
        {
            foreach (var f in Directory.EnumerateFiles(from, "*.awc", new EnumerationOptions { RecurseSubdirectories = true, MaxRecursionDepth = 8, IgnoreInaccessible = true }).Take(40))
            {
                Directory.CreateDirectory(to);
                File.Copy(f, Path.Combine(to, Path.GetFileName(f)), true);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"fivem: sounds: {ex.Message}"); }
    }
}
