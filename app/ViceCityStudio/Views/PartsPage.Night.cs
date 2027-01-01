using System.Numerics;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>
/// "Generate lights" on the Lights tab: the car at night with its lamps on, their light on the ground reckoned as the game does it (<see cref="NightLights"/>).
/// The lamps can still be moved and tuned; the light follows.
/// </summary>
public sealed partial class PartsPage
{
    private bool _night, _nightBusy, _nightAgain;
    /// <summary>What the night put into the view, and what it took out.</summary>
    private readonly List<Element3D> _nightItems = new(), _dayItems = new();
    private readonly HashSet<string> _lampsOn = new(StringComparer.OrdinalIgnoreCase);
    private MeshGeometryModel3D? _ground;
    private readonly List<Element3D> _nightLamps = new();
    private string _nightOf = "";

    /// <summary>The switches: what the driver does, and the kinds of lamps it lights.</summary>
    private IEnumerable<(ToggleButton Button, string Kind)> NightSwitches => new[] { (NightHigh, "highbeam"), (NightFog, "foglight"), (NightBrake, "brakelight"), (NightTurn, "indicator"), (NightReverse, "reversinglight") };

    /// <summary>Lit whenever the headlights are.</summary>
    private static readonly string[] AlwaysLit = { "headlight", "drlight", "taillight", "marker", "platelight", "neon" };

    private async void Lights_Click(object sender, RoutedEventArgs e) => await SetNightAsync(!_night);

    private async Task SetNightAsync(bool on)
    {
        if (on == _night || _viewport is not { } viewport || on && _project == null) return;
        _night = on;
        if (_render != null) _render.Held = on;
        LightsButton.IsChecked = on;
        LightsButton.Content = on ? "Back to editing" : "Generate lights";
        NightBar.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        BeamsMode.IsEnabled = !on;
        if (!on)
        {
            NightSolo.IsChecked = false;
            foreach (var i in _nightItems.Concat(_nightLamps)) viewport.Items.Remove(i);
            foreach (var i in _dayItems) viewport.Items.Add(i);
            _nightItems.Clear(); _nightLamps.Clear(); _dayItems.Clear(); _lampsOn.Clear();
            (_ground, _nightOf) = (null, "");
            viewport.BackgroundColor = Windows.UI.Color.FromArgb(255, 46, 49, 54);
            foreach (var d in _drawn.Values) d.Skin = "";
            Sync();
            return;
        }
        foreach (var light in viewport.Items.OfType<Light3D>().ToList()) { viewport.Items.Remove(light); _dayItems.Add(light); }
        if (_grid != null && viewport.Items.Remove(_grid)) _dayItems.Add(_grid);
        viewport.BackgroundColor = Windows.UI.Color.FromArgb(255, 7, 8, 11);
        // a night sky: enough to see the car by
        Put(new AmbientLight3D { Color = Windows.UI.Color.FromArgb(255, 96, 101, 116) });
        Put(new DirectionalLight3D { Direction = new SDX.Vector3(-0.3f, -1, -0.25f), Color = Windows.UI.Color.FromArgb(255, 48, 53, 68) });
        foreach (var (button, kind) in NightSwitches)
            button.Visibility = _project!.Parts.Any(p => p.Light && VehicleLamps.KindOf(p.Bone).Id == (kind == "highbeam" ? "headlight" : kind)) ? Visibility.Visible : Visibility.Collapsed;
        await LoadLampsAsync();
        Sync();

        void Put(Element3D item) { viewport.Items.Add(item); _nightItems.Add(item); }
    }

    private void Night_Click(object sender, RoutedEventArgs e) => Sync();

    /// <summary>The light a lamp shines now: the headlights' low or high beam where one bone has both.</summary>
    private LampLight? LitAs(PartState p)
    {
        if (p.Hidden || _lamps?.All(p.Bone) is not { Count: > 0 } all) return null;
        var kind = VehicleLamps.KindOf(p.Bone).Id;
        bool solo = NightSolo.IsChecked == true && Selected.Any(x => x.Light);
        bool on = solo ? _selection.Contains(p.Id) : AlwaysLit.Contains(kind) || NightSwitches.Any(s => s.Kind == kind && s.Button.IsChecked == true);
        if (!on) return null;
        return kind == "headlight" && NightHigh.IsChecked != true ? all.FirstOrDefault(l => l.Low) ?? all[^1] : all[0];
    }

    /// <summary>The bone of the lamp that a piece belongs to: its glass and what shines behind it.</summary>
    private string LampBoneOf(PartState p) => _project!.CircuitOf(p);

    /// <summary>How a piece of a lamp that is on looks, or null.</summary>
    private SDX.Color4? LitFace(PartState p)
    {
        if (!_night || p.Light || !_lampsOn.Contains(LampBoneOf(p)) || _project!.Parts.FirstOrDefault(l => l.Light && l.Bone.Equals(LampBoneOf(p), StringComparison.OrdinalIgnoreCase)) is not { } lamp || LitAs(lamp) is not { } lit) return null;
        var c = ColourOf(lamp);
        var colour = new Vector3(c.Red, c.Green, c.Blue);
        if ((p is { IsLampGlass: false, Glow: { } glow } ? _project.Share(glow) : _project.GlassShare(lamp.Bone)) is { } share) colour *= new Vector3(share[0], share[1], share[2]) / 255;
        var face = NightLights.Face(colour, (float)(lit.Light.Power * (TuneOf(lamp)?.Power ?? 1)));
        return new SDX.Color4(face.X, face.Y, face.Z, 1);
    }

    /// <summary>How a license plate looks at night: in the light of its lamps, or hardly at all.</summary>
    private SDX.Color4 PlateAtNight(PartState plate) => PlateLights(plate).Select(id => _project![id]!).FirstOrDefault(l => LitAs(l) != null) is { } lamp && ColourOf(lamp) is var c
        ? new SDX.Color4(0.35f + 0.5f * c.Red, 0.35f + 0.5f * c.Green, 0.35f + 0.5f * c.Blue, 1) : new SDX.Color4(0.07f, 0.075f, 0.085f, 1);

    /// <summary>The lamps that are on, as they stand and are tuned now.</summary>
    private List<(PartState Part, LampLight Lit)> LitLamps() =>
        _project!.Parts.Where(p => p.Light && !IsPlace(p)).Select(p => (Part: p, Lit: LitAs(p))).Where(x => x.Lit is { } l && l.Light.Power * (TuneOf(x.Part)?.Power ?? 1) > 0).Select(x => (x.Part, x.Lit!)).ToList();

    private NightLamp LampOf(PartState p, LampLight lit, IReadOnlyDictionary<string, BeamPicture?> pictures)
    {
        var tune = TuneOf(p) ?? LampTune.Stock;
        var place = Place(p);
        Vector3 Turned(Vector3 v) => Vector3.Normalize(Vector3.TransformNormal(v, place));
        var (way, right, up) = (Turned(-Vector3.UnitZ), Turned(Vector3.UnitX), Turned(Vector3.UnitY));
        var c = ColourOf(p);
        var l = lit.Light;
        return new NightLamp(place.Translation, way, right, up, new Vector3(c.Red, c.Green, c.Blue), (float)(l.Power * tune.Power), (float)(l.Reach * tune.Reach),
            (float)Math.Min(l.Outer * tune.Width, 88), l.Picture is { } name ? pictures.GetValueOrDefault(name) : null);
    }

    /// <summary>Brings the night's light to the lamps' state; the last of several changes in a row is the one that is drawn.</summary>
    private async Task SyncNightAsync()
    {
        if (!_night || _viewport == null || _lamps == null) return;
        if (_nightBusy) { _nightAgain = true; return; }
        _nightBusy = true;
        try
        {
            do
            {
                _nightAgain = false;
                var lit = LitLamps();
                var pictures = await NightLights.PicturesAsync(lit.Select(l => l.Lit.Light.Picture).OfType<string>());
                if (!_night || _viewport is not { } viewport) return;
                var lamps = lit.Select(l => LampOf(l.Part, l.Lit, pictures)).ToList();
                var is_ = string.Join("|", lamps.Select(l => $"{l.At:0.000}{l.Way:0.000}{l.Up:0.000}{l.Colour}{l.Power}{l.Reach}{l.Outer}"));
                if (is_ == _nightOf) continue;
                float ground = GroundHeight();
                var pixels = await Task.Run(() => NightLights.Ground(lamps, ground));
                if (!_night || _viewport != viewport) return;
                _nightOf = is_;
                ShowGround(viewport, pixels, ground);
                ShowLamps(viewport, lit, lamps);
            }
            while (_nightAgain);
        }
        catch (Exception ex)
        {
            App.Log($"lights at night: {ex}");
            Result(InfoBarSeverity.Error, "The lights could not be drawn", ex.Message);
        }
        finally { _nightBusy = false; }
    }

    /// <summary>Where the ground is: under the wheels, or under the lowest part of a vehicle without any.</summary>
    private float GroundHeight() => _drawn.Where(d => d.Key < 0).Select(d => d.Value.Shape.Min.Y).DefaultIfEmpty(_view!.Bounds.Minimum.Y).Min();

    private void ShowGround(Viewport3DX viewport, byte[] pixels, float y)
    {
        if (_ground == null)
        {
            const float s = NightLights.Side, a = NightLights.Ahead, b = NightLights.Behind;
            var mesh = new MeshGeometry3D
            {
                Positions = new Vector3Collection { new(-s, 0, -a), new(s, 0, -a), new(s, 0, b), new(-s, 0, b) }, Normals = new Vector3Collection(Enumerable.Repeat(SDX.Vector3.UnitY, 4)),
                TextureCoordinates = new Vector2Collection { new(0, 0), new(1, 0), new(1, 1), new(0, 1) }, Indices = new IntCollection { 0, 2, 1, 0, 3, 2 }
            };
            _ground = new MeshGeometryModel3D { Geometry = mesh, CullMode = SDX.Direct3D11.CullMode.None, IsHitTestVisible = false, IsTransparent = true, HxTransform3D = SDX.Matrix.Translation(0, y, 0) };
            viewport.Items.Add(_ground);
            _nightItems.Add(_ground);
        }
        _ground.Material = new DiffuseMaterial { DiffuseColor = new SDX.Color4(1, 1, 1, 1), EnableUnLit = true, DiffuseMap = Picture(pixels, NightLights.Width, NightLights.Height) };
    }

    /// <summary>The lamps' faces, the glow round them, and their light on the car itself.</summary>
    private void ShowLamps(Viewport3DX viewport, List<(PartState Part, LampLight Lit)> lit, List<NightLamp> lamps)
    {
        foreach (var i in _nightLamps) viewport.Items.Remove(i);
        _nightLamps.Clear();
        for (int i = 0; i < lamps.Count; i++)
        {
            var (part, lamp) = (lit[i].Part, lamps[i]);
            // a plate's lamps are hidden over it: what shows is the plate
            if (VehicleLamps.KindOf(part.Bone).Id == "platelight") continue;
            // the glow lies before the lamp and looks where it does: from the side it is thin, from behind there is none
            var place = Matrix4x4.CreateWorld(FaceOf(part, lamp), lamp.Way, MathF.Abs(lamp.Way.Y) > 0.95f ? Vector3.UnitZ : Vector3.UnitY);
            _nightLamps.Add(new MeshGeometryModel3D
            {
                Geometry = GlowQuad.Value, Material = new DiffuseMaterial { DiffuseColor = new SDX.Color4(1, 1, 1, 1), EnableUnLit = true, DiffuseMap = Halo(lamp.Colour) },
                HxTransform3D = X(Matrix4x4.CreateScale(NightLights.Halo(lamp.Power)) * place), CullMode = SDX.Direct3D11.CullMode.Back, IsTransparent = true, IsHitTestVisible = false
            });
        }
        // the view takes 16 lights: the ones that shine on the car, not away from it
        foreach (var lamp in lamps.Zip(lit).Where(l => VehicleLamps.KindOf(l.Second.Part.Bone).Id is not ("headlight" or "highbeam" or "foglight") && l.First.Reach > 0.05f).OrderByDescending(l => l.First.Power).Take(12).Select(l => l.First))
            _nightLamps.Add(new SpotLight3D
            {
                Position = Sharp(lamp.At), Direction = Sharp(lamp.Way), InnerAngle = 0.96f * lamp.Outer, OuterAngle = 1.36f * lamp.Outer, Falloff = 1, Range = lamp.Reach,
                Attenuation = new SDX.Vector3(0.6f, 0, 1 / (lamp.Power * NightLights.OnPaint)), Color = Windows.UI.Color.FromArgb(255, B(lamp.Colour.X), B(lamp.Colour.Y), B(lamp.Colour.Z))
            });
        foreach (var i in _nightLamps) viewport.Items.Add(i);

        static byte B(float v) => (byte)(Math.Clamp(v, 0, 1) * 255);
    }

    /// <summary>Where a lamp is seen from outside: before its glass, or a little before the lamp of a car whose glass is of one piece.</summary>
    private Vector3 FaceOf(PartState part, NightLamp lamp)
    {
        var glass = _project!.Parts.Where(p => !p.Light && InView(p) && ShapeOf(p) != null && LampBoneOf(p).Equals(part.Bone, StringComparison.OrdinalIgnoreCase)).ToList();
        if (glass.Count == 0) return lamp.At + lamp.Way * 0.12f;
        var (min, max) = BoxOf(glass);
        var (middle, half) = ((min + max) / 2, (max - min) / 2);
        // a strip across the whole car glows where its lamp is
        middle = Vector3.Clamp(lamp.At, min, max) is var near && half.Length() > 0.35f ? near : middle;
        return middle + lamp.Way * (Vector3.Dot(Vector3.Abs(lamp.Way), half) + 0.02f);
    }

    /// <summary>A square a metre wide that looks along -z, seen from there only.</summary>
    private static readonly Lazy<MeshGeometry3D> GlowQuad = new(() => new MeshGeometry3D
    {
        Positions = new Vector3Collection { new(0.5f, 0.5f, 0), new(-0.5f, 0.5f, 0), new(-0.5f, -0.5f, 0), new(0.5f, -0.5f, 0) }, Normals = new Vector3Collection(Enumerable.Repeat(-SDX.Vector3.UnitZ, 4)),
        TextureCoordinates = new Vector2Collection { new(0, 0), new(1, 0), new(1, 1), new(0, 1) }, Indices = new IntCollection { 0, 2, 1, 0, 3, 2 }
    });

    private static readonly Dictionary<(int, int, int), TextureModel> Halos = new();

    /// <summary>A soft glow in a lamp's colour: bright in the middle, thin outside.</summary>
    private static TextureModel Halo(Vector3 colour)
    {
        var key = ((int)(colour.X * 32), (int)(colour.Y * 32), (int)(colour.Z * 32));
        if (Halos.TryGetValue(key, out var made)) return made;
        const int n = 64;
        var pixels = new byte[n * n * 4];
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++)
            {
                float dx = (x + 0.5f) / n * 2 - 1, dy = (y + 0.5f) / n * 2 - 1, v = Math.Clamp(1 - MathF.Sqrt(dx * dx + dy * dy), 0, 1);
                int at = (y * n + x) * 4;
                // the lamp itself is in the middle; round it the glow is in its colour
                var c = Vector3.Lerp(colour, Vector3.One, 0.12f + 0.8f * MathF.Pow(v, 3));
                (pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]) = ((byte)(c.Z * 255), (byte)(c.Y * 255), (byte)(c.X * 255), (byte)(255 * MathF.Min(1, 0.85f * v * v)));
            }
        return Halos[key] = Picture(pixels, n, n);
    }

    private static TextureModel Picture(byte[] bgra, int width, int height) => new(bgra, SDX.DXGI.Format.B8G8R8A8_UNorm, width, height);

    /// <summary>The view is gone, and what the night put into it.</summary>
    private void ForgetNight()
    {
        (_night, _ground, _nightOf) = (false, null, "");
        _nightItems.Clear(); _nightLamps.Clear(); _dayItems.Clear(); _lampsOn.Clear();
        Halos.Clear();
        LightsButton.IsChecked = false;
        LightsButton.Content = "Generate lights";
        NightBar.Visibility = Visibility.Collapsed;
        NightSolo.IsChecked = false;
        BeamsMode.IsEnabled = true;
    }
}
