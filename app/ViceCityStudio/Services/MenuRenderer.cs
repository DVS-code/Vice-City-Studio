using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.UI;

namespace GTA6TechStudio.Services;

/// <summary>
/// Draws a menu layout with WinUI's elements, each in a <see cref="MenuSlot"/> that gives it the place and size the game does.
/// The screen is 3840 × 2160.
/// </summary>
public sealed class MenuRenderer
{
    public const double ScreenWidth = 3840, ScreenHeight = 2160;

    private readonly MenuDocument _doc;
    private readonly MenuTheme _theme;
    private readonly bool _hidden;
    private readonly HashSet<MenuNode> _shown, _skipped;

    /// <summary>What each element of the menu is drawn as.</summary>
    public Dictionary<MenuNode, FrameworkElement> Drawn { get; } = new();
    /// <summary>The place each has.</summary>
    public Dictionary<MenuNode, MenuSlot> Slots { get; } = new();
    /// <summary>Pictures still to be loaded.</summary>
    private readonly List<(MenuNode Node, ImageBrush Image, Color Tint)> _pictures = new();

    /// <param name="hidden">draws what is hidden when the menu opens, too</param>
    /// <param name="show">a hidden element to draw all the same, with all it lies in</param>
    /// <param name="layers">the screens of the menu that take turns, when only one is to be drawn</param>
    public MenuRenderer(MenuDocument doc, MenuTheme theme, bool hidden, MenuNode? show, IEnumerable<MenuNode>? layers = null, MenuNode? layer = null)
    {
        (_doc, _theme, _hidden) = (doc, theme, hidden);
        _skipped = layers?.Where(l => l != layer).ToHashSet() ?? new();
        _shown = new();
        for (var n = show; n != null; n = n.Parent) _shown.Add(n);
        for (var n = layer; n != null; n = n.Parent) _shown.Add(n);
    }

    public FrameworkElement Draw()
    {
        // what a mod's colours change is seen at once
        return (FrameworkElement?)Make(_doc.Root) ?? new Grid();
    }

    private Color ColorOf(string name) => _doc.NewColor(name) ?? _theme.Resolve(name);

    private static Color Faded(Color c, float alpha) => Color.FromArgb((byte)Math.Clamp(c.A * alpha, 0, 255), c.R, c.G, c.B);

    /// <summary>The colour an element's own layout or its style gives it.</summary>
    public MenuFill? FillOf(MenuNode n, MenuStyle? style)
    {
        if (n.Xml.Element("FillProperties")?.Element("FillParameters") is { } p)
        {
            var records = p.Element("Records")?.Elements("Item").ToList();
            if (records is { Count: > 0 })
                return new MenuFill("", 1, records.Select(r => new MenuStop(MenuNode.Number(r, "Ratio") ?? 0, r.Element("Color")?.Value ?? "COLOR_WHITE", (MenuNode.Number(r, "Alpha") ?? 0) / 100)).ToList(),
                    MenuNode.Number(p, "Rotation") ?? 0);
            return new MenuFill(p.Element("Color")?.Value ?? "COLOR_WHITE", (MenuNode.Number(p, "Alpha") ?? 100) / 100);
        }
        if (n.String("Color") is { Length: > 0 } c) return new MenuFill(c, 1);
        return style?.Fill;
    }

    private Brush BrushOf(MenuFill? fill)
    {
        if (fill == null) return new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        if (fill.Stops == null) return new SolidColorBrush(Faded(ColorOf(fill.Color), fill.Alpha));
        // the game's gradients run from left to right, turned by an angle
        double a = fill.Rotation * Math.PI / 180, x = Math.Cos(a) / 2, y = Math.Sin(a) / 2;
        var b = new LinearGradientBrush { StartPoint = new Point(0.5 - x, 0.5 - y), EndPoint = new Point(0.5 + x, 0.5 + y) };
        foreach (var s in fill.Stops) b.GradientStops.Add(new GradientStop { Offset = s.Ratio, Color = Faded(ColorOf(s.Color), s.Alpha) });
        return b;
    }

    private MenuSlot? Make(MenuNode n)
    {
        if (_skipped.Contains(n)) return null;
        bool inside = _shown.Contains(n);
        if (!inside && !_hidden && (!n.Visible || n.Alpha == 0)) return null;
        var style = n.String("Style") is { Length: > 0 } s ? _theme.StyleOf(s) : null;
        var e = Body(n, style);
        var slot = new MenuSlot(e, e is IMenuGroup);
        Place(n, style, slot);
        Slots[n] = slot;
        if (n.Alpha is { } alpha) e.Opacity = alpha == 0 && (inside || _hidden) ? 0.5 : alpha;
        Drawn[n] = e;
        return slot;
    }

    private FrameworkElement Body(MenuNode n, MenuStyle? style)
    {
        if (n.IsText) return Words(n, style);
        if (n.IsPicture) return Picture(n, style);
        switch (n.Type)
        {
            case "UICircle" or "UIEllipse":
            {
                var (stroke, thickness) = Stroke(n);
                return new Microsoft.UI.Xaml.Shapes.Ellipse { Fill = BrushOf(FillOf(n, style)), Stroke = stroke, StrokeThickness = thickness };
            }
            case "UIIcon":
                return new Border
                {
                    Width = style?.Icon ?? 60, Height = style?.Icon ?? 60, CornerRadius = new CornerRadius((style?.Icon ?? 60) / 2),
                    Background = new SolidColorBrush(Color.FromArgb(230, 240, 240, 240)),
                    Child = new FontIcon { Glyph = "", FontSize = (style?.Icon ?? 60) * 0.55, Foreground = new SolidColorBrush(Microsoft.UI.Colors.Black) }
                };
            case "UICircularMask":
                return new Grid();
            case "UIMeter" or "UISegmentedMeter":
                return new Border { MinHeight = 8, Background = new SolidColorBrush(Color.FromArgb(160, 230, 230, 230)) };
        }
        if (n.IsShape)
        {
            var (stroke, thickness) = Stroke(n);
            float R(string name) => n.Number("RadiusProperties/" + name) is { } v and >= 0 ? v : -1;
            float all = R("RadiusX") is >= 0 and var r ? r : style?.Radius ?? 0;
            float Corner(string name) => R(name) is >= 0 and var v ? v : all;
            return new Border
            {
                Background = BrushOf(FillOf(n, style)), BorderBrush = stroke, BorderThickness = new Thickness(thickness),
                CornerRadius = new CornerRadius(all, Corner("RadiusY"), Corner("RadiusZ"), Corner("RadiusW"))
            };
        }
        return Container(n, style);
    }

    private (Brush?, double) Stroke(MenuNode n)
    {
        if (n.Xml.Element("StrokeProperties") is not { } s || MenuNode.Number(s, "Thickness") is not { } t) return (null, 0);
        var p = s.Element("FillParameters");
        return (new SolidColorBrush(Faded(ColorOf(p?.Element("Color")?.Value ?? "COLOR_WHITE"), (MenuNode.Number(p, "Alpha") ?? 100) / 100)), t);
    }

    private FrameworkElement Container(MenuNode n, MenuStyle? style)
    {
        var p = n.Xml.Element("SpecializedLayoutParams");
        if (n.Type == "rage__fwuiViewbox")
        {
            var inner = new MenuGrid();
            Fill(inner, n);
            return new MenuScaler
            {
                Children = { inner },
                Stretch = p?.Element("stretchType")?.Value switch { "STRETCH_TYPE_FILL" => Stretch.Fill, "STRETCH_TYPE_UNIFORM_TO_FILL" => Stretch.UniformToFill, _ => Stretch.Uniform }
            };
        }
        if (n.Type is "rage__fwuiStackPanel" or "rage__fwuiVirtualizingStackPanel" or "rage__fwuiWrapPanel" or "rage__fwuiVirtualizingWrapPanel")
        {
            var stack = new MenuStackPanel
            {
                Horizontal = p?.Element("orientation")?.Value == "PANEL_ORIENT_HORIZONTAL" || style?.Stack?.Across == true,
                Spacing = MenuNode.Number(p, "padding") ?? style?.Stack?.Padding ?? 0
            };
            Fill(stack, n, style?.Stack?.Reversed == true || p?.Element("reverseContentOrder")?.Attribute("value")?.Value.EndsWith("true") == true);
            return stack;
        }
        var grid = new MenuGrid();
        if (n.Type == "rage__fwuiGrid")
        {
            foreach (var t in Tracks(p?.Element("columns")) ?? style?.Columns ?? new())
                grid.ColumnDefinitions.Add(new ColumnDefinition { Width = Length(t), MinWidth = t.Min, MaxWidth = t.Max > 30000 ? double.PositiveInfinity : t.Max });
            foreach (var t in Tracks(p?.Element("rows")) ?? style?.Rows ?? new())
                grid.RowDefinitions.Add(new RowDefinition { Height = Length(t), MinHeight = t.Min, MaxHeight = t.Max > 30000 ? double.PositiveInfinity : t.Max });
        }
        Fill(grid, n);
        return grid;
    }

    private static List<MenuTrack>? Tracks(System.Xml.Linq.XElement? e) => e?.Elements("Item").Select(t => new MenuTrack(
        MenuNode.Number(t, "size") ?? 1,
        t.Element("type")?.Value switch { "SIZING_TYPE_PIXEL" => MenuSizing.Pixel, "SIZING_TYPE_AUTO" => MenuSizing.Auto, _ => MenuSizing.Star },
        MenuNode.Number(t, "minSize") ?? 0, MenuNode.Number(t, "maxSize") ?? float.MaxValue)).ToList();

    private static GridLength Length(MenuTrack t) => t.Type switch
    {
        MenuSizing.Pixel => new GridLength(t.Size), MenuSizing.Auto => GridLength.Auto, _ => new GridLength(t.Size, GridUnitType.Star)
    };

    private void Fill(Panel panel, MenuNode n, bool reversed = false)
    {
        var children = n.Children.AsEnumerable();
        if (reversed) children = children.Reverse();
        foreach (var c in children)
            if (Make(c) is { } e) panel.Children.Add(e);
    }

    /// <summary>Gives a drawn element the place its layout says.</summary>
    public static void Place(MenuNode n, MenuStyle? style, MenuSlot slot)
    {
        var e = slot.Content;
        var s = style?.Layout;
        double At(string name, float? own) => n.Number("LayoutParams/" + name) ?? own ?? 0;
        slot.Space = new Thickness(At("leftMargin", s?.Left), At("topMargin", s?.Top), At("rightMargin", s?.Right), At("bottomMargin", s?.Bottom));
        float? Size(string name, float? own) => n.Number("LayoutParams/" + name) is { } v and > 0 ? v : own is > 0 ? own : null;
        slot.Wide = Size("width", s?.Width);
        slot.High = Size("height", s?.Height);
        slot.MinWide = Size("minWidth", s?.MinWidth) ?? 0;
        slot.MinHigh = Size("minHeight", s?.MinHeight) ?? 0;
        slot.MaxWide = Size("maxWidth", s?.MaxWidth) ?? double.PositiveInfinity;
        slot.MaxHigh = Size("maxHeight", s?.MaxHeight) ?? double.PositiveInfinity;
        if ((e as Border)?.Background is ImageBrush image)
        {
            slot.Stretch = n.Xml.Element("SpecializedLayoutParams")?.Element("Stretch")?.Value switch { "FILL" => Stretch.Fill, "UNIFORM_TO_FILL" => Stretch.UniformToFill, "NONE" => Stretch.None, _ => Stretch.Uniform };
            image.Stretch = slot.Stretch == Stretch.None ? Stretch.None : Stretch.Fill;
        }

        var lp = n.Xml.Element("LayoutParams");
        slot.Across = lp?.Element("horizontalAlignment")?.Value switch
        {
            "HALIGN_LEFT" => HorizontalAlignment.Left, "HALIGN_CENTER" => HorizontalAlignment.Center, "HALIGN_RIGHT" => HorizontalAlignment.Right,
            "HALIGN_STRETCH" when s?.Across is null => HorizontalAlignment.Stretch,
            _ => s?.Across switch { 0 => HorizontalAlignment.Left, 1 => HorizontalAlignment.Center, 2 => HorizontalAlignment.Right, _ => HorizontalAlignment.Stretch }
        };
        slot.Down = lp?.Element("verticalAlignment")?.Value switch
        {
            "VALIGN_TOP" => VerticalAlignment.Top, "VALIGN_CENTER" => VerticalAlignment.Center, "VALIGN_BOTTOM" => VerticalAlignment.Bottom,
            "VALIGN_STRETCH" when s?.Down is null => VerticalAlignment.Stretch,
            _ => s?.Down switch { 0 => VerticalAlignment.Top, 1 => VerticalAlignment.Center, 2 => VerticalAlignment.Bottom, _ => VerticalAlignment.Stretch }
        };

        if (n.Xml.Element("DependencyLayoutParams") is { } g)
        {
            int Cell(string name, int none) => (int)(MenuNode.Number(g, name) ?? none);
            Grid.SetRow(slot, Math.Max(0, Cell("row", 0)));
            Grid.SetColumn(slot, Math.Max(0, Cell("column", 0)));
            Grid.SetRowSpan(slot, Math.Max(1, Cell("rowSpan", 1)));
            Grid.SetColumnSpan(slot, Math.Max(1, Cell("columnSpan", 1)));
        }

        slot.Changed();

        bool fx = n.Flag("FlipHorizontal") == true, fy = n.Flag("FlipVertical") == true;
        if (fx || fy || n.Number("Rotation") is not null)
        {
            e.RenderTransformOrigin = new Point(0.5, 0.5);
            e.RenderTransform = new CompositeTransform { ScaleX = fx ? -1 : 1, ScaleY = fy ? -1 : 1, Rotation = n.Number("Rotation") ?? 0 };
        }
    }

    // ---- words ----

    // the game's fonts are outlines in its own font library; these look most like them
    private static readonly HashSet<uint> Narrow = new() { 0xDE97E86C, 0x06B7B8A7, 0xF7711A1A, 0xE15D6DEF, 0x087CBD09, 0x93E22FEE };
    private static readonly HashSet<uint> Bold = new() { 0x0B5BC1EF, 0xBCF9A528 };

    private FrameworkElement Words(MenuNode n, MenuStyle? style)
    {
        var t = style?.Text;
        var words = n.String("Text") is { Length: > 0 } label ? _doc.WordsOf(label) ?? label : n.String("RawText");
        // colour codes and other markup between tildes aren't shown
        if (words != null) words = System.Text.RegularExpressions.Regex.Replace(words.Replace("~n~", "\n"), "~[^~\\s]{0,40}~", "");
        uint font = n.String("Font") is { Length: > 0 } own ? MenuTheme.Hash(own) : t?.Font ?? 0;
        var block = new TextBlock
        {
            Text = words ?? n.Title,
            FontSize = n.Number("PointSize") is { } ps and > 0 ? ps : t?.Size is { } size and > 0 ? size : 52,
            FontFamily = new FontFamily(Narrow.Contains(font) ? "Bahnschrift SemiBold Condensed, Bahnschrift" : "Segoe UI"),
            FontWeight = Narrow.Contains(font) ? FontWeights.SemiBold : Bold.Contains(font) ? FontWeights.SemiBold : FontWeights.Normal,
            TextWrapping = n.String("ParagraphStyle") switch { "MULTILINE" => TextWrapping.Wrap, "SINGLELINE" or "MULTILINE_NO_WRAP" => TextWrapping.NoWrap, _ => t?.Wraps == true ? TextWrapping.Wrap : TextWrapping.NoWrap },
            TextTrimming = TextTrimming.None,
            Foreground = BrushOf(FillOf(n, style) ?? new MenuFill("COLOR_WHITE", 1)),
            TextAlignment = (n.String("HAlign") ?? (t?.Across switch { 1 => "CENTER", 2 => "RIGHT", _ => "LEFT" })) switch { "CENTER" => TextAlignment.Center, "RIGHT" => TextAlignment.Right, _ => TextAlignment.Left }
        };
        if (t?.Upper == true || n.String("CaseConversionType") == "CONVERT_UPPERCASE") block.Text = block.Text.ToUpperInvariant();
        // what the game fills in while it runs stands there as a name
        if (words == null) { block.Opacity = 0.55; block.FontStyle = Windows.UI.Text.FontStyle.Italic; }
        return block;
    }

    // ---- pictures ----

    private static readonly Dictionary<string, (byte[] Pixels, int Width, int Height, DateTime Written)> Loaded = new(StringComparer.OrdinalIgnoreCase);

    private FrameworkElement Picture(MenuNode n, MenuStyle? style)
    {
        var fill = FillOf(n, style);
        var image = new ImageBrush();
        var tint = fill is { Stops: null } ? Faded(ColorOf(fill.Color), fill.Alpha) : Microsoft.UI.Colors.White;
        if (MenuDocument.TextureOf(n) is { } t && _doc.PictureAtOnce(t) is { } png && Loaded.TryGetValue(png, out var have) && have.Written == File.GetLastWriteTimeUtc(png))
            image.ImageSource = Tinted(png, (have.Pixels, have.Width, have.Height), tint);
        else _pictures.Add((n, image, tint));
        return new Border { Background = image };
    }

    /// <summary>Loads the menu's pictures; each is shown as soon as it is there.</summary>
    public async Task LoadPicturesAsync(Func<bool> still)
    {
        var names = _pictures.Select(p => (p.Node, p.Image, p.Tint, Texture: MenuDocument.TextureOf(p.Node))).ToList();
        foreach (var group in names.GroupBy(p => p.Texture ?? "", StringComparer.OrdinalIgnoreCase))
        {
            if (!still()) return;
            string? png = null;
            try { if (group.Key.Length > 0) png = await _doc.PictureAsync(group.Key, group.First().Node.String("TextureDictionary")); }
            catch (Exception ex) { App.Log($"picture {group.Key}: {ex.Message}"); }   // the others still show
            if (!still()) return;
            var px = png == null ? ((byte[], int, int)?)null : await PixelsAsync(png);
            foreach (var p in group)
            {
                p.Image.ImageSource = px is { } x ? Tinted(png!, x, p.Tint) : _missing ??= Missing();
                Slots[p.Node].Changed();
            }
        }
    }

    private static readonly Dictionary<(string, Color), (byte[] Of, WriteableBitmap Bitmap)> Colored = new();
    private const long MostKept = 256L << 20;   // bytes of each: the pictures of a few menus
    private static WriteableBitmap? _missing;

    private static async Task<(byte[], int, int)?> PixelsAsync(string png)
    {
        var written = File.GetLastWriteTimeUtc(png);
        if (Loaded.TryGetValue(png, out var have) && have.Written == written) return (have.Pixels, have.Width, have.Height);
        try
        {
            using var s = File.OpenRead(png).AsRandomAccessStream();
            var d = await BitmapDecoder.CreateAsync(s);
            var data = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            var px = data.DetachPixelData();
            if (Loaded.Values.Sum(l => (long)l.Pixels.Length) + px.Length > MostKept) Loaded.Clear();
            Loaded[png] = (px, (int)d.PixelWidth, (int)d.PixelHeight, written);
            return (px, (int)d.PixelWidth, (int)d.PixelHeight);
        }
        catch (Exception ex)
        {
            App.Log($"picture {png}: {ex.Message}");
            return null;
        }
    }

    /// <summary>A picture in a colour: the game multiplies the two.</summary>
    private static WriteableBitmap Tinted(string png, (byte[] Pixels, int Width, int Height) picture, Color c)
    {
        var (px, w, h) = picture;
        if (Colored.TryGetValue((png, c), out var have) && have.Of == px) return have.Bitmap;
        var o = new byte[px.Length];
        for (int i = 0; i < px.Length; i += 4)
        {
            int a = px[i + 3] * c.A / 255;
            o[i] = (byte)(px[i] * c.B / 255 * a / 255);
            o[i + 1] = (byte)(px[i + 1] * c.G / 255 * a / 255);
            o[i + 2] = (byte)(px[i + 2] * c.R / 255 * a / 255);
            o[i + 3] = (byte)a;
        }
        var b = new WriteableBitmap(w, h);
        using (var s = b.PixelBuffer.AsStream()) s.Write(o);
        if (Colored.Count > 300 || Colored.Values.Sum(l => (long)l.Of.Length) + px.Length > MostKept) Colored.Clear();
        Colored[(png, c)] = (px, b);
        return b;
    }

    /// <summary>A picture the game chooses while it runs: a faint square.</summary>
    private static WriteableBitmap Missing()
    {
        const int n = 64;
        var o = new byte[n * n * 4];
        for (int y = 0; y < n; y++)
        for (int x = 0; x < n; x++)
            if (x < 2 || y < 2 || x >= n - 2 || y >= n - 2 || Math.Abs(x - y) < 1 || Math.Abs(x + y - n) < 1)
                for (int k = 0; k < 4; k++) o[(y * n + x) * 4 + k] = 70;
        var b = new WriteableBitmap(n, n);
        using (var s = b.PixelBuffer.AsStream()) s.Write(o);
        return b;
    }
}
