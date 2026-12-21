using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>A menu or HUD layout of the game.</summary>
public sealed class MenuFileRow
{
    public string Entry { get; init; } = "";
    public string Group { get; init; } = "";
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
}

/// <summary>The game's menu layouts (data/ui/ui_content), and the names of colours and textures they use.</summary>
public static class MenuFiles
{
    private const string Archive = "data.rpf/data/ui/ui_content.rpf";
    private static List<MenuFileRow>? _all;

    public static List<string> Colors { get; private set; } = new();
    public static List<string> Textures { get; private set; } = new();

    /// <summary>All menu files as the game has them, as XML.</summary>
    public static string StockFolder => Path.Combine(App.Settings.WorkFolder, "files", "stock", Archive.Replace('/', Path.DirectorySeparatorChar));

    public static async Task<List<MenuFileRow>> AllAsync()
    {
        if (_all != null) return _all;
        var stock = Path.Combine(App.Settings.WorkFolder, "files", "stock");
        var folder = StockFolder;
        var mark = Path.Combine(folder, ".complete");
        if (!File.Exists(mark) || File.GetLastWriteTimeUtc(mark) < File.GetLastWriteTimeUtc(Path.Combine(App.Settings.GameFolder, "data.rpf")))
        {
            var done = await Vicerpf.ConvertAsync(Path.Combine(App.Settings.GameFolder, Archive.Replace('/', Path.DirectorySeparatorChar)), stock);
            if (!Directory.Exists(folder)) throw new ToolException(done.Combined);
            await File.WriteAllTextAsync(mark, "");
        }
        return _all = await Task.Run(() =>
        {
            var rows = new List<MenuFileRow>();
            SortedSet<string> colors = new(), textures = new(StringComparer.OrdinalIgnoreCase);
            foreach (var f in Directory.EnumerateFiles(folder, "*.xml", SearchOption.AllDirectories))
            {
                var text = File.ReadAllText(f);
                foreach (Match m in Regex.Matches(text, "<Color>(COLOR_[A-Z0-9_]+)<")) colors.Add(m.Groups[1].Value);
                foreach (Match m in Regex.Matches(text, "<TiledTextureId>([^<]+)<")) textures.Add(m.Groups[1].Value);
                if (Regex.Match(text, "<rbf[^>]*>\\s*<([A-Za-z_]+)").Groups[1].Value is not { Length: > 0 } root
                    || root.Contains("Animation") || root.Contains("Flow") || root.Contains("Feedback") || root.Contains("Dataset")
                    || !Regex.IsMatch(text, "type=\"(UIText|UIImage|UIRectangle|UICircle|UIIcon)\"")) continue;
                var path = Path.GetRelativePath(folder, f).Replace('\\', '/');
                path = path[..^".xml".Length];
                var name = Path.GetFileNameWithoutExtension(path);
                int slash = path.IndexOf('/');
                bool nameless = slash < 0 && Regex.IsMatch(name, "^[0-9a-f]{16}$");
                rows.Add(new MenuFileRow
                {
                    Entry = Archive + "/" + path,
                    Group = nameless ? "Without a name" : Words(slash < 0 ? name : path[..slash]),
                    Title = nameless ? Named(text) ?? name : Words(name),
                    Detail = path
                });
            }
            Colors = colors.ToList();
            Textures = textures.ToList();
            return rows.OrderBy(r => r.Group == "Pause menu" ? 0 : r.Group == "Hud" ? 1 : r.Group == "Without a name" ? 3 : 2).ThenBy(r => r.Group).ThenBy(r => r.Title).ToList();
        });
    }

    private static string? Named(string text) => Regex.Match(text, "<Name>([A-Z]+_)?([A-Za-z][A-Za-z0-9_]+)<") is { Success: true } m ? Words(m.Groups[2].Value) : null;

    private static string Words(string name)
    {
        var s = name.Replace('_', ' ').Trim();
        return s.Length == 0 ? name : char.ToUpperInvariant(s[0]) + s[1..];
    }
}
