using System.Numerics;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls.Primitives;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>Picking single things off a part that was added: a converted car's parts are all there is of a material in one place.</summary>
public sealed partial class PartsPage
{
    private sealed record Picks(Shape Shape, HashSet<int> Pieces);

    private bool _pieces;
    private readonly Dictionary<int, Picks> _picks = new();
    private readonly List<(int Id, MeshGeometryModel3D View)> _pickViews = new();
    private readonly Dictionary<(Shape, bool, bool), LoosePieces> _loose = new();

    private bool Finer => FinerCheck.IsChecked == true;

    private bool CanPick => _project != null && !OnLights && !OnPlates && !OnAnims && !OnWheels;

    private bool OneByOne => FacesCheck.IsChecked == true;

    private LoosePieces Loose(Shape shape) => _loose.TryGetValue((shape, Finer, OneByOne), out var l) ? l : _loose[(shape, Finer, OneByOne)] = new LoosePieces(shape.Meshes, Finer, OneByOne);

    /// <summary>Where the view has a part, its door or lid open or shut.</summary>
    private Matrix4x4 Shown(PartState p) => Place(p) * OpenOf(p);

    /// <summary>The game's own parts, and those from its vehicles, are pieces already.</summary>
    private static bool HasPieces(PartState p) => p is { Light: false, Source.FromGame: false };

    private void PiecesMode_Click(object sender, RoutedEventArgs e) => SetPieces(PiecesMode.IsChecked == true);

    private void PickPieces_Click(object sender, RoutedEventArgs e) => SetPieces(true);

    private void SetPieces(bool on)
    {
        if (on && !CanPick) return;
        SetMode(on ? GizmoMode.None : GizmoMode.Move);   // ends the picking
        _pieces = on;
        PiecesMode.IsChecked = on;
        if (!on) return;
        SelectMode.IsChecked = false;
        _selection.Clear();
        Sync();
    }

    /// <summary>The last click that picked, and how many pieces deep it went.</summary>
    private (Vector2 At, ViewRay Ray, int Depth)? _clicked;

    /// <summary>A second click where the last one was, however fast, goes to the piece behind.</summary>
    private bool ClickBehind() => _pieces && !Held && _clicked is { } c && ClickPiece(c.At, false);

    /// <summary>What a click picks in place of a part. False: it is for the part as a whole.</summary>
    private bool ClickPiece(Vector2 at, bool more)
    {
        var ray = _orbit.Ray(at);
        var hits = new List<(PartState Part, int Mesh, int Triangle, float Far)>();
        var met = new List<(int Triangle, float Far)>();
        foreach (var p in _project!.Parts.Where(p => !p.Light && InView(p)))
        {
            if (ShapeOf(p) is not { } s) continue;
            for (int m = 0; m < s.Meshes.Count; m++)
            {
                met.Clear();
                Picking.Hit(ray, s.Meshes[m].Geometry, Shown(p), out _, met);
                hits.AddRange(met.Select(t => (p, m, t.Triangle, t.Far)));
            }
        }
        hits.Sort((a, b) => a.Far.CompareTo(b.Far));
        if (OnUpgrades ? hits.Count == 0 || KeyOf(hits[0].Part) != _upgrade : hits.Count > 0 && hits[0].Part.Option != null) return false;
        if (hits.Count == 0 || !HasPieces(hits[0].Part))
        {
            _clicked = null;
            if (more) return true;
            _picks.Clear();
            Sync();
            if (hits.Count > 0) PieceDetail.Text = $"{hits[0].Part.Label} is the game's own and one piece. Choose Select to pick it.";
            return true;
        }
        var deep = hits.Where(h => HasPieces(h.Part) && (!OnUpgrades || KeyOf(h.Part) == _upgrade)).Select(h => (h.Part, Piece: Loose(ShapeOf(h.Part)!).Of(h.Mesh, h.Triangle))).Distinct().ToList();
        int depth = !more && _picks.Count > 0 && _clicked is { } last && last.Ray.Origin == ray.Origin && Vector3.Dot(last.Ray.Direction, ray.Direction) > 1 - 1e-5f ? (last.Depth + 1) % deep.Count : 0;
        Pick(deep[depth].Part, new[] { deep[depth].Piece }, more);
        _clicked = more ? null : (at, ray, depth);
        return true;
    }

    private void Pick(PartState part, IReadOnlyCollection<int> pieces, bool more)
    {
        if (!more) _picks.Clear();
        if (!_picks.TryGetValue(part.Id, out var on)) on = _picks[part.Id] = new Picks(ShapeOf(part)!, new());
        // one that was picked is let go
        if (more && pieces.All(on.Pieces.Contains)) on.Pieces.ExceptWith(pieces); else on.Pieces.UnionWith(pieces);
        if (on.Pieces.Count == 0) _picks.Remove(part.Id);
        Sync();
    }

    private static (Vector3 Min, Vector3 Max) BoxAt((Vector3 Min, Vector3 Max) box, Matrix4x4 place)
    {
        var (min, max) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
        for (int i = 0; i < 8; i++)
        {
            var c = Vector3.Transform(new Vector3((i & 1) == 0 ? box.Min.X : box.Max.X, (i & 2) == 0 ? box.Min.Y : box.Max.Y, (i & 4) == 0 ? box.Min.Z : box.Max.Z), place);
            (min, max) = (Vector3.Min(min, c), Vector3.Max(max, c));
        }
        return (min, max);
    }

    private List<(Vector3 Min, Vector3 Max)> PickedBoxes() => _picks.SelectMany(k => k.Value.Pieces.Select(n => BoxAt(Loose(k.Value.Shape).Boxes[n], Shown(_project![k.Key]!)))).ToList();

    /// <summary>Picks the pieces within the picked ones too, of every material: a lamp's bulb, a bumper's bolts.</summary>
    private void Inside_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null || Held || _picks.Count == 0) return;
        const float room = 0.005f;
        // as all is when shut; what is on the hood is not what lies under it
        var boxes = _picks.SelectMany(k => k.Value.Pieces.Select(n => (Box: BoxAt(Loose(k.Value.Shape).Boxes[n], Place(_project[k.Key]!)), On: OpeningOf(_project[k.Key]!.Bone)))).ToList();
        foreach (var p in _project.Parts.Where(p => HasPieces(p) && InView(p) && (!OnUpgrades || KeyOf(p) == _upgrade)).ToList())
        {
            if (ShapeOf(p) is not { } shape) continue;
            var (loose, place) = (Loose(shape), Place(p));
            var on = OpeningOf(p.Bone);
            for (int n = 0; n < loose.Count; n++)
            {
                var (min, max) = BoxAt(loose.Boxes[n], place);
                if (!boxes.Any(b => b.On == on && Vector3.Min(b.Box.Min - new Vector3(room), min) == b.Box.Min - new Vector3(room) && Vector3.Max(b.Box.Max + new Vector3(room), max) == b.Box.Max + new Vector3(room))) continue;
                if (!_picks.TryGetValue(p.Id, out var pick)) pick = _picks[p.Id] = new Picks(shape, new());
                pick.Pieces.Add(n);
            }
        }
        Sync();
    }

    private void Finer_Click(object sender, RoutedEventArgs e)
    {
        _picks.Clear();   // the pieces have other numbers
        FinerCheck.IsEnabled = !OneByOne;
        Sync();
    }

    /// <summary>Picking ends with a part selected or on a tab without it, and what was opened for it shuts. Called early in each <see cref="Sync"/>.</summary>
    private void KeepPieces()
    {
        if (_pieces && (!CanPick || _selection.Count > 0)) (_pieces, PiecesMode.IsChecked, SelectMode.IsChecked) = (false, false, _gizmo.Mode == GizmoMode.None);
        if (_pieces) return;
        _clicked = null;
        if (!OnAnims && _open.Count > 0) ShutAll();
    }

    private IEnumerable<Opening> OpeningsOf(ToggleButton button) => OpeningsHere.Where(o => o.Bone.StartsWith((string)button.Tag));

    private void OpenBar_Click(object sender, RoutedEventArgs e)
    {
        var button = (ToggleButton)sender;
        foreach (var o in OpeningsOf(button)) OpenTo(o.Bone, button.IsChecked == true ? 1 : 0);
    }

    /// <summary>The panel and the glow of what is picked. Called at the end of each <see cref="Sync"/>.</summary>
    private void ShowPieces()
    {
        PiecesMode.Visibility = CanPick ? Visibility.Visible : Visibility.Collapsed;
        PickPiecesButton.Visibility = CanPick && Primary is { } one && HasPieces(one) ? Visibility.Visible : Visibility.Collapsed;
        foreach (var id in _picks.Where(k => !_pieces || _project?[k.Key] is not { } p || !InView(p) || ShapeOf(p) != k.Value.Shape || OnUpgrades && KeyOf(p) != _upgrade).Select(k => k.Key).ToList()) _picks.Remove(id);
        foreach (var v in _pickViews) _viewport?.Items.Remove(v.View);
        _pickViews.Clear();
        bool any = _picks.Count > 0;
        PiecePanel.Visibility = _pieces && (any || !OnUpgrades || _upgrade == null) ? Visibility.Visible : Visibility.Collapsed;
        PieceButtons.Visibility = any ? Visibility.Visible : Visibility.Collapsed;
        if (!_pieces) return;
        NothingText.Visibility = Visibility.Collapsed;
        foreach (var button in new[] { OpenHood, OpenTrunk, OpenDoors })
        {
            button.IsEnabled = OpeningsOf(button).Any();
            button.IsChecked = OpeningsOf(button).Any(o => _open.TryGetValue(o.Bone, out var f) && f.To > 0);
        }
        HintText.Text = "Click: pick a piece  ·  Click again: the one behind it  ·  Ctrl+click: pick more  ·  Delete: remove  ·  Drag: look around";
        if (!any)
        {
            (PieceTitle.Text, PieceDetail.Text) = ("Pieces", OnUpgrades ? "Pick an upgrade on the left, then click a piece of it" : "Click a single thing on the car");
            return;
        }
        PartPanel.Visibility = Visibility.Collapsed;
        var boxes = PickedBoxes();
        var size = (boxes.Select(b => b.Max).Aggregate(Vector3.Max) - boxes.Select(b => b.Min).Aggregate(Vector3.Min)) * 100;
        PieceTitle.Text = boxes.Count == 1 ? "1 piece" : $"{boxes.Count} pieces";
        PieceDetail.Text = $"{size.X:0.#} × {size.Y:0.#} × {size.Z:0.#} cm  ·  {_picks.Sum(k => k.Value.Pieces.Sum(n => Loose(k.Value.Shape).Triangles[n])):N0} triangles\nOf {string.Join(", ", _picks.Keys.Select(id => _project![id]!.Label).Distinct())}";
        foreach (var (id, on) in _picks)
        {
            var loose = Loose(on.Shape);
            for (int m = 0; m < on.Shape.Meshes.Count; m++)
            {
                var some = loose.Of(on.Shape.Meshes, m, on.Pieces);
                if (some.Count == 0) continue;
                var whole = on.Shape.Meshes[m].Geometry;
                var geometry = new MeshGeometry3D { Positions = whole.Positions, Normals = whole.Normals, TriangleIndices = new IntCollection(some) };
                geometry.UpdateBounds();
                var view = new MeshGeometryModel3D
                {
                    Geometry = geometry, CullMode = SDX.Direct3D11.CullMode.None, DepthBias = -200, HxTransform3D = X(Shown(_project![id]!)), IsHitTestVisible = false,
                    Material = PlainMaterial(new SDX.Color4(1, 0.72f, 0.1f, 1), true)
                };
                _pickViews.Add((id, view));
                _viewport?.Items.Add(view);
            }
        }
    }

    private async void RemovePieces_Click(object sender, RoutedEventArgs e) => await CutAsync(keep: false);

    private async void OwnPart_Click(object sender, RoutedEventArgs e) => await CutAsync(keep: true);

    /// <summary>Cuts the picked pieces off their parts: gone, or (<paramref name="keep"/>) as parts of their own to go on with.</summary>
    private async Task CutAsync(bool keep)
    {
        if (_project is not { } project || Held || _picks.Count == 0) return;
        var jobs = _picks.Select(k => (Part: project[k.Key]!, k.Value.Shape, Loose: Loose(k.Value.Shape), k.Value.Pieces)).ToList();
        SetBusy("Cutting…");
        try
        {
            var files = await Task.Run(() => jobs.Select(j =>
            {
                if (j.Pieces.Count == j.Loose.Count) return (Left: null, Taken: null);   // all of it
                string Write(bool others) => LoosePieces.Write(j.Shape.Scene, j.Shape.Meshes, j.Shape.Meshes.Select((_, m) => j.Loose.Of(j.Shape.Meshes, m, j.Pieces, others)).ToList());
                return ((string? Left, string? Taken))(Write(true), keep ? Write(false) : null);
            }).ToList());
            PartSource With(PartSource s, string file) => s with { From = file, Pieces = Array.Empty<string>() };
            var cuts = new Dictionary<int, (PartState? Left, PartState? Taken)>();
            foreach (var (j, f) in jobs.Zip(files))
            {
                if (f.Left == null)
                {
                    cuts[j.Part.Id] = keep ? (j.Part, null) : (null, null);
                    continue;
                }
                // each has a centre of its own: it is posed about that one from now on, and stays where it is
                async Task<PartState> Posed(PartState p)
                {
                    var shape = await ShapeAsync(p.Source!);
                    if (p.Pose.IsNone) return p;
                    var centre = Vector3.Transform((shape.Min + shape.Max) / 2, p.Fit);
                    return p with { Pose = p.Pose with { Move = Vector3.Transform(centre, p.Pose.Matrix(Pivot(j.Part))) - centre } };
                }
                var rest = await Posed(j.Part with { Source = With(j.Part.Source!, f.Left) });
                var taken = f.Taken == null ? null : await Posed(j.Part with { Source = With(j.Part.Source!, f.Taken), Label = j.Part.Label.EndsWith(" (piece)") ? j.Part.Label : $"{j.Part.Label} (piece)", Replaces = Array.Empty<string>() });
                cuts[j.Part.Id] = (rest, taken);
            }
            if (_project != project) return;
            var made = project.Cut(cuts);
            _picks.Clear();
            if (keep)
            {
                SetMode(GizmoMode.Move);
                _selection.Clear();
                _selection.AddRange(made.Concat(cuts.Where(c => c.Value is { Left: not null, Taken: null }).Select(c => c.Key)));
            }
            Edited();
        }
        catch (Exception ex)
        {
            App.Log($"parts: cut: {ex}");
            await App.ShowMessageAsync("The part could not be cut", ex.Message);
        }
        finally { SetBusy(null); ShowPieces(); }
    }
}
