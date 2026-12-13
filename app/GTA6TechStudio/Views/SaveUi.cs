using System.Globalization;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GTA6TechStudio.Views;

/// <summary>Small builders for the Save Editor's cards, in the app's styles (App.xaml).</summary>
internal static class SaveUi
{
    public static string Fmt(double n) => n.ToString("#,0", CultureInfo.InvariantCulture);
    public static string Usd(double n) => (n < 0 ? "−$" : "$") + Fmt(Math.Abs(n));

    private static Style Find(string key) => (Style)Application.Current.Resources[key];

    public static TextBlock Text(string text, string? style = null, double margin = 0)
    {
        var t = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap };
        if (style != null) t.Style = Find(style);
        if (margin != 0) t.Margin = new Thickness(0, margin, 0, 0);
        return t;
    }

    public static TextBlock Muted(string text) => Text(text, "MutedTextStyle");
    public static TextBlock Bold(string text) => new() { Text = text, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap };
    public static TextBlock Big(string text) => new() { Text = text, FontSize = 28, FontWeight = FontWeights.SemiBold };

    /// <summary>A small rounded label: kind is "", "Ok", "Warn" or "Accent".</summary>
    public static Border Pill(string text, string kind = "") => new()
    {
        Style = Find("PillStyle"),
        Background = (Brush)Application.Current.Resources[kind switch
        {
            "Ok" => "SystemFillColorSuccessBackgroundBrush",
            "Warn" => "SystemFillColorCautionBackgroundBrush",
            "Accent" => "AccentFillColorDefaultBrush",
            _ => "ControlFillColorSecondaryBrush"
        }],
        Child = new TextBlock
        {
            Text = text,
            FontSize = 12,
            Foreground = (Brush)Application.Current.Resources[kind switch
            {
                "Ok" => "SystemFillColorSuccessBrush",
                "Warn" => "SystemFillColorCautionBrush",
                "Accent" => "TextOnAccentFillColorPrimaryBrush",
                _ => "TextFillColorSecondaryBrush"
            }]
        }
    };

    public static Button Btn(string text, Func<Task> click, bool primary = false, string? tip = null)
    {
        var b = new Button { Content = text, VerticalAlignment = VerticalAlignment.Center };
        if (primary) b.Style = Find("AccentButtonStyle");
        if (tip != null) ToolTipService.SetToolTip(b, tip);
        b.Click += async (_, _) =>
        {
            b.IsEnabled = false;   // one press, one request
            try { await click(); }
            finally { b.IsEnabled = true; }
        };
        return b;
    }

    public static Button Btn(string text, Action click, bool primary = false, string? tip = null) =>
        Btn(text, () => { click(); return Task.CompletedTask; }, primary, tip);

    /// <summary>Elements side by side; the first stretches when <paramref name="stretchFirst"/>.</summary>
    public static Grid Row(bool stretchFirst, params FrameworkElement[] items)
    {
        var g = new Grid { ColumnSpacing = 8 };
        for (int i = 0; i < items.Length; i++)
        {
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = i == 0 && stretchFirst ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            if (items[i] is TextBlock or Border) items[i].VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(items[i], i);
            g.Children.Add(items[i]);
        }
        return g;
    }

    public static StackPanel Stack(double spacing, params UIElement[] items)
    {
        var s = new StackPanel { Spacing = spacing };
        foreach (var i in items) s.Children.Add(i);
        return s;
    }

    /// <summary>A card with a heading, an optional pill and its content underneath.</summary>
    public static (Border Card, StackPanel Body) Card(string title, FrameworkElement? pill = null)
    {
        var body = new StackPanel { Spacing = 10 };
        var heading = Text(title, "CardTitleStyle");
        body.Children.Add(pill == null ? heading : Row(true, heading, pill));
        return (new Border { Style = Find("CardBorderStyle"), Child = body }, body);
    }

    /// <summary>A line of a list: title, subtitle and what stands on the right.</summary>
    public static Border Item(string title, string sub, params FrameworkElement[] right)
    {
        var text = Stack(1, Bold(title), Muted(sub));
        return new Border { Style = Find("ListItemStyle"), Child = Row(true, new FrameworkElement[] { text }.Concat(right).ToArray()) };
    }

    public static Grid KeyValue(string key, string value) =>
        Row(true, Muted(key), new TextBlock { Text = value, TextWrapping = TextWrapping.Wrap, MaxWidth = 260, TextAlignment = TextAlignment.Right });

    public static StackPanel Steps(params string[] lines) =>
        Stack(4, lines.Select((l, i) => (UIElement)Text($"{i + 1}.  {l}")).ToArray());

    public static CheckBox Check(string label, string? sub = null, bool enabled = true, bool on = false)
    {
        var content = Stack(0, Text(label));
        if (!string.IsNullOrEmpty(sub)) content.Children.Add(Muted(sub));
        return new CheckBox { Content = content, IsEnabled = enabled, IsChecked = on };
    }

    /// <summary>What an action did: empty until there is something to say.</summary>
    public static TextBlock LogBox() => new()
    {
        Style = Find("LogTextStyle"),
        Visibility = Visibility.Collapsed
    };

    public static void Say(this TextBlock log, string text)
    {
        log.Text = text;
        log.Visibility = text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    public static Expander Fold(string header, UIElement content) => new()
    {
        Header = header,
        Content = content,
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch
    };

    public static NumberBox Number(double value, double max, double min = 0) => new()
    {
        Value = value,
        Minimum = min,
        Maximum = max,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Hidden,
        ValidationMode = NumberBoxValidationMode.InvalidInputOverwritten,
        NumberFormatter = new Windows.Globalization.NumberFormatting.DecimalFormatter { FractionDigits = 0, IsGrouped = true }
    };

    /// <summary>Cards side by side, as many columns as fit, each column as tall as its own cards.</summary>
    public static CardColumns Columns(double minWidth, params UIElement[] cards)
    {
        var p = new CardColumns { MinColumnWidth = minWidth };
        foreach (var c in cards) p.Children.Add(c);
        return p;
    }
}

/// <summary>Lays cards out in equal columns, putting each card under the shortest column so far.</summary>
public sealed class CardColumns : Panel
{
    public double MinColumnWidth { get; set; } = 320;
    public double Spacing { get; set; } = 12;

    private int ColumnCount(double width) =>
        double.IsInfinity(width) ? 1 : Math.Clamp((int)((width + Spacing) / (MinColumnWidth + Spacing)), 1, Math.Max(1, Children.Count));

    protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size available)
    {
        double total = double.IsInfinity(available.Width) ? MinColumnWidth : available.Width;
        return new Windows.Foundation.Size(total, Place(total, (c, r) => c.Measure(new Windows.Foundation.Size(r.Width, double.PositiveInfinity))));
    }

    protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size final)
    {
        Place(final.Width, (c, r) => c.Arrange(r));
        return final;
    }

    private double Place(double total, Action<UIElement, Windows.Foundation.Rect> each)
    {
        int n = ColumnCount(total);
        double width = Math.Max(0, (total - Spacing * (n - 1)) / n);
        var heights = new double[n];
        foreach (var child in Children)
        {
            int col = Array.IndexOf(heights, heights.Min());
            double y = heights[col] > 0 ? heights[col] + Spacing : 0;
            each(child, new Windows.Foundation.Rect(col * (width + Spacing), y, width, child.DesiredSize.Height));
            heights[col] = y + child.DesiredSize.Height;
        }
        return heights.Max();
    }
}
