using System.Numerics;
using GTA6TechStudio.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>The Animations tab: the doors, the hood and the trunk open and shut in the 3D view, with every part on them, so it can be
/// seen how the parts swing and what is behind them. Only shown here: nothing of it is saved, and leaving the tab shuts them.</summary>
public sealed partial class PartsPage
{
    /// <summary>What opens: its name, the piece that turns (the hood's mesh has a bone of its own under the hood's), whether it turns about the upright (a door) or across the car (a lid),
    /// and how far it opens in degrees. How far the game opens them is not known: these are about what cars do.</summary>
    private sealed record Opening(string Name, string Bone, bool Door, float Degrees);

    private static readonly Opening[] Openings =
    {
        new("Driver's door", "door_dside_f", true, 65),
        new("Passenger's door", "door_pside_f", true, 65),
        new("Rear door, driver's side", "door_dside_r", true, 65),
        new("Rear door, passenger's side", "door_pside_r", true, 65),
        new("Hood", "bonnet_mesh", false, 50),
        new("Trunk", "boot_mesh", false, 55),
    };

    /// <summary>How far each opening is open now and is to be (0 to 1), by bone.</summary>
    private readonly Dictionary<string, (float Now, float To)> _open = new();
    /// <summary>For each bone of the vehicle open here, the opening it moves with (itself or one above it), or null.</summary>
    private Dictionary<string, Opening?>? _openingOf;
    private DispatcherQueueTimer? _swing;
    private DateTime _swungAt;

    private bool OnAnims => ViewBar.SelectedItem == AnimItem;

    /// <summary>The openings this vehicle has: those with a piece of their own and its hinge.</summary>
    private IEnumerable<Opening> OpeningsHere => Openings.Where(o => Hinge(o) != null);

    private Vector3? Hinge(Opening o) => _scene?.Pieces.FirstOrDefault(p => string.Equals(p.Name, o.Bone, StringComparison.OrdinalIgnoreCase))?.Origin is { Length: 3 } at
        ? new Vector3(at[0], at[1], at[2]) : null;

    /// <summary>Whether the vehicle's "bonnet" is the lid of an engine behind the seats, as on the Comet S2: its hinge is then behind the trunk's.</summary>
    private bool EngineBehind => Hinge(Openings.First(o => o.Bone == "bonnet_mesh")) is { } hood && Hinge(Openings.First(o => o.Bone == "boot_mesh")) is { } trunk && hood.Z > trunk.Z;

    private string LidName(string bone) => bone.StartsWith("bonnet") ? EngineBehind ? "Engine lid" : "Hood" : EngineBehind ? "Front trunk" : "Trunk";

    /// <summary>The opening a part on this bone moves with: the bone's own, or that of a piece it hangs on (a window on its door).</summary>
    private Opening? OpeningOf(string bone)
    {
        if (_scene == null) return null;
        if (_openingOf == null)
        {
            _openingOf = new(StringComparer.OrdinalIgnoreCase);
            var pieces = _scene.Pieces.GroupBy(p => p.Name, StringComparer.OrdinalIgnoreCase).ToDictionary(g => g.Key, g => g.First(), StringComparer.OrdinalIgnoreCase);
            var here = OpeningsHere.ToList();
            foreach (var name in pieces.Keys)
            {
                Opening? found = null;
                var at = name;
                for (int i = 0; i < 32 && at != null && found == null; i++)
                {
                    var parent = pieces.GetValueOrDefault(at)?.Parent;
                    found = here.FirstOrDefault(o => Is(o, at) || parent != null && Is(o, parent));
                    at = pieces.GetValueOrDefault(at)?.On;
                }
                _openingOf[name] = found;
            }
            // a lamp without glass in the game's own model (one lent to a trunk lid) is no piece
            foreach (var l in _scene.Lights.Where(l => l.Opens != null && !_openingOf.ContainsKey(l.Bone)))
                _openingOf[l.Bone] = here.FirstOrDefault(o => Is(o, l.Opens!));
        }
        return _openingOf.TryGetValue(bone, out var o) ? o : OpeningsHere.FirstOrDefault(o => Is(o, bone));
    }

    /// <summary>Whether a bone is that of the opening: the hood's mesh hangs on the bone "bonnet", the trunk's on "boot".</summary>
    private static bool Is(Opening o, string bone) => string.Equals(o.Bone, bone, StringComparison.OrdinalIgnoreCase)
        || o.Bone.EndsWith("_mesh") && string.Equals(o.Bone[..^5], bone, StringComparison.OrdinalIgnoreCase);

    /// <summary>The way a part moves as its door or lid is opened now: none when shut, and elsewhere than on the tab and while pieces are picked.</summary>
    private Matrix4x4 OpenOf(PartState p)
    {
        if (!OnAnims && !_pieces || p.Light || OpeningOf(p.Bone) is not { } o || !_open.TryGetValue(o.Bone, out var f) || f.Now <= 0) return Matrix4x4.Identity;
        return Swing(o, f.Now);
    }

    private readonly Dictionary<string, Matrix4x4> _fullOpen = new();

    /// <summary>The turn of opening <paramref name="o"/> as far as <paramref name="share"/>, about its bone: a door about the upright,
    /// outwards; a lid across the car, upwards (which way is told by where the parts on it go).</summary>
    private Matrix4x4 Swing(Opening o, float share)
    {
        var view = _view!;
        var hinge = Hinge(o) ?? Vector3.Zero;
        var up = Vector3.UnitY;
        // across the car: x, as the model stands (front towards -z)
        var across = Vector3.UnitX;
        var axis = o.Door ? up : across;
        // the middle of what is on it
        var on = _project?.Parts.Where(p => !p.Light && InView(p) && OpeningOf(p.Bone) == o).ToList() ?? new();
        var (min, max) = on.Count > 0 ? BoxOf(on) : (hinge, hinge);
        var middle = (min + max) / 2;
        var centre = (view.Bounds.Minimum + view.Bounds.Maximum) / 2;
        var outward = Vector3.Dot(middle - new Vector3(centre.X, centre.Y, centre.Z), across) >= 0 ? across : -across;
        Matrix4x4 Turn(float degrees) => Matrix4x4.CreateTranslation(-hinge) * Matrix4x4.CreateFromAxisAngle(axis, degrees * MathF.PI / 180) * Matrix4x4.CreateTranslation(hinge);
        float Gain(float sign)
        {
            var moved = Vector3.Transform(middle, Turn(sign * o.Degrees)) - middle;
            return o.Door ? Vector3.Dot(moved, outward) : moved.Y;
        }
        float sign = Gain(1) >= Gain(-1) ? 1 : -1;
        return Turn(sign * o.Degrees * Ease(share));
    }

    private static float Ease(float t) => t * t * (3 - 2 * t);

    /// <summary>Fills the tab's panel with a switch for each opening of the vehicle.</summary>
    private void FillAnims()
    {
        AnimList.Children.Clear();
        var here = OpeningsHere.ToList();
        AnimNone.Visibility = here.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var o in here)
        {
            var on = _open.TryGetValue(o.Bone, out var f) && f.To > 0;
            var toggle = new ToggleSwitch { Header = o.Door ? o.Name : LidName(o.Bone), IsOn = on, OnContent = "Open", OffContent = "Shut", Tag = o.Bone };
            toggle.Toggled += (_, _) => OpenTo(o.Bone, toggle.IsOn ? 1 : 0);
            AnimList.Children.Add(toggle);
        }
        AnimAll.IsEnabled = AnimNoneButton.IsEnabled = here.Count > 0;
    }

    private void AnimAll_Click(object sender, RoutedEventArgs e) => SetAll(true);
    private void AnimShut_Click(object sender, RoutedEventArgs e) => SetAll(false);

    private void SetAll(bool open)
    {
        foreach (var t in AnimList.Children.OfType<ToggleSwitch>()) t.IsOn = open;
    }

    /// <summary>Starts an opening on its way.</summary>
    private void OpenTo(string bone, float to)
    {
        var now = _open.TryGetValue(bone, out var f) ? f.Now : 0;
        _open[bone] = (now, to);
        if (_swing == null)
        {
            _swing = DispatcherQueue.CreateTimer();
            _swing.Interval = TimeSpan.FromMilliseconds(16);
            _swing.Tick += (_, _) => SwingStep();
        }
        _swungAt = DateTime.UtcNow;
        _swing.Start();
    }

    /// <summary>Moves the openings a step towards where they are to be, in about seven tenths of a second all the way.</summary>
    private void SwingStep()
    {
        var now = DateTime.UtcNow;
        float step = (float)(now - _swungAt).TotalSeconds / 0.7f;
        _swungAt = now;
        bool moving = false;
        foreach (var (bone, f) in _open.ToList())
        {
            if (f.Now == f.To) continue;
            var next = f.To > f.Now ? MathF.Min(f.To, f.Now + step) : MathF.Max(f.To, f.Now - step);
            _open[bone] = (next, f.To);
            moving |= next != f.To;
        }
        if (!moving) _swing?.Stop();
        PlaceOpenings();
    }

    /// <summary>Puts every drawn part where its door or lid has it now.</summary>
    private void PlaceOpenings()
    {
        if (_project == null) return;
        foreach (var p in _project.Parts)
        {
            if (!_drawn.TryGetValue(p.Id, out var d)) continue;
            var place = Place(p) * OpenOf(p);
            if (d.Place == place) continue;
            foreach (var v in d.Views) v.HxTransform3D = X(place);
            d.Place = place;
            foreach (var (_, view) in _pickViews.Where(v => v.Id == p.Id)) view.HxTransform3D = X(place);
        }
    }

    /// <summary>On leaving the tab or opening another vehicle all is shut again at once.</summary>
    private void ShutAll()
    {
        _swing?.Stop();
        _open.Clear();
        _openingOf = null;
    }

    /// <summary>The tab's panel in place of the selected part's.</summary>
    private void ShowAnimPanel()
    {
        AnimPanel.Visibility = OnAnims && _project != null ? Visibility.Visible : Visibility.Collapsed;
        if (!OnAnims) return;
        PartPanel.Visibility = PlatePanel.Visibility = NothingText.Visibility = Visibility.Collapsed;
    }
}
