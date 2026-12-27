using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using N = System.Numerics.Vector3;
using Q = System.Numerics.Quaternion;
using SDX = SharpDX;
using V = SharpDX.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>
/// The backfire in the dyno cell: at each exhaust the game's own effect, painted from its recipe (<see cref="BackfireFlame"/>) as it is seen from where
/// the camera is, with its sparks, which the game leaves orange, and its light.
/// </summary>
public sealed partial class DynoRoom
{
    /// <summary>An exhaust's mouth, the turn from +z to the way it blows, and what its flame is shown on.</summary>
    private sealed record Flame(V At, Q Turn, MeshGeometryModel3D Model, DiffuseMaterial Material);

    /// <summary>What the game draws the flame with, read once; null: not read, and there is no flame.</summary>
    public static FlamePictures? Pictures { get; set; }

    private readonly List<Flame> _flames = new();
    /// <summary>The backfires out or to come, and which exhaust each is at.</summary>
    private readonly List<(BackfireFlame Fire, int At)> _fires = new();
    private readonly Random _random = new();
    private PointLight3D? _flash;
    private LineGeometryModel3D? _sparkModel;
    private double[]? _flameColour;
    private float _flameSize = 1, _flameLife = 1;
    private float? _held;
    /// <summary>What a flame's quad shows while there is none: without a picture it would be white until the first has been taken in.</summary>
    private static readonly TextureModel Clear4 = new(new SDX.Color4[16], 4, 4);

    /// <summary>What the flames were placed by, for the app's tests.</summary>
    public string FlameNote { get; private set; } = "";
    /// <summary>The longest that moving the flames on took, in milliseconds, for the app's tests.</summary>
    public double FlameCost { get; private set; }
    /// <summary>How fast the flames' time goes, for the app's tests.</summary>
    public float Pace { get; set; } = 1;

    /// <summary>
    /// A flame at each of the bones the game blows its own from (the exhausts of the Part Editor's Lights and places tab), the way the bone has it.
    /// </summary>
    private void MakeFlames(ViewScene car, IReadOnlyList<SceneLight>? places)
    {
        var mouths = new List<(V At, Q Turn)>();
        foreach (var p in places ?? Array.Empty<SceneLight>())
        {
            if (!p.Bone.StartsWith("exhaust", StringComparison.OrdinalIgnoreCase) || p.Place.Length != 16) continue;
            // one that is off has no size
            var way = new N(p.Place[8], p.Place[9], p.Place[10]);
            var at = new V(p.Place[12], p.Place[13], p.Place[14]);
            if (way.Length() < 0.1f || mouths.Any(m => (m.At - at).Length() < 0.03f)) continue;
            way = N.Normalize(way);
            float along = Math.Clamp(way.Z, -1, 1);
            var axis = N.Cross(N.UnitZ, way);
            mouths.Add((at, axis.Length() < 1e-4f ? along > 0 ? Q.Identity : Q.CreateFromAxisAngle(N.UnitY, MathF.PI) : Q.CreateFromAxisAngle(N.Normalize(axis), MathF.Acos(along))));
        }
        FlameNote = $"{mouths.Count} exhaust bones: {string.Join("; ", mouths.Select(m => $"{m.At.X:0.00},{m.At.Y:0.00},{m.At.Z:0.00} blows {N.Transform(N.UnitZ, m.Turn):0.00}"))}";
        // a model whose bones aren't known, or a vehicle without any
        bool off = places?.Any(p => p.Bone.StartsWith("exhaust", StringComparison.OrdinalIgnoreCase)) == true;
        if (mouths.Count == 0 && !off) mouths.AddRange(TailPipes(car).Select(t => (t, Q.Identity)));

        foreach (var (at, turn) in mouths)
        {
            var material = new DiffuseMaterial { EnableUnLit = true, DiffuseMap = Clear4 };
            var m = new MeshBuilder(true, true);
            m.AddQuad(new V(-1, -1, 0), new V(1, -1, 0), new V(1, 1, 0), new V(-1, 1, 0), new SDX.Vector2(0, 1), new SDX.Vector2(1, 1), new SDX.Vector2(1, 0), new SDX.Vector2(0, 0));
            var model = new MeshGeometryModel3D { Geometry = m.ToMesh(), Material = material, IsTransparent = true, IsThrowingShadow = false, CullMode = SDX.Direct3D11.CullMode.None, HxTransform3D = SDX.Matrix.Scaling(0.001f) * SDX.Matrix.Translation(at) };
            _body!.Children.Add(model);
            _flames.Add(new Flame(at, turn, model, material));
        }
        if (mouths.Count == 0) return;
        var lit = mouths.Select(m => m.At + Turned(m.Turn, N.UnitZ) * 0.2f).Aggregate((a, b) => a + b) / mouths.Count;
        _flash = new PointLight3D { Position = lit, Attenuation = new V(1, 0, 4), Range = 4, Color = Windows.UI.Color.FromArgb(255, 0, 0, 0) };
        Add(_flash);
        _sparkModel = new LineGeometryModel3D { Color = Microsoft.UI.Colors.White, Thickness = 1.6, Visibility = Visibility.Collapsed };
        Add(_sparkModel);
    }

    private static V Turned(Q turn, N way) => N.Transform(way, turn) is var v ? new V(v.X, v.Y, v.Z) : default;

    /// <summary>
    /// The back end of each piece called exhaust… or muffler… that reaches the back of the car, or the middle of the back when it has none.
    /// </summary>
    private static List<V> TailPipes(ViewScene car)
    {
        float back = car.Bounds.Maximum.Z;
        var tips = new List<V>();
        bool Pipe(string piece) => piece.Contains("exhaust", StringComparison.OrdinalIgnoreCase) || piece.Contains("muffler", StringComparison.OrdinalIgnoreCase);
        foreach (var piece in car.Meshes.Where(m => Pipe(m.Piece) && m.Geometry.Positions?.Count > 0).GroupBy(m => m.Piece))
        {
            var points = piece.SelectMany(m => m.Geometry.Positions).ToList();
            float end = points.Max(p => p.Z);
            if (end < back - 0.7f) continue;
            // the pipe's mouth: the points at its very end, one on either side when it is a pair
            foreach (var side in points.Where(p => p.Z > end - 0.04f).GroupBy(p => MathF.Round(p.X / 0.25f)))
                tips.Add(new V(side.Average(p => p.X), side.Average(p => p.Y), side.Max(p => p.Z)));
        }
        tips = tips.GroupBy(t => (MathF.Round(t.X / 0.12f), MathF.Round(t.Y / 0.12f))).Select(g => g.MaxBy(t => t.Z)).Take(8).ToList();
        if (tips.Count == 0) tips.Add(new V(0, car.Bounds.Minimum.Y + 0.3f, back));
        return tips;
    }

    /// <summary>Where the first exhaust ends, for the app's tests.</summary>
    public V? FirstExhaust => _flames.Count > 0 ? _flames[0].At : null;

    /// <summary>The flame's colour (null: the game's own) and its size against the game's.</summary>
    public void FlameLook(double[]? colour, float size, float life) => (_flameColour, _flameSize, _flameLife) = (colour, size, life);

    /// <summary>A backfire at every exhaust, after <paramref name="delay"/> seconds, which the sound takes to be heard. The game plays its effect once a pop.</summary>
    public void Fire(float delay, int? seed = null)
    {
        if (Pictures == null) return;
        _held = null;
        var random = seed is { } s ? new Random(s) : _random;
        for (int i = 0; i < _flames.Count; i++) _fires.Add((new BackfireFlame(Pictures, _flameSize, _flameLife, delay, random), i));
    }

    /// <summary>One backfire kept as it is <paramref name="age"/> seconds after it began, for a picture; null lets it go.</summary>
    public void Hold(float? age, int seed)
    {
        _fires.Clear();
        if (age != null) Fire(0, seed);
        _held = age;
    }

    /// <summary>Whether a flame or a spark is out, or to come.</summary>
    public bool Firing => _fires.Count > 0;

    /// <summary>Moves the flames and the sparks on by <paramref name="dt"/> seconds.</summary>
    public void Animate(float dt)
    {
        var clock = System.Diagnostics.Stopwatch.StartNew();
        foreach (var (fire, _) in _fires) fire.Age = _held ?? fire.Age + dt * Pace;
        _fires.RemoveAll(f => f.Fire.Over);
        // the strongest channel 1, as the mod writes it
        float most = _flameColour == null ? 1 : (float)Math.Max(0.001, _flameColour.Max());
        var tint = _flameColour?.Select(c => (float)c / most).ToArray();
        float light = 0, far = 0;
        // the latest at each exhaust, when one is out already
        var now = _flames.Select((f, i) => (Flame: f, Fire: _fires.LastOrDefault(o => o.At == i && o.Fire.Age >= 0).Fire)).Select(o => (o.Flame, o.Fire, Seen: o.Fire == null ? default : Seen(o.Flame, o.Fire))).ToList();
        var pictures = new SDX.Color4[now.Count][];
        Parallel.For(0, now.Count, i =>
        {
            if (now[i].Fire is { } fire && now[i].Seen is var v) pictures[i] = fire.Paint(v.W, v.H, v.Towards, v.Along, v.Sky, tint, _floor - now[i].Flame.At.Y);
        });
        for (int i = 0; i < now.Count; i++)
        {
            var (f, fire, seen) = now[i];
            if (fire == null)
            {
                if (f.Material.DiffuseMap != Clear4) f.Material.DiffuseMap = Clear4;
                continue;
            }
            f.Material.DiffuseMap = new TextureModel(pictures[i], seen.W, seen.H);
            f.Model.HxTransform3D = seen.Place;
            var (power, range) = fire.Light();
            (light, far) = (Math.Max(light, power), Math.Max(far, range));
        }
        if (_flash != null)
        {
            var orange = Pictures?.Recipe.Top.Light;
            byte Of(int channel) => (byte)Math.Clamp((tint?[channel] ?? orange?.At(0, channel) ?? 0) * light * 255, 0, 255);
            _flash.Color = Windows.UI.Color.FromArgb(255, Of(0), Of(1), Of(2));
            _flash.Range = Math.Max(0.1f, far * 2);
        }
        ShowSparks();
        FlameCost = Math.Max(FlameCost, clock.Elapsed.TotalMilliseconds);
    }

    /// <summary>How the camera sees a backfire: in the flame's own space, where it blows towards +z, the way to the camera, where the flame's way goes on its picture and which way is up; the picture's size in pixels, and where it stands: through the flame's middle, facing the camera.</summary>
    private (N Towards, N Along, N Sky, int W, int H, SDX.Matrix Place) Seen(Flame f, BackfireFlame fire)
    {
        var (middle, half, high) = fire.Frame;
        var way = Turned(f.Turn, N.UnitZ);
        var centre = f.At + way * middle;
        var to = V.UnitX;
        if (_viewport.Camera is PerspectiveCamera camera) to = new V((float)camera.Position.X, (float)camera.Position.Y, (float)camera.Position.Z) - centre;
        float away = Math.Max(0.1f, to.Length());
        var towards = V.Normalize(to);
        // seen from right behind, its way goes up, so its tongues lie flat as the game's do
        var along = way - towards * V.Dot(way, towards);
        if (along.Length() < 0.02f)
        {
            along = V.UnitY - towards * towards.Y;
            if (along.Length() < 0.02f) along = V.UnitX - towards * towards.X;
        }
        along = V.Normalize(along);
        var up = V.Cross(towards, along);
        // as many pixels as it takes up on the screen (the camera has 45 degrees from top to bottom)
        int w = Math.Clamp((int)(2 * half / (away * 0.828f) * Math.Max(200, _viewport.ActualHeight)) / 8 * 8, 96, 288), h = Math.Max(48, (int)(w * high / half) / 8 * 8);
        var back = Q.Conjugate(f.Turn);
        return (N.Transform(new N(towards.X, towards.Y, towards.Z), back), N.Transform(new N(along.X, along.Y, along.Z), back), N.Transform(N.UnitY, back), w, h,
            new SDX.Matrix(along.X * half, along.Y * half, along.Z * half, 0, up.X * high, up.Y * high, up.Z * high, 0, towards.X, towards.Y, towards.Z, 0, centre.X, centre.Y, centre.Z, 1));
    }

    /// <summary>The sparks as streaks along their way, bright at first and orange as they die.</summary>
    private void ShowSparks()
    {
        if (_sparkModel == null || Pictures?.Recipe.Sparks is not { } layer) return;
        var at = new Vector3Collection();
        var colours = new Color4Collection();
        var pairs = new IntCollection();
        foreach (var (fire, i) in _fires.Where(o => o.Fire.Age >= 0))
            foreach (var s in fire.Sparks)
            {
                float t = fire.Age / s.Life, size = layer.Size(t, 0.5f) * _flameSize / 2;
                // gone from sight before its life is over
                if (t > 1 || layer.Colour.At(t, 3) < 0.1f) continue;
                var way = Turned(_flames[i].Turn, s.Way);
                var head = _flames[i].At + way * fire.Age - new V(0, s.Fall * fire.Age * fire.Age / 2, 0);
                float length = Math.Min(size * (layer.Edges.At(t, 0) + layer.Edges.At(t, 1)), way.Length() * fire.Age);
                // not see-through: a line that is hides the flame behind it
                float left = 0.6f + 0.4f * layer.Colour.At(t, 3);
                var c = new SDX.Color4(left, left * Math.Min(1, layer.Colour.At(t, 1) * 1.7f), left * layer.Colour.At(t, 2) * 1.9f, 1);
                pairs.Add(at.Count);
                pairs.Add(at.Count + 1);
                at.Add(head);
                at.Add(head - V.Normalize(way) * length);
                colours.Add(c);
                colours.Add(c);
            }
        _sparkModel.Visibility = at.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (at.Count > 0) _sparkModel.Geometry = new LineGeometry3D { Positions = at, Colors = colours, Indices = pairs };
    }
}
