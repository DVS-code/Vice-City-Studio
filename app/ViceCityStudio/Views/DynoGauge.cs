using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;

namespace GTA6TechStudio.Views;

/// <summary>A rev counter: the needle, the red end of the engine's range, the gear and the road speed.</summary>
public sealed class DynoGauge : Canvas
{
    private const double R = 92, From = -220, Sweep = 260;   // degrees, clockwise from the right
    private static readonly SolidColorBrush White = new(Color.FromArgb(230, 255, 255, 255)), Dim = new(Color.FromArgb(120, 255, 255, 255)),
        Red = new(Color.FromArgb(255, 255, 70, 60)), Accent = new(Color.FromArgb(255, 255, 122, 89));
    private readonly RotateTransform _turn = new() { CenterX = R, CenterY = R };
    private readonly TextBlock _gear, _speed;
    private readonly List<UIElement> _scale = new();
    private double _top = 8000, _redline;

    public DynoGauge()
    {
        Width = Height = 2 * R;
        IsHitTestVisible = false;
        Children.Add(new Ellipse { Width = 2 * R, Height = 2 * R, Fill = new SolidColorBrush(Color.FromArgb(205, 18, 20, 24)), Stroke = new SolidColorBrush(Color.FromArgb(70, 255, 255, 255)), StrokeThickness = 1 });
        var needle = new Polygon { Fill = Accent, Points = { new Point(R - 14, R - 2.2), new Point(2 * R - 16, R - 0.7), new Point(2 * R - 16, R + 0.7), new Point(R - 14, R + 2.2) }, RenderTransform = _turn };
        _gear = Text(34, White, 60);
        _speed = Text(13, Dim, 100);
        SetLeft(_gear, R - 30);
        SetTop(_gear, R + 14);
        SetLeft(_speed, R - 50);
        SetTop(_speed, R + 58);
        Children.Add(needle);
        var hub = new Ellipse { Width = 18, Height = 18, Fill = new SolidColorBrush(Color.FromArgb(255, 52, 55, 61)) };
        SetLeft(hub, R - 9);
        SetTop(hub, R - 9);
        Children.Add(hub);
        Children.Add(_gear);
        Children.Add(_speed);
        Range(7000);
        Show(0, 0, 0);
    }

    private static TextBlock Text(double size, Brush brush, double width) => new()
    {
        FontSize = size, Foreground = brush, Width = width, TextAlignment = TextAlignment.Center, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold
    };

    private static Point At(double radius, double degrees) => new(R + radius * Math.Cos(degrees * Math.PI / 180), R + radius * Math.Sin(degrees * Math.PI / 180));
    private double Angle(double rpm) => From + Sweep * Math.Clamp(rpm / _top, 0, 1.02);

    /// <summary>Numbers the dial for an engine whose range ends at <paramref name="redline"/>.</summary>
    public void Range(double redline)
    {
        if (redline == _redline) return;
        _redline = redline;
        double step = redline > 10000 ? 2000 : redline < 3800 ? 500 : 1000;
        _top = Math.Ceiling(redline * 1.08 / step) * step;
        foreach (var old in _scale) Children.Remove(old);
        _scale.Clear();
        void Put(UIElement e) { _scale.Add(e); Children.Insert(1, e); }
        var (a, b) = (At(R - 7, Angle(redline)), At(R - 7, Angle(_top)));
        var arc = new PathFigure { StartPoint = a, Segments = { new ArcSegment { Point = b, Size = new Size(R - 7, R - 7), SweepDirection = SweepDirection.Clockwise } } };
        Put(new Microsoft.UI.Xaml.Shapes.Path { Data = new PathGeometry { Figures = { arc } }, Stroke = Red, StrokeThickness = 5 });
        for (double rpm = 0; rpm <= _top + 1; rpm += step / 2)
        {
            bool whole = Math.Abs(rpm / step - Math.Round(rpm / step)) < 0.01;
            var (p, q) = (At(R - 5, Angle(rpm)), At(R - (whole ? 15 : 10), Angle(rpm)));
            Put(new Line { X1 = p.X, Y1 = p.Y, X2 = q.X, Y2 = q.Y, Stroke = rpm >= redline ? Red : White, StrokeThickness = whole ? 2 : 1 });
            if (!whole) continue;
            var n = Text(13, rpm >= redline ? Red : White, 36);
            n.Text = (rpm / 1000).ToString(step < 1000 ? "0.#" : "0");
            var c = At(R - 27, Angle(rpm));
            SetLeft(n, c.X - 18);
            SetTop(n, c.Y - 10);
            Put(n);
        }
    }

    public void Show(double rpm, int gear, double kmh)
    {
        _turn.Angle = Angle(rpm);
        _gear.Text = gear == 0 ? "N" : gear.ToString();
        _speed.Text = $"{kmh:0} km/h";
    }
}
