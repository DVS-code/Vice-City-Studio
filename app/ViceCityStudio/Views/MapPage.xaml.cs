using System.Globalization;
using System.Numerics;
using System.Text.Json;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using Windows.System;

namespace GTA6TechStudio.Views;

/// <summary>The world of the game to fly through, with its layers, and to move, delete and add things in.</summary>
public sealed partial class MapPage : Page
{
    /// <summary>One object of a map file, as the backend's `who` tells it.</summary>
    private sealed record Found(string File, string Kind, string Archetype, string Name, float[] Position, float[] Turn, float[] Size, float Away, string? Level, bool Switched = false, MapTarget[]? Far = null)
    {
        public uint Hash => Convert.ToUInt32(Archetype, 16);
        public MapTarget Target => new(File, Kind, Hash, Position);
        /// <summary>Its placement in the game's space.</summary>
        public Matrix4x4 Place => Matrix4x4.CreateScale(Size[0], Size[1], Size[2]) * Matrix4x4.CreateFromQuaternion(new(Turn[0], Turn[1], Turn[2], Turn[3])) * Matrix4x4.CreateTranslation(Position[0], Position[1], Position[2]);
    }

    private sealed record ModelKey(string Name, ulong Key, string Archetype);

    private sealed class ChangeRow
    {
        public Guid Id { get; init; }
        /// <summary>Of a change to a layer: where it is, in the game's space.</summary>
        public Vector3? Place { get; init; }
        public string Text { get; init; } = "";
        public override string ToString() => Text;
    }

    private static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);

    // places to start from, in the game's space
    private static readonly (string Name, float X, float Y)[] Places =
    {
        ("Downtown", -980, -900), ("The beach", 1850, 600), ("Port", 700, -560), ("Airport", -2300, -800), ("The lake", -1900, 4800), ("The keys", -2300, -5900)
    };

    private readonly FlyCamera _camera = new() { Position = new Vector3(-620, 190, 1500), Yaw = -0.35f, Pitch = -0.2f };
    private readonly GizmoPaint _paint = new(), _gizmoPaint = new();
    private readonly TransformGizmo _gizmo;
    private readonly MapEdits _edits = new();
    private readonly RoadNodes _roads = new();
    private readonly LayerEdits _layers = new();
    // what was clicked in the Collision or the Navigation layer
    private LayerPick? _layerPick;
    private bool _layerWhole;
    private int _layerAsked;
    private RoadNode? _node;
    private int _roadTile = int.MinValue;
    private bool _fillingNode;
    private readonly HashSet<VirtualKey> _down = new();
    private readonly List<(WorldModel, Matrix4x4)> _picked = new();

    private WorldClient? _client;
    private WorldRenderer? _renderer;
    private WorldScene? _scene;
    private WorldInfo? _info;
    private float[]? _groundBox;
    private float[]? _ground;
    private int _groundWidth;
    private bool _open, _opening, _roadsRead, _lightsRead;
    private float _speed = 60;
    private TimeSpan _last;
    private DateTime _updated;
    private Vector3 _drawnFrom;
    private (float, float) _drawnTo;
    private bool _redraw = true;
    private bool _filling;

    // what is selected: a change already, or the object as it stands until it is changed
    private MapEdit? _selected;
    private WorldModel? _selectedModel;
    private bool _editable;
    private int _selectedLevel;

    // the drag under way
    private enum Pull { None, Look, Gizmo }
    private Pull _pull;
    private Vector2 _pressed, _lastPoint;
    private Vector3 _pivot;
    private bool _moved;
    private MapEdit? _before;
    private bool _quiet;

    public MapPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _gizmo = new TransformGizmo { Paint = _gizmoPaint, Mode = GizmoMode.Move };
        _edits.Altered += EditsAltered;
        Asset.Use = UseAssetAsync;
        Asset.Closed += () => { _last = default; _redraw = true; };
        _roads.Altered += RoadsAltered;
        _layers.Altered += LayersAltered;
        Mod.Bind(this, SaveAsync, () => { Load(); return Task.CompletedTask; });
        Load();
        foreach (var p in Places)
        {
            var b = new HyperlinkButton { Content = p.Name, Padding = new Thickness(6, 4, 6, 4) };
            b.Click += (_, _) => { GoFlyout.Hide(); GoTo(p.X, p.Y, null); };
            PlaceList.Children.Add(b);
        }
        SelectMode.Tag = GizmoMode.None;
        MoveMode.Tag = GizmoMode.Move;
        TurnMode.Tag = GizmoMode.Turn;
        SizeMode.Tag = GizmoMode.Size;
        ShowMode();
        Title.HelpRequested += (_, _) => ShellPage.Current.Navigate(typeof(DocsPage), "map");
        _away.Tick += (_, _) => { _away.Stop(); Close(); };
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _away.Stop();
        if (_scene != null && _sceneOf != App.Settings.GameFolder) Close();   // another game was chosen meanwhile
        if (_scene != null)
        {
            _last = default;
            _redraw = true;
            CompositionTarget.Rendering -= Tick;
            CompositionTarget.Rendering += Tick;
        }
        else if (_opening && _client == null) _again = true;
        else if (_open && _scene == null) _ = OpenAsync();   // back on the page
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        // the open map stays for a while, not drawn: opening it again takes seconds
        if (_scene != null || _opening && e.SourcePageType == typeof(DocsPage))
        {
            CompositionTarget.Rendering -= Tick;
            _down.Clear();
            _away.Start();
        }
        else
        {
            _again = false;
            Close();
        }
    }

    /// <summary>Lets go of the map, and the graphics memory it takes, when nobody comes back to it.</summary>
    private readonly DispatcherTimer _away = new() { Interval = TimeSpan.FromMinutes(3) };
    private string _sceneOf = "";

    private void Load()
    {
        Select(null, null);
        _edits.Load(EditMod.Folder);
        _layers.Load(EditMod.Folder);
        DamagedBar.Message = _edits.Damaged ?? _layers.Damaged ?? "";
        DamagedBar.IsOpen = DamagedBar.Message.Length > 0;
        ShowNotes(null);
        SelectLayer(null);
        SelectNode(null);
        _roads.Clear();
        _roadTile = int.MinValue;
        ShowOwn();
        LookForStale();
    }

    /// <summary>An own model of the mod has to be built again (exported again, solid as something else, of an older version): there is something to save.</summary>
    private bool _stale;

    private void LookForStale()
    {
        _stale = _edits.Damaged == null && OwnModels.Stale(EditMod.Folder, _edits.All);
        Mod.Unsaved = IsUnsaved;
    }

    private bool IsUnsaved => _edits.Unsaved || _roads.Unsaved || _layers.Unsaved || _stale;

    /// <summary>Tells the view where the models of the user's own are.</summary>
    private void ShowOwn()
    {
        if (_scene is not { } scene) return;
        foreach (var e in _edits.Changed.Where(e => e.Own != null)) scene.Own(e.Model, e.Name, Path.Combine(EditMod.Folder, e.Own!));
    }

    // ---------- opening and closing ----------

    private async void Open_Click(object sender, RoutedEventArgs e) => await OpenAsync();

    private async Task OpenAsync()
    {
        if (_opening || _scene != null) return;
        if (!App.Settings.GameFolderValid)
        {
            BusyText.Text = "Choose the game's folder in Game Setup first.";
            return;
        }
        _opening = true;
        OpenButton.Visibility = Visibility.Collapsed;
        Busy.Visibility = Visibility.Visible;
        Busy.IsActive = true;
        BusyText.Text = "Opening the map…";
        WorldClient? client = null;
        int closes = _closes;
        try
        {
            // being read ahead: wait for it instead of reading the same beside it
            await GameIndex.WaitAsync(GameIndex.Map, t => DispatcherQueue.TryEnqueue(() => { if (_opening && _scene == null) BusyText.Text = t; }));
            if (closes != _closes) return; // left meanwhile
            client = _client = new WorldClient();
            client.Progress += t => DispatcherQueue.TryEnqueue(() =>
            {
                if (_client != client) return;
                if (_scene != null) Say(t);
                else BusyText.Text = t + (t.Contains("levels.rpf") ? "\n\nOnly the first time: 10 to 20 minutes" : "");
            });
            _renderer = new WorldRenderer(Panel) { Shadows = ShadowsBox.IsChecked == true };
            var scene = new WorldScene(client, _renderer) { Edits = _edits, LayerEdits = () => _layers.Request(_edits, EditMod.Folder), Entered = of => _edits.Bring(of.Archetype, of.Placed) };
            _info = await scene.OpenAsync();
            if (_client != client)
            {
                scene.Dispose();
                return;
            }
            _scene = scene;
            _sceneOf = App.Settings.GameFolder;
            _roadsRead = _lightsRead = false;
            scene.Detail = (float)DetailSlider.Value;
            scene.OnlyLevel = LevelBox.SelectedIndex - 1;
            SetTime((float)TimeSlider.Value);
            ShowOwn();
            scene.EditsChanged();
            _open = true;
            EmptyPanel.Visibility = Visibility.Collapsed;
            HintHost.Visibility = StatusHost.Visibility = Visibility.Visible;
            GoButton.IsEnabled = AddButton.IsEnabled = true;
            ApplyLayers();
            _last = default;
            CompositionTarget.Rendering += Tick;
            Surface.Focus(FocusState.Programmatic);
            await LoadGroundAsync(client);
        }
        catch (Exception ex) when (ex is ToolException or SharpDX.SharpDXException or InvalidOperationException or IOException)
        {
            App.Log($"map: {ex}");
            if (_client != client) return;
            if (_scene == null)
            {
                Close();
                BusyText.Text = ex.Message;
            }
            else Say(ex.Message);
        }
        finally
        {
            _opening = false;
            Busy.IsActive = false;
            Busy.Visibility = Visibility.Collapsed;
            if (_scene == null) OpenButton.Visibility = Visibility.Visible;
        }
        // left while it opened, and back since: that one was closed
        if (_again)
        {
            _again = false;
            await OpenAsync();
        }
    }

    private bool _again;
    private int _closes;

    private void Close()
    {
        _closes++;
        CompositionTarget.Rendering -= Tick;
        Select(null, null);
        Asset.Close();
        CloseTraced();
        CloseFinds();
        _client?.Dispose();
        _scene?.Dispose();
        _renderer?.Dispose();
        _client = null;
        _scene = null;
        _renderer = null;
        _down.Clear();
        GoButton.IsEnabled = AddButton.IsEnabled = false;
        ExportButton.IsEnabled = AssetButton.IsEnabled = false;
        MiniHost.Visibility = HintHost.Visibility = StatusHost.Visibility = Visibility.Collapsed;
        StatusText.Text = "";
        EmptyPanel.Visibility = Visibility.Visible;
        OpenButton.Visibility = Visibility.Visible;
        BusyText.Text = "";
    }

    private async Task LoadGroundAsync(WorldClient client)
    {
        var picture = await client.AskAsync("ground-picture");
        var heights = await client.AskAsync("ground");
        if (_client != client) return;
        _groundBox = Enumerable.Range(0, 6).Select(i => BitConverter.ToSingle(heights, i * 4)).ToArray();
        _groundWidth = BitConverter.ToInt32(heights, 24);
        _ground = new float[(heights.Length - 32) / 4];
        Buffer.BlockCopy(heights, 32, _ground, 0, _ground.Length * 4);
        var image = new BitmapImage { DecodePixelWidth = 1024 };
        using (var ms = new MemoryStream(picture))
        using (var ras = ms.AsRandomAccessStream()) await image.SetSourceAsync(ras);
        MiniImage.Source = image;
        MiniHost.Visibility = Visibility.Visible;
        ShowPlace();
    }

    private float GroundAt(float x, float y)
    {
        if (_ground == null || _groundBox is not { } b) return 0;
        int rows = _ground.Length / _groundWidth;
        int c = (int)((x - b[0]) / (b[3] - b[0]) * _groundWidth), r = (int)((y - b[1]) / (b[4] - b[1]) * rows);
        return c < 0 || r < 0 || c >= _groundWidth || r >= rows ? 0 : MathF.Max(0, _ground[r * _groundWidth + c]);
    }

    // ---------- every frame ----------

    private void Tick(object? sender, object e)
    {
        if (!IsLoaded || _scene == null || _renderer == null || Asset.IsOpen) return;
        var now = e is RenderingEventArgs r ? r.RenderingTime : TimeSpan.Zero;
        float dt = _last == default ? 0 : Math.Clamp((float)(now - _last).TotalSeconds, 0, 0.1f);
        _last = now;
        try { Fly(dt); Step(); Trace(); }
        catch (SharpDX.SharpDXException ex)
        {
            // the graphics driver was reset or updated
            App.Log($"map: {ex.Message}");
            Close();
            BusyText.Text = "The graphics driver stopped. Open the map again.";
        }
    }

    private void Fly(float dt)
    {
        var go = Vector3.Zero;
        bool Is(VirtualKey k) => _down.Contains(k);
        if (Is(VirtualKey.W) || Is(VirtualKey.Up)) go += _camera.Forward;
        if (Is(VirtualKey.S) || Is(VirtualKey.Down)) go -= _camera.Forward;
        if (Is(VirtualKey.D) || Is(VirtualKey.Right)) go += _camera.Right;
        if (Is(VirtualKey.A) || Is(VirtualKey.Left)) go -= _camera.Right;
        if (Is(VirtualKey.E)) go += Vector3.UnitY;
        if (Is(VirtualKey.Q)) go -= Vector3.UnitY;
        if (go != Vector3.Zero) _camera.Position += Vector3.Normalize(go) * _speed * (Is(VirtualKey.Shift) ? 4 : 1) * dt;
    }

    private void Step(string? picture = null)
    {
        var scene = _scene!;
        bool moved = _camera.Position != _drawnFrom || (_camera.Yaw, _camera.Pitch) != _drawnTo;
        var now = DateTime.UtcNow;
        if ((now - _updated).TotalMilliseconds > 130)
        {
            _updated = now;
            scene.Update(_camera.Position);
            if (TrafficBox.IsChecked == true) LoadTraffic();
            Say(null);
            ShowInterior();
            Lighten(scene);
            if (moved) ShowPlace();
        }
        if (!moved && !scene.Dirty && !_redraw && (!_renderer!.Settling || scene.Loading) && picture == null) return;
        scene.Dirty = _redraw = false;
        _drawnFrom = _camera.Position;
        _drawnTo = (_camera.Yaw, _camera.Pitch);
        _camera.SetView((float)Panel.ActualWidth, (float)Panel.ActualHeight);

        _picked.Clear();
        _paint.Clear();
        PaintMark();
        if (_selected is { Deleted: false } s && _selectedModel is { } m)
        {
            _picked.Add((m, s.Now));
            var (lo, hi) = m.Box;
            _paint.Box(lo, hi, s.Now, Windows.UI.Color.FromArgb(255, 255, 190, 60));
            _gizmo.Update(_editable ? Pivot(s) : null, _camera);
            _paint.Lines.AddRange(_gizmoPaint.Lines);
            _paint.Corners.AddRange(_gizmoPaint.Corners);
        }
        else _gizmo.Update(null, _camera);
        if (TrafficBox.IsChecked == true) PaintTraffic();
        PaintLayer();
        _renderer!.Draw(_camera, scene, _picked, _paint, picture);
    }

    private string _said = "";
    private DateTime _saidUntil;

    private void Say(string? text)
    {
        if (text != null) (_said, _saidUntil) = (text, DateTime.UtcNow.AddSeconds(6));
        if (_scene == null || _renderer == null) return;
        var at = FlyCamera.ToGame(_camera.Position);
        var line = string.Create(CultureInfo.InvariantCulture, $"{at.X:0}, {at.Y:0}, {at.Z:0}   ·   {_speed:0} m/s");
        var more = DateTime.UtcNow < _saidUntil ? _said : _scene.Wrong ?? (_scene.Waiting > 0 || _scene.Reading ? "Loading…" : "");
        StatusText.Text = more.Length > 0 ? line + "\n" + more : line;
    }

    // ---------- the small map ----------

    private void ShowPlace()
    {
        if (_groundBox is not { } b || MiniHost.Visibility != Visibility.Visible) return;
        var at = FlyCamera.ToGame(_camera.Position);
        double side = MiniHost.Width - 2;
        Canvas.SetLeft(MiniArrow, Math.Clamp((at.X - b[0]) / (b[3] - b[0]) * side, 0, side));
        Canvas.SetTop(MiniArrow, Math.Clamp((1 - (at.Y - b[1]) / (b[4] - b[1])) * side, 0, side));
        MiniArrow.RenderTransform = new RotateTransform { Angle = _camera.Yaw * 180 / Math.PI };
    }

    private void Mini_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_groundBox is not { } b) return;
        var p = e.GetCurrentPoint(MiniImage).Position;
        GoTo((float)(b[0] + p.X / MiniImage.ActualWidth * (b[3] - b[0])), (float)(b[4] - p.Y / MiniImage.ActualHeight * (b[4] - b[1])), null);
        if (MiniHost.Width > 300) MiniSize_Click(sender, null!);
        e.Handled = true;
    }

    private void MiniSize_Click(object sender, RoutedEventArgs e)
    {
        bool large = MiniHost.Width < 300;
        MiniHost.Width = MiniHost.Height = large ? Math.Max(320, Math.Min(ViewHost.ActualWidth, ViewHost.ActualHeight) - 24) : 210;
        MiniIcon.Glyph = large ? "" : "";
        ShowPlace();
    }

    /// <summary>Goes above a place of the game's space, or to it when the height is given.</summary>
    private void GoTo(float x, float y, float? z)
    {
        _camera.Pitch = z == null ? -0.5f : -0.25f;
        _camera.LookAt(FlyCamera.FromGame(new Vector3(x, y, z ?? GroundAt(x, y))), z == null ? 160 : 14);
        _redraw = true;
        ShowPlace();
        Surface.Focus(FocusState.Programmatic);
    }

    private static float[]? Numbers(string text)
    {
        var parts = text.Split(new[] { ',', ' ', ';' }, StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length is < 2 or > 3) return null;
        var list = new List<float>();
        foreach (var p in parts)
            if (float.TryParse(p, NumberStyles.Float, CultureInfo.InvariantCulture, out var v) && MathF.Abs(v) < 50000) list.Add(v);
            else return null;
        return list.ToArray();
    }

    // ---------- layers ----------

    private void Layer_Click(object sender, RoutedEventArgs e) => ApplyLayers();

    private void ApplyLayers()
    {
        if (_scene == null) return;
        var l = _scene.Layers;
        l.Roads = RoadsBox.IsChecked == true;
        l.Lights = LightsBox.IsChecked == true;
        l.Sea = SeaBox.IsChecked == true;
        _scene.Interiors = InteriorsBox.IsChecked == true;
        _scene.Story = StoryBox.IsChecked == true;
        ShowInterior();
        Retrace();
        _scene.ShowPieces(0, CollisionBox.IsChecked == true);
        _scene.ShowPieces(1, NavigationBox.IsChecked == true);
        FitPanel.Visibility = NavigationBox.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        if (_layerPick is { } picked && (picked.Walking ? NavigationBox : CollisionBox).IsChecked != true) SelectLayer(null);
        if (l.Roads && !_roadsRead) { _roadsRead = true; _ = Try(_scene.LoadRoadsAsync()); }
        if (TrafficBox.IsChecked != true) SelectNode(null);
        else _roadTile = int.MinValue;
        if (l.Lights && !_lightsRead) { _lightsRead = true; _ = Try(_scene.LoadLightsAsync()); }
        _redraw = true;
    }

    private async Task Try(Task work)
    {
        try { await work; }
        catch (Exception ex) when (ex is ToolException or SharpDX.SharpDXException or IOException)
        {
            App.Log($"map: {ex.Message}");
            Say(ex.Message);
        }
    }

    private void LevelBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_scene != null) { _scene.OnlyLevel = LevelBox.SelectedIndex - 1; _redraw = true; }
    }

    private void DetailSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_scene != null) { _scene.Detail = (float)e.NewValue; _redraw = true; }
    }

    private void TimeSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetTime((float)e.NewValue);

    private void ShadowsBox_Click(object sender, RoutedEventArgs e)
    {
        if (_renderer == null) return;
        _renderer.Shadows = ShadowsBox.IsChecked == true;
        _redraw = true;
    }

    /// <summary>Lights the view as at <paramref name="hours"/>; at night with the street lights, read for it if they weren't.</summary>
    private void SetTime(float hours)
    {
        TimeSlider.Header = $"Time of day: {SkyLight.Clock(hours)}";
        if (_renderer == null || _scene == null) return;
        _renderer.Light = SkyLight.At(hours);
        if (_renderer.Light.Night > 0.5f && !_lightsRead) { _lightsRead = true; _ = Try(_scene.LoadLightsAsync()); }
        _redraw = true;
        Retrace();
    }

    // ---------- mouse and keys ----------

    private void Surface_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_scene == null) return;
        Surface.Focus(FocusState.Pointer);
        var point = e.GetCurrentPoint(Surface);
        _pressed = _lastPoint = new((float)point.Position.X, (float)point.Position.Y);
        _moved = false;
        _pull = point.Properties.IsLeftButtonPressed && BeginGizmo(_pressed) ? Pull.Gizmo : Pull.Look;
        Surface.CapturePointer(e.Pointer);
        e.Handled = true;
    }

    private void Surface_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_scene == null) return;
        var p = e.GetCurrentPoint(Surface).Position;
        var at = new Vector2((float)p.X, (float)p.Y);
        if (_pull == Pull.None)
        {
            if (_editable) { _gizmo.Hover(at, _camera); _redraw = true; }
            return;
        }
        if (!_moved && Vector2.Distance(at, _pressed) < 4) return;
        _moved = true;
        if (_pull == Pull.Look) _camera.Turn((at.X - _lastPoint.X) * 0.004f, -(at.Y - _lastPoint.Y) * 0.004f);
        else DragGizmo(at, e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control));
        _lastPoint = at;
    }

    private void Surface_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        bool click = _pull == Pull.Look && !_moved && e.GetCurrentPoint(Surface).Properties.PointerUpdateKind == PointerUpdateKind.LeftButtonReleased;
        EndPull();
        Surface.ReleasePointerCapture(e.Pointer);
        if (click) _ = PickAsync(_pressed);
    }

    private void Surface_PointerCaptureLost(object sender, PointerRoutedEventArgs e) => EndPull();

    private void EndPull()
    {
        if (_pull == Pull.Gizmo)
        {
            _gizmo.End();
            if (_before is { } was && _selected is { } now && now.Now != was.Now)
            {
                // one step to undo for the whole drag
                _quiet = true;
                _edits.Swap(now.Id, _known ? was : null);
                _quiet = false;
                Change(now);
            }
            _before = null;
        }
        _pull = Pull.None;
    }

    private void Surface_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        int notches = e.GetCurrentPoint(Surface).Properties.MouseWheelDelta / 120;
        _speed = Math.Clamp(_speed * MathF.Pow(1.25f, notches), 1, 2000);
        Say(null);
        e.Handled = true;
    }

    private static bool Ctrl => InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    private void Surface_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_scene == null) return;
        e.Handled = true;
        if (Ctrl)
        {
            switch (e.Key)
            {
                case VirtualKey.Z: Undo_Click(sender, e); break;
                case VirtualKey.Y: Redo_Click(sender, e); break;
                case VirtualKey.D: Duplicate_Click(sender, e); break;
                case VirtualKey.S: _ = Mod.SaveAsync(); break;
                default: e.Handled = false; break;
            }
            return;
        }
        switch (e.Key)
        {
            case VirtualKey.W or VirtualKey.A or VirtualKey.S or VirtualKey.D or VirtualKey.Q or VirtualKey.E or VirtualKey.Shift or VirtualKey.Up or VirtualKey.Down or VirtualKey.Left or VirtualKey.Right:
                _down.Add(e.Key);
                break;
            case VirtualKey.Number1: SetMode(GizmoMode.None); break;
            case VirtualKey.Number2: SetMode(GizmoMode.Move); break;
            case VirtualKey.Number3: SetMode(GizmoMode.Turn); break;
            case VirtualKey.Number4: SetMode(GizmoMode.Size); break;
            case VirtualKey.Delete: Delete_Click(sender, e); break;
            case VirtualKey.F: Closer_Click(sender, e); break;
            case VirtualKey.Escape: Select(null, null); break;
            default: e.Handled = false; break;
        }
    }

    private void Surface_KeyUp(object sender, KeyRoutedEventArgs e) => _down.Remove(e.Key);

    private void Surface_LostFocus(object sender, RoutedEventArgs e) => _down.Clear();

    private void Mode_Click(object sender, RoutedEventArgs e) => SetMode((GizmoMode)((FrameworkElement)sender).Tag);

    private void SetMode(GizmoMode mode)
    {
        _gizmo.Mode = mode;
        ShowMode();
        _redraw = true;
    }

    private void ShowMode()
    {
        foreach (var b in new[] { SelectMode, MoveMode, TurnMode, SizeMode }) b.IsChecked = (GizmoMode)b.Tag == _gizmo.Mode;
    }

    // ---------- selecting ----------

    private async Task PickAsync(Vector2 pixel)
    {
        if (_scene is not { } scene) return;
        if (TrafficBox.IsChecked == true)
        {
            if (NodeAt(pixel) is { } node)
            {
                Select(null, null);
                SelectNode(node);
                return;
            }
            SelectNode(null);
        }
        var ray = _camera.Ray(pixel);
        var met = scene.Pick(ray);
        if ((NavigationBox.IsChecked == true || CollisionBox.IsChecked == true) && await PickLayerAsync(ray, met?.Distance)) return;
        SelectLayer(null);
        if (met is not { } hit)
        {
            Select(null, null);
            return;
        }
        var d = hit.Thing;
        var inside = scene.InteriorOf(d);
        if (_edits.Changed.FirstOrDefault(x => !x.Deleted && x.Model == d.Model.Key && x.Now == d.Place) is { } known)
        {
            Select(known, d.Model);
            return;
        }
        if (inside is { } i)
        {
            Select(DraftOf(i.Of, i.Thing), d.Model);
            return;
        }
        var draft = new MapEdit { Name = d.Model.Name, Model = d.Model.Key, Archetype = HashOf(d.Model.Name), Stock = d.Place, Now = d.Place, Node = d.Node };
        int level = scene.LevelOf(d.Node);
        Select(draft, d.Model, level);
        if (level == 0) await Try(FindAsync(draft, d.Model));
    }

    /// <summary>The game's hash of a name; a name that isn't known is its hash already.</summary>
    internal static uint HashOf(string name)
    {
        if (name.Length == 8 && uint.TryParse(name, NumberStyles.HexNumber, null, out var direct)) return direct;
        uint h = 0;
        foreach (char c in name.ToLowerInvariant())
        {
            h += c;
            h += h << 10;
            h ^= h >> 6;
        }
        h += h << 3;
        h ^= h >> 11;
        return h + (h << 15);
    }

    /// <param name="far">the model whose stand-ins for far away are looked for too</param>
    private async Task<List<Found>> WhoAsync(Vector3 at, uint? far = null)
    {
        var g = FlyCamera.ToGame(at);
        return JsonSerializer.Deserialize<List<Found>>(await _client!.AskAsync("who", new { position = new[] { g.X, g.Y, g.Z }, far }), Web)!;
    }

    /// <summary>Finds the files that hold the object and what stands in for it alone; then it can be edited.</summary>
    private async Task FindAsync(MapEdit draft, WorldModel model)
    {
        var at = draft.Stock!.Value.Translation;
        var found = await WhoAsync(at, draft.Archetype);
        if (_selected?.Id != draft.Id || _scene is not { } scene) return;
        // the game has some objects several times at one place, most in a file each: all that stand as this one does look
        // like one, and change together
        var here = MapEdits.GameMatrix(draft.Stock!.Value);
        var same = found.Where(f => f.Hash == draft.Archetype && MapEdits.Near(f.Place, here)).OrderBy(f => f.Kind == "entity" ? 0 : 1).ToList();
        if (same.Count == 0)
        {
            ThingDetail.Text = "Which map file holds this one isn't known, so it can't be edited.";
            return;
        }
        var targets = same.Select(f => f.Target).ToList();
        // the same at a distance, when it is drawn in groups there
        targets.AddRange(same.SelectMany(f => f.Far ?? Array.Empty<MapTarget>()));
        int standIn = -1;
        if (draft.Node < 0 && scene.StandInOf(draft.Model, draft.Stock.Value, out bool alone) is var n and >= 0 && alone)
        {
            var theirs = await scene.ModelAsync(scene.KeyOf(n));
            var place = scene.PlaceOf(n).Translation;
            var others = place == at ? found : await WhoAsync(place);
            if (_selected?.Id != draft.Id) return;
            var stands = MapEdits.GameMatrix(scene.PlaceOf(n));
            if (others.Where(f => f.Hash == HashOf(theirs.Name) && MapEdits.Near(f.Place, stands)).Select(f => f.Target).ToList() is { Count: > 0 } them)
            {
                targets.AddRange(them);
                standIn = n;
            }
        }
        // one target for those of one file: they are found there together
        targets = targets.DistinctBy(t => (t.File, t.Kind, t.Archetype)).ToList();
        Select(draft with { Targets = targets, StandIn = standIn, Times = same.Count, Switched = same.All(f => f.Switched) }, model);
    }

    private void Select(MapEdit? edit, WorldModel? model, int level = 0)
    {
        _selected = edit;
        _selectedModel = model;
        _selectedLevel = level;
        _editable = edit is { Deleted: false } && level == 0 && edit.Targets.Count > 0;
        _redraw = true;
        NothingText.Visibility = edit == null ? Visibility.Visible : Visibility.Collapsed;
        ThingPanel.Visibility = edit == null ? Visibility.Collapsed : Visibility.Visible;
        ModeBar.Visibility = _editable ? Visibility.Visible : Visibility.Collapsed;
        ExportButton.IsEnabled = AssetButton.IsEnabled = edit != null && model is { IsNothing: false };
        ShowOwnNotes(edit, model);
        if (edit == null) return;
        ThingName.Text = edit.Name;
        EditPanel.Visibility = _editable ? Visibility.Visible : Visibility.Collapsed;
        CloserButton.Visibility = level > 0 ? Visibility.Visible : Visibility.Collapsed;
        ResetButton.IsEnabled = !edit.IsNew && edit.IsChanged;
        ThingDetail.Text = level > 0 ? $"{LevelName(level)}: it stands in for what is there up close."
            : edit.Targets.Count == 0 ? (edit.Placed != null ? "Which file holds this interior isn't known, so it can't be edited." : "Looking it up…")
            : (edit.IsNew ? "New, in " : "") + Path.GetFileName(edit.Targets[0].File)
                + (edit.Placed != null && InteriorCopies(edit) is > 1 and var n ? $"\nThe game uses this interior {n} times: all change together." : "")
                + (edit.Targets[0].Set != null ? "\nThe game shows it only with its group." : "")
                + (edit.Times > 1 ? $"\nThe game has it {edit.Times} times at this spot: all change together." : "")
                + (edit.Switched ? "\nThe game has it there only for a part of the story or an event." : "")
                + (edit.Targets.Any(t => t.Archetype != edit.Archetype) ? "\nIts distant versions change with it." : "");
        ToolTipService.SetToolTip(ThingDetail, edit.Targets.Count > 0 ? string.Join("\n", edit.Targets.Select(t => t.File).Distinct()) : null);
        Fill();
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (_selected is null || _selectedModel is not { IsNothing: false }) return;
        var folder = await SetupPage.PickFolderAsync();
        if (folder == null) return;
        ExportButton.IsEnabled = false;
        try
        {
            var (glb, textures) = await ExportAsync(folder);
            await App.ShowMessageAsync("Model exported", $"Saved {glb}{(textures > 0 ? $" with {textures} pictures in textures" : "")} and its map details (.map.json) to {folder}.");
        }
        catch (Exception ex) { await App.ShowMessageAsync("Could not export the model", ex.Message); }
        finally { ExportButton.IsEnabled = _selected is not null && _selectedModel is { IsNothing: false }; }
    }

    /// <summary>Saves the selected model as a .glb with its pictures, and where this one stands as .map.json.</summary>
    private async Task<(string Glb, int Textures)> ExportAsync(string folder)
    {
        if (_selected is not { } edit || _selectedModel is not { IsNothing: false } model) throw new ToolException("Nothing is selected.");
        {
            string name = new string((model.Name.Length == 0 ? "map-model" : model.Name).Select(c => char.IsLetterOrDigit(c) || c is '_' or '-' ? c : '_').ToArray());
            if (name.Length == 0) name = "map-model";
            string glb;
            string? member = null;
            int textures = 0;
            bool own = _selectedLevel == 0 && edit.Own != null;
            if (own)
            {
                // the mod's own model: the user's file as they gave it, not the game's
                var source = Path.Combine(EditMod.Folder, edit.Own!);
                if (!File.Exists(source)) throw new ToolException($"The map's own model is missing: {edit.Own}");
                glb = Path.Combine(folder, name + ".glb");
                File.Copy(source, glb, true);
            }
            else
            {
                // always the game's stock model from levels.rpf (a member of a drawable dictionary too), never the
                // page's preview of it
                (glb, member, textures) = await Backend.SaveMapModelAsync("levels.rpf", model.Key, folder, name);
            }
            static float[] Game(Vector3 v) { var g = FlyCamera.ToGame(v); return new[] { g.X, g.Y, g.Z }; }
            static float[] Row(Matrix4x4 m) => new[] { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };
            var info = new
            {
                // the model: what was saved
                model = model.Name,
                source = own ? "own model of the mod" : "levels.rpf",
                key = $"0x{model.Key:X16}",
                drawable = $"0x{model.Key & 0xFF_FFFF_FFFF:X10}",
                member,
                level = _selectedLevel == 0 ? "high" : LevelName(_selectedLevel),
                textures,
                // the instance: where this one object stands in the map (the model above is shared by every copy)
                instance = new
                {
                    name = edit.Name,
                    isNew = edit.IsNew,
                    // game axes (Z up), metres
                    position = Game(edit.Now.Translation),
                    stockPosition = edit.Stock is { } sp ? Game(sp.Translation) : null,
                    // row-major, in the .glb's own axes (Y up): places the saved model where this one stands
                    matrixYUp = Row(edit.Now),
                    stockMatrixYUp = edit.Stock is { } st ? Row(st) : null,
                    drawnWithin = edit.Far > 0 ? edit.Far : (float?)null,
                },
                mapFile = edit.Targets.Select(t => t.File).Distinct().ToArray(),
                kind = edit.Targets.Select(t => t.Kind).Distinct().ToArray(),
                targets = edit.Targets
            };
            await File.WriteAllTextAsync(Path.Combine(folder, name + ".map.json"), JsonSerializer.Serialize(info, Web));
            return (glb, textures);
        }
    }

    private static string LevelName(int level) => level == 1 ? "LOD" : $"SLOD {level - 1}";

    private void Closer_Click(object sender, RoutedEventArgs e)
    {
        if (_selected is not { } s || _selectedModel is not { } m) return;
        float radius = MathF.Max(2, m.Radius);
        _camera.LookAt(Vector3.Transform(m.Centre, s.Now), _selectedLevel > 0 ? MathF.Min(radius * 1.4f, 70) : radius * 2.2f);
        _redraw = true;
    }

    // ---------- changing ----------

    /// <summary>The point an object turns about: its own, or the middle of its foot when that lies outside of it.</summary>
    private Vector3 Pivot(MapEdit e)
    {
        var (lo, hi) = _selectedModel!.Box;
        var nearest = Vector3.Clamp(Vector3.Zero, lo, hi);
        return Vector3.Transform(nearest.Length() < 0.1f * (hi - lo).Length() ? Vector3.Zero : new Vector3((lo.X + hi.X) / 2, lo.Y, (lo.Z + hi.Z) / 2), e.Now);
    }

    private static Quaternion TurnOf(Matrix4x4 m) => Matrix4x4.Decompose(m, out _, out var q, out _) ? q : Quaternion.Identity;

    private bool _known;

    private bool BeginGizmo(Vector2 pixel)
    {
        if (!_editable || _selected is not { } s || !_gizmo.Begin(pixel, _camera, new PartPose { Turn = TurnOf(s.Now) })) return false;
        _before = s;
        _known = _edits.Find(s.Id) != null;
        _pivot = Pivot(s);
        return true;
    }

    private void DragGizmo(Vector2 pixel, bool snap)
    {
        if (_before is not { } b) return;
        var pose = _gizmo.Drag(pixel, _camera, snap);
        var size = pose.Size;
        if (!b.IsInstance && size.X != size.Z) size.X = size.Z = size.X != 1 ? size.X : size.Z;   // the files have one number for both
        var start = b.Now;
        var turn = Quaternion.Concatenate(Quaternion.Conjugate(TurnOf(start)), pose.Turn);
        // about the pivot, with the far place left out of the sums for the sake of the digits
        start.Translation -= _pivot;
        Matrix4x4.Invert(start, out var back);
        var own = Vector3.Transform(Vector3.Zero, back);
        var now = Matrix4x4.CreateTranslation(-own) * Matrix4x4.CreateScale(size) * Matrix4x4.CreateTranslation(own) * start * Matrix4x4.CreateFromQuaternion(turn);
        now.Translation += _pivot + pose.Move;

        // shown while it is dragged, without a step to undo
        var e = b with { Now = now };
        _quiet = true;
        _edits.Swap(b.Id, e);
        _quiet = false;
        _selected = e;
        _scene?.EditsChanged();
        _scene?.Update(_camera.Position);
        Fill();
        _redraw = true;
    }

    private void Change(MapEdit e)
    {
        _edits.Set(e);
        Select(e, _selectedModel);
    }

    private void EditsAltered()
    {
        if (_quiet) return;
        ShowChanges();
        _scene?.EditsChanged();
        ShowInterior(true);
        Retrace();
        if (_layers.Fit) _scene?.RenewPieces(1);
        _updated = default;
        _redraw = true;
    }

    private void ShowChanges()
    {
        Mod.Unsaved = IsUnsaved;
        if (!_stepping) LookForSteps();
        UndoButton.IsEnabled = _done.Count > 0;
        RedoButton.IsEnabled = _undone.Count > 0;
        var list = _edits.Changed.Select(e => new ChangeRow { Id = e.Id, Text = $"{(e.Deleted ? "Deleted" : e.IsNew ? "New" : "Changed")}: {e.Name}" })
            .Concat(_layers.Blocked.Select(b => new ChangeRow { Place = new Vector3(b[0], b[1], b[2]), Text = string.Create(CultureInfo.InvariantCulture, $"Nobody walks at {b[0]:0}, {b[1]:0}") }))
            .Concat(_layers.Holes.Select(h => new ChangeRow { Place = h.Place, Text = $"Collision taken out: {h.Name}" })).ToList();
        ChangesCard.Visibility = list.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        ChangesTitle.Text = list.Count == 1 ? "1 change" : $"{list.Count} changes";
        ChangesList.ItemsSource = list;
    }

    private async void ChangesList_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is ChangeRow { Place: { } place })
        {
            GoTo(place.X, place.Y, place.Z);
            return;
        }
        if (_scene is not { } scene || e.ClickedItem is not ChangeRow row || _edits.Find(row.Id) is not { } edit) return;
        await Try(Show());
        async Task Show()
        {
            var model = await scene.ModelAsync(edit.Model);
            Select(edit, model);
            if (edit.Deleted)
            {
                // nothing but Reset makes sense
                ThingDetail.Text = "Deleted. Reset brings it back.";
                EditPanel.Visibility = Visibility.Visible;
            }
            Closer_Click(sender, e);
        }
    }

    // with the traffic nodes shown (or nothing else to undo), undo and redo are theirs
    // the steps of objects (0), road nodes (1) and layers (2) in the order they were made: each keeps its own list
    private readonly List<int> _done = new(), _undone = new();
    private readonly (int Undo, int Redo)[] _steps = new (int, int)[3];

    private void LookForSteps(bool made = true)
    {
        var now = new[] { _edits.Steps, _roads.Steps, _layers.Steps };
        for (int k = 0; k < 3; k++)
        {
            int more = now[k].Undo - _steps[k].Undo;
            _steps[k] = now[k];
            if (!made) continue;
            if (now[k] == (0, 0)) { _done.RemoveAll(d => d == k); _undone.RemoveAll(d => d == k); }
            else if (more > 0) { _done.AddRange(Enumerable.Repeat(k, more)); _undone.Clear(); }
        }
    }

    private bool _stepping;

    private void Undo_Click(object sender, RoutedEventArgs e) => StepOver(_done, _undone, () => _edits.Undo(), () => _roads.Undo(), () => _layers.Undo());
    private void Redo_Click(object sender, RoutedEventArgs e) => StepOver(_undone, _done, () => _edits.Redo(), () => _roads.Redo(), () => _layers.Redo());

    private void StepOver(List<int> from, List<int> to, params Action[] each)
    {
        LookForSteps();
        if (from.Count == 0) return;
        int k = from[^1];
        from.RemoveAt(from.Count - 1);
        to.Add(k);
        _stepping = true;
        try { each[k](); }
        finally { _stepping = false; }
        LookForSteps(false);
        if (k == 0) AfterUndo(); else if (k == 1) SelectNode(_node);
        ShowChanges();
    }

    private void AfterUndo()
    {
        if (_selected is not { } s || _selectedLevel > 0) return;
        var now = _edits.Find(s.Id) ?? (s.IsNew ? null : s with { Now = s.Stock!.Value, Deleted = false });
        Select(now is { Deleted: true } ? null : now, _selectedModel);
    }

    private void Delete_Click(object sender, RoutedEventArgs e)
    {
        if (_selected is not { } s || !_editable) return;
        if (s.IsNew) _edits.Forget(s.Id);
        else _edits.Set(s with { Deleted = true });
        Select(null, null);
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (_selected is not { IsNew: false } s) return;
        _edits.Forget(s.Id);
        Select(s with { Now = s.Stock!.Value, Deleted = false }, _selectedModel);
    }

    private void Ground_Click(object sender, RoutedEventArgs e)
    {
        if (!_editable || _selected is not { } s || _selectedModel is not { } m || _scene is not { } scene) return;
        var (lo, hi) = m.Box;
        var corners = Enumerable.Range(0, 8).Select(i => Vector3.Transform(new Vector3((i & 1) != 0 ? hi.X : lo.X, (i & 2) != 0 ? hi.Y : lo.Y, (i & 4) != 0 ? hi.Z : lo.Z), s.Now)).ToList();
        var middle = corners.Aggregate(Vector3.Zero, (a, b) => a + b) / 8;
        float foot = corners.Min(c => c.Y);
        var from = new Vector3(middle.X, middle.Y + 0.5f, middle.Z);
        if (scene.Pick(new ViewRay(from, -Vector3.UnitY), 2000, d => d.Model == m && d.Place == s.Now) is not { } hit)
        {
            Say("There is no ground under it");
            return;
        }
        var now = s.Now;
        now.M42 += from.Y - hit.Distance - foot;
        Change(s with { Now = now });
    }

    // ---------- new objects ----------

    /// <summary>A map file near a place that holds objects of its own.</summary>
    private async Task<string> FileNearAsync(Vector3 at)
    {
        int tries = 0;
        foreach (var (_, where) in _scene!.Around(at).Where((_, i) => i % 4 == 0).Take(120).ToList())
        {
            if ((await WhoAsync(where)).FirstOrDefault(f => f.Kind == "entity" && f.Level is "HD" or "ORPHAN_HD" && !f.Switched) is { } f) return f.File;
            if (++tries > 30) break;
        }
        throw new ToolException("There is no map file near enough. Go closer to something and try again.");
    }

    private async void Duplicate_Click(object sender, RoutedEventArgs e) => await Try(DuplicateAsync());

    private async Task DuplicateAsync()
    {
        if (_selected is not { } s || !_editable || _selectedModel is not { } m) return;
        var now = s.Now;
        var (lo, hi) = m.Box;
        now.Translation += _camera.Right * MathF.Max(0.5f, MathF.Max(hi.X - lo.X, hi.Z - lo.Z) * 1.1f);
        if (s.IsInstance) now = Straight(now);
        var into = s.IsNew || !s.IsInstance ? Into.Of(s) : new Into(await FileNearAsync(now.Translation));
        AddNew(s.Name, s.Archetype, m, now, into, s.IsNew ? s.Like : s.Targets[0].File, s.Far, s.Own);
    }

    /// <summary>A placement as the objects of the files have it: the same size east and north.</summary>
    private static Matrix4x4 Straight(Matrix4x4 m)
    {
        if (!Matrix4x4.Decompose(m, out var size, out var turn, out var at)) return m;
        size.X = size.Z = (size.X + size.Z) / 2;
        return Matrix4x4.CreateScale(size) * Matrix4x4.CreateFromQuaternion(turn) * Matrix4x4.CreateTranslation(at);
    }

    private void AddNew(string name, uint archetype, WorldModel model, Matrix4x4 now, Into into, string? like, float far, string? own = null)
    {
        var edit = new MapEdit
        {
            Name = name, Model = model.Key, Archetype = archetype, Now = now, Like = like, Far = far, Own = own, Placed = into.Placed, Targets = new() { into.Target(archetype, now) }
        };
        _edits.Set(edit);
        Select(edit, model);
        if (_gizmo.Mode == GizmoMode.None) SetMode(GizmoMode.Move);
    }

    private async Task AddAsync(string name)
    {
        if (_scene is not { } scene || _client is not { } client) return;
        var key = JsonSerializer.Deserialize<ModelKey>(await client.AskAsync("model-key", new { name }), Web)!;
        var home = JsonSerializer.Deserialize<List<Found>>(await client.AskAsync("home", new { name }), Web)!.FirstOrDefault(f => f.Archetype == key.Archetype)
            ?? throw new ToolException($"The game's map has no {name} in it, so what it needs isn't known.");
        var model = await scene.ModelAsync(key.Key);
        if (_scene != scene) return;
        if (model.IsNothing) throw new ToolException($"{name} has nothing to draw.");
        var ray = _camera.Ray(new Vector2((float)Panel.ActualWidth / 2, (float)Panel.ActualHeight / 2));
        float away = scene.Pick(ray, 400)?.Distance ?? MathF.Max(10, model.Radius * 2.5f);
        var at = ray.Origin + ray.Direction * away;
        at.Y -= model.Box.Min.Y;
        var into = await IntoAsync(at);
        if (_scene != scene) return;
        if (into.Interior != null && !_scene.InteriorAt(at)!.Things.Any(t => t.Archetype == home.Hash))
        {
            var (own, kept, made) = await AsOwnAsync(name, key.Key);
            if (_scene != scene) return;
            AddNew(own, Vehicles.Joaat(own), made, Matrix4x4.CreateTranslation(at), into, null, OwnModels.Far, kept);
        }
        else AddNew(name, home.Hash, model, Matrix4x4.CreateTranslation(at), into, home.File, 0);
        Say($"Added {name}");
    }

    private async void Own_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in Blender.Files.Prepend(".obj").Prepend(".glb")) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is not { } file) return;
        AddFlyout.Hide();
        Say($"Adding {file.Name}…");
        await Try(AddFileAsync(file.Path));
    }

    /// <summary>Puts a model file of the user's own into the world: a .glb, or an OBJ or a file Blender reads made one first.</summary>
    private async Task AddFileAsync(string path)
    {
        var kind = Path.GetExtension(path).ToLowerInvariant();
        // the map takes a .glb: what isn't one is made one, with its materials' pictures in it, in the work folder
        var glb = Path.Combine(App.Settings.WorkFolder, "own-models", Path.GetFileNameWithoutExtension(path) + ".glb");
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        if (Blender.Files.Contains(kind)) await Blender.ToGlbAsync(path, glb);
        if (kind != ".obj")
        {
            var file = Blender.Files.Contains(kind) ? glb : path;
            if (!await AddSceneAsync(file)) await AddOwnAsync(file);
            return;
        }
        var unread = await Backend.ObjGlbAsync(path, glb);
        foreach (var why in unread) App.Log($"map: {Path.GetFileName(path)}: {why}");
        await AddOwnAsync(glb);
        if (unread.Count > 0) Say($"Added {Path.GetFileName(path)}, but {unread.Count} of its pictures couldn't be read: those parts show a plain colour.");
    }

    /// <summary>What to do with a file of several objects without asking (tests): apart or not.</summary>
    private bool? _apart;

    /// <summary>
    /// Puts the objects of a .glb of several (a map made in Blender) in one by one, as they stand to each other, the middle of their foot where the
    /// view points. False when it is one object, or the user wants it as one.
    /// </summary>
    private async Task<bool> AddSceneAsync(string glb)
    {
        if (_scene is not { } scene) return true;
        var parts = await Backend.MapSceneAsync(glb, Path.Combine(App.Settings.WorkFolder, "own-models", "scene", Path.GetFileNameWithoutExtension(glb)));
        if (_scene != scene) return true;
        if (parts.Places.Count == 0) return false;
        if (_apart is not { } apart)
        {
            var ask = new ContentDialog
            {
                XamlRoot = XamlRoot, Title = $"{Path.GetFileName(glb)} has {parts.Places.Count} objects", Content = "Separate objects can be moved one by one.",
                PrimaryButtonText = "Separate objects", SecondaryButtonText = "One model", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary
            };
            var said = await ask.ShowAsync();
            if (said == ContentDialogResult.None) { Say(""); return true; }
            apart = said == ContentDialogResult.Primary;
        }
        if (!apart || _scene != scene) return _scene != scene;
        var models = new List<(string Name, string Kept, WorldModel Model)>();
        foreach (var (file, _) in parts.Models)
        {
            Say($"Adding model {models.Count + 1} of {parts.Models.Count}…");
            // the names of those just added are taken too
            var name = OwnModels.NameFor(file, _edits.Changed.Concat(models.Select(m => new MapEdit { Name = m.Name, Own = m.Kept })));
            var kept = OwnModels.Keep(file, EditMod.Folder, name);
            // solid in its own shape: a house of one block can't be walked into
            OwnModels.SetSolid(Path.Combine(EditMod.Folder, kept), "boxes");
            scene.Own(OwnModels.Key(name), name, Path.Combine(EditMod.Folder, kept));
            var model = await scene.ModelAsync(OwnModels.Key(name));
            if (_scene != scene) return true;
            models.Add((name, kept, model));
        }
        var places = parts.Places.Where(p => !models[p.Model].Model.IsNothing).ToList();
        if (places.Count == 0) throw new ToolException($"{Path.GetFileName(glb)} has nothing to draw: it needs a mesh, in a .glb with its textures in it.");
        Vector3 low = new(float.MaxValue), high = new(float.MinValue);
        foreach (var (m, to) in places)
            for (int k = 0; k < 8; k++)
            {
                var box = models[m].Model.Box;
                var c = Vector3.Transform(new Vector3((k & 1) == 0 ? box.Min.X : box.Max.X, (k & 2) == 0 ? box.Min.Y : box.Max.Y, (k & 4) == 0 ? box.Min.Z : box.Max.Z), to);
                (low, high) = (Vector3.Min(low, c), Vector3.Max(high, c));
            }
        var ray = _camera.Ray(new Vector2((float)Panel.ActualWidth / 2, (float)Panel.ActualHeight / 2));
        var at = ray.Origin + ray.Direction * (scene.Pick(ray, 400)?.Distance ?? MathF.Max(10, (high - low).Length() * 1.2f));
        var move = Matrix4x4.CreateTranslation(at - new Vector3((low.X + high.X) / 2, low.Y, (low.Z + high.Z) / 2));
        var into = await IntoAsync(at);
        if (_scene != scene) return true;
        var edits = places.Select(p =>
        {
            var (name, kept, _) = models[p.Model];
            var now = p.At * move;
            return new MapEdit
            {
                Name = name, Model = OwnModels.Key(name), Archetype = Vehicles.Joaat(name), Now = now, Far = OwnModels.Far, Own = kept, Placed = into.Placed,
                Targets = new() { into.Target(Vehicles.Joaat(name), now) }
            };
        }).ToList();
        _edits.Add(edits);
        Select(edits[0], models[places[0].Model].Model);
        if (_gizmo.Mode == GizmoMode.None) SetMode(GizmoMode.Move);
        Say($"Added {edits.Count} objects. Save puts them into the mod.");
        return true;
    }

    /// <summary>Puts a .glb of the user's own where the middle of the view points (see <see cref="OwnModels"/>).</summary>
    private async Task AddOwnAsync(string glb)
    {
        if (_scene is not { } scene) return;
        var name = OwnModels.NameFor(glb, _edits.Changed);
        var kept = OwnModels.Keep(glb, EditMod.Folder, name);
        var key = OwnModels.Key(name);
        scene.Own(key, name, Path.Combine(EditMod.Folder, kept));
        var model = await scene.ModelAsync(key);
        if (_scene != scene) return;
        if (model.IsNothing) throw new ToolException($"{Path.GetFileName(glb)} has nothing to draw: it needs a mesh, in a .glb with its textures in it.");
        var ray = _camera.Ray(new Vector2((float)Panel.ActualWidth / 2, (float)Panel.ActualHeight / 2));
        float away = scene.Pick(ray, 400)?.Distance ?? MathF.Max(10, model.Radius * 2.5f);
        var at = ray.Origin + ray.Direction * away;
        at.Y -= model.Box.Min.Y;
        var into = await IntoAsync(at);
        if (_scene != scene) return;
        AddNew(name, Vehicles.Joaat(name), model, Matrix4x4.CreateTranslation(at), into, null, OwnModels.Far, kept);
        Say($"Added {name}. Save puts it into the mod.");
    }

    // ---------- the numbers ----------

    private NumberBox[] Fields => new[] { PX, PY, PZ, TX, TY, TZ, SX, SY, SZ };

    private void Fill()
    {
        if (_selected is not { } s) return;
        var m = MapEdits.GameMatrix(s.Now);
        Vector3 a = new(m.M11, m.M12, m.M13), b = new(m.M21, m.M22, m.M23), c = new(m.M31, m.M32, m.M33);
        float sx = a.Length(), sy = b.Length(), sz = c.Length();
        a /= sx;
        b /= sy;
        c /= sz;
        const float deg = 180 / MathF.PI;
        float ty = MathF.Asin(Math.Clamp(-a.Z, -1, 1)), tx = MathF.Atan2(b.Z, c.Z), tz = MathF.Atan2(a.Y, a.X);
        _filling = true;
        var values = new[] { m.M41, m.M42, m.M43, tx * deg, ty * deg, tz * deg, sx * 100, sy * 100, sz * 100 };
        for (int i = 0; i < 9; i++) Fields[i].Value = Math.Round(values[i], 2) + 0.0;
        SY.IsEnabled = s.IsInstance;
        _filling = false;
    }

    private void Field_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling || !_editable || _selected is not { } s) return;
        var v = Fields.Select(f => (float)f.Value).ToArray();
        if (v.Any(float.IsNaN) || v.Skip(6).Any(x => x is < 0.05f or > 100000)) { Fill(); return; }
        if (!s.IsInstance) v[7] = v[6];
        const float rad = MathF.PI / 180;
        var game = Matrix4x4.CreateScale(v[6] / 100, v[7] / 100, v[8] / 100) * Matrix4x4.CreateRotationX(v[3] * rad) * Matrix4x4.CreateRotationY(v[4] * rad) * Matrix4x4.CreateRotationZ(v[5] * rad)
            * Matrix4x4.CreateTranslation(v[0], v[1], v[2]);
        Change(s with { Now = MapEdits.ViewMatrix(game) });
    }

    private async Task SaveAsync()
    {
        // with a list that can't be read only what is changed here is saved, and then it says so
        bool roads = _roads.Unsaved, edited = _edits.Unsaved || _edits.Damaged == null && (OwnModels.Stale(EditMod.Folder, _edits.All) || await OwnModels.OtherWayAsync(EditMod.Folder, _edits.All));
        bool layers = _layers.Unsaved || _layers.Fit && edited, layersDone = false, roadsDone = false, editsDone = false;
        List<string>? notes = null;
        // all of it beside the project once, which then takes its place
        if (roads || edited || layers)
            try
            {
                await ProjectFolder.ReplaceAsync(EditMod.Folder, true, async stage =>
                {
                    if (roads) { await _roads.SaveAsync(stage); roadsDone = true; }
                    if (edited) { await _edits.SaveAsync(stage); editsDone = true; }
                    if (!layers) return;
                    // saved from another page the map is closed
                    using var own = _client == null ? new WorldClient() : null;
                    notes = await _layers.SaveAsync(stage, _edits, _client ?? own!);
                    layersDone = true;
                });
            }
            catch
            {
                if (roadsDone) _roads.NotSaved();
                if (editsDone) _edits.NotSaved();
                if (layersDone) _layers.NotSaved();
                throw;
            }
        if (notes != null) ShowNotes(notes);
        LookForStale();
    }

    // ---------- the Collision and Navigation layers ----------

    /// <summary>What was clicked in a layer, as the backend tells it.</summary>
    private sealed record LayerPick(bool Walking, JsonElement Told)
    {
        public JsonElement First => Told.GetProperty("layers")[0];
        public Vector3 Middle => Point(Told.GetProperty("middle"));
        /// <summary>The place it is blocked by, when it is.</summary>
        public float[]? Blocked => Told.TryGetProperty("blocked", out var b) && b.ValueKind == JsonValueKind.Array ? b.EnumerateArray().Select(v => v.GetSingle()).ToArray() : null;

        public static Vector3 Point(JsonElement e) => new(e[0].GetSingle(), e[1].GetSingle(), e[2].GetSingle());
    }

    private bool LayersShown => NavigationBox.IsChecked == true || CollisionBox.IsChecked == true;

    /// <summary>Asks what a click meets of the layers shown. Something that stands before it is clicked itself.</summary>
    private async Task<bool> PickLayerAsync(ViewRay ray, float? thing)
    {
        if (_scene is not { } scene) return false;
        int asked = ++_layerAsked;
        LayerPick? best = null;
        float away = float.MaxValue;
        try
        {
            foreach (int kind in new[] { 1, 0 })
                if (await scene.LayerHitAsync(kind, ray) is { } told && told.GetProperty("away").GetSingle() is var d && d < away)
                    (best, away) = (new LayerPick(kind == 1, told), d);
        }
        catch (ToolException ex)
        {
            App.Log($"map layers: {ex.Message}");
            Say(ex.Message);
            return false;
        }
        if (asked != _layerAsked || scene != _scene) return true;   // clicked again since
        // the layers lie on what is seen, a little before or behind it
        if (best == null || thing < away - 0.5f) return false;
        Select(null, null);
        SelectLayer(best);
        return true;
    }

    private void SelectLayer(LayerPick? pick)
    {
        _layerPick = pick;
        _layerWhole = false;
        _redraw = true;
        LayerCard.Visibility = pick == null ? Visibility.Collapsed : Visibility.Visible;
        if (pick == null) return;
        if (pick.Walking)
        {
            bool blocked = pick.Blocked != null;
            LayerName.Text = blocked ? "Nobody walks here" : $"People walk here: {pick.Told.GetProperty("kind").GetString()!.ToLowerInvariant()}";
            LayerDetail.Text = string.Create(CultureInfo.InvariantCulture, $"navmesh[{pick.Told.GetProperty("tile")[0]}][{pick.Told.GetProperty("tile")[1]}].znv · {pick.Told.GetProperty("area").GetDouble():0.0} m²");
            LayerFirst.Content = blocked ? "Let people walk here" : "Block it";
            LayerSecond.Visibility = Visibility.Collapsed;
            return;
        }
        var first = pick.First;
        bool taken = first.GetProperty("taken").GetBoolean();
        int level = first.GetProperty("level").GetProperty("surfaces").GetInt32(), whole = first.GetProperty("whole").GetProperty("surfaces").GetInt32();
        LayerName.Text = taken ? "Collision taken out" : $"Collision: {first.GetProperty("kind").GetString()!.ToLowerInvariant()}";
        LayerDetail.Text = $"{Path.GetFileName(first.GetProperty("file").GetString())}{(pick.Told.GetProperty("layers").GetArrayLength() > 1 ? " and its twin" : "")}\nThis surface: {Size(first.GetProperty("level"))}{(whole > level ? $"\nAll joined to it: {Size(first.GetProperty("whole"))}" : "")}";
        LayerFirst.Content = taken ? "Put it back" : "Take this surface out";
        LayerSecond.Visibility = !taken && whole > level ? Visibility.Visible : Visibility.Collapsed;
        LayerSecond.Content = "Take out all joined to it";
    }

    private static string Size(JsonElement part)
    {
        var size = LayerPick.Point(part.GetProperty("max")) - LayerPick.Point(part.GetProperty("min"));
        return string.Create(CultureInfo.InvariantCulture, $"{size.X:0.0} × {size.Y:0.0} × {size.Z:0.0} m");
    }

    private void LayerFirst_Click(object sender, RoutedEventArgs e)
    {
        if (_layerPick is not { } pick) return;
        if (pick.Walking)
        {
            if (pick.Blocked is { } place) _layers.Allow(place);
            else _layers.Block(pick.Middle);
        }
        else if (pick.First.GetProperty("taken").GetBoolean())
        {
            var f = pick.First;
            if (_layers.HoleOf(f.GetProperty("file").GetString()!, f.GetProperty("part").GetInt32(), f.GetProperty("surface").GetInt32()) is { } hole) _layers.PutBack(hole);
        }
        else TakeOut(pick, "level");
    }

    private void LayerSecond_Click(object sender, RoutedEventArgs e)
    {
        if (_layerPick is { Walking: false } pick) TakeOut(pick, "whole");
    }

    // shows how much the second button takes
    private void LayerSecond_PointerEntered(object sender, PointerRoutedEventArgs e) => (_layerWhole, _redraw) = (true, true);
    private void LayerSecond_PointerExited(object sender, PointerRoutedEventArgs e) => (_layerWhole, _redraw) = (false, true);

    private void TakeOut(LayerPick pick, string what)
    {
        var cuts = pick.Told.GetProperty("layers").EnumerateArray().Select(l => new CollisionCut(l.GetProperty("file").GetString()!, l.GetProperty("part").GetInt32(),
            l.GetProperty(what).GetProperty("runs").EnumerateArray().Select(r => new[] { r[0].GetInt32(), r[1].GetInt32() }).ToList(),
            l.GetProperty("place").EnumerateArray().Select(v => v.GetSingle()).ToArray())).ToList();
        _layers.TakeOut(new CollisionHole(Path.GetFileNameWithoutExtension(cuts[0].File), cuts));
    }

    private void LayersAltered()
    {
        FitBox.IsChecked = _layers.Fit;
        ShowChanges();
        _scene?.RenewPieces(0);
        _scene?.RenewPieces(1);
        SelectLayer(null);
        _updated = default;
        _redraw = true;
    }

    private void Fit_Click(object sender, RoutedEventArgs e) => _layers.SetFit(FitBox.IsChecked == true);

    private void ShowNotes(List<string>? notes)
    {
        FitNotes.Visibility = notes is { Count: > 0 } ? Visibility.Visible : Visibility.Collapsed;
        FitNotes.Text = notes == null ? "" : string.Join("\n", notes.Take(6)) + (notes.Count > 6 ? $"\nand {notes.Count - 6} more, in the log" : "");
    }

    /// <summary>The outline of what was clicked.</summary>
    private void PaintLayer()
    {
        if (_layerPick is not { } pick) return;
        var up = new Vector3(0, 0, 0.05f);
        if (pick.Walking)
        {
            var c = pick.Told.GetProperty("corners").EnumerateArray().Select(p => FlyCamera.FromGame(LayerPick.Point(p) + up)).ToArray();
            for (int i = 0; i < c.Length; i++) _paint.Line(c[i], c[(i + 1) % c.Length], PickedColour, 3);
            return;
        }
        // a wall of very many surfaces as the box around it
        var part = pick.First.GetProperty(_layerWhole ? "whole" : "level");
        if (part.GetProperty("surfaces").GetInt32() > 400)
        {
            Vector3 a = FlyCamera.FromGame(LayerPick.Point(part.GetProperty("min"))), b = FlyCamera.FromGame(LayerPick.Point(part.GetProperty("max")));
            _paint.Box(Vector3.Min(a, b), Vector3.Max(a, b), Matrix4x4.Identity, PickedColour);
            return;
        }
        var v = part.GetProperty("corners").EnumerateArray().Select(x => x.GetSingle()).ToArray();
        for (int i = 0; i + 8 < v.Length; i += 9)
        {
            Vector3 P(int k) => FlyCamera.FromGame(new Vector3(v[i + k], v[i + k + 1], v[i + k + 2]));
            var (a, b, c) = (P(0), P(3), P(6));
            _paint.Line(a, b, PickedColour, 2);
            _paint.Line(b, c, PickedColour, 2);
            _paint.Line(c, a, PickedColour, 2);
        }
    }

    // ---------- traffic nodes ----------

    /// <summary>Reads the road tiles around the camera when it comes into another.</summary>
    private void LoadTraffic()
    {
        var at = FlyCamera.ToGame(_camera.Position);
        int tile = RoadNodes.TileAt(at.X, at.Y);
        if (tile == _roadTile) return;
        _roadTile = tile;
        _ = Try(_roads.LoadAroundAsync(at.X, at.Y, EditMod.Folder));
    }

    private static readonly Windows.UI.Color LinkColour = Windows.UI.Color.FromArgb(255, 60, 200, 255), NodeColour = Windows.UI.Color.FromArgb(255, 255, 255, 255),
        MovedColour = Windows.UI.Color.FromArgb(255, 255, 120, 60), PickedColour = Windows.UI.Color.FromArgb(255, 255, 214, 64);

    /// <summary>The links as lines and the nodes as small marks, within 400 m of the camera, a little above the road.</summary>
    private void PaintTraffic()
    {
        var eye = FlyCamera.ToGame(_camera.Position);
        var up = new Vector3(0, 0, 0.6f);
        bool Near(Vector3 p) => Vector2.DistanceSquared(new(p.X, p.Y), new(eye.X, eye.Y)) < 400 * 400;
        foreach (var link in _roads.Links)
            if (_roads.Find(link.From.Tile, link.From.Index) is { } a && _roads.Find(link.To.Tile, link.To.Index) is { } b && (Near(a.Position) || Near(b.Position)))
                _paint.Line(FlyCamera.FromGame(a.Position + up), FlyCamera.FromGame(b.Position + up), a.Position != a.Stock || b.Position != b.Stock ? MovedColour : LinkColour, 1.5);
        foreach (var node in _roads.Nodes.Where(n => Near(n.Position)))
        {
            bool picked = node == _node;
            float r = picked ? 1.2f : 0.5f;
            var c = FlyCamera.FromGame(node.Position + up);
            var colour = picked ? PickedColour : node.Position != node.Stock ? MovedColour : NodeColour;
            _paint.Line(c - Vector3.UnitX * r, c + Vector3.UnitX * r, colour, picked ? 3 : 2);
            _paint.Line(c - Vector3.UnitZ * r, c + Vector3.UnitZ * r, colour, picked ? 3 : 2);
            if (picked) _paint.Line(c, c + Vector3.UnitY * 4, colour, 3);
        }
    }

    /// <summary>The node drawn nearest a point of the view, within 14 pixels.</summary>
    private RoadNode? NodeAt(Vector2 pixel)
    {
        RoadNode? best = null;
        float bestD = 14 * 14;
        foreach (var node in _roads.Nodes)
            if (_camera.Project(FlyCamera.FromGame(node.Position + new Vector3(0, 0, 0.6f))) is { } p && Vector2.DistanceSquared(p, pixel) is var d && d < bestD)
                (best, bestD) = (node, d);
        return best;
    }

    private void SelectNode(RoadNode? node)
    {
        _node = node;
        TrafficCard.Visibility = node == null ? Visibility.Collapsed : Visibility.Visible;
        if (node != null)
        {
            TrafficName.Text = $"Traffic node {node.Name}";
            int links = _roads.Links.Count(l => l.From == (node.Tile, node.Index));
            var moved = Vector3.Distance(node.Position, node.Stock);
            TrafficDetail.Text = string.Create(CultureInfo.InvariantCulture, $"nodes{node.Tile}.zmt · {links} links from it") + (moved > 0.005f ? string.Create(CultureInfo.InvariantCulture, $" · moved {moved:0.0} m") : "");
            _fillingNode = true;
            (NX.Value, NY.Value, NZ.Value) = (Math.Round(node.Position.X, 2), Math.Round(node.Position.Y, 2), Math.Round(node.Position.Z, 2));
            _fillingNode = false;
            NodeResetButton.IsEnabled = node.Position != node.Stock;
        }
        _redraw = true;
    }

    private async void Node_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_fillingNode || _node is not { } node || double.IsNaN(sender.Value)) return;
        // the field changed only: the others show the place rounded
        var to = node.Position;
        if (sender == NX) to.X = (float)NX.Value;
        else if (sender == NY) to.Y = (float)NY.Value;
        else to.Z = (float)NZ.Value;
        await MoveNodeAsync(node, to);
    }

    private void NodeReset_Click(object sender, RoutedEventArgs e)
    {
        if (_node is { } node) _ = MoveNodeAsync(node, node.Stock);
    }

    private async Task MoveNodeAsync(RoadNode node, Vector3 to)
    {
        try
        {
            // a link from the next tile may end at it
            await _roads.LoadAroundAsync(node.Position.X, node.Position.Y, EditMod.Folder);
            _roads.Move(node, to);
            SelectNode(node);
        }
        catch (Exception ex) when (ex is ToolException or IOException or System.Xml.XmlException)
        {
            App.Log($"map: traffic: {ex.Message}");
            Say(ex.Message);
        }
    }

    private void RoadsAltered()
    {
        EditsAltered();
    }

#if DEBUG
    [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "GetFocus")] private static extern nint TestGetFocus();
    [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "PostMessageW")] private static extern bool TestPostMessage(nint window, uint message, nint w, nint l);

    /// <summary>Drives the page for tests on a desktop nobody sees.</summary>
    public async Task<string> TestAsync(string[] a, string folder)
    {
        static float F(string s) => float.Parse(s, CultureInfo.InvariantCulture);
        switch (a[1])
        {
            case "open":
                await OpenAsync();
                return $"{_info?.Entities} objects, {_info?.Nodes} nodes; {BusyText.Text}";
            case "view":
                _camera.Position = FlyCamera.FromGame(new Vector3(F(a[2]), F(a[3]), F(a[4])));
                _camera.Yaw = F(a[5]) * MathF.PI / 180;
                _camera.Pitch = F(a[6]) * MathF.PI / 180;
                return "ok";
            case "settle":
            {
                var begun = DateTime.UtcNow;
                int calm = 0;
                while (calm < 8 && (DateTime.UtcNow - begun).TotalSeconds < int.Parse(a[2]))
                {
                    await Task.Delay(250);
                    calm = !_scene!.Loading && !_scene.Reading ? calm + 1 : 0;
                }
                return $"{(DateTime.UtcNow - begun).TotalSeconds:0.0} s; {_renderer!.Placed} drawn in {_renderer.Calls} calls, {_scene!.Shown.Count} there; {_scene.Room}; {_scene.Wrong}";
            }
            case "inside": return await TestInteriorAsync(a);
            case "traced": return await TestTracedAsync(a, folder);
            case "asset":
                // the editor's own commands after its name; alone: opens it for what is picked
                if (a.Length > 2) return await Asset.TestAsync(a[2..], folder);
                await OpenAssetAsync();
                return await Asset.TestAsync(new[] { "list" }, folder);
            case "picture": Step(Path.Combine(folder, a[2] + ".png")); return "ok";
            case "fps":
            {
                Array.Clear(_renderer!.Laps);
                var w = System.Diagnostics.Stopwatch.StartNew();
                // each from a hair farther on, as it is while the camera flies
                for (int i = 0; i < 60; i++) { _camera.Position += new Vector3(i % 2 == 0 ? 0.002f : -0.002f, 0, 0); Step(); }
                return $"{60000.0 / w.ElapsedMilliseconds:0} frames/s; {_renderer!.Took:0.0} ms on the card, {_renderer.TookResting:0.0} at rest, level {_renderer.Level}; {_renderer.LampsTold}; {string.Join(" ", _renderer.Laps.Select(l => (l / 60).ToString("0.0")))}";
            }
            case "slow": _renderer!.Keep(a[2] == "on" ? 1 : 0); return "ok";
            case "layer":
                foreach (var b in new[] { RoadsBox, LightsBox, SeaBox, CollisionBox, NavigationBox, TrafficBox }) if ((string)b.Content == a[2]) b.IsChecked = a[3] == "on";
                ApplyLayers();
                return "ok";
            case "level": LevelBox.SelectedIndex = int.Parse(a[2]); return LevelBox.SelectedIndex.ToString();
            case "shadows": ShadowsBox.IsChecked = a[2] == "on"; ShadowsBox_Click(this, null!); await Task.Delay(300); return $"shadows {_renderer?.Shadows}";
            case "time": TimeSlider.Value = F(a[2]); await Task.Delay(1500); return $"{TimeSlider.Header}: sun {_renderer!.Light.Sun}, night {_renderer.Light.Night:0.00}, lights read {_renderer.HasLights}";
            case "click":
                await PickAsync(new Vector2((float)Panel.ActualWidth * F(a[2]), (float)Panel.ActualHeight * F(a[3])));
                return $"{ThingName.Text}: {ThingDetail.Text}; {(_editable ? "can be edited" : "not editable")}; {string.Join(" + ", _selected?.Targets.Select(t => $"{t.Kind} {t.Archetype:x8} {Path.GetFileName(t.File)}") ?? Array.Empty<string>())}";
            case "field": Fields[int.Parse(a[2])].Value = F(a[3]); await Task.Delay(100); return $"{_selected!.Now}";
            case "fields": return string.Join(" ", Fields.Select(f => f.Value.ToString(CultureInfo.InvariantCulture)));
            case "mode": SetMode(Enum.Parse<GizmoMode>(a[2])); return "ok";
            case "drag":
            {
                var was = FlyCamera.ToGame(_selected!.Now.Translation);
                var pivot = Pivot(_selected);
                var axis = a[2] switch { "X" => Vector3.UnitX, "Y" => Vector3.UnitY, _ => Vector3.UnitZ };
                var around = a[2] switch { "Y" => Vector3.UnitX, _ => Vector3.UnitY };
                float scale = Vector3.Distance(_camera.Position, pivot) * 0.24f;
                var from = _camera.Project(_gizmo.Mode == GizmoMode.Turn ? pivot + around * scale * 0.7f : pivot + axis * scale * 0.6f)!.Value;
                if (!BeginGizmo(from)) return "no handle there";
                _pull = Pull.Gizmo;
                _moved = true;
                for (int i = 1; i <= 8; i++) { DragGizmo(from + new Vector2(F(a[3]), F(a[4])) * i / 8, false); await Task.Delay(20); }
                EndPull();
                return $"{was} to {FlyCamera.ToGame(_selected!.Now.Translation)}; {string.Join(" ", Fields.Select(f => f.Value))}";
            }
            case "copy": await DuplicateAsync(); return $"{_selected?.Name} new {_selected?.IsNew} {_selected?.Targets[0].File}";
            case "ground": Ground_Click(this, null!); return $"{FlyCamera.ToGame(_selected!.Now.Translation)}";
            case "delete": Delete_Click(this, null!); return ChangesTitle.Text;
            case "reset": Reset_Click(this, null!); return ChangesTitle.Text;
            case "undo": Undo_Click(this, null!); return ChangesTitle.Text;
            case "redo": Redo_Click(this, null!); return ChangesTitle.Text;
            case "type":   // type | add or go | <text> [| keep [| nofocus]]: keys into a flyout's search box, as messages to this window only
            {
                var (flyout, button, box) = a[2] == "go" ? (GoFlyout, GoButton, GoBox) : (AddFlyout, AddButton, AddBox);
                flyout.ShowAt(button);
                await Task.Delay(800);
                var first = FocusManager.GetFocusedElement(XamlRoot) as FrameworkElement;
                if (a.Length < 6 || a[5] != "nofocus") box.Focus(FocusState.Keyboard);
                await Task.Delay(400);
                var trail = new List<string>();
                foreach (var ch in a[3])
                {
                    // to the window that has the focus now, as a keyboard's keys go; a posted key-down is translated into its character
                    var at = TestGetFocus();
                    var key = (nint)char.ToUpperInvariant(ch);
                    TestPostMessage(at, 0x0100, key, 1);
                    TestPostMessage(at, 0x0101, key, unchecked((nint)0xC0000001));
                    await Task.Delay(300);
                    trail.Add($"{ch}>{at:x}/{(FocusManager.GetFocusedElement(XamlRoot) as FrameworkElement)?.GetType().Name}");
                }
                await Task.Delay(1500);
                var focused = FocusManager.GetFocusedElement(XamlRoot);
                var suggested = box == AddBox ? AddList.Items.Count : (box.ItemsSource as System.Collections.ICollection)?.Count;
                var said = $"focus on click: button {button.AllowFocusOnInteraction}, box {box.AllowFocusOnInteraction}; on opening {first?.GetType().Name}; text '{box.Text}'; focus {focused?.GetType().Name} ({string.Join(" ", trail)}); {suggested} suggested, list open {box.IsSuggestionListOpen}";
                if (a.Length < 5 || a[4] != "keep") flyout.Hide();
                return said;
            }
            case "scene":
                _apart = a.Length < 4 || a[3] != "one";
                try { await AddFileAsync(a[2]); }
                finally { _apart = null; }
                return $"{ChangesTitle.Text}; {string.Join("; ", _edits.All.Where(e => e.Own != null).Select(e => $"{e.Name} {FlyCamera.ToGame(e.Now.Translation)}"))}";
            case "own": await AddFileAsync(a[2]); return $"{_selected?.Name} in {_selected?.Targets[0].File}, own {_selected?.Own}";
            case "resave-own":
            {
                var own = _edits.All.FirstOrDefault(e => e.Own != null)
                    ?? throw new InvalidOperationException("The current map mod has no own model to resave.");
                _edits.Set(own);
                EditMod.Name = a.Length > 2 ? a[2] : EditMod.Name;
                return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            }
            case "find": return await TestFindAsync(a);
            case "models": return await TestModelsAsync(a);
            case "notes": await Task.Delay(1500); return $"loss [{(LossBar.IsOpen ? LossBar.Message : "")}] unit [{(UnitBar.IsOpen ? $"{UnitBar.Message} | {UnitButton.Content}" : "")}] damaged [{(DamagedBar.IsOpen ? DamagedBar.Message : "")}]";
            case "solid":   // map | solid | box, boxes or none
                SolidPick.SelectedIndex = Array.FindIndex(OwnModels.Solids, s => s.Id == a[2]);
                return $"shown {SolidPick.Visibility}, {OwnModels.SolidOf(Path.Combine(EditMod.Folder, _selected!.Own!))}, unsaved {Mod.Unsaved}";
            case "unsaved": return $"{Mod.Unsaved}";
            case "unit": Unit_Click(this, null!); return string.Join(" ", Fields.Select(f => f.Value.ToString(CultureInfo.InvariantCulture)));
            case "add": await AddAsync(a[2]); return $"{_selected?.Name} in {_selected?.Targets[0].File}, like {_selected?.Like}";
            case "place": GoTo(F(a[2]), F(a[3]), a.Length > 4 ? F(a[4]) : null); return "ok";
            case "closer": Closer_Click(this, null!); return $"{FlyCamera.ToGame(_camera.Position)}";
            case "deselect": Select(null, null); return "ok";
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "traffic":
                switch (a[2])
                {
                    case "load":
                        await _roads.LoadAroundAsync(F(a[3]), F(a[4]), EditMod.Folder);
                        return $"{_roads.Nodes.Count()} nodes, {_roads.Links.Count()} links; tile {RoadNodes.TileAt(F(a[3]), F(a[4]))}";
                    case "pick":
                    {
                        // the node drawn nearest the middle of the view
                        Step();
                        await PickAsync(new Vector2((float)Panel.ActualWidth * F(a[3]), (float)Panel.ActualHeight * F(a[4])));
                        return _node == null ? "no node there" : $"{TrafficName.Text}: {TrafficDetail.Text}";
                    }
                    case "select":
                        SelectNode(_roads.Find(int.Parse(a[3]), int.Parse(a[4])) ?? throw new InvalidOperationException("no such node read"));
                        return $"{TrafficName.Text}: {TrafficDetail.Text}; {NX.Value} {NY.Value} {NZ.Value}";
                    case "by":
                    {
                        var n = _node ?? throw new InvalidOperationException("no node selected");
                        foreach (var (box, by) in new[] { (NX, F(a[3])), (NY, F(a[4])), (NZ, F(a[5])) })
                            if (by != 0) { box.Value += by; await Task.Delay(50); }
                        await Task.Delay(200);
                        return $"{TrafficName.Text}: {TrafficDetail.Text}; at {n.Position}";
                    }
                    case "links":
                    {
                        var key = (int.Parse(a[3]), int.Parse(a[4]));
                        return string.Join("; ", _roads.Links.Where(l => l.From == key || l.To == key).Select(l => $"{l.From.Item1}:{l.From.Item2}>{l.To.Item1}:{l.To.Item2} {l.Length.Value} m"));
                    }
                    case "reset": NodeReset_Click(this, null!); await Task.Delay(200); return $"{TrafficName.Text}: {TrafficDetail.Text}";
                    case "moved": return $"{_roads.Moved.Count()} moved; unsaved {_roads.Unsaved}; undo {_roads.CanUndo}";
                }
                return "?";
            case "walk":
                switch (a[2])
                {
                    case "pick":
                        Step();
                        await PickAsync(new Vector2((float)Panel.ActualWidth * F(a[3]), (float)Panel.ActualHeight * F(a[4])));
                        return _layerPick == null ? $"no layer there; {ThingName.Text}" : $"{LayerName.Text}: {LayerDetail.Text} [{LayerFirst.Content}]{(LayerSecond.Visibility == Visibility.Visible ? $" [{LayerSecond.Content}]" : "")}";
                    case "first": LayerFirst_Click(this, null!); return $"{ChangesTitle.Text}: {string.Join("; ", ((List<ChangeRow>)ChangesList.ItemsSource).Select(r => r.Text))}; unsaved {Mod.Unsaved}";
                    case "second": LayerSecond_Click(this, null!); return $"{ChangesTitle.Text}: {string.Join("; ", ((List<ChangeRow>)ChangesList.ItemsSource).Select(r => r.Text))}; unsaved {Mod.Unsaved}";
                    case "whole": (_layerWhole, _redraw) = (a[3] == "on", true); return "ok";
                    case "fit": FitBox.IsChecked = a[3] == "on"; Fit_Click(this, null!); return $"fit {_layers.Fit}";
                    case "notes": return $"{FitNotes.Text} ({_layers.Blocked.Count} blocked, {_layers.Holes.Count} taken out, fit {_layers.Fit}, undo {UndoButton.IsEnabled}, redo {RedoButton.IsEnabled}, unsaved {Mod.Unsaved})";
                }
                return "?";
            case "reload": Load(); return ChangesTitle.Text;
            case "minimap": MiniSize_Click(this, null!); return "ok";
            case "pick-shown":
            {
                // the first thing drawn that is a dictionary member ("member") or at a distance level ("level N")
                var d = _scene!.Shown.Where(x => !x.Model.IsNothing && (a[2] == "member" ? x.Model.Key >> 40 != 0 : _scene.LevelOf(x.Node) == int.Parse(a[3]))).Select(x => (Drawn?)x).FirstOrDefault()
                    ?? throw new InvalidOperationException("nothing like that is drawn");
                var draft = new MapEdit { Name = d.Model.Name, Model = d.Model.Key, Archetype = HashOf(d.Model.Name), Stock = d.Place, Now = d.Place, Node = d.Node };
                Select(draft, d.Model, _scene.LevelOf(d.Node));
                return $"{d.Model.Name} key 0x{d.Model.Key:x} level {_selectedLevel}; export {ExportButton.IsEnabled}";
            }
            case "export":
            {
                var (glb, n) = await ExportAsync(a[2]);
                return $"{glb} with {n} pictures";
            }
            case "help":
            {
                var before = _scene;
                var position = _camera.Position;
                Title.OpenHelp(new RoutedEventArgs());
                await Task.Delay(700);
                if (ShellPage.Current.TestPage is not DocsPage) throw new InvalidOperationException("Help did not open");
                ShellPage.Current.TestBack();
                await Task.Delay(700);
                if (before == null || !ReferenceEquals(before, _scene) || !ReferenceEquals(ShellPage.Current.TestPage, this) || position != _camera.Position)
                    throw new InvalidOperationException("Map scene or position changed");
                return $"help kept map scene at {position}, {_renderer!.Placed} drawn";
            }
        }
        return "?";
    }
#endif
}
