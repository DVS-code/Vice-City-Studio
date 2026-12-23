using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;

namespace GTA6TechStudio.Services;

/// <summary>Clothes made for GTA V and FiveM: the models of a pack and their colours (backend/src/fivem/clothes.rs reads them).</summary>
public static class GtaVClothes
{
    /// <summary>What the clothes of one zip may unpack to.</summary>
    private const long Most = 4L << 30;

    /// <summary>The clothes of a pack, a folder or a .zip: each colour of a garment is one of them.</summary>
    /// <param name="category">what a slot is called in the list; one the pack doesn't name comes under <paramref name="other"/></param>
    public static async Task<List<ForzaGarment>> ReadAsync(string pack, Func<string, string> category, string other)
    {
        var folder = Directory.Exists(pack) ? pack : await Task.Run(() => Unpack(pack));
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

    /// <summary>The models and textures of a zip, in a folder of its own in the work folder: garments made of them are made again from there.</summary>
    private static string Unpack(string zip)
    {
        var info = new FileInfo(zip);
        var name = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes($"{info.FullName.ToLowerInvariant()}|{info.Length}|{info.LastWriteTimeUtc.Ticks}")))[..16].ToLowerInvariant();
        var to = Path.Combine(App.Settings.WorkFolder, "clothes", name);
        if (Directory.Exists(to)) return to;
        var part = to + ".part";
        if (Directory.Exists(part)) Directory.Delete(part, true);
        Directory.CreateDirectory(part);
        long left = Most;
        using (var archive = ZipFile.OpenRead(zip))
            foreach (var e in archive.Entries.Where(e => Path.GetExtension(e.Name).ToLowerInvariant() is ".ydd" or ".ytd"))
            {
                var at = Path.GetFullPath(Path.Combine(part, e.FullName));
                if (!at.StartsWith(Path.GetFullPath(part) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) continue;
                if ((left -= e.Length) < 0) throw new ToolException("The clothes in this zip are over 4 GB: unpack it, and pick the folder of the ones you want.");
                Directory.CreateDirectory(Path.GetDirectoryName(at)!);
                e.ExtractToFile(at, true);
            }
        Directory.Move(part, to);
        return to;
    }
}
