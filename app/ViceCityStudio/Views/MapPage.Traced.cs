using System.Numerics;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>
/// The map's ray-traced view: what is in view is drawn with real light, mirrors and shadows once the camera rests; while it moves, or something is
/// dragged, the quick view shows.
/// </summary>
public sealed partial class MapPage
{
    // so much of the world at most, the largest in view first; farther away than this there is only the sky
    private const int MostTraced = 3000, TracedPictures = 512;
    private const float TracedWithin = 500;

    private TraceRunner? _tracer;
    private TraceScene? _traced;
    private readonly Dictionary<ulong, TraceModel?> _tracedModels = new();
    private readonly Dictionary<ulong, byte[]> _tracedTextures = new();
    private Vector3 _tracedFrom;
    private bool _tracedStale, _tracing;
    // which models the picture was begun with, and since when those shown are the same: it may begin before all that is near has been read
    private int _tracedSet, _calmSet;
    private DateTime _calmSince;
    private DateTime _restedSince;
    private Vector3 _restedAt;
    private (float, float) _restedTo;
    private WriteableBitmap? _tracedBitmap;
    private byte[]? _tracedShown;
    private int _tracedSamples;

    private bool IsTraced => TracedButton.IsChecked == true;

    private void Traced_Click(object sender, RoutedEventArgs e)
    {
        if (!IsTraced) CloseTraced();
        else Say("Reading the materials…");
        TracedPictureButton.Visibility = IsTraced ? Visibility.Visible : Visibility.Collapsed;
        _restedSince = default;
    }

    /// <summary>Lets go of what the ray tracer has.</summary>
    private void CloseTraced()
    {
        _tracer?.Dispose();
        (_tracer, _traced, _tracedBitmap, _tracedShown, _tracedSamples) = (null, null, null, null, 0);
        _tracedModels.Clear();
        _tracedTextures.Clear();
        TracedImage.Source = null;
        TracedImage.Visibility = Visibility.Collapsed;
        TracedButton.IsChecked = false;
        TracedPictureButton.Visibility = Visibility.Collapsed;
    }

    /// <summary>With each tick: starts a picture when the camera has rested, and takes it away when it moves.</summary>
    private void Trace()
    {
        if (!IsTraced || _scene is not { } scene) return;
        var to = (_camera.Yaw, _camera.Pitch);
        var now = DateTime.UtcNow;
        if (_camera.Position != _restedAt || to != _restedTo || _gizmo.Dragging)
        {
            (_restedAt, _restedTo, _restedSince) = (_camera.Position, to, now);
            TracedImage.Visibility = Visibility.Collapsed;
            _tracedSamples = 0;
            return;
        }
        bool still = scene.Waiting > 0 || scene.Reading;
        if (still || scene.Set != _calmSet) (_calmSet, _calmSince) = (scene.Set, now);
        if (_traced != null && !_tracing && _camera.Position == _tracedFrom && _calmSet != _tracedSet && (now - _calmSince).TotalMilliseconds > 500 && _restedSince == default) Retrace();
        if (_restedSince == default) return;
        if ((now - _restedSince).TotalMilliseconds < 200 || _tracing) return;
        // what is there is known once the quick view has it
        if (still && (now - _restedSince).TotalSeconds < 6) return;
        _restedSince = default;
        _ = Try(TraceAsync());
    }

    /// <summary>Something changed: the picture is drawn anew.</summary>
    private void Retrace()
    {
        _tracedStale = true;
        if (IsTraced) _restedSince = DateTime.UtcNow;
    }

    private async Task TraceAsync()
    {
        _tracing = true;
        try
        {
            if (_traced == null || _tracedStale || Vector3.Distance(_tracedFrom, _camera.Position) > 12)
            {
                _tracedStale = false;
                await GatherAsync();
            }
            else ShowTraced(_traced);
        }
        finally { _tracing = false; }
    }

    /// <summary>Draws the scene from where the camera is. False when it moved meanwhile: the next rest draws it.</summary>
    private bool ShowTraced(TraceScene made)
    {
        if (!IsTraced) return false;
        _traced = made;
        if (_camera.Position != _restedAt || (_camera.Yaw, _camera.Pitch) != _restedTo || _tracedStale) return false;
        if (_tracer == null)
        {
            var runner = new TraceRunner { Enough = 400 };
            runner.Shown += (picture, w, h, n) => DispatcherQueue.TryEnqueue(() => { if (_tracer == runner) PutTraced(picture, w, h, n); });
            runner.Failed += text => DispatcherQueue.TryEnqueue(() => { if (_tracer != runner) return; CloseTraced(); Say(text); });
            _tracer = runner;
        }
        double scale = XamlRoot.RasterizationScale, wide = Panel.ActualWidth * scale, high = Panel.ActualHeight * scale, k = Math.Min(1, 1600 / Math.Max(wide, high));
        _tracedSamples = 0;
        _tracer.Show(made, new(_camera.Position, _camera.Forward, Vector3.UnitY, FlyCamera.Fov * 180 / MathF.PI), (int)(wide * k), (int)(high * k), 6);
        return true;
    }

    private void PutTraced(byte[] picture, int w, int h, int samples)
    {
        if (_camera.Position != _restedAt || (_camera.Yaw, _camera.Pitch) != _restedTo || _gizmo.Dragging) return;
        if (_tracedBitmap == null || _tracedBitmap.PixelWidth != w || _tracedBitmap.PixelHeight != h) TracedImage.Source = _tracedBitmap = new WriteableBitmap(w, h);
        using (var to = _tracedBitmap.PixelBuffer.AsStream()) to.Write(picture);
        _tracedBitmap.Invalidate();
        TracedImage.Visibility = Visibility.Visible;
        (_tracedShown, _tracedSamples) = (picture, samples);
        Say(samples < (_tracer?.Enough ?? 0) ? $"Drawing… {samples * 100 / _tracer!.Enough} %" : "Finished");
    }

    /// <summary>
    /// Reads what is there with its materials: what is in sight first, and shown as soon as that is read; the rest, which is seen in mirrors and
    /// throws shadows, joins as it comes.
    /// </summary>
    private async Task GatherAsync()
    {
        if (_scene is not { } scene || _client is not { } client) return;
        var eye = _tracedFrom = _camera.Position;
        _tracedSet = scene.Set;
        static float Size(Drawn d) => d.Model.Radius * MathF.Cbrt(MathF.Abs(d.Place.GetDeterminant())) / MathF.Max(d.Away - d.Model.Radius, 0.5f);
        // in a room what is in it comes first
        var room = scene.InteriorAt(eye);
        int Order(Drawn d) => _camera.Sees(Vector3.Transform(d.Model.Centre, d.Place), d.Model.Radius) ? (room == null || room.Away(d.Place.Translation) < 1 ? 0 : 1) : 2;
        var things = scene.Shown.Where(d => d.Away - d.Model.Radius < TracedWithin).OrderByDescending(Size).Take(MostTraced).OrderBy(Order).ToList();
        var wanted = things.Select(d => d.Model.Key).Distinct().Where(k => !_tracedModels.ContainsKey(k)).ToList();
        var own = _edits.All.Where(e => e.Own != null).DistinctBy(e => e.Model).ToDictionary(e => e.Model, e => e);
        bool Goes() => _scene == scene && IsTraced && !_tracedStale && Vector3.Distance(eye, _camera.Position) < 12;

        foreach (var key in wanted.Where(own.ContainsKey))
        {
            var model = TraceModel.Read(own[key].Name, await client.AskAsync("studio-own", new { glb = Path.Combine(EditMod.Folder, own[key].Own!), most = 2048 }));
            if (!Goes()) return;
            _tracedModels[key] = model;
        }
        var since = System.Diagnostics.Stopwatch.StartNew();
        bool shown = false;
        int done = 0;
        foreach (var some in wanted.Where(k => !own.ContainsKey(k)).Chunk(48))
        {
            if (!shown) Say($"Reading the materials… {done * 100 / wanted.Count} %");
            ReadTraced(await client.AskAsync("studio", new { keys = some, most = TracedPictures }));
            if (!Goes()) return;
            foreach (var key in some) _tracedModels.TryAdd(key, null);
            done += some.Length;
            // once early, and once with all of it: the picture starts anew each time
            if (shown || since.Elapsed.TotalSeconds < 3) continue;
            if (await MadeAsync() is not { } partly) return;
            shown = ShowTraced(partly);
            // reading takes every core: the first picture gets them for itself
            for (int i = 0; shown && _tracedSamples < 8 && i < 40 && Goes(); i++) await Task.Delay(100);
        }
        if (await MadeAsync() is { } made) ShowTraced(made);

        async Task<TraceScene?> MadeAsync()
        {
            var made = new TraceScene { Textures = _tracedTextures, Eye = eye };
            foreach (var d in things)
                if (_tracedModels.GetValueOrDefault(d.Model.Key) is { } model) made.Things.Add(new(model, d.Place, made.Things.Count));
            foreach (var some in made.Missing().Chunk(128))
            {
                var answer = await client.AskAsync("studio-textures", new { keys = some.Select(k => k.ToString("x16")).ToArray() });
                if (!Goes()) return null;
                int at = 0;
                foreach (var key in some)
                {
                    int n = BitConverter.ToInt32(answer, at);
                    _tracedTextures[key] = answer.AsSpan(at + 4, n).ToArray();
                    at += 4 + (n + 3 & ~3);
                }
            }
            Light(made, scene, eye);
            // the ray tracer's thread reads its pictures while the next ones are put to the rest
            made.Textures = new(_tracedTextures);
            return made;
        }
    }

    private void ReadTraced(byte[] b)
    {
        int at = 0;
        while (at < b.Length)
        {
            ulong key = (ulong)BitConverter.ToDouble(b, at);
            int name = BitConverter.ToInt32(b, at + 8), size = BitConverter.ToInt32(b, at + 12);
            at += 16;
            var called = Encoding.UTF8.GetString(b, at, name);
            at += name + 3 & ~3;
            _tracedModels[key] = TraceModel.Read(called, b.AsSpan(at, size).ToArray());
            at += size + 3 & ~3;
        }
    }

    /// <summary>The sun and sky of the hour, and the lamps of the interiors in view.</summary>
    private void Light(TraceScene made, WorldScene scene, Vector3 eye)
    {
        var sky = SkyLight.At((float)TimeSlider.Value);
        // the sky of the quick view is brighter at night than it is, to see by
        float dim = 1 - 0.85f * sky.Night;
        (made.Sun, made.SunLight, made.Zenith, made.Horizon, made.Ground) = (sky.Sun, sky.SunLight * dim, sky.Zenith * dim, sky.Horizon * dim, sky.GroundFill * dim);
        made.Lamps.AddRange(LampsOf(scene, eye, sky.Night));
    }

    /// <summary>The lamps of the interiors shown, as they are after the changes to them.</summary>
    private List<TraceLamp> LampsOf(WorldScene scene, Vector3 eye, float night)
    {
        var lamps = new List<TraceLamp>();
        static float Linear(uint v) => MathF.Pow((v & 255) / 255f, 2.2f);
        foreach (var of in scene.InteriorsShown)
        {
            var gone = _edits.Changed.Where(e => IsOf(e, of) && e.Stock != null).ToList();
            foreach (var l in of.Lamps)
            {
                var thing = of.Things[l.Thing];
                if (thing.Set is { } s && !of.Shown.Contains(s) || l.Night && night < 0.3f) continue;
                Vector3 at = new(l.At[0], l.At[1], l.At[2]), along = new(l.Along[0], l.Along[1], l.Along[2]);
                // a lamp goes with what carries it
                if (gone.FirstOrDefault(e => e.Archetype == thing.Archetype && MapEdits.Near(e.Stock!.Value, thing.Place)) is { } moved)
                {
                    if (moved.Deleted || !Matrix4x4.Invert(moved.Stock!.Value, out var back)) continue;
                    (at, along) = (Vector3.Transform(at, back * moved.Now), Vector3.TransformNormal(along, back * moved.Now));
                }
                lamps.Add(new()
                {
                    // 32: shines like a cone, through what it lights up
                    Kind = l.Kind switch { 2 or 32 => TraceLamp.Shape.Cone, 4 => TraceLamp.Shape.Tube, _ => TraceLamp.Shape.Point }, At = at,
                    Along = along.LengthSquared() > 1e-6f ? Vector3.Normalize(along) : -Vector3.UnitY, Colour = new Vector3(Linear(l.Colour >> 16), Linear(l.Colour >> 8), Linear(l.Colour)) * l.Intensity * 0.02f,
                    Range = l.Range, Inner = l.Inner, Outer = l.Outer
                });
            }
        }
        // a room whose lamps are taken out, or come from the game's scripts, would be black
        if (scene.InteriorAt(eye) is { } here && !lamps.Any(l => Vector3.Distance(l.At, eye) < 15))
            lamps.AddRange(here.Middles().Where(at => Vector3.Distance(at, eye) < 16).OrderBy(at => Vector3.Distance(at, eye)).Take(9)
                .Select(at => new TraceLamp { At = at, Colour = new Vector3(1, 0.92f, 0.82f) * 1.5f, Range = 14 }));
        return lamps;
    }

    /// <summary>The lamps for the quick view, and whether the camera is in a building.</summary>
    private void Lighten(WorldScene scene)
    {
        bool inside = scene.InteriorAt(_camera.Position) != null;
        var lamps = LampsOf(scene, _camera.Position, _renderer!.Light.Night)
            .Select(l => new RoomLamp(l.At, l.Along, l.Colour, l.Range, l.Kind == TraceLamp.Shape.Cone, l.Inner, l.Outer)).ToList();
        if (inside == _renderer.Indoors && lamps.SequenceEqual(_renderer.Lamps)) return;
        (_renderer.Indoors, _renderer.Lamps, _redraw) = (inside, lamps, true);
    }

    private async void TracedPicture_Click(object sender, RoutedEventArgs e)
    {
        if (_tracedShown is not { } picture || _tracedBitmap is not { } b) return;
        var picker = new FileSavePicker { SuggestedFileName = "Vice City" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("Picture", new List<string> { ".png" });
        if (await picker.PickSaveFileAsync() is { } file) await Try(TracePicture.SaveAsync(file.Path, picture, b.PixelWidth, b.PixelHeight));
    }

#if DEBUG
    private async Task<string> TestTracedAsync(string[] a, string folder)
    {
        switch (a[2])
        {
            case "on": TracedButton.IsChecked = true; Traced_Click(this, null!); Retrace(); return "ok";
            case "off": TracedButton.IsChecked = false; Traced_Click(this, null!); return "ok";
            case "wait":
            {
                var clock = System.Diagnostics.Stopwatch.StartNew();
                int enough = int.Parse(a[3]);
                double first = 0;
                while (_tracedSamples < enough && IsTraced && clock.Elapsed.TotalSeconds < int.Parse(a[4])) { if (first == 0 && _tracedSamples > 0) first = clock.Elapsed.TotalSeconds; await Task.Delay(50); }
                return $"first {first:0.0} s, {_tracedSamples} samples after {clock.Elapsed.TotalSeconds:0.0} s; {_traced?.Things.Count} things, {_traced?.Lamps.Count} lamps, {_tracedTextures.Count} textures {_tracedTextures.Values.Sum(t => (long)t.Length) >> 20} MB; {_said}";
            }
            case "picture": await TracePicture.SaveAsync(Path.Combine(folder, a[3] + ".png"), _tracedShown!, _tracedBitmap!.PixelWidth, _tracedBitmap.PixelHeight); return "ok";
            // what is drawn at a place of the picture, in parts of its width and height
            case "at":
            {
                if (await _tracer!.AtAsync((int)(F(a[3]) * _tracedBitmap!.PixelWidth), (int)(F(a[4]) * _tracedBitmap.PixelHeight)) is not { } hit) return "sky";
                var model = _traced!.Things[hit.Tag].Model;
                var m = model.Materials[hit.Material];
                return $"{model.Name}, material {hit.Material}: {System.Text.Json.JsonSerializer.Serialize(m, new System.Text.Json.JsonSerializerOptions { IncludeFields = true })}";
                static float F(string s) => float.Parse(s, System.Globalization.CultureInfo.InvariantCulture);
            }
        }
        return "?";
    }
#endif
}
