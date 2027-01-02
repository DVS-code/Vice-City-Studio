using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using HelixToolkit.SharpDX.Core.Model;
using HelixToolkit.SharpDX.Core.Model.Scene;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using GTA6TechStudio.Services.World;
using Mesh = HelixToolkit.SharpDX.Core.MeshGeometry3D;
using SDX = SharpDX;

namespace GTA6TechStudio.Services.Render;

/// <summary>What is known of a model's geometry, whatever material a page has put on it.</summary>
internal sealed class Known
{
    private static readonly ConditionalWeakTable<HelixToolkit.SharpDX.Core.Geometry3D, Known> All = new();

    public string Piece { get; private init; } = "";
    public ViewMaterial Material { get; private init; } = null!;
    public bool Transparent { get; private init; }
    /// <summary>It is of a vehicle; and what its material has is the car's paint.</summary>
    public bool Car { get; private init; }
    public bool Paint { get; private init; }
    /// <summary>What it is made of was told point by point, so no name has to tell it.</summary>
    public bool Sure { get; private init; }
    /// <summary>Its triangles are there twice, facing either way.</summary>
    public bool Shell => (_shell ??= Geometry is { } g && g.TryGetTarget(out var m) && CarSurface.IsShell(m)) == true;
    private bool? _shell;
    private WeakReference<Mesh>? Geometry { get; init; }

    public static Known? Of(HelixToolkit.SharpDX.Core.Geometry3D? g) => g != null && All.TryGetValue(g, out var k) ? k : null;

    /// <summary>Remembers a scene's geometries.</summary>
    public static void Keep(ViewScene scene)
    {
        static bool Wheel(ViewMesh m) => m.Piece.StartsWith("wheel ", StringComparison.OrdinalIgnoreCase);
        bool sure = scene.Materials.Any(m => m.Name.StartsWith("finish ")), car = sure || scene.Meshes.Any(m => Wheel(m) || m.Surfaces != null || m.Piece is "bodyshell" or "chassis");
        // the colour most of the body has
        var paint = !car ? null : scene.Meshes.Where(m => !Wheel(m) && !m.Transparent && scene.Materials[m.MaterialIndex] is { BaseColorImage: null } l && !l.Name.StartsWith("finish "))
            .GroupBy(m => scene.Materials[m.MaterialIndex].Factor).OrderByDescending(g => g.Sum(m => m.Triangles)).Select(g => (SDX.Color4?)g.Key).FirstOrDefault();
        foreach (var m in scene.Meshes)
        {
            var look = scene.Materials[m.MaterialIndex];
            All.AddOrUpdate(m.Geometry, new Known
            {
                Piece = m.Piece.ToLowerInvariant(), Material = look, Transparent = m.Transparent, Car = car, Sure = sure, Geometry = new(m.Geometry),
                Paint = paint != null && look.BaseColorImage == null && look.Factor == paint && !look.Name.StartsWith("finish ") && !Wheel(m)
            });
        }
    }
}

/// <summary>
/// A page's 3D scene drawn by the <see cref="CarRenderer"/>. It reads the elements the page has for its other view, each frame, so what the page moves,
/// paints or hides shows here too; and it draws only what has changed.
/// </summary>
public sealed class CarView : IDisposable
{
    private readonly Grid _host;
    private readonly OrbitCamera _orbit;
    private readonly Func<IEnumerable<Element3D>> _items;
    private readonly SwapChainPanel _panel;
    private readonly CarRenderer _renderer;
    private readonly Dictionary<GeometryNode, (object? Geometry, object? Material, SDX.Color4 Colour, SDX.Color4 Glow, object? Picture, bool Through, Look Look)> _looks = new(ReferenceEqualityComparer.Instance);
    private List<Placed> _shown = new(), _next = new();
    private List<SparkLine> _sparksShown = new(), _sparks = new();
    private GizmoPaint _toolsShown = new(), _tools = new();
    private Glint? _flashShown;
    private Matrix4x4 _toRoom = Matrix4x4.Identity;
    private float _scale = 1;
    private (Vector3, bool) _plan;
    private HashSet<object> _fitted = new(ReferenceEqualityComparer.Instance);
    private int _failed;

    /// <summary>The dyno's own floor and pits, in the car's space; null: the car stands on its wheels in a room made for its size.</summary>
    public (SDX.BoundingBox Car, IReadOnlyList<Pit> Pits)? Place { get; set; }

    /// <summary>The first picture is there.</summary>
    public event Action? Drawn;
    /// <summary>It can't draw, and has stopped.</summary>
    public event Action<Exception>? Failed;

#if DEBUG
    internal double Cost { get; private set; }
    /// <summary>A folder that each frame is written to, for a test that looks for flicker.</summary>
    internal string? Film { get; set; }
    internal int Filmed { get; set; }
    internal int FilmLength { get; set; }
    internal Action<int>? FilmStep { get; set; }
    internal static CarView? Latest { get; private set; }
    /// <summary>How often what the page has was other than before.</summary>
    internal int Changes { get; private set; }
    internal string Told => $"{_renderer.Told}, read and drawn in {Cost:0.0} ms, floor {_plan}";
    internal bool Settled => !_renderer.Settling && !_renderer.Reading;
#endif

    /// <summary>To be made on the window's thread, after <see cref="CarRenderer.PrepareAsync"/>.</summary>
    public CarView(Grid host, OrbitCamera orbit, Func<IEnumerable<Element3D>> items)
    {
        (_host, _orbit, _items) = (host, orbit, items);
        _panel = new SwapChainPanel { IsHitTestVisible = false };
        _renderer = new CarRenderer(_panel);
        host.Children.Insert(0, _panel);
#if DEBUG
        Latest = this;
#endif
        CompositionTarget.Rendering += Tick;
    }

    private void Tick(object? sender, object e)
    {
        if (_panel.ActualWidth < 8) return;
        // on a tab that isn't shown
        for (DependencyObject? at = _host; at is UIElement up; at = VisualTreeHelper.GetParent(at)) if (up.Visibility != Visibility.Visible) return;
        var clock = Stopwatch.StartNew();
        try
        {
            Read();
#if DEBUG
            if (Film is { } film) { Draw(Path.Combine(film, $"{Filmed:000}.raw")); if (++Filmed >= FilmLength) Film = null; else FilmStep?.Invoke(Filmed); }
            else
#endif
            Draw(null);
        }
        catch (Exception ex)
        {
            App.Log($"rendered view: {ex}");
            // a lost graphics device stays lost
            if (++_failed < 3) return;
            CompositionTarget.Rendering -= Tick;
            Failed?.Invoke(ex);
            return;
        }
#if DEBUG
        Cost = Cost * 0.9 + clock.Elapsed.TotalMilliseconds * 0.1;
#endif
        if (Drawn is { } told) { Drawn = null; told(); }
    }

    private void Draw(string? onto) =>
        _renderer.Draw(Vector3.Transform(_orbit.Position, _toRoom), _orbit.Forward, Vector3.UnitY, _orbit.Lens * MathF.PI / 180, onto);

    // ---------- reading the page's scene ----------

    private static Matrix4x4 N(in SDX.Matrix m) => new(m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44);

    private void Read()
    {
        _next.Clear();
        _sparks.Clear();
        _tools.Clear();
        Glint? flash = null;
        foreach (var item in _items())
        {
            // its node isn't told of this
            if (item.Visibility != Visibility.Visible) continue;
            if (item.SceneNode is LightNode) { if (item.SceneNode is PointLightNode p && p.Visible && p.Color.Red + p.Color.Green + p.Color.Blue > 0.01f) flash = new Glint(new(p.Position.X, p.Position.Y, p.Position.Z), p.Range, Linear(p.Color, 5)); }
            else Walk(item.SceneNode, Matrix4x4.Identity, item.Tag as string);
        }
        Fit();
        for (int i = 0; i < _next.Count; i++) _next[i] = _next[i] with { At = _next[i].At * _toRoom };
        for (int i = 0; i < _sparks.Count; i++) _sparks[i] = _sparks[i] with { A = Vector3.Transform(_sparks[i].A, _toRoom), B = Vector3.Transform(_sparks[i].B, _toRoom) };
        for (int i = 0; i < _tools.Lines.Count; i++) { var l = _tools.Lines[i]; _tools.Lines[i] = l with { From = Vector3.Transform(l.From, _toRoom), To = Vector3.Transform(l.To, _toRoom) }; }
        for (int i = 0; i < _tools.Corners.Count; i++) { var c = _tools.Corners[i]; _tools.Corners[i] = c with { At = Vector3.Transform(c.At, _toRoom) }; }
        if (flash is { } f) flash = f with { At = Vector3.Transform(f.At, _toRoom) };
        if (_next.SequenceEqual(_shown) && _sparks.SequenceEqual(_sparksShown) && flash == _flashShown && _tools.Lines.SequenceEqual(_toolsShown.Lines) && _tools.Corners.SequenceEqual(_toolsShown.Corners)) return;
#if DEBUG
        Changes++;
#endif
        (_shown, _next, _sparksShown, _sparks, _toolsShown, _tools, _flashShown) = (_next, _shown, _sparks, _sparksShown, _tools, _toolsShown, flash);
        _renderer.Show(_shown, _sparksShown, _toolsShown, flash);
        if (_looks.Count > _shown.Count * 2 + 64) _looks.Clear();
    }

    private void Walk(SceneNode node, Matrix4x4 at, string? tag)
    {
        if (!node.Visible || tag == SceneViewport.GridTag) return;
        at = N(node.ModelMatrix) * at;
        if (node is GroupNode group)
        {
            foreach (var child in group.Items) Walk(child, at, tag);
            return;
        }
        if (node is LineNode line && line.Geometry is HelixToolkit.SharpDX.Core.LineGeometry3D lines && lines.Positions != null && lines.Indices != null)
        {
            var c = (line.Material as LineMaterialCore)?.LineColor ?? SDX.Color4.White;
            float wide = (line.Material as LineMaterialCore)?.Thickness ?? 1;
            bool spark = tag == SceneViewport.SparkTag, own = lines.Colors?.Count == lines.Positions.Count;
            for (int i = 0; i + 1 < lines.Indices.Count; i += 2)
            {
                var (a, b) = (lines.Positions[lines.Indices[i]], lines.Positions[lines.Indices[i + 1]]);
                uint colour = Pack(own ? lines.Colors![lines.Indices[i]] : c);
                var (from, to) = (Vector3.Transform(new Vector3(a.X, a.Y, a.Z), at), Vector3.Transform(new Vector3(b.X, b.Y, b.Z), at));
                if (spark) _sparks.Add(new SparkLine(from, wide, to, colour)); else _tools.Lines.Add(new(from, wide, to, colour));
            }
            return;
        }
        if (node is not MeshNode { Geometry: Mesh mesh } model || mesh.Positions == null) return;
        // the page's tools, and the marks of lamps, which nothing hides
        if (model.RenderOrder >= 10000 || model.DepthBias <= -50_000)
        {
            var (colour, glow, _, _) = Of(model.Material);
            uint c = Pack(new SDX.Color4(MathF.Max(colour.Red, glow.Red), MathF.Max(colour.Green, glow.Green), MathF.Max(colour.Blue, glow.Blue), colour.Alpha));
            foreach (int i in mesh.TriangleIndices) { var p = mesh.Positions[i]; _tools.Corners.Add(new(Vector3.Transform(new Vector3(p.X, p.Y, p.Z), at), c)); }
            return;
        }
        _next.Add(new Placed(mesh, at, LookOf(model)));
    }

    private static uint Pack(SDX.Color4 c)
    {
        static uint B(float v) => (uint)(Math.Clamp(v, 0, 1) * 255 + 0.5f);
        return B(c.Red) | B(c.Green) << 8 | B(c.Blue) << 16 | B(c.Alpha) << 24;
    }

    private static float Linear(float v) => v <= 0.04045f ? MathF.Max(v, 0) / 12.92f : MathF.Pow((v + 0.055f) / 1.055f, 2.4f);
    private static Vector3 Linear(SDX.Color4 c, float by = 1) => new Vector3(Linear(c.Red), Linear(c.Green), Linear(c.Blue)) * by;
    private static Vector4 Whole(Vector3 c, float a = 1) => new(c, a);

    private static (SDX.Color4 Colour, SDX.Color4 Glow, HelixToolkit.SharpDX.Core.TextureModel? Picture, HelixToolkit.SharpDX.Core.TextureModel? Bump) Of(MaterialCore? m) => m switch
    {
        PBRMaterialCore p => (p.AlbedoColor, p.EmissiveColor, p.RenderAlbedoMap ? p.AlbedoMap : null, p.RenderNormalMap ? p.NormalMap : null),
        PhongMaterialCore p => (p.DiffuseColor, p.EmissiveColor, p.DiffuseMap, p.NormalMap),
        DiffuseMaterialCore d => (d.DiffuseColor, default, d.DiffuseMap, null),
        _ => (new SDX.Color4(0.5f, 0.5f, 0.5f, 1), default, null, null),
    };

    private Look LookOf(MeshNode model)
    {
        var m = model.Material;
        var (colour, glow, picture, bump) = Of(m);
        bool through = model.IsTransparent;
        if (_looks.TryGetValue(model, out var had) && had.Geometry == model.Geometry && had.Material == m && had.Colour == colour && had.Glow == glow && had.Picture == picture && had.Through == through) return had.Look;
        var look = Made(model, m, Known.Of(model.Geometry), colour, glow, picture, bump, through);
        // a sticker on a window: nothing past its picture's edges
        if (m is PhongMaterialCore { DiffuseMapSampler.AddressU: SDX.Direct3D11.TextureAddressMode.Border }) look = look with { Flags = look.Flags | LookFlags.Once };
        _looks[model] = (model.Geometry, m, colour, glow, picture, through, look);
        return look;
    }

    /// <summary>What a piece is made of: by its physical material where the page has one, else by what is known of it.</summary>
    private static Look Made(MeshNode model, MaterialCore? m, Known? known, SDX.Color4 colour, SDX.Color4 glow, HelixToolkit.SharpDX.Core.TextureModel? picture, HelixToolkit.SharpDX.Core.TextureModel? bump, bool through)
    {
        var both = model.CullMode == SDX.Direct3D11.CullMode.None && known?.Shell != true ? LookFlags.BothSides : 0;
        if (m is DiffuseMaterialCore { EnableUnLit: true })
            return new Look(Whole(Linear(colour), colour.Alpha), Glow: new Vector3(through ? 1.8f : 2.5f), Flags: LookFlags.Unlit | LookFlags.BothSides | (through ? LookFlags.Laid : 0), Picture: picture);
        var physical = m as PBRMaterialCore;
        var tone = physical != null ? new Vector3(colour.Red, colour.Green, colour.Blue) : Linear(colour);
        var shine = physical != null ? new Vector3(glow.Red, glow.Green, glow.Blue) : Linear(glow);
        string piece = known?.Piece ?? "";
        // what is printed on a converted car, over its paint and its trim
        if (picture != null && known != null && (piece.Contains("livery") || known.Material.Name.Contains("livery", StringComparison.OrdinalIgnoreCase)))
            return new Look(Whole(tone), 0.35f, 0, 0.6f, shine, both | (through ? LookFlags.Laid : 0), picture, bump);
        if (known is { Car: true })
        {
            if (known.Transparent && through) return new Look(new Vector4(0.012f, 0.014f, 0.016f, 0.42f), 0.02f, Glow: shine, Flags: LookFlags.Glass | LookFlags.BothSides);
            bool lamp = piece.Contains("light") || piece.Contains("indicator"), glass = piece.Contains("glass");
            // the lenses of the lamps: what is behind them is seen
            if (lamp && glass)
            {
                bool red = piece.Contains("brake") || piece.Contains("tail") || piece.Contains("bootlight"), amber = piece.Contains("indicator") && !piece.Contains("_lm") && !piece.Contains("_rm");
                return new Look(red ? new Vector4(0.42f, 0.006f, 0.008f, 0.72f) : amber ? new Vector4(0.5f, 0.42f, 0.36f, 0.12f) : new Vector4(0.5f, 0.52f, 0.55f, 0.08f), 0.03f, Glow: shine, Flags: LookFlags.Glass | LookFlags.BothSides);
            }
            if (lamp && picture == null) return new Look(Whole(new Vector3(0.62f, 0.63f, 0.65f)), 0.2f, 0.9f, Glow: shine, Bump: bump, Flags: both);
        }
        if (physical != null) return new Look(Whole(tone, colour.Alpha), (float)physical.RoughnessFactor, (float)physical.MetallicFactor, physical.ClearCoatStrength, shine, both | (through ? picture != null ? LookFlags.Laid : LookFlags.Glass : 0), picture, bump);
        if (through) return new Look(Whole(tone, colour.Alpha), picture != null ? 0.35f : 0.04f, Glow: shine, Flags: both | (picture != null ? LookFlags.Laid : LookFlags.Glass), Picture: picture, Bump: bump);
        Look Is(float rough, float metal = 0, float coat = 0) => new(Whole(tone), rough, metal, coat, shine, both, picture, bump);
        if (known == null) return Is(0.3f, 0.1f, 0.6f);
        if (known.Material.Name.StartsWith("finish ") && CarSurface.Named(known.Material.Name[7..]) is { } finish) return Is(finish.Rough, finish.Metal, finish.Coat);
        if (known.Car)
        {
            if (piece.StartsWith("wheel ")) return known.Material.Factor.Red > 0.06f || known.Material.Factor.Red < 0.03f ? Is(0.26f, 0.85f) : Is(0.8f);
            if (known.Paint) return !known.Sure && picture == null && DynoRoom.IsTrim(piece) ? new Look(Whole(new Vector3(0.022f, 0.023f, 0.025f)), 0.6f, Glow: shine, Flags: both, Bump: bump) : Is(0.28f, 0.25f, 1);
            // a plain white piece has lost its picture
            if (picture == null && known.Material.BaseColorImage == null && known.Material.Factor is { Red: > 0.8f, Green: > 0.8f }) return Is(0.3f, 0.5f) with { Colour = Whole(new Vector3(0.35f, 0.36f, 0.38f)) };
            return Is(0.5f, 0.05f);
        }
        // a model from elsewhere says it itself, or its names do
        string name = known.Material.Name.ToLowerInvariant();
        bool Named(params string[] any) => any.Any(a => name.Contains(a) || piece.Contains(a));
        if (Named("carpaint", "car_paint", "paint", "bodycolor", "livery", "lacquer")) return Is(0.28f, 0.25f, 1);
        if (Named("chrome", "mirror")) return Is(0.1f, 1);
        if (Named("tyre", "tire", "rubber")) return Is(0.8f);
        if (Named("rim", "wheel", "alloy", "metal", "steel", "caliper", "disc", "exhaust")) return Is(0.3f, 0.8f);
        return Is(known.Material.Roughness is > 0.05f and < 0.95f ? known.Material.Roughness : 0.5f, known.Material.Metal is > 0 and < 0.95f ? known.Material.Metal : 0);
    }

    // ---------- where it stands ----------

    /// <summary>
    /// Puts the model on the workshop's floor, on its wheels when it has any, and makes the room for its size. A model that moves or turns stays
    /// where it is put: only other models make a new place.
    /// </summary>
    private void Fit()
    {
        var geometries = _next.Where(t => (t.Look.Flags & LookFlags.Unlit) == 0).Select(t => (object)t.Mesh);
        SDX.BoundingBox car;
        if (Place is { } given) car = given.Car;
        else
        {
            var now = new HashSet<object>(geometries, ReferenceEqualityComparer.Instance);
            if (now.Count == 0 && _plan.Item1 != default || now.Count > 0 && now.SetEquals(_fitted)) return;
            _fitted = now;
            var (min, max, low, wheels) = (new Vector3(float.MaxValue), new Vector3(float.MinValue), float.MaxValue, 0);
            foreach (var t in _next)
            {
                if ((t.Look.Flags & LookFlags.Unlit) != 0) continue;
                var b = t.Mesh.Bound;
                var (lo, hi) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
                for (int i = 0; i < 8; i++)
                {
                    var c = Vector3.Transform(new Vector3((i & 1) == 0 ? b.Minimum.X : b.Maximum.X, (i & 2) == 0 ? b.Minimum.Y : b.Maximum.Y, (i & 4) == 0 ? b.Minimum.Z : b.Maximum.Z), t.At);
                    (lo, hi) = (Vector3.Min(lo, c), Vector3.Max(hi, c));
                }
                (min, max) = (Vector3.Min(min, lo), Vector3.Max(max, hi));
                if (Known.Of(t.Mesh)?.Piece.StartsWith("wheel ") == true) (low, wheels) = (MathF.Min(low, lo.Y), wheels + 1);
            }
            if (now.Count == 0) (min, max, low) = (new Vector3(-1, 0, -2.3f), new Vector3(1, 1.3f, 2.3f), 0);
            float under = wheels > 0 ? low : min.Y;
            car = new SDX.BoundingBox(new(min.X, under, min.Z), new(max.X, max.Y, max.Z));
        }
        var size = new Vector3(car.Maximum.X - car.Minimum.X, car.Maximum.Y - car.Minimum.Y, car.Maximum.Z - car.Minimum.Z);
        float most = MathF.Max(size.X, MathF.Max(size.Y, size.Z));
        _scale = most > 16 ? 16 / most : most is < 1.2f and > 1e-4f ? 1.2f / most : 1;
        _toRoom = Matrix4x4.CreateTranslation(-(car.Minimum.X + car.Maximum.X) / 2, -car.Minimum.Y, -(car.Minimum.Z + car.Maximum.Z) / 2) * Matrix4x4.CreateScale(_scale);
        size = Workshop.Stepped(size * _scale);
        if (_plan == (size, true)) return;
        _plan = (size, true);
        var middle = new Vector2((car.Minimum.X + car.Maximum.X) / 2, (car.Minimum.Z + car.Maximum.Z) / 2);
        _renderer.Show(Workshop.Make(size, Place?.Pits.Select(p => new Pit(p.Lo - middle, p.Hi - middle)).ToList()));
    }

    /// <summary>Another place, or another car at it.</summary>
    public void Replace() => (_plan, _fitted) = (default, new(ReferenceEqualityComparer.Instance));

#if DEBUG
    internal void Save(string file) { Read(); Draw(file); }
#endif

    public void Dispose()
    {
        CompositionTarget.Rendering -= Tick;
        _host.Children.Remove(_panel);
        _renderer.Dispose();
    }
}

/// <summary>
/// The Render car button in the corner of a page's 3D view: on, the <see cref="CarView"/> shows in the view's place. Which it is holds for all pages.
/// </summary>
public sealed class RenderSwitch : IDisposable
{
    private readonly Grid _host;
    private readonly Viewport3DX _viewport;
    private readonly OrbitCamera _orbit;
    private readonly Microsoft.UI.Xaml.Controls.Primitives.ToggleButton _button;
    private CarView? _view;
    private bool _held, _gone;
    private int _turn;

    public RenderSwitch(Grid host, Viewport3DX viewport, OrbitCamera orbit)
    {
        (_host, _viewport, _orbit) = (host, viewport, orbit);
        _button = new() { Content = "Render car", IsChecked = App.Settings.RenderCars, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 10, 10, 0) };
        ToolTipService.SetToolTip(_button, "Shows the car rendered in a workshop");
        _button.Click += (_, _) =>
        {
            App.Settings.RenderCars = _button.IsChecked == true;
            App.Settings.Save();
            _ = ShowAsync();
        };
        host.Children.Add(_button);
#if DEBUG
        Latest = this;
#endif
        _ = ShowAsync();
    }

    /// <summary>The page shows something that only its own view has, as the lamps at night.</summary>
    public bool Held { get => _held; set { if (_held == value) return; _held = value; _button.IsEnabled = !value; _ = ShowAsync(); } }

    public bool On => _view != null;
#if DEBUG
    internal CarView? View => _view;
    internal static RenderSwitch? Latest { get; private set; }
    internal void TestTurn(float by) => _orbit.TestTurn(by);
    internal void Set(bool on) { App.Settings.RenderCars = on; _button.IsChecked = on; _ = ShowAsync(); }
#endif

    private async Task ShowAsync()
    {
        int turn = ++_turn;
        bool on = App.Settings.RenderCars && !_held && !_gone;
        if (on == (_view != null)) return;
        if (!on)
        {
            _view!.Dispose();
            _view = null;
            Own(true);
            return;
        }
        try
        {
            await CarRenderer.PrepareAsync();
            if (turn != _turn || _gone) return;
            _view = new CarView(_host, _orbit, () => _viewport.Items);
            // until its first picture is there, the page's own view stays
            Canvas.SetZIndex(_viewport, 0);
            _view.Drawn += () => Own(false);
            _view.Failed += ex => Stop(ex);
        }
        catch (Exception ex) { Stop(ex); }
    }

    private void Stop(Exception ex)
    {
        App.Log($"Render car: {ex}");
        try { _view?.Dispose(); } catch (Exception e) { App.Log($"Render car: {e.Message}"); }
        _view = null;
        Own(true);
        _button.IsChecked = false;
        ToolTipService.SetToolTip(_button, "This graphics card could not render the car");
    }

    private void Own(bool shown)
    {
        _viewport.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        if (_viewport.RenderHost is { } render) render.IsRendering = shown;
        if (shown) _orbit.Apply();
    }

    public void Dispose()
    {
        _gone = true;
        _turn++;
        _view?.Dispose();
        _view = null;
        _host.Children.Remove(_button);
    }
}
