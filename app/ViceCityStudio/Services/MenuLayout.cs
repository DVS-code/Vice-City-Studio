using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Foundation;

namespace GTA6TechStudio.Services;

/// <summary>
/// The place a menu element has in its parent. It follows the game's rules, measured in the game itself: shapes, pictures
/// and words are never larger than the space their parent leaves between their margins, whatever size they are given;
/// a picture that keeps its proportions is as large as it is drawn, and lies at its side of that space; and nothing is cut off.
/// </summary>
public sealed class MenuSlot : Panel
{
    public FrameworkElement Content { get; }
    private ImageBrush? Shown => (Content as Border)?.Background as ImageBrush;
    /// <summary>A group of elements: its size isn't limited by its parent.</summary>
    private readonly bool _group;

    public Thickness Space { get; set; }
    public double? Wide, High;
    public double MinWide, MinHigh, MaxWide = double.PositiveInfinity, MaxHigh = double.PositiveInfinity;
    public HorizontalAlignment Across { get; set; }
    public VerticalAlignment Down { get; set; }

    /// <summary>The size of the picture in it, once it is loaded.</summary>
    public Size? Picture => Shown?.ImageSource is BitmapSource { PixelWidth: > 0 } b ? new Size(b.PixelWidth, b.PixelHeight) : null;
    /// <summary>How the picture fills its box.</summary>
    public Stretch Stretch { get; set; } = Stretch.Uniform;

    /// <summary>The space it would take if there was enough, its margins included.</summary>
    public Size Wish { get; private set; }
    /// <summary>What was missing to give the element its own size, across and down.</summary>
    public Size Missing { get; private set; }

    public MenuSlot(FrameworkElement content, bool group)
    {
        (Content, _group) = (content, group);
        Children.Add(content);
    }

    /// <summary>To be called when anything of it has changed.</summary>
    public void Changed()
    {
        InvalidateMeasure();
        InvalidateArrange();
    }

    private double W(double w) => Math.Max(MinWide, Math.Min(MaxWide, Math.Max(0, w)));
    private double H(double h) => Math.Max(MinHigh, Math.Min(MaxHigh, Math.Max(0, h)));

    /// <summary>The size a picture has in a box.</summary>
    private Size Fit(Size box)
    {
        if (Picture is not { Width: > 0, Height: > 0 } p) return box;
        double sx = box.Width / p.Width, sy = box.Height / p.Height;
        bool fx = double.IsFinite(sx), fy = double.IsFinite(sy);
        if (Stretch == Stretch.None || !fx && !fy) return new Size(Math.Min(p.Width, box.Width), Math.Min(p.Height, box.Height));
        if (!fx) sx = sy;
        else if (!fy) sy = sx;
        else if (Stretch == Stretch.Uniform) sx = sy = Math.Min(sx, sy);
        else if (Stretch == Stretch.UniformToFill) sx = sy = Math.Max(sx, sy);
        return new Size(p.Width * sx, p.Height * sy);
    }

    /// <summary>The size the content asks for, even when there is less space.</summary>
    private Size Wanted => Content is IMenuGroup g ? g.Wanted : Content.DesiredSize;

    protected override Size MeasureOverride(Size available)
    {
        double mw = Space.Left + Space.Right, mh = Space.Top + Space.Bottom;
        double w = W(Wide ?? available.Width - mw), h = H(High ?? available.Height - mh);
        Content.Measure(Content is TextBlock t ? new Size(t.TextWrapping == TextWrapping.NoWrap ? double.PositiveInfinity : w, double.PositiveInfinity) : new Size(w, h));
        var size = Shown != null ? Picture == null ? new Size(0, 0) : Fit(new Size(w, h)) : Wanted;
        Wish = new Size(Math.Max(0, W(Wide ?? size.Width) + mw), Math.Max(0, H(High ?? size.Height) + mh));
        // asking for more than there is would cut the content off
        return new Size(Math.Min(available.Width, Wish.Width), Math.Min(available.Height, Wish.Height));
    }

    protected override Size ArrangeOverride(Size final)
    {
        double sw = Math.Max(0, final.Width - Space.Left - Space.Right), sh = Math.Max(0, final.Height - Space.Top - Space.Bottom);
        var wanted = Wanted;
        bool picture = Shown != null;
        double w = W(Wide ?? (picture || Across == HorizontalAlignment.Stretch ? sw : wanted.Width)), h = H(High ?? (picture || Down == VerticalAlignment.Stretch ? sh : wanted.Height));
        Missing = _group ? new Size(0, 0) : new Size(Math.Max(0, w - sw), Math.Max(0, h - sh));
        if (!_group) (w, h) = (Math.Min(w, sw), Math.Min(h, sh));
        if (picture) (w, h) = (Fit(new Size(w, h)) is var f ? f.Width : 0, f.Height);
        double x = Across switch { HorizontalAlignment.Left => 0, HorizontalAlignment.Right => sw - w, HorizontalAlignment.Stretch when w > sw => 0, _ => (sw - w) / 2 };
        double y = Down switch { VerticalAlignment.Top => 0, VerticalAlignment.Bottom => sh - h, VerticalAlignment.Stretch when h > sh => 0, _ => (sh - h) / 2 };
        // words run on over the edge of their box
        if (Content is TextBlock) (w, h) = (Math.Max(w, wanted.Width), Math.Max(h, wanted.Height));
        Content.Arrange(new Rect(Space.Left + x, Space.Top + y, w, h));
        return final;
    }
}

/// <summary>An element that holds others. It never asks for more than there is, or it would be cut off; what it wants is kept.</summary>
public interface IMenuGroup
{
    Size Wanted { get; }
}

public sealed class MenuGrid : Grid, IMenuGroup
{
    public Size Wanted { get; private set; }

    protected override Size MeasureOverride(Size available)
    {
        var s = Wanted = base.MeasureOverride(available);
        if (RowDefinitions.Count == 0 && ColumnDefinitions.Count == 0)
            foreach (var c in Children.OfType<MenuSlot>()) Wanted = new Size(Math.Max(Wanted.Width, c.Wish.Width), Math.Max(Wanted.Height, c.Wish.Height));
        return new Size(Math.Min(s.Width, available.Width), Math.Min(s.Height, available.Height));
    }
}

public sealed class MenuStackPanel : Panel, IMenuGroup
{
    public bool Horizontal { get; init; }
    public double Spacing { get; init; }
    public Size Wanted { get; private set; }

    protected override Size MeasureOverride(Size available)
    {
        double along = 0, beside = 0;
        foreach (var c in Children)
        {
            c.Measure(Horizontal ? new Size(double.PositiveInfinity, available.Height) : new Size(available.Width, double.PositiveInfinity));
            var d = (c as MenuSlot)?.Wish ?? c.DesiredSize;
            along += Horizontal ? d.Width : d.Height;
            beside = Math.Max(beside, Horizontal ? d.Height : d.Width);
        }
        along += Math.Max(0, Children.Count - 1) * Spacing;
        Wanted = Horizontal ? new Size(along, beside) : new Size(beside, along);
        return new Size(Math.Min(Wanted.Width, available.Width), Math.Min(Wanted.Height, available.Height));
    }

    protected override Size ArrangeOverride(Size final)
    {
        double at = 0;
        foreach (var c in Children)
        {
            var d = c.DesiredSize;
            c.Arrange(Horizontal ? new Rect(at, 0, d.Width, final.Height) : new Rect(0, at, final.Width, d.Height));
            at += (Horizontal ? d.Width : d.Height) + Spacing;
        }
        return final;
    }
}

/// <summary>Scales its content to its own size. Content that stretches fills what the scale leaves over.</summary>
public sealed class MenuScaler : Panel, IMenuGroup
{
    public Stretch Stretch { get; init; } = Stretch.Uniform;
    public Size Wanted { get; private set; }
    private double _x = 1, _y = 1;

    protected override Size MeasureOverride(Size available)
    {
        if (Children.Count == 0) return new Size(0, 0);
        var c = Children[0];
        c.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var d = c is IMenuGroup g ? g.Wanted : c.DesiredSize;
        (_x, _y) = Ratios(available, d);
        c.Measure(new Size(available.Width / _x, available.Height / _y));
        Wanted = new Size(d.Width * _x, d.Height * _y);
        return new Size(Math.Min(Wanted.Width, available.Width), Math.Min(Wanted.Height, available.Height));
    }

    private (double, double) Ratios(Size box, Size d)
    {
        double x = d.Width > 0 ? box.Width / d.Width : double.PositiveInfinity, y = d.Height > 0 ? box.Height / d.Height : double.PositiveInfinity;
        bool fx = double.IsFinite(x) && x > 0, fy = double.IsFinite(y) && y > 0;
        if (!fx && !fy) return (1, 1);
        if (!fx) return (y, y);
        if (!fy) return (x, x);
        return Stretch switch { Stretch.Fill => (x, y), Stretch.UniformToFill => (Math.Max(x, y), Math.Max(x, y)), _ => (Math.Min(x, y), Math.Min(x, y)) };
    }

    protected override Size ArrangeOverride(Size final)
    {
        if (Children.Count == 0) return final;
        var c = Children[0];
        c.RenderTransform = new ScaleTransform { ScaleX = _x, ScaleY = _y };
        c.Arrange(new Rect(0, 0, final.Width / _x, final.Height / _y));
        return final;
    }
}
