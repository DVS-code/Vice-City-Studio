using System.IO.Compression;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>A mod in the asset library, as vicecitymodz.com tells of it.</summary>
/// <param name="Picture">its address, null when it has none</param>
/// <param name="MyStars">what the user gave it, 0 for nothing</param>
/// <param name="Actions">it has buttons that open links or start programs</param>
/// <param name="Plugin">of a plugin for the app: its id. Null for a mod.</param>
/// <param name="Version">of a plugin: its version</param>
public sealed record LibraryMod(long Id, string Name, string Author, string Category, string Description, string? Picture, long Size, string Sha256, long Downloads,
    double Rating, int Ratings, int MyStars, bool Mine, bool Scripts, bool Actions, string? Plugin = null, string? Version = null);

/// <summary>Unpacks mods of the asset library into the mods folder, and knows which are there.</summary>
public static class Library
{
    private const string Manifest = "vicerpf-mod.json";
    /// <summary>Far more than any mod has; it stops a small file that unpacks to fill the drive.</summary>
    private const long MostBytes = 20L << 30;

    /// <summary>The mod's folder in a .zip: the one with the manifest, else the one that holds the .rpf folders and vcs. "" is the top.
    /// The site has the same rule (lib/files.js).</summary>
    public static string RootOf(IEnumerable<string> files)
    {
        HashSet<string> listed = new(), plain = new();
        foreach (var file in files)
        {
            var parts = file.Split('/');
            if (parts[^1].Equals(Manifest, StringComparison.OrdinalIgnoreCase)) listed.Add(string.Join('/', parts[..^1]));
            int i = Array.FindIndex(parts, 0, parts.Length - 1, p => p.EndsWith(".rpf", StringComparison.OrdinalIgnoreCase) || p.Equals("vcs", StringComparison.OrdinalIgnoreCase));
            if (i >= 0) plain.Add(string.Join('/', parts[..i]));
        }
        var roots = listed.Count > 0 ? listed : plain;
        return roots.Count switch
        {
            0 => throw new InvalidDataException("There is no mod in the download."),
            1 => roots.First(),
            _ => throw new InvalidDataException("There is more than one mod in the download.")
        };
    }

    /// <summary>A name for a folder and a mod: letters, digits, - and _.</summary>
    private static string Clean(string text)
    {
        var name = string.Concat(text.Select(c => char.IsAsciiLetterOrDigit(c) || c == '_' ? c : '-')).Trim('-');
        return name.Length > 0 ? name[..Math.Min(60, name.Length)] : "mod";
    }

    /// <summary>Unpacks a mod into a folder of its own in the mods folder, which is there whole or not at all. Gives the folder.</summary>
    /// <param name="title">names the folder when the .zip has none</param>
    /// <param name="replace">the folder of the version before, which goes; null for a new one</param>
    /// <param name="taken">whether another mod has this name already: installing one takes the place of another of its name</param>
    public static string Unpack(string zip, string mods, string title, string? replace, Func<string, bool> taken, CancellationToken stop)
    {
        using var z = ZipFile.OpenRead(zip);
        var files = z.Entries.Select(e => (Entry: e, Path: e.FullName.Replace('\\', '/'))).Where(f => !f.Path.EndsWith('/')).ToList();
        var root = RootOf(files.Select(f => f.Path));
        if (root.Length > 0) files = files.Where(f => f.Path.StartsWith(root + "/", StringComparison.Ordinal)).Select(f => (f.Entry, f.Path[(root.Length + 1)..])).ToList();
        if (files.Sum(f => f.Entry.Length) > MostBytes) throw new InvalidDataException("The mod is too large.");

        string name;
        if (replace != null) name = Path.GetFileName(replace.TrimEnd(Path.DirectorySeparatorChar));
        else
        {
            var first = name = Clean(root.Length > 0 ? root.Split('/')[^1] : title);
            for (int n = 2; Directory.Exists(Path.Combine(mods, name)) || taken(name); n++) name = $"{first}-{n}";
        }

        Directory.CreateDirectory(mods);
        var half = Path.Combine(mods, $".download-{Guid.NewGuid():N}");
        try
        {
            var inside = Path.GetFullPath(half) + Path.DirectorySeparatorChar;
            var buffer = new byte[1 << 17];
            foreach (var (entry, path) in files)
            {
                // no way out of the folder, and no name that Windows takes for another
                if (path.Split('/').Any(p => p.Length == 0 || p.EndsWith('.') || p.EndsWith(' ') || p.IndexOfAny(new[] { ':', '*', '?', '"', '<', '>', '|' }) >= 0 || p.Any(char.IsControl)))
                    throw new InvalidDataException($"The mod has a file with a name that can't be used: {path}");
                var to = Path.GetFullPath(Path.Combine(half, path));
                if (!to.StartsWith(inside, StringComparison.Ordinal)) throw new InvalidDataException($"The mod has a file outside its folder: {path}");
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                using var from = entry.Open();
                using var into = new FileStream(to, FileMode.CreateNew);
                long left = entry.Length;
                for (int n; (n = from.Read(buffer)) > 0;)
                {
                    stop.ThrowIfCancellationRequested();
                    if ((left -= n) < 0) throw new InvalidDataException("The download is damaged.");
                    into.Write(buffer, 0, n);
                }
            }
            Rename(Path.Combine(half, Manifest), name);

            var target = Path.Combine(mods, name);
            if (replace == null) Directory.Move(half, target);
            else
            {
                // moved aside first: that fails while a file in it is in use, and then it is still whole
                var old = Path.Combine(mods, $".old-{Guid.NewGuid():N}");
                Directory.Move(target, old);
                try { Directory.Move(half, target); }
                catch { Directory.Move(old, target); throw; }
                try { Directory.Delete(old, true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            }
            return target;
        }
        finally
        {
            if (Directory.Exists(half)) Directory.Delete(half, true);
        }
    }

    /// <summary>A mod has its folder's name, so that two called my-mod don't take each other's place in the game.</summary>
    private static void Rename(string manifest, string name)
    {
        if (!File.Exists(manifest)) return;
        var o = JsonNode.Parse(File.ReadAllText(manifest)) as JsonObject ?? throw new InvalidDataException("The mod's list of files is damaged.");
        o["name"] = name;
        File.WriteAllText(manifest, o.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
    }

    // ---------- which are here ----------

    /// <param name="Sha256">of the .zip it came from: another one on the site is a new version</param>
    public sealed record Here(string Folder, string Sha256);

    /// <summary>The library's mods on this PC by their ids, without those whose folder is gone.</summary>
    public static Dictionary<long, Here> Read(string list)
    {
        try
        {
            return (JsonSerializer.Deserialize<Dictionary<long, Here>>(File.ReadAllText(list)) ?? new()).Where(h => Directory.Exists(h.Value.Folder)).ToDictionary(h => h.Key, h => h.Value);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { return new(); }
    }

    public static void Note(string list, long id, Here here)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(list)!);
        Dictionary<long, Here> all = new();
        // one that is held by another program is an error here, not an empty list to write over it
        if (File.Exists(list))
            try { all = JsonSerializer.Deserialize<Dictionary<long, Here>>(File.ReadAllText(list)) ?? new(); }
            catch (JsonException ex) { ProjectFile.Damaged(list, ex); }
        all[id] = here;
        ProjectFile.Write(list, JsonSerializer.Serialize(all));
    }
}
