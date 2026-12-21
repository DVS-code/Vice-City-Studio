using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace GTA6TechStudio.Services;

/// <summary>The app's accent colour: Windows' own, or one of the user's.</summary>
public static class Accent
{
    private static readonly string[] Keys =
    {
        "SystemAccentColor", "SystemAccentColorLight1", "SystemAccentColorLight2", "SystemAccentColorLight3",
        "SystemAccentColorDark1", "SystemAccentColorDark2", "SystemAccentColorDark3"
    };

    private static readonly Color White = Color.FromArgb(255, 255, 255, 255), Black = Color.FromArgb(255, 0, 0, 0);

    /// <summary>The colour in the settings; null for Windows' own.</summary>
    public static Color? Own => Parse(App.Settings.AccentColor);

    public static Color? Parse(string? text) =>
        text is { Length: 7 } && text[0] == '#' && int.TryParse(text.AsSpan(1), System.Globalization.NumberStyles.HexNumber, null, out int v)
            ? Color.FromArgb(255, (byte)(v >> 16), (byte)(v >> 8), (byte)v) : null;

    public static string Text(Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    /// <summary>The colour in use.</summary>
    public static Color Now => Own ?? Windows();

    public static Color Windows() => new UISettings().GetColorValue(UIColorType.Accent);

    /// <summary>White or black, whichever reads better on a colour.</summary>
    public static Color Over(Color c) => Contrast(c, White) >= 3 ? White : Black;

    private static Color Mix(Color a, Color b, double t) =>
        Color.FromArgb(255, (byte)Math.Round(a.R + (b.R - a.R) * t), (byte)Math.Round(a.G + (b.G - a.G) * t), (byte)Math.Round(a.B + (b.B - a.B) * t));

    private static double Light(Color c)
    {
        static double L(byte b) => b / 255.0 is var v && v <= 0.04045 ? v / 12.92 : Math.Pow((v + 0.055) / 1.055, 2.4);
        return 0.2126 * L(c.R) + 0.7152 * L(c.G) + 0.0722 * L(c.B);
    }

    private static double Contrast(Color a, Color b)
    {
        double x = Light(a) + 0.05, y = Light(b) + 0.05;
        return Math.Max(x, y) / Math.Min(x, y);
    }

    // the controls' own brushes, which are made once, and the shade each has in the dark and the light theme
    private static readonly (string Brush, string Dark, string Light)[] Brushes =
    {
        ("AccentFillColorDefaultBrush", "SystemAccentColorLight2", "SystemAccentColorDark1"),
        ("AccentFillColorSecondaryBrush", "SystemAccentColorLight2", "SystemAccentColorDark1"),
        ("AccentFillColorTertiaryBrush", "SystemAccentColorLight2", "SystemAccentColorDark1"),
        ("AccentFillColorSelectedTextBackgroundBrush", "SystemAccentColor", "SystemAccentColor"),
        ("AccentTextFillColorPrimaryBrush", "SystemAccentColorLight3", "SystemAccentColorDark2"),
        ("AccentTextFillColorSecondaryBrush", "SystemAccentColorLight3", "SystemAccentColorDark3"),
        ("AccentTextFillColorTertiaryBrush", "SystemAccentColorLight2", "SystemAccentColorDark1"),
        ("SystemFillColorAttentionBrush", "SystemAccentColorLight2", "SystemAccentColorDark1"),
        ("SystemControlBackgroundAccentBrush", "SystemAccentColor", "SystemAccentColor"),
        ("SystemControlForegroundAccentBrush", "SystemAccentColor", "SystemAccentColor"),
        ("SystemControlHighlightAccentBrush", "SystemAccentColor", "SystemAccentColor"),
        ("SystemControlHighlightAltAccentBrush", "SystemAccentColor", "SystemAccentColor"),
        ("SystemControlHyperlinkTextBrush", "SystemAccentColor", "SystemAccentColor")
    };

    private static Dictionary<string, Color> Shades()
    {
        if (Own is not { } c)
        {
            var w = new UISettings();
            return Keys.Zip(new[]
            {
                UIColorType.Accent, UIColorType.AccentLight1, UIColorType.AccentLight2, UIColorType.AccentLight3, UIColorType.AccentDark1, UIColorType.AccentDark2, UIColorType.AccentDark3
            }).ToDictionary(k => k.First, k => w.GetColorValue(k.Second));
        }
        // in the dark theme controls are filled with Light2 and have black words on them, in the light one with Dark1 and white words
        Color light = Mix(c, White, 0.1), dark = Mix(c, Black, 0.1);
        for (double t = 0.15; Contrast(light, Black) < 6 && t < 1; t += 0.05) light = Mix(c, White, t);
        for (double t = 0.15; Contrast(dark, White) < 4.5 && t < 1; t += 0.05) dark = Mix(c, Black, t);
        return Keys.Zip(new[] { c, Mix(c, light, 0.5), light, Mix(light, White, 0.35), dark, Mix(dark, Black, 0.2), Mix(dark, Black, 0.4) }).ToDictionary(k => k.First, k => k.Second);
    }

    /// <summary>Puts the colour where the controls take theirs from.</summary>
    public static void Apply()
    {
        var r = Application.Current.Resources;
        var shades = Shades();
        foreach (var (key, c) in shades)
            if (Own != null) r[key] = c;
            else r.Remove(key);
        foreach (var d in r.MergedDictionaries.Append(r))
        foreach (var (theme, dark) in new[] { ("Default", true), ("Dark", true), ("Light", false) })
            if (d.ThemeDictionaries.TryGetValue(theme, out var t) && t is ResourceDictionary of)
                foreach (var b in Brushes)
                    if (of.TryGetValue(b.Brush, out var have) && have is SolidColorBrush brush) brush.Color = shades[dark ? b.Dark : b.Light];
    }

    /// <summary>Changes the colour while the app runs.</summary>
    public static void Set(Color? c)
    {
        App.Settings.AccentColor = c is { } own ? Text(own) : "";
        App.Settings.Save();
        Apply();
        // what is on the screen looks its colours up again when the theme changes
        if (App.MainWindow?.Content is FrameworkElement root)
        {
            var theme = root.ActualTheme;
            root.RequestedTheme = theme == ElementTheme.Dark ? ElementTheme.Light : ElementTheme.Dark;
            root.RequestedTheme = theme;
            root.RequestedTheme = ElementTheme.Default;
        }
    }
}
