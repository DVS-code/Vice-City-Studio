using System.Numerics;
using System.Runtime.InteropServices.WindowsRuntime;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;
using Windows.UI.Core;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>The layout: what is painted, the box around the selection, and the mouse on it.</summary>
public sealed partial class UvEditorPage
{
    private UvView _view = new(new Vector2(0.5f), 400, 1);
    private bool _painting, _sized;
    private int _round;

    /// <summary>Brings every control in line with the model, and paints the layout.</summary>
    private void Refresh()
    {
        _filling = true;
        bool on = _piece != null;
        int count = _picked.Count(p => p);
        var box = on ? UvMoves.Box(_piece!.Uv, _picked) : null;
        UndoButton.IsEnabled = _model?.CanUndo == true;
        RedoButton.IsEnabled = _model?.CanRedo == true;
        TextureButton.IsEnabled = LayoutButton.IsEnabled = on;
        OwnTexture.IsEnabled = _piece?.Material.BaseColorImage != null;
        bool shown = on && _shown.TryGetValue(_piece!, out var s) && s.Texture != _checker;
        PictureTexture.IsChecked = shown;
        CheckerTexture.IsChecked = on && !shown && _texture == _checker;
        OwnTexture.IsChecked = on && !shown && _texture != _checker;
        FlatTools.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!on) PlacePill.Visibility = Visibility.Collapsed;
        ResetButton.IsEnabled = on && Enumerable.Range(0, _picked.Length).Any(i => (count == 0 || _picked[i]) && _piece!.Uv[i] != _piece.Stock[i]);
        foreach (var c in Numbers.Children.Concat(Buttons.Children).OfType<Control>()) c.IsEnabled = box != null;

        int islands = on ? _piece!.Island.Where((_, i) => _picked[i]).Distinct().Count() : 0;
        PickedText.Text = !on ? "No model open" : count == 0 ? "Nothing selected" : PointMode.IsChecked == true ? $"{count:N0} points" : islands == 1 ? "1 island" : $"{islands:N0} islands";
        static double Round(float v) => Math.Round(v, 4);
        XBox.Value = box is { } x ? Round((x.Min.X + x.Max.X) / 2) : double.NaN;
        YBox.Value = box is { } y ? Round((y.Min.Y + y.Max.Y) / 2) : double.NaN;
        WBox.Value = box is { } w ? Round(w.Max.X - w.Min.X) : double.NaN;
        HBox.Value = box is { } h ? Round(h.Max.Y - h.Min.Y) : double.NaN;
        TurnBox.Value = double.NaN;
        foreach (var (p, dot) in _dots) dot.Visibility = p.Changed ? Visibility.Visible : Visibility.Collapsed;
        Mod.Unsaved = _model?.Unsaved == true;
        _filling = false;
        Paint();
    }

    /// <summary>Paints the layout; while it is painted, only the newest wish is kept.</summary>
    private async void Paint()
    {
        PlaceOverlay();
        _round++;
        if (_painting) return;
        _painting = true;
        for (int done = -1; done != _round;)
        {
            done = _round;
            float by = (float)(XamlRoot?.RasterizationScale ?? 1);
            int w = (int)(Flat.ActualWidth * by), h = (int)(Flat.ActualHeight * by);
            if (_piece is not { } piece || _texture is not { } texture || w < 8 || h < 8) break;
            var view = _view with { Scale = _view.Scale * by, Aspect = Aspect };
            var uv = (Vector2[])piece.Uv.Clone();
            var picked = (bool[])_picked.Clone();
            bool points = PointMode.IsChecked == true;
            var px = await Task.Run(() => UvPicture.Paint(w, h, view, texture, uv, piece.Edges, picked, points));
            if (_piece != piece) continue;
            if (FlatImage.Source is not WriteableBitmap b || b.PixelWidth != w || b.PixelHeight != h) FlatImage.Source = b = new WriteableBitmap(w, h);
            px.CopyTo(0, b.PixelBuffer, 0, px.Length);
            b.Invalidate();
        }
        _painting = false;
    }

    /// <summary>The texture's width over its height, so that it is seen in its shape.</summary>
    private float Aspect => _texture is { } t ? (float)t.Width / t.Height : 1;

    private Vector2 ToScreen(Vector2 uv) => (_view with { Aspect = Aspect }).ToScreen(uv, (float)Flat.ActualWidth, (float)Flat.ActualHeight);
    private Vector2 ToUv(Vector2 p) => (_view with { Aspect = Aspect }).ToUv(p, (float)Flat.ActualWidth, (float)Flat.ActualHeight);

    /// <summary>The texture and all of the layout in view.</summary>
    private void ShowWhole()
    {
        Vector2 min = Vector2.Zero, max = Vector2.One;
        if (_piece is { } p && UvMoves.Box(p.Uv, p.Island.Select(i => i >= 0).ToArray()) is { } b) (min, max) = (Vector2.Min(min, b.Min), Vector2.Max(max, b.Max));
        var size = max - min;
        float w = (float)Math.Max(Flat.ActualWidth, 100), h = (float)Math.Max(Flat.ActualHeight, 160);
        _view = new UvView((min + max) / 2, Math.Min((w - 48) / (size.X * Aspect), (h - 110) / size.Y), 1);
        Paint();
    }

    private void Whole_Click(object sender, RoutedEventArgs e) => ShowWhole();

    private void Flat_SizeChanged(object sender, SizeChangedEventArgs e)
    {
        Overlay.Clip = new RectangleGeometry { Rect = new(0, 0, e.NewSize.Width, e.NewSize.Height) };
        if (!_sized && _piece != null) { _sized = true; ShowWhole(); }
        else Paint();
    }

    // ---- the box around the selection ----

    private readonly Rectangle _box = new() { StrokeThickness = 1.5, StrokeDashArray = new DoubleCollection { 4, 3 } };
    private readonly Rectangle _band = new() { StrokeThickness = 1, Stroke = new SolidColorBrush(Microsoft.UI.Colors.White), Fill = new SolidColorBrush(Color.FromArgb(40, 120, 180, 255)), Visibility = Visibility.Collapsed };
    private readonly Line _stem = new() { StrokeThickness = 1.5 };
    private readonly Ellipse _knob = new() { Width = 12, Height = 12 };
    private readonly Rectangle[] _handles = new Rectangle[8];
    private static readonly Vector2[] Sides = { new(-1, -1), new(0, -1), new(1, -1), new(1, 0), new(1, 1), new(0, 1), new(-1, 1), new(-1, 0) };
    /// <summary>How far above the box the knob that turns it is.</summary>
    private const float KnobAway = 26;

    private void BuildOverlay()
    {
        var orange = new SolidColorBrush(Color.FromArgb(255, 255, 160, 40));
        _box.Stroke = _stem.Stroke = _knob.Fill = orange;
        _knob.Stroke = new SolidColorBrush(Microsoft.UI.Colors.Black);
        Overlay.Children.Add(_box);
        Overlay.Children.Add(_stem);
        Overlay.Children.Add(_knob);
        for (int i = 0; i < 8; i++) Overlay.Children.Add(_handles[i] = new Rectangle { Width = 9, Height = 9, Fill = new SolidColorBrush(Microsoft.UI.Colors.White), Stroke = orange, StrokeThickness = 1.5 });
        Overlay.Children.Add(_band);
    }

    /// <summary>The selection's box on the screen, with some room around it so that its points stay free; null without one.</summary>
    private (Vector2 Min, Vector2 Max)? ScreenBox()
    {
        if (_piece == null || _picked.Count(p => p) < 2 || UvMoves.Box(_piece.Uv, _picked) is not { } b) return null;
        var room = new Vector2(8);
        return (ToScreen(b.Min) - room, ToScreen(b.Max) + room);
    }

    private static Vector2 HandleAt((Vector2 Min, Vector2 Max) b, Vector2 side) => (b.Min + b.Max) / 2 + (b.Max - b.Min) / 2 * side;

    private void PlaceOverlay()
    {
        var box = ScreenBox();
        var seen = box != null ? Visibility.Visible : Visibility.Collapsed;
        _box.Visibility = _stem.Visibility = _knob.Visibility = seen;
        foreach (var h in _handles) h.Visibility = seen;
        if (box is not { } b) return;
        static void Put(FrameworkElement e, Vector2 middle) { Canvas.SetLeft(e, middle.X - e.Width / 2); Canvas.SetTop(e, middle.Y - e.Height / 2); }
        Canvas.SetLeft(_box, b.Min.X);
        Canvas.SetTop(_box, b.Min.Y);
        _box.Width = b.Max.X - b.Min.X;
        _box.Height = b.Max.Y - b.Min.Y;
        for (int i = 0; i < 8; i++) Put(_handles[i], HandleAt(b, Sides[i]));
        var top = HandleAt(b, new(0, -1));
        (_stem.X1, _stem.Y1, _stem.X2, _stem.Y2) = (top.X, top.Y, top.X, top.Y - KnobAway);
        Put(_knob, top - new Vector2(0, KnobAway));
    }

    // ---- selecting ----

    private void Pick(IEnumerable<int> points, bool on, bool only)
    {
        if (only) Array.Clear(_picked);
        foreach (int i in points) _picked[i] = on;
        Highlight();
        Refresh();
    }

    private void Clear() => Pick(Array.Empty<int>(), false, true);

    private void All()
    {
        if (_piece is { } piece) Pick(Enumerable.Range(0, _picked.Length).Where(i => piece.Island[i] >= 0), true, true);
    }

    private void AllKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        All();
    }

    private IEnumerable<int> OfIslands(IReadOnlySet<int> islands) => Enumerable.Range(0, _piece!.Island.Length).Where(i => _piece.Island[i] >= 0 && islands.Contains(_piece.Island[i]));

    /// <summary>The points a click there means: an island, or one point with those on the same spot.</summary>
    private List<int> Under(Vector2 at)
    {
        var piece = _piece!;
        if (PointMode.IsChecked == true)
        {
            int best = -1;
            float near = 9;
            for (int i = 0; i < piece.Uv.Length; i++)
                if (piece.Island[i] >= 0 && Vector2.Distance(ToScreen(piece.Uv[i]), at) is var d && d < near) (best, near) = (i, d);
            return best < 0 ? new() : Enumerable.Range(0, piece.Uv.Length).Where(i => piece.Island[i] == piece.Island[best] && Vector2.DistanceSquared(piece.Uv[i], piece.Uv[best]) < 1e-9f).ToList();
        }
        // thin ones are easily missed
        foreach (var by in new Vector2[] { new(0, 0), new(4, 0), new(-4, 0), new(0, 4), new(0, -4) })
            if (piece.At(ToUv(at + by)) is var triangle and >= 0) return OfIslands(new HashSet<int> { piece.Island[piece.Triangles[triangle * 3]] }).ToList();
        return new();
    }

    private void Mode_Click(object sender, RoutedEventArgs e)
    {
        bool points = ReferenceEquals(sender, PointMode);
        (PointMode.IsChecked, IslandMode.IsChecked) = (points, !points);
        // whole islands again
        if (!points && _piece is { } piece) Pick(OfIslands(piece.Island.Where((_, i) => _picked[i]).ToHashSet()).ToList(), true, true);
        else Refresh();
    }

    // ---- the mouse ----

    private enum Drag { None, Pan, Band, Move, Size, Turn }
    private Drag _drag;
    private uint _pointer;
    private Vector2 _from, _last, _side;
    private (Vector2 Min, Vector2 Max) _fromBox;
    private Vector2[] _before = Array.Empty<Vector2>();
    private bool _moved;
    /// <summary>What a click does when nothing was dragged.</summary>
    private Action? _click;

    private static bool Down(VirtualKey key) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);
    private static bool More(PointerRoutedEventArgs e) => (e.KeyModifiers & (VirtualKeyModifiers.Shift | VirtualKeyModifiers.Control)) != 0;
    private Vector2 At(PointerRoutedEventArgs e) => e.GetCurrentPoint(Flat).Position is var p ? new((float)p.X, (float)p.Y) : default;

    private void Flat_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_piece == null || _texture == null || _opening || _drag != Drag.None) return;
        Stage.Focus(FocusState.Pointer);
        Flat.CapturePointer(e.Pointer);
        _pointer = e.Pointer.PointerId;
        Press(At(e), e.GetCurrentPoint(Flat).Properties.IsLeftButtonPressed && !Down(VirtualKey.Space), More(e));
        e.Handled = true;
    }

    private void Press(Vector2 at, bool left, bool more)
    {
        _from = _last = at;
        _moved = false;
        _click = null;
        _before = (Vector2[])_piece!.Uv.Clone();
        if (!left) { _drag = Drag.Pan; return; }
        var screen = ScreenBox();
        if (screen is { } b)
        {
            _fromBox = UvMoves.Box(_piece.Uv, _picked)!.Value;
            if (Vector2.Distance(at, HandleAt(b, new(0, -1)) - new Vector2(0, KnobAway)) < 11) { _drag = Drag.Turn; return; }
            foreach (var side in Sides)
                if (Vector2.Distance(at, HandleAt(b, side)) < 9) { (_drag, _side) = (Drag.Size, side); return; }
        }
        bool inside = screen is { } s && at.X > s.Min.X && at.Y > s.Min.Y && at.X < s.Max.X && at.Y < s.Max.Y;
        var hit = Under(at);
        if (more)
        {
            // adds, or takes away what was selected
            _drag = Drag.Band;
            if (hit.Count > 0) _click = () => Pick(hit, !hit.All(i => _picked[i]), false);
            return;
        }
        if (inside)
        {
            // inside the box all of it moves; a click there goes to what is under it
            _drag = Drag.Move;
            _click = () => Pick(hit, true, true);
            return;
        }
        if (hit.Count > 0)
        {
            Pick(hit, true, true);
            _fromBox = UvMoves.Box(_piece.Uv, _picked)!.Value;
            _drag = Drag.Move;
            return;
        }
        _drag = Drag.Band;
        _click = Clear;
    }

    private static Vector2 Whole(Vector2 v) => new(MathF.Round(v.X), MathF.Round(v.Y));

    private void Flat_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_piece == null || _texture is not { } t) return;
        var at = At(e);
        var uv = ToUv(at);
        PlaceText.Text = $"{uv.X:0.000}, {uv.Y:0.000}   pixel {Math.Floor(uv.X * t.Width):0}, {Math.Floor(uv.Y * t.Height):0}";
        PlacePill.Visibility = Visibility.Visible;
        if (_drag == Drag.None || e.Pointer.PointerId != _pointer) return;
        MoveTo(at, e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift), e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control));
        e.Handled = true;
    }

    private void MoveTo(Vector2 at, bool shift, bool control)
    {
        if (!_moved && Vector2.Distance(at, _from) < 4) return;
        _moved = true;
        bool snap = (SnapToggle.IsChecked == true) != control;
        var size = new Vector2(_texture!.Width, _texture.Height);
        switch (_drag)
        {
            case Drag.Pan:
                _view = _view with { Middle = _view.Middle - (ToUv(at) - ToUv(_last)) };
                Paint();
                break;
            case Drag.Band:
                Vector2 min = Vector2.Min(at, _from), max = Vector2.Max(at, _from);
                _band.Visibility = Visibility.Visible;
                Canvas.SetLeft(_band, min.X);
                Canvas.SetTop(_band, min.Y);
                (_band.Width, _band.Height) = (max.X - min.X, max.Y - min.Y);
                break;
            case Drag.Move:
            {
                var by = ToUv(at) - ToUv(_from);
                // one way only
                if (shift) by = MathF.Abs(at.X - _from.X) > MathF.Abs(at.Y - _from.Y) ? new(by.X, 0) : new(0, by.Y);
                if (snap) by = Whole((_fromBox.Min + by) * size) / size - _fromBox.Min;
                Try(UvMoves.Shift(_before, _picked, by));
                break;
            }
            case Drag.Size:
            {
                var middle = (_fromBox.Min + _fromBox.Max) / 2;
                var half = Vector2.Max((_fromBox.Max - _fromBox.Min) / 2, new Vector2(1e-5f));
                Vector2 still = middle - half * _side, grip = middle + half * _side, to = grip + ToUv(at) - ToUv(_from);
                if (snap) to = Whole(to * size) / size;
                var by = Vector2.One;
                if (_side.X != 0) by.X = (to.X - still.X) / (grip.X - still.X);
                if (_side.Y != 0) by.Y = (to.Y - still.Y) / (grip.Y - still.Y);
                // a corner keeps the shape; a side, or a corner with Shift, does not
                if (_side.X != 0 && _side.Y != 0 && !shift)
                {
                    var seen = new Vector2(Aspect, 1);
                    var d = (grip - still) * seen;
                    by = new Vector2(Vector2.Dot((to - still) * seen, d) / d.LengthSquared());
                }
                Try(UvMoves.Scale(_before, _picked, still, by));
                break;
            }
            case Drag.Turn:
            {
                var about = (_fromBox.Min + _fromBox.Max) / 2;
                var middle = ToScreen(about);
                float Angle(Vector2 p) => MathF.Atan2(p.Y - middle.Y, p.X - middle.X) * 180 / MathF.PI;
                float by = Angle(at) - Angle(_from);
                if (snap || shift) by = MathF.Round(by / 15) * 15;
                Try(UvMoves.Turn(_before, _picked, about, by, Aspect));
                break;
            }
        }
        _last = at;
    }

    /// <summary>Shows new UVs, unless the game could not hold them.</summary>
    private bool Try(Vector2[] uv)
    {
        if (!UvMoves.Holds(_piece!.Stock, uv)) return false;
        UvModel.Set(_piece, uv);
        ShowUvs(_piece);
        Refresh();
        return true;
    }

    private void Flat_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (_drag == Drag.None || e.Pointer.PointerId != _pointer) return;
        Release(At(e), More(e));
        Flat.ReleasePointerCapture(e.Pointer);
        e.Handled = true;
    }

    private void Release(Vector2 at, bool more)
    {
        var drag = _drag;
        _drag = Drag.None;
        _band.Visibility = Visibility.Collapsed;
        if (!_moved) { _click?.Invoke(); return; }
        if (drag == Drag.Band)
        {
            var piece = _piece!;
            Vector2 a = ToUv(Vector2.Min(at, _from)), b = ToUv(Vector2.Max(at, _from));
            var within = Enumerable.Range(0, piece.Uv.Length).Where(i => piece.Island[i] >= 0 && piece.Uv[i] is var p && p.X >= a.X && p.Y >= a.Y && p.X <= b.X && p.Y <= b.Y);
            Pick((PointMode.IsChecked == true ? within : OfIslands(within.Select(i => piece.Island[i]).ToHashSet())).ToList(), true, !more);
        }
        else if (drag != Drag.Pan)
        {
            _model!.Keep(_piece!, _before);
            Refresh();
        }
    }

    private void Flat_PointerCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        if (_drag == Drag.None || e.Pointer.PointerId != _pointer) return;
        _click = null;
        Release(_last, true);
    }

    private void Flat_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        if (_piece == null) return;
        Zoom(At(e), MathF.Pow(1.15f, e.GetCurrentPoint(Flat).Properties.MouseWheelDelta / 120f));
        e.Handled = true;
    }

    /// <summary>Nearer or farther, with the spot under the mouse staying there.</summary>
    private void Zoom(Vector2 at, float by)
    {
        var spot = ToUv(at);
        _view = _view with { Scale = Math.Clamp(_view.Scale * by, 20, 60000) };
        _view = _view with { Middle = _view.Middle + spot - ToUv(at) };
        Paint();
    }

    private void Stage_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_piece == null || _texture == null) return;
        var by = e.Key switch { VirtualKey.Left => new Vector2(-1, 0), VirtualKey.Right => new(1, 0), VirtualKey.Up => new(0, -1), VirtualKey.Down => new(0, 1), _ => Vector2.Zero };
        if (e.Key == VirtualKey.Escape) Clear();
        else if (by != Vector2.Zero) Do((uv, _) => UvMoves.Shift(uv, _picked, by * (Down(VirtualKey.Shift) ? 10 : 1) / new Vector2(_texture.Width, _texture.Height)));
        else return;
        e.Handled = true;
    }
}
