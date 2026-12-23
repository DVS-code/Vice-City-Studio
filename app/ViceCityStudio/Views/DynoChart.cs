using GTA6TechStudio.Services;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;

namespace GTA6TechStudio.Views;

/// <summary>A dyno's sheet: power and torque over the engine's speed, the run being made over the one it is compared with. Point at it to read it.</summary>
public sealed class DynoChart : Canvas
{
    private static SolidColorBrush B(byte a, byte r, byte g, byte b) => new(Color.FromArgb(a, r, g, b));
    private static readonly SolidColorBrush Power = B(255, 100, 190, 255), Torque = B(255, 255, 170, 80), Grid = B(28, 255, 255, 255), Label = B(150, 255, 255, 255);
    private const double Left = 44, Right = 14, Top = 30, Bottom = 26;
    // only the sheet itself takes the mouse: what is drawn on it comes and goes under the pointer
    private readonly Canvas _back = new() { IsHitTestVisible = false }, _reading = new() { IsHitTestVisible = false, Visibility = Microsoft.UI.Xaml.Visibility.Collapsed };
    private readonly Line _at = new() { Stroke = Label, StrokeThickness = 1 };
    private readonly Ellipse[] _dots = { new() { Width = 8, Height = 8, Fill = Power }, new() { Width = 8, Height = 8, Fill = Torque } };
    private readonly TextBlock _says = new() { FontSize = 12, Foreground = new SolidColorBrush(Microsoft.UI.Colors.White) };
    private Point? _pointed;
    private bool _waiting;
    private readonly Polyline _power = new() { Stroke = Power, StrokeThickness = 2.5, StrokeLineJoin = PenLineJoin.Round, IsHitTestVisible = false }, _torque = new() { Stroke = Torque, StrokeThickness = 2.5, StrokeLineJoin = PenLineJoin.Round, IsHitTestVisible = false };
    private IReadOnlyList<DynoPoint> _run = Array.Empty<DynoPoint>();
    private IReadOnlyList<DynoPoint>? _other;
    private string _otherName = "";
    private double _lo, _hi = 7000, _max = 300;
    private int _drawn;

    public DynoChart()
    {
        Background = B(1, 0, 0, 0);
        Children.Add(_back);
        Children.Add(_torque);
        Children.Add(_power);
        Children.Add(_reading);
        SizeChanged += (_, _) => Redraw();
        _reading.Children.Add(_at);
        foreach (var d in _dots) _reading.Children.Add(d);
        _reading.Children.Add(_says);
        PointerMoved += (_, e) => Pointed(e.GetCurrentPoint(this).Position);
        PointerExited += (_, _) => Pointed(null);
    }

    /// <summary>Reads where the mouse is once Windows is done with its event, and once for all the moves until then.</summary>
    private void Pointed(Point? at)
    {
        _pointed = at;
        if (_waiting) return;
        _waiting = DispatcherQueue.TryEnqueue(() =>
        {
            _waiting = false;
            if (_pointed is { } p) Read(p); else _reading.Visibility = Microsoft.UI.Xaml.Visibility.Collapsed;
        });
    }

    private double X(double rpm) => Left + (rpm - _lo) / Math.Max(_hi - _lo, 1) * Math.Max(ActualWidth - Left - Right, 1);
    private double Y(double v) => ActualHeight - Bottom - v / _max * Math.Max(ActualHeight - Top - Bottom, 1);

    /// <summary>The engine's range and about how much the car makes, so the sheet is ready before the run.</summary>
    public void Range(double to, double most)
    {
        (_lo, _hi) = (0, Math.Ceiling(to / 500) * 500);
        _expected = most;
        Redraw();
    }
    private double _expected = 250;

    public void Show(IReadOnlyList<DynoPoint> run, IReadOnlyList<DynoPoint>? other, string otherName)
    {
        (_run, _other, _otherName) = (run, other, otherName);
        Redraw();
    }

    /// <summary>Draws the points the run has got since the last time.</summary>
    public void Extend()
    {
        if (_run.Count < _drawn || _run.Skip(_drawn).Any(p => Math.Max(p.Horsepower, p.Torque) > _max)) { Redraw(); return; }
        for (; _drawn < _run.Count; _drawn++)
        {
            var p = _run[_drawn];
            _power.Points.Add(new Point(X(p.Rpm), Y(p.Horsepower)));
            _torque.Points.Add(new Point(X(p.Rpm), Y(p.Torque)));
        }
    }

    private static TextBlock Text(string text, double size, Brush brush) => new() { Text = text, FontSize = size, Foreground = brush };
    private static void Put(Canvas on, TextBlock t, double x, double y) { SetLeft(t, x); SetTop(t, y); on.Children.Add(t); }

    private void Redraw()
    {
        _back.Children.Clear();
        _reading.Visibility = Microsoft.UI.Xaml.Visibility.Collapsed;
        _power.Points.Clear();
        _torque.Points.Clear();
        _drawn = 0;
        if (ActualWidth < 80 || ActualHeight < 80) return;
        double most = Math.Max(_expected, _run.Concat(_other ?? Array.Empty<DynoPoint>()).Select(p => (double)Math.Max(p.Horsepower, p.Torque)).DefaultIfEmpty(0).Max());
        double step = new[] { 10.0, 20, 25, 50, 100, 200, 250, 500, 1000 }.FirstOrDefault(s => most * 1.08 / s <= 7, 2000);
        _max = Math.Ceiling(most * 1.08 / step) * step;
        for (double v = 0; v <= _max; v += step)
        {
            _back.Children.Add(new Line { X1 = Left, X2 = ActualWidth - Right, Y1 = Y(v), Y2 = Y(v), Stroke = Grid, StrokeThickness = 1 });
            var t = Text($"{v:0}", 11, Label);
            t.Width = Left - 8;
            t.TextAlignment = Microsoft.UI.Xaml.TextAlignment.Right;
            Put(_back, t, 0, Y(v) - 8);
        }
        double every = _hi - _lo > 9000 ? 2000 : _hi - _lo < 3500 ? 500 : 1000;
        for (double rpm = Math.Ceiling(_lo / every) * every; rpm <= _hi; rpm += every)
        {
            _back.Children.Add(new Line { X1 = X(rpm), X2 = X(rpm), Y1 = Top, Y2 = ActualHeight - Bottom, Stroke = Grid, StrokeThickness = 1 });
            var t = Text($"{rpm:0}", 11, Label);
            t.Width = 50;
            t.TextAlignment = Microsoft.UI.Xaml.TextAlignment.Center;
            Put(_back, t, X(rpm) - 25, ActualHeight - Bottom + 5);
        }
        Put(_back, Text("Power, hp", 12, Power), Left, 6);
        Put(_back, Text("Torque, N·m", 12, Torque), Left + 74, 6);
        if (_other is { Count: > 1 })
        {
            Put(_back, Text($"- - {_otherName}", 12, Label), Left + 164, 6);
            foreach (var (of, brush) in new (Func<DynoPoint, double>, Brush)[] { (p => p.Torque, B(150, 255, 170, 80)), (p => p.Horsepower, B(150, 100, 190, 255)) })
            {
                var line = new Polyline { Stroke = brush, StrokeThickness = 1.5, StrokeDashArray = new DoubleCollection { 4, 3 } };
                foreach (var p in _other) line.Points.Add(new Point(X(p.Rpm), Y(of(p))));
                _back.Children.Add(line);
            }
        }
        Extend();
    }

    private static DynoPoint? At(IReadOnlyList<DynoPoint>? run, double rpm)
    {
        if (run is not { Count: > 1 } || rpm < run[0].Rpm || rpm > run[^1].Rpm) return null;
        int i = 1;
        while (i < run.Count - 1 && run[i].Rpm < rpm) i++;
        float t = (float)((rpm - run[i - 1].Rpm) / Math.Max(run[i].Rpm - run[i - 1].Rpm, 1));
        return new((float)rpm, run[i - 1].Horsepower + (run[i].Horsepower - run[i - 1].Horsepower) * t, run[i - 1].Torque + (run[i].Torque - run[i - 1].Torque) * t);
    }

    internal void Read(Point at)
    {
        double rpm = _lo + (at.X - Left) / Math.Max(ActualWidth - Left - Right, 1) * (_hi - _lo);
        if ((At(_run, rpm) ?? At(_other, rpm)) is not { } p)
        {
            _reading.Visibility = Microsoft.UI.Xaml.Visibility.Collapsed;
            return;
        }
        (_at.X1, _at.X2, _at.Y1, _at.Y2) = (X(rpm), X(rpm), Top, ActualHeight - Bottom);
        foreach (var (dot, v) in new[] { (_dots[0], p.Horsepower), (_dots[1], p.Torque) })
        {
            SetLeft(dot, X(rpm) - 4);
            SetTop(dot, Y(v) - 4);
        }
        _says.Text = $"{p.Rpm:0} rpm   {p.Horsepower:0} hp   {p.Torque:0} N·m";
        SetLeft(_says, Math.Clamp(X(rpm) + 10, Left, Math.Max(Left, ActualWidth - 190)));
        SetTop(_says, Top + 2);
        _reading.Visibility = Microsoft.UI.Xaml.Visibility.Visible;
    }
}
