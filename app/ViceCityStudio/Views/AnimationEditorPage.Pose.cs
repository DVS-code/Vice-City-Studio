using System.Numerics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Colors = Microsoft.UI.Colors;

namespace GTA6TechStudio.Views;

/// <summary>Posing by hand: the joints over the view, the handles on the one chosen, and the keys above the time line.</summary>
public sealed partial class AnimationEditorPage
{
    private const float JointPixels = 14;

    private TransformGizmo? _gizmo;
    private readonly Dictionary<string, Ellipse> _dots = new();
    private string? _bone;
    // the drag under way: the change it began with, and where the bones were
    private ClipChange? _dragged, _posed;
    private readonly Dictionary<string, ClipPlayer.Joint> _stood = new();
    private Vector3? _free;
    private double _dragAt;

    /// <summary>The joints and handles are there: not while it plays.</summary>
    private bool PosingNow => PoseSwitch.IsOn && !_playing && EditPanel.Visibility == Visibility.Visible && GroundButton.IsChecked != true && _player != null && _view is { Shown: true };
    private bool Moving => MoveButton.IsChecked == true && _bone != null && Posing.CanMove(_bone);

    private void StartPosing()
    {
        PartBox.ItemsSource = Posing.Parts;
        _orbit.Changed += ShowJoints;
        _orbit.Hovered += p => { if (PosingNow) _gizmo?.Hover(p, _orbit); };
        _orbit.Clicked += (p, _) => { if (PosingNow && JointAt(p) is { } bone) ChoosePart(bone); };
        _orbit.Grab = Grab;
        _orbit.Dragged = (p, snap) => { if (_dragged != null) Drag(p, snap); };
        _orbit.Dropped = LetGo;
    }

    // ---- the parts ----

    /// <summary>The parts shown: all but the fingers, and those of the hand that is chosen.</summary>
    private IEnumerable<BodyPart> PartsShown()
    {
        var hand = Posing.Parts.FirstOrDefault(p => p.Bone == _bone)?.Hand ?? _bone;
        return Posing.Parts.Where(p => (p.Hand == null || p.Hand == hand) && _player!.Turned.Contains(p.Bone));
    }

    private string? JointAt(Vector2 pixel)
    {
        string? best = null;
        float near = JointPixels;
        foreach (var part in PartsShown())
            if (_player!.Bone(part.Bone) is { } j && _orbit.Project(j.At) is { } at && Vector2.Distance(at, pixel) is var d && d < near) (best, near) = (part.Bone, d);
        return best;
    }

    private void ChoosePart(string? bone)
    {
        _bone = bone;
        RefreshPose();
        ShowJoints();
    }

    private void PartBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling && PartBox.SelectedItem is BodyPart part) ChoosePart(part.Bone);
    }

    private void Pose_Toggled(object sender, RoutedEventArgs e)
    {
        if (_filling) return;
        if (PoseSwitch.IsOn)
        {
            _playing = false;
            if (GroundButton.IsChecked == true)
            {
                GroundButton.IsChecked = false;
                _ = ShowAsync();
            }
            ShowTime();
        }
        RefreshPose();
        ShowJoints();
    }

    private void Turn_Click(object sender, RoutedEventArgs e) => SetMoving(false);
    private void Move_Click(object sender, RoutedEventArgs e) => SetMoving(true);

    private void SetMoving(bool move)
    {
        (MoveButton.IsChecked, TurnButton.IsChecked) = (move, !move);
        ShowJoints();
    }

    /// <summary>The panel for the part and the time now.</summary>
    private void RefreshPose()
    {
        bool filling = _filling;
        _filling = true;
        PosePanel.Visibility = PoseSwitch.IsOn ? Visibility.Visible : Visibility.Collapsed;
        PartBox.SelectedItem = Posing.Parts.FirstOrDefault(p => p.Bone == _bone);
        var pose = Now?.Pose ?? Array.Empty<PoseKey>();
        MoveButton.IsEnabled = _bone == null || Posing.CanMove(_bone);
        if (!MoveButton.IsEnabled) (MoveButton.IsChecked, TurnButton.IsChecked) = (false, true);
        ClearPoseButton.IsEnabled = pose.Count > 0;
        ClearPartButton.IsEnabled = pose.Any(k => k.Bone == _bone);
        _filling = filling;
        ShowKeys();
    }

    // ---- over the view ----

    private void ShowJoints()
    {
        bool on = PosingNow;
        JointLayer.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!on)
        {
            _gizmo?.Update(null, _orbit);
            return;
        }
        var shown = PartsShown().Select(p => p.Bone).ToHashSet();
        var keyed = Now?.Pose.Select(k => k.Bone).ToHashSet() ?? new();
        foreach (var part in Posing.Parts)
        {
            var at = shown.Contains(part.Bone) && _player!.Bone(part.Bone) is { } j ? _orbit.Project(j.At) : null;
            if (!_dots.TryGetValue(part.Bone, out var dot))
            {
                if (at == null) continue;
                dot = new Ellipse { Stroke = new SolidColorBrush(Colors.Black), StrokeThickness = 1 };
                JointLayer.Children.Add(_dots[part.Bone] = dot);
            }
            dot.Visibility = at != null ? Visibility.Visible : Visibility.Collapsed;
            if (at is not { } p) continue;
            double size = part.Bone == _bone ? 13 : part.Hand != null ? 7 : 10;
            var colour = part.Bone == _bone ? Colors.Gold : keyed.Contains(part.Bone) ? Colors.DeepSkyBlue : Colors.White;
            (dot.Width, dot.Height) = (size, size);
            if ((dot.Fill as SolidColorBrush)?.Color != colour) dot.Fill = new SolidColorBrush(colour);
            Canvas.SetLeft(dot, p.X - size / 2);
            Canvas.SetTop(dot, p.Y - size / 2);
        }
        if (_gizmo == null) return;
        _gizmo.Mode = Moving ? GizmoMode.Move : GizmoMode.Turn;
        _gizmo.Update(_free == null && _bone != null && _player!.Turned.Contains(_bone) ? _player.Bone(_bone)?.At : null, _orbit);
    }

    // ---- dragging ----

    private bool Grab(Vector2 at)
    {
        if (!PosingNow || Now is not { } now || PreviewBusy.IsActive) return false;
        if (_bone == null || _gizmo?.Begin(at, _orbit, PartPose.None) != true)
        {
            // a hand, a foot or the body itself, moved across the view
            if (MoveButton.IsChecked != true || JointAt(at) is not { } joint || !Posing.CanMove(joint) || _player!.Bone(joint) is not { } j) return false;
            ChoosePart(joint);
            _free = j.At;
        }
        _playing = false;
        ShowTime();
        Begin(now);
        return true;
    }

    private void Begin(ClipChange now)
    {
        _dragged = now;
        _posed = null;
        _dragAt = new PoseLayer(now, Whole).Source(_time);
        _stood.Clear();
        foreach (var bone in new[] { _bone!, Posing.Limb(_bone!)?.Upper, Posing.Limb(_bone!)?.Lower })
            if (bone != null && _player!.Bone(bone) is { } j) _stood[bone] = j;
    }

    private void Drag(Vector2 pixel, bool snap)
    {
        if (_free is { } from)
        {
            var ray = _orbit.Ray(pixel);
            float down = Vector3.Dot(ray.Direction, _orbit.Forward);
            if (down > 1e-3f) MoveBy(ray.Origin + ray.Direction * (Vector3.Dot(from - ray.Origin, _orbit.Forward) / down) - from);
            return;
        }
        var pose = _gizmo!.Drag(pixel, _orbit, snap);
        if (Moving) MoveBy(pose.Move);
        else TurnBy(pose.Turn);
    }

    /// <summary>Turns the part in the world from how it stood when the drag began.</summary>
    private void TurnBy(Quaternion turn)
    {
        if (_dragged is not { } was || !_stood.TryGetValue(_bone!, out var j)) return;
        var kept = new PoseLayer(was, Whole).Sample(_bone!, _dragAt);
        ShowPosed(Posing.WithKey(was, _bone!, _dragAt, Posing.Offset(turn * j.Turn, j.Parent, j.Base), kept.Move));
    }

    private void MoveBy(Vector3 by)
    {
        if (_dragged is not { } was || !_stood.TryGetValue(_bone!, out var j)) return;
        var layer = new PoseLayer(was, Whole);
        if (Posing.Limb(_bone!) is not { } limb)
        {
            var kept = layer.Sample(_bone!, _dragAt);
            ShowPosed(Posing.WithKey(was, _bone!, _dragAt, kept.Turn, kept.Move + Vector3.Transform(by, Quaternion.Conjugate(j.Parent))));
            return;
        }
        if (!_stood.TryGetValue(limb.Upper, out var upper) || !_stood.TryGetValue(limb.Lower, out var lower)) return;
        var (u, l) = Posing.Reach(upper, lower, j.At, j.At + by);
        var next = Posing.WithKey(was, limb.Upper, _dragAt, Posing.Offset(u, upper.Parent, upper.Base), layer.Sample(limb.Upper, _dragAt).Move);
        // whatever is between the two bones goes along with the one above
        var under = Quaternion.Normalize(u * Quaternion.Conjugate(upper.Turn) * lower.Parent);
        next = Posing.WithKey(next, limb.Lower, _dragAt, Posing.Offset(l, under, lower.Base), layer.Sample(limb.Lower, _dragAt).Move);
        // a foot keeps the way it points; a hand goes with the arm, and has a key for the time line
        var above = Quaternion.Normalize(l * Quaternion.Conjugate(lower.Turn) * j.Parent);
        var own = layer.Sample(_bone!, _dragAt);
        ShowPosed(Posing.WithKey(next, _bone!, _dragAt, _bone!.EndsWith("Foot") ? Posing.Offset(j.Turn, above, j.Base) : own.Turn, own.Move));
    }

    private void ShowPosed(ClipChange next)
    {
        _posed = next;
        if (_player == null) return;
        _player.Layer = new PoseLayer(next, Whole);
        _ = PoseAsync();
    }

    private async void LetGo()
    {
        _gizmo?.End();
        _free = null;
        var posed = _posed;
        (_dragged, _posed) = (null, null);
        if (posed != null) Change(_ => posed);
        await PoseAgainAsync();
    }

    /// <summary>Shows the time and the pose now, also when the last picture is still being worked out.</summary>
    private async Task PoseAgainAsync()
    {
        while (_posing) await Task.Delay(5);
        await PoseAsync();
        ShowJoints();
    }

    // ---- the keys ----

    private (IReadOnlyList<PoseKey> Pose, string? Bone, float Seconds, ClipChange? Change)? _marks;

    /// <summary>When the part has keys (all parts' when none is chosen), in seconds of the movement.</summary>
    private List<double> KeyTimes => (Now?.Pose ?? Array.Empty<PoseKey>()).Where(k => _bone == null || k.Bone == _bone).Select(k => k.At).ToList();

    private void KeyLayer_SizeChanged(object sender, SizeChangedEventArgs e) { _marks = null; ShowKeys(); }

    private void ShowKeys()
    {
        var change = PoseSwitch.IsOn && _player != null ? Now : null;
        if (change != null)
        {
            var at = new PoseLayer(change, Whole).Source(_time);
            var mine = KeyTimes;
            KeyButton.Content = _bone != null && mine.Any(k => Math.Abs(k - at) < Posing.Same) ? "Delete key" : "Set key";
            KeyButton.IsEnabled = _bone != null;
            BeforeButton.IsEnabled = AfterButton.IsEnabled = mine.Count > 0;
        }
        var now = (change?.Pose ?? Array.Empty<PoseKey>(), _bone, _player?.Seconds ?? 0, change);
        if (_marks == now) return;
        _marks = now;
        KeyLayer.Children.Clear();
        if (change == null || _player!.Seconds <= 0) return;
        var layer = new PoseLayer(change, Whole);
        // the slider's thumb is 20 wide, its middle on the time
        double room = Math.Max(0, KeyLayer.ActualWidth - 20);
        foreach (var time in change.Pose.GroupBy(k => Math.Round(k.At, 2)).OrderBy(g => g.Any(k => k.Bone == _bone)))
        {
            double t = layer.Clip(time.First().At);
            if (t < -0.01 || t > _player.Seconds + 0.01) continue;
            bool mine = time.Any(k => k.Bone == _bone);
            var mark = new Rectangle
            {
                Width = 8, Height = 8, Fill = new SolidColorBrush(mine ? Colors.Gold : Colors.DeepSkyBlue), RenderTransformOrigin = new(0.5, 0.5), RenderTransform = new RotateTransform { Angle = 45 }
            };
            ToolTipService.SetToolTip(mark, string.Join(", ", time.Select(k => Posing.Parts.FirstOrDefault(p => p.Bone == k.Bone)?.Title ?? k.Bone)));
            var bone = mine ? _bone : time.First().Bone;
            mark.Tapped += (_, _) => { _bone = bone; GoTo(t); };
            Canvas.SetLeft(mark, 10 + room * t / _player.Seconds - 4);
            Canvas.SetTop(mark, 1);
            KeyLayer.Children.Add(mark);
        }
    }

    private async void GoTo(double t)
    {
        _playing = false;
        _time = (float)Math.Clamp(t, 0, _player?.Seconds ?? 0);
        ShowTime();
        RefreshPose();
        await PoseAgainAsync();
    }

    private void Before_Click(object sender, RoutedEventArgs e) => StepKey(-1);
    private void After_Click(object sender, RoutedEventArgs e) => StepKey(1);

    private void StepKey(int way)
    {
        if (_player == null || Now == null) return;
        var layer = new PoseLayer(Now, Whole);
        var times = KeyTimes.Select(layer.Clip).Where(t => t > -0.01 && t < _player.Seconds + 0.01).Order().ToList();
        if (times.Count == 0) return;
        GoTo(way > 0 ? times.FirstOrDefault(t => t > _time + Posing.Same, times[0]) : times.LastOrDefault(t => t < _time - Posing.Same, times[^1]));
    }

    /// <summary>Keeps the part as it is at this time, or takes the key there away.</summary>
    private void Key_Click(object sender, RoutedEventArgs e)
    {
        if (_bone is not { } bone || Now is not { } now) return;
        _playing = false;
        var layer = new PoseLayer(now, Whole);
        double at = layer.Source(_time);
        if (now.Pose.Any(k => k.Bone == bone && Math.Abs(k.At - at) < Posing.Same))
            Change(c => c with { Pose = c.Pose.Where(k => !WithPart(k.Bone) || Math.Abs(k.At - at) >= Posing.Same).ToList() });
        else
        {
            var (turn, move) = layer.Sample(bone, at);
            Change(c => Posing.WithKey(c, bone, at, turn, move));
        }
        ShowTime();
    }

    /// <summary>Whether a bone goes with the part chosen: the arm with its hand, the leg with its foot.</summary>
    private bool WithPart(string bone) => bone == _bone || _bone != null && Posing.Limb(_bone) is { } limb && (bone == limb.Upper || bone == limb.Lower);

    private void ClearPart_Click(object sender, RoutedEventArgs e) => Change(c => c with { Pose = c.Pose.Where(k => !WithPart(k.Bone)).ToList() });
    private void ClearPose_Click(object sender, RoutedEventArgs e) => Change(c => c with { Pose = Array.Empty<PoseKey>() });

#if DEBUG
    /// <summary>pose|on, part|title, mode|move, turn|x|y|z|degrees, move|x|y|z, drag|from the joint by dx|dy|then by dx|dy pixels, click|title, key, step|1,
    /// clear, clearpart, where</summary>
    private async Task<string> TestPoseAsync(string[] a)
    {
        static float F(string s) => float.Parse(s, System.Globalization.CultureInfo.InvariantCulture);
        Vector2 Pixel(string bone) => _orbit.Project(_player!.Bone(bone)!.At)!.Value;
        await Settled();
        switch (a[1])
        {
            case "on": PoseSwitch.IsOn = true; break;
            case "off": PoseSwitch.IsOn = false; break;
            case "part": ChoosePart(Posing.Parts.First(p => p.Title == a[2]).Bone); break;
            case "mode": SetMoving(a[2] == "move"); break;
            case "turn": Begin(Now!); TurnBy(Quaternion.CreateFromAxisAngle(Vector3.Normalize(new(F(a[2]), F(a[3]), F(a[4]))), F(a[5]) * MathF.PI / 180)); LetGo(); break;
            case "move": Begin(Now!); MoveBy(new(F(a[2]), F(a[3]), F(a[4]))); LetGo(); break;
            case "drag":
                // as the pointer does it: press on the joint (or beside it, on a ring), move, let go
                var from = Pixel(_bone!) + new Vector2(F(a[2]), F(a[3]));
                if (!Grab(from)) return "nothing there to grab";
                for (int i = 1; i <= 5; i++) { Drag(from + new Vector2(F(a[4]), F(a[5])) * i / 5, false); await Task.Delay(40); }
                LetGo();
                break;
            case "click": ChoosePart(JointAt(Pixel(Posing.Parts.First(p => p.Title == a[2]).Bone) + new Vector2(3, 3))); break;
            case "key": Key_Click(this, null!); break;
            case "step": StepKey((int)F(a[2])); break;
            case "clear": ClearPose_Click(this, null!); break;
            case "clearpart": ClearPart_Click(this, null!); break;
            case "where": break;
            default: throw new ToolException($"No pose step {a[1]}");
        }
        await Settled();
        await Task.Delay(300);
        string At(string? b) => b != null && _player?.Bone(b) is { } j ? $"{j.At.X:0.000},{j.At.Y:0.000},{j.At.Z:0.000}" : "-";
        return $"{_bone} at {At(_bone)}; {Now?.Pose.Count} keys {string.Join(" ", Now?.Pose.Select(k => $"{k.Bone[5..]}@{k.At:0.00}") ?? Array.Empty<string>())}; time {_time:0.00}; {KeyButton.Content}; "
            + $"{KeyLayer.Children.Count} marks; joints {_dots.Values.Count(d => d.Visibility == Visibility.Visible)}";
    }
#endif
}
