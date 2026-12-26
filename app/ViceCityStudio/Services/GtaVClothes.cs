using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;

namespace GTA6TechStudio.Services;

/// <summary>Clothes made for GTA V and FiveM: the models of a pack and their colours (backend/src/fivem/clothes.rs reads them).</summary>
public static class GtaVClothes
{
    /// <summary>What the clothes of one zip may unpack to.</summary>
    private const long Most = 4L << 30;

    /// <summary>What a pack of clothes can be, apart from a folder. An .oiv (OpenIV) is a .zip by another name.</summary>
    public static readonly string[] Packs = { ".zip", ".rar", ".7z", ".oiv" };

    /// <summary>The clothes of a pack, a folder or one file: each colour of a garment is one of them.</summary>
    /// <param name="category">what a slot is called in the list; one the pack doesn't name comes under <paramref name="other"/></param>
    public static async Task<List<ForzaGarment>> ReadAsync(string pack, Func<string, string> category, string other)
    {
        var folder = Directory.Exists(pack) ? pack : await UnpackAsync(pack);
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "fivem-clothes", folder }), "Reading the clothes");
        var all = new List<ForzaGarment>();
        foreach (var g in node["garments"]!.AsArray())
        {
            string slot = g!["slot"]!.GetValue<string>(), title = g["title"]!.GetValue<string>(), file = g["file"]!.GetValue<string>();
            var body = g["body"]!.GetValue<string>();
            ForzaGarment One(string path, string name) => new()
            {
                Path = path, Title = name, Detail = $"{Path.GetFileName(Path.GetDirectoryName(file))}/{Path.GetFileName(file)}", Category = slot.Length > 0 ? category(slot) : other, Body = body.Length > 0 ? body[0] : 'N'
            };
            var colours = g["colours"]!.AsArray();
            if (colours.Count == 0) all.Add(One(file, title));
            foreach (var c in colours) all.Add(One(c!["file"]!.GetValue<string>(), $"{title}, colour {c["name"]!.GetValue<string>()}"));
        }
        return all;
    }

    /// <summary>The models and textures of a pack, in a folder of its own in the work folder: garments made of them are made again from there.</summary>
    private static async Task<string> UnpackAsync(string zip)
    {
        var info = new FileInfo(zip);
        var name = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes($"{info.FullName.ToLowerInvariant()}|{info.Length}|{info.LastWriteTimeUtc.Ticks}")))[..16].ToLowerInvariant();
        var to = Path.Combine(App.Settings.WorkFolder, "clothes", name);
        if (Directory.Exists(to)) return to;
        var part = to + ".part";
        if (Directory.Exists(part)) Directory.Delete(part, true);
        Directory.CreateDirectory(part);
        if (info.Extension.ToLowerInvariant() is ".rar" or ".7z") await WithTarAsync(zip, part);
        else await Task.Run(() => OfZip(zip, part));
        if (!Directory.EnumerateFiles(part, "*.ydd", SearchOption.AllDirectories).Any())
        {
            Directory.Delete(part, true);
            throw new ToolException(await HasRpfAsync(zip) ? "Its clothes are inside an .rpf, for GTA V's story mode. Use the FiveM version, which has .ydd and .ytd files." : "There are no clothes (.ydd) in it.");
        }
        Directory.Move(part, to);
        return to;
    }

    private const string TooLarge = "The clothes in this pack are over 4 GB: unpack it, and pick the folder of the ones you want.";
    private static readonly string Tar = Path.Combine(Environment.SystemDirectory, "tar.exe");

    /// <summary>Windows' own tar reads .rar and .7z; it doesn't write outside the folder.</summary>
    private static async Task WithTarAsync(string pack, string to)
    {
        string[] only = { "--include", "*.[yY][dD][dD]", "--include", "*.[yY][tT][dD]" };
        // rights, links, owner, group, size, date, name
        var list = await ToolRunner.RunAsync(Tar, new[] { "-tvf", pack }.Concat(only));
        if (list.StdOut.Split('\n').Sum(l => l.Split(' ', StringSplitOptions.RemoveEmptyEntries) is { Length: > 5 } w && long.TryParse(w[4], out var n) ? n : 0) > Most) throw new ToolException(TooLarge);
        var found = await ToolRunner.RunAsync(Tar, new[] { "-xf", pack, "-C", to }.Concat(only));
        if (!found.Ok) App.Log($"clothes: {pack}: {found.Combined}");   // also when there are none in it
        if (!found.Ok && !(await ToolRunner.RunAsync(Tar, new[] { "-tf", pack })).Ok) throw new ToolException("Windows could not unpack it. Unpack it yourself and pick the folder.");
    }

    private static async Task<bool> HasRpfAsync(string pack) =>
        (await ToolRunner.RunAsync(Tar, new[] { "-tf", pack })).StdOut.Contains(".rpf", StringComparison.OrdinalIgnoreCase);

    private static void OfZip(string zip, string part)
    {
        long left = Most;
        using (var archive = ZipFile.OpenRead(zip))
            foreach (var e in archive.Entries.Where(e => Path.GetExtension(e.Name).ToLowerInvariant() is ".ydd" or ".ytd"))
            {
                var at = Path.GetFullPath(Path.Combine(part, e.FullName));
                if (!at.StartsWith(Path.GetFullPath(part) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) continue;
                if ((left -= e.Length) < 0) throw new ToolException(TooLarge);
                Directory.CreateDirectory(Path.GetDirectoryName(at)!);
                e.ExtractToFile(at, true);
            }
    }
}
