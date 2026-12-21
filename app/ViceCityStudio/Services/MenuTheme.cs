using System.Globalization;
using System.Xml.Linq;
using Windows.UI;

namespace GTA6TechStudio.Services;

/// <summary>How a menu element is laid out; a null is not given.</summary>
public sealed class MenuLayout
{
    public float? Left, Top, Right, Bottom, MaxWidth, MaxHeight, Width, Height, MinWidth, MinHeight;
    /// <summary>0 left or top, 1 centre, 2 right or bottom, 3 stretch</summary>
    public int? Across, Down;
}

public enum MenuSizing { Auto, Pixel, Star }

public sealed record MenuTrack(float Size, MenuSizing Type, float Min, float Max);

public sealed record MenuText(uint Font, float Tracking, float Size, int Across, bool Upper, bool Wraps);

public sealed record MenuStack(float Padding, bool Across, bool Reversed);

public sealed record MenuStop(float Ratio, string Color, float Alpha);

/// <summary>A colour, or a gradient when there are stops.</summary>
public sealed record MenuFill(string Color, float Alpha, List<MenuStop>? Stops = null, float Rotation = 0);

/// <summary>What one name of the game's style catalogue stands for.</summary>
public sealed class MenuStyle
{
    public MenuLayout? Layout;
    public List<MenuTrack>? Columns, Rows;
    public MenuText? Text;
    public MenuFill? Fill;
    public MenuStack? Stack;
    public float? Radius;
    public float? Icon;
}

/// <summary>
/// The colours and styles the game's menus name: data/ui/loose/main_colortable and data/ui/styles_catalog. Their members
/// are only known by hashes; which is which was read off their values and the order of the same members in the layouts.
/// </summary>
public sealed class MenuTheme
{
    public const string ColorTable = "data.rpf/data/ui/loose/main_colortable.zmt";
    private const string Catalogue = "data.rpf/data/ui/styles_catalog.zmt";

    private static MenuTheme? _game;

    private readonly Dictionary<uint, Color> _colors = new();
    private readonly Dictionary<uint, MenuStyle> _styles = new();

    public static uint Hash(string s) => Vehicles.Joaat(s.ToLowerInvariant());

    /// <summary>The game's theme with the mod's own colours.</summary>
    public static async Task<MenuTheme> LoadAsync()
    {
        if (_game == null)
        {
            var styles = await GameFiles.OpenAsync(Catalogue);
            var theme = new MenuTheme();
            await Task.Run(() => theme.ReadStyles(XDocument.Load(styles.Stock)));
            _game = theme;
        }
        var colors = await GameFiles.OpenAsync(ColorTable);
        var mine = colors.In(EditMod.Folder);
        _game._colors.Clear();
        foreach (var (hash, item) in ReadColors(XDocument.Load(File.Exists(mine) ? mine : colors.Stock))) _game._colors[hash] = FromNumber(item.First().Value);
        return _game;
    }

    /// <summary>The colours of a colour table: the hash of the name, and the colour in each of the game's four modes.</summary>
    private static IEnumerable<(uint Hash, List<XElement> Modes)> ReadColors(XDocument doc) =>
        doc.Root!.Elements().MaxBy(e => e.Elements("Item").Count())!.Elements("Item")
            .Select(i => (Number(i.Elements().First().Value), i.Elements().ElementAt(1).Descendants("Item").ToList())).Where(i => i.Item2.Count > 0);

    private static Color FromNumber(string number)
    {
        var v = uint.Parse(number, CultureInfo.InvariantCulture);
        // seen in the game: red is the lowest byte
        return Color.FromArgb((byte)(v >> 24), (byte)v, (byte)(v >> 8), (byte)(v >> 16));
    }

    /// <summary>A name's hash, written as such or as the name itself.</summary>
    private static uint Number(string s) => s.StartsWith("0x") ? Convert.ToUInt32(s, 16) : s.Length == 0 ? 0 : Hash(s);

    public Color? ColorOf(string name) => _colors.TryGetValue(Hash(name), out var c) ? c : null;

    public MenuStyle? StyleOf(string name) => _styles.GetValueOrDefault(Hash(name));

    /// <summary>Changes a colour wherever the game uses it, in the mod's copy of the colour table.</summary>
    public async Task SetColorsAsync(IReadOnlyDictionary<string, Color> changed)
    {
        if (changed.Count == 0) return;
        var file = await GameFiles.OpenAsync(ColorTable);
        var mine = file.In(EditMod.Folder);
        var doc = XDocument.Load(File.Exists(mine) ? mine : file.Stock, LoadOptions.PreserveWhitespace);
        var want = changed.ToDictionary(c => Hash(c.Key), c => c.Value);
        foreach (var (hash, modes) in ReadColors(doc))
            if (want.TryGetValue(hash, out var c))
                foreach (var m in modes) m.Value = (((uint)c.A << 24) | ((uint)c.B << 16) | ((uint)c.G << 8) | c.R).ToString(CultureInfo.InvariantCulture);
        Directory.CreateDirectory(Path.GetDirectoryName(mine)!);
        doc.Save(mine, SaveOptions.DisableFormatting);
    }

    // ---- the style catalogue ----

    private static float F(XElement e) => float.Parse(e.Value, CultureInfo.InvariantCulture);
    private static int I(XElement e) => int.Parse(e.Value, CultureInfo.InvariantCulture);

    private void ReadStyles(XDocument doc)
    {
        // the first group is the game's own theme; the others are those of the arcade games
        foreach (var group in doc.Root!.Elements().First().Elements("Item").Reverse())
        foreach (var item in group.Elements().ElementAt(1).Elements("Item"))
        {
            // a style has variants by the text size chosen in the settings; 1 is the normal one
            var variants = item.Elements().ElementAt(1).Elements("Item").ToList();
            var v = variants.FirstOrDefault(x => x.Elements().Last().Value == "1") ?? variants.FirstOrDefault();
            if (v == null) continue;
            var style = new MenuStyle();
            foreach (var r in v.Elements().First().Elements("Item")) Read(r, style);
            _styles[Number(item.Elements().First().Value)] = style;
        }
    }

    private static void Read(XElement r, MenuStyle style)
    {
        var f = r.Elements().ToList();
        switch (r.Attribute("type")?.Value)
        {
            case "_0x8EB3D397":
            {
                var p = f[0].Elements().ToList();
                float? Given(int i) => F(p[i]) is var x && x < 1e30f ? x : null;
                style.Layout = new MenuLayout
                {
                    Left = Given(0), Top = Given(1), Right = Given(2), Bottom = Given(3), MaxWidth = Given(4), MaxHeight = Given(5),
                    Width = Given(6), Height = Given(7), MinWidth = Given(8), MinHeight = Given(9),
                    Across = I(p[12]) is var a and < 4 ? a : null, Down = I(p[13]) is var d and < 4 ? d : null
                };
                break;
            }
            case "_0x0D061743":
            {
                // a stack's values or a grid's, told apart by the names of the members
                XElement? Member(string name) => f[0].Elements().FirstOrDefault(m => m.Name.LocalName == name || m.Name.LocalName == $"_0x{Hash(name):X8}");
                List<MenuTrack>? Tracks(string name) => Member(name)?.Elements("Item").Select(t => t.Elements().ToList())
                    .Select(t => new MenuTrack(F(t[0]), (MenuSizing)I(t[3]), F(t[1]), F(t[2]))).ToList();
                style.Columns = Tracks("columns") ?? style.Columns;
                style.Rows = Tracks("rows") ?? style.Rows;
                if (Member("orientation") is { } o) style.Stack = new MenuStack(F(Member("padding")!), I(o) == 0, f[0].Elements().Last().Value == "true");
                break;
            }
            case "_0x817F7129":
                style.Text = new MenuText(Number(f[0].Value), F(f[2]), F(f[6]), I(f[8]) switch { 1 => 2, 2 => 1, _ => 0 }, I(f[10]) == 1, I(f[12]) == 1);
                break;
            case "_0x6909EC99":
                style.Fill = Fill(f[0]);
                break;
            case "_0x1B11554F":
                style.Radius = F(f[0]);
                break;
            case "_0x6C0204F5":
                style.Icon = F(f[0]);
                break;
        }
    }

    private static MenuFill? Fill(XElement p)
    {
        var f = p.Elements().ToList();
        // colours are named by their hash here; ColorOf takes a name, so the hash is kept as one
        if (f.Count == 2) return new MenuFill(Named(f[0]), F(f[1]) / 100);
        var stops = f.FirstOrDefault(e => e.Elements("Item").Any())?.Elements("Item").Select(i => i.Elements().ToList())
            .Select(i => new MenuStop(F(i[0]), Named(i[1]), F(i[2]) / 100)).ToList();
        return stops == null ? null : new MenuFill("", 1, stops, F(f[^1]));
    }

    private static string Named(XElement e) => e.Value.StartsWith("0x") ? "#" + e.Value : e.Value;

    /// <summary>A colour by its name, or by "#0x" and the hash of it as the styles have it.</summary>
    public Color Resolve(string name) =>
        (name.StartsWith("#0x") ? _colors.TryGetValue(Number(name[1..]), out var c) ? c : null : ColorOf(name)) ?? Color.FromArgb(255, 200, 200, 200);
}
