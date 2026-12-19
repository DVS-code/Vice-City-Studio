using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Numerics;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using Windows.System;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>A row of the part list.</summary>
public sealed class PartRow : INotifyPropertyChanged
{
    public int Id { get; init; }
    public string Bone { get; init; } = "";
    public string Label { get; init; } = "";
    public bool Hidden { get; private set; }
    public bool Changed { get; private set; }

    public string Eye => Hidden ? "" : "";
    public double Fade => Hidden ? 0.4 : 1;
    public Visibility Dot => Changed ? Visibility.Visible : Visibility.Collapsed;

    public event PropertyChangedEventHandler? PropertyChanged;

    public void Show(PartState p)
    {
        if (Hidden == p.Hidden && Changed == p.IsChanged) return;
        Hidden = p.Hidden;
        Changed = p.IsChanged;
        foreach (var n in new[] { nameof(Eye), nameof(Fade), nameof(Dot) }) PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(n));
    }
}

/// <summary>
/// Moves, turns, scales, removes and replaces the parts of a vehicle, and makes a mod of it. The edits are a
/// <see cref="PartProject"/>; this page shows them and gta6ts-core part-build makes them in the game's models.
/// </summary>
public sealed partial class PartsPage : Page
{
    /// <summary>What a part is made of, as the viewport draws it: in its own place, before it is fitted.</summary>
    private sealed record Shape(ViewScene Scene, List<ViewMesh> Meshes, Vector3 Min, Vector3 Max, int Triangles);

    /// <summary>The viewport's objects of a part.</summary>
    private sealed record Drawn(Shape Shape, List<MeshGeometryModel3D> Views)
    {
        public string Skin = "";   // what its materials were last made for
        public Matrix4x4 Place = Matrix4x4.Identity;
    }

    private static VehicleInfo? _pending;
    private static string? _pendingPaint;
    private static (List<SplitPart> Parts, string Name)? _pendingCar;
    /// <summary>The model name of the new car a converted car becomes (the Car Converter's choice), or null.</summary>
    private static string? _pendingAddOn;
    /// <summary>A saved mod's folder to open the next time the page is shown (the Car Converter's saved conversions).</summary>
    private static string? _pendingProject;

    private readonly OrbitCamera _orbit;
    private readonly TransformGizmo _gizmo = new();
    private readonly ObservableCollection<PartRow> _rows = new();
    private readonly Dictionary<string, Shape> _shapes = new();
    private readonly Dictionary<int, Drawn> _drawn = new();
    private readonly Dictionary<(ViewScene, int, bool), PhongMaterial> _materials = new();
    private readonly List<int> _selection = new();   // the last one picked is the one the gizmo is on

    private Viewport3DX? _viewport;
    private LineGeometryModel3D? _grid;
    private VehicleInfo? _vehicle;
    private VehicleScene? _scene;
    private ViewScene? _view;
    private string? _paint;
    private PartProject? _project;
    private Dictionary<int, PartState> _dragStart = new();
    private bool _syncing, _busy, _working;
    private string? _savedAs;
    private List<string> _notes = new();   // what the last save could not do

    public PartsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        PartList.ItemsSource = _rows;
        foreach (var g in PartNames.Groups) GroupBox.Items.Add(g);
        GroupBox.SelectedIndex = 0;

        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += FrameSelected;
        _orbit.Changed += UpdateGizmo;
        _orbit.Hovered += p => _gizmo.Hover(p, _orbit);
        _orbit.Clicked += Viewport_Clicked;
        _orbit.Grab = BeginDrag;
        _orbit.Dragged = Drag;
        _orbit.Dropped = EndDrag;
        InputSurface.PointerPressed += (_, _) => Focus(FocusState.Programmatic);
        SetMode(GizmoMode.Move);

        // As in the 3D viewer: the viewport lives only while the page is shown.
        Loaded += Page_Loaded;
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
    }

    /// <summary>Opens the page with <paramref name="vehicle"/>.</summary>
    public static void Open(VehicleInfo vehicle, string? paint)
    {
        _pending = vehicle;
        _pendingPaint = paint;
        _pendingCar = null;
        _pendingProject = null;
        ShellPage.Current.Navigate(typeof(PartsPage));
    }

    /// <summary>Opens the page with a mod saved in it before.</summary>
    public static void OpenSaved(string folder)
    {
        _pending = null;
        _pendingCar = null;
        _pendingProject = folder;
        ShellPage.Current.Navigate(typeof(PartsPage));
    }

    /// <summary>Opens the page with a converted car in place of the vehicle's body; <paramref name="addOn"/>: the model
    /// name of the new car it becomes, the vehicle staying as it is, or null to replace the vehicle.</summary>
    public static void Open(VehicleInfo vehicle, List<SplitPart> car, string name, string? addOn = null)
    {
        _pending = vehicle;
        _pendingPaint = null;
        _pendingCar = (car, name);
        _pendingAddOn = addOn;
        _pendingProject = null;
        ShellPage.Current.Navigate(typeof(PartsPage));
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e.Parameter is Wheels) await ShowViewAsync(true);
        if (IsLoaded) await OpenPendingAsync();
    }

    /// <summary>What the shell gives to go to the Wheels tab (the menu's Wheel Editor of before, the home page's tile).</summary>
    public sealed class Wheels { }

    private async void Page_Loaded(object sender, RoutedEventArgs e)
    {
        EnsureViewport();
        await OpenPendingAsync();
    }

    private async Task OpenPendingAsync()
    {
        if (_pendingProject is { } folder)
        {
            _pendingProject = null;
            if (!_busy && CheckGame() && await MayLeaveAsync()) await OpenProjectAsync(folder);
            return;
        }
        if (_pending is not { } vehicle) return;
        var car = _pendingCar;
        _pending = null;
        _pendingCar = null;
        if (car == null && _vehicle?.Name == vehicle.Name && _project is { IsChanged: true }) return;   // its edits are still here
        var addOn = _pendingAddOn;
        _pendingAddOn = null;
        if (!await MayLeaveAsync() || !await OpenAsync(vehicle, _pendingPaint, more: car != null) || car == null) return;
        await PutCarAsync(car.Value.Parts);
        NameBox.Text = car.Value.Name;
        SetAddOn(addOn);
        if (OnWheels) await ShowViewAsync();
    }

    /// <summary>Puts a converted car on: the vehicle keeps its wheels and what holds them.</summary>
    private async Task PutCarAsync(List<SplitPart> car)
    {
        SetBusy("Putting the car on…");
        try
        {
            var project = _project!;
            string? Surface(params string[] ids) => ids.FirstOrDefault(_scene!.Surfaces.ContainsKey) is { } id ? "#" + id : null;
            string? Like(params string[] pieces) => pieces.Select(n => project.Parts.Where(p => p.IsStock && p.Bone.StartsWith(n)).MinBy(p => p.Bone.Length)?.Bone).FirstOrDefault(n => n != null);
            // a door's glass is its own window's: that is the one that breaks with it
            string Window(string? on) => on?.Split('_') switch
            {
                ["door", "dside", "f", ..] => "window_lf",
                ["door", "dside", "r", ..] => "window_lr",
                ["door", "pside", "f", ..] => "window_rf",
                ["door", "pside", "r", ..] => "window_rr",
                _ => "windscreen"
            };
            string? Look(string finish, string? on) => finish switch
            {
                "paint" => PaintFinish,
                LiveryFinish => LiveryFinish,
                "glass" => Like(Window(on), "windscreen", "window"),
                "headlight" => Like("headlight", "drlight"),
                "taillight" => Like("taillight", "brakelight"),
                _ => Surface(Finishes.First(f => f.Name.EndsWith(finish, StringComparison.OrdinalIgnoreCase)).Ids)
            } ?? Surface("09", "07", "0a", "00");
            var added = new List<PartState>();
            foreach (var part in car)
            {
                var source = new PartSource { From = part.File, Label = PartNames.Friendly(part.Name.Replace('-', '_')) };
                await ShapeAsync(source);
                added.Add(new PartState { Bone = part.On ?? BodyBone(), Label = source.Label, Source = source, Finish = Look(part.Finish, part.On), Whole = true });
            }
            project.PutCar(added, p => PartNames.Group(p.Bone) == PartNames.Mechanical && !p.Bone.StartsWith("deform") && !p.Bone.Contains("liner"));
            FillBones();
            Sync();
        }
        catch (Exception ex)
        {
            App.Log($"parts: converted car: {ex}");
            await App.ShowMessageAsync("Could not put the car on", ex.Message);
        }
        finally
        {
            SetBusy(null);
        }
    }

    // ---------- viewport ----------

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out _grid);
        ViewportHost.Children.Insert(0, _viewport);
        foreach (var d in _drawn.Values)
            foreach (var v in d.Views) _viewport.Items.Add(v);
        _viewport.Items.Add(_gizmo.Root);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        Sync();
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _grid = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
        _materials.Clear();
        foreach (var d in _drawn.Values) d.Skin = "";
    }

    private void SetBusy(string? text)
    {
        _busy = text != null;
        Busy.IsActive = _busy;
        BusyText.Text = text ?? "";
        EmptyPanel.Visibility = !_busy && _project == null ? Visibility.Visible : Visibility.Collapsed;
        UpdateButtons();
    }

    // ---------- opening ----------

    private async Task<bool> MayLeaveAsync() =>
        _project is not { IsChanged: true } || _savedAs != null ||
        await App.ConfirmAsync("Discard the changes?", $"The changes to {_vehicle?.Title} are not saved.", "Discard");

    private async void OpenVehicle_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || !CheckGame()) return;
        var dialog = new PartPickerDialog(withPart: false);
        if (await dialog.PickAsync() && dialog.Vehicle is { } v && await MayLeaveAsync()) await OpenAsync(v, null);
    }

    // ---- the Wheels tab: the Wheel Editor, on the vehicle open here ----

    /// <summary>The Wheel Editor of the Wheels tab, once it has been shown.</summary>
    internal WheelEditorPage? WheelPage => WheelFrame.Content as WheelEditorPage;

    private bool OnWheels => ViewBar.SelectedItem == WheelsItem;

    private async void ViewBar_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args) => await ShowViewAsync();

    /// <summary>
    /// The car as it stands here, for the Wheels tab: a converted car's body, moved, added and hidden parts and all, not the game's own vehicle again.
    /// </summary>
    private WheelCar? CarForWheels()
    {
        if (_project is not { } project || _vehicle is not { } vehicle) return null;
        return new WheelCar(vehicle.Name, (project.Parts, _paint), () =>
        {
            var body = new GroupModel3D();
            var shown = project.Parts.Where(p => !p.Hidden && ShapeOf(p) != null).ToList();
            foreach (var p in shown)
            {
                var shape = ShapeOf(p)!;
                var (place, colour) = (X(Place(p)), Plain(p));
                foreach (var m in shape.Meshes)
                    body.Children.Add(new MeshGeometryModel3D
                    {
                        Geometry = m.Geometry, HxTransform3D = place, CullMode = SDX.Direct3D11.CullMode.None,
                        // of its own: the other view has its own graphics device
                        Material = colour is { } c ? PlainMaterial(c, false) : SceneBuilder.CreateMaterial(shape.Scene.Materials[m.MaterialIndex], textured: true, reused: true),
                        IsTransparent = colour == null ? m.Transparent : colour.Value.Alpha < 1
                    });
            }
            var (min, max) = BoxOf(shown);
            foreach (var w in _scene!.Pieces.Where(p => p.Wheel))
                if (_shapes.GetValueOrDefault(StockKey(w.Name)) is { } s) (min, max) = (Vector3.Min(min, s.Min), Vector3.Max(max, s.Max));
            return (body, new SDX.BoundingBox(new(min.X, min.Y, min.Z), new(max.X, max.Y, max.Z)));
        });
    }

    /// <summary>Shows the parts or the wheels; the wheels of the car open here, else the Wheel Editor's list.</summary>
    internal async Task ShowViewAsync(bool? wheels = null)
    {
        if (wheels is { } w && OnWheels != w)
        {
            // the bar's own SelectionChanged comes back here
            ViewBar.SelectedItem = w ? WheelsItem : PartsItem;
            return;
        }
        bool on = OnWheels;
        PartsView.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        WheelFrame.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        foreach (var b in new FrameworkElement[] { AddButton, UndoButton, RedoButton, PartsSeparator, ResetAllButton }) b.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        if (!on) return;
        // one Wheel Editor for the whole app: it registers its saving once, by its type
        if (WheelPage == null) WheelFrame.Navigate(typeof(WheelEditorPage));
        await WheelPage!.FollowAsync(CarForWheels());
    }

    private static bool CheckGame()
    {
        if (App.Settings.GameFolderValid) return true;
        _ = App.ShowMessageAsync("Set up the game first", "Choose your game folder in Game Setup.");
        return false;
    }

    /// <param name="more">more is put on it right after this: the Wheels tab waits for that</param>
    private async Task<bool> OpenAsync(VehicleInfo vehicle, string? paint, bool more = false)
    {
        SetBusy($"Opening {vehicle.Title}…");
        try
        {
            var scene = await Vehicles.SceneAsync(vehicle, paint);
            var view = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(scene.Glb)));

            foreach (var d in _drawn.Values)
                foreach (var v in d.Views) _viewport?.Items.Remove(v);
            _drawn.Clear();
            _shapes.Clear();
            _materials.Clear();
            _selection.Clear();

            _vehicle = vehicle;
            _scene = scene;
            _view = view;
            _paint = paint;
            foreach (var p in scene.Pieces)
                if (MakeShape(view, view.Meshes.Where(m => m.Piece == p.Name)) is { } shape) _shapes[StockKey(p.Name)] = shape;
            _project = new PartProject(vehicle.Name, vehicle.Models, scene.Pieces.Where(p => !p.Wheel).Select(p => p.Name));
            _savedAs = null;
            CarText.Text = vehicle.Title;
            NameBox.Text = $"{vehicle.Name}-parts";
            SetAddOn(null);
            ResultBar.IsOpen = false;
            FillBones();

            // the wheels are other models in the game: shown, not edited
            foreach (var w in scene.Pieces.Where(p => p.Wheel)) Draw(-1 - _drawn.Count, _shapes[StockKey(w.Name)]);
            FillRows();
            Sync();
            _orbit.Frame(view.Bounds);
            if (OnWheels && !more) await ShowViewAsync();
            return true;
        }
        catch (Exception ex)
        {
            App.Log($"parts: {vehicle.Name}: {ex}");
            await App.ShowMessageAsync("Could not open the vehicle", ex.Message);
            return false;
        }
        finally
        {
            SetBusy(null);
        }
    }

    private static string StockKey(string piece) => "\n" + piece;

    private static Shape? MakeShape(ViewScene scene, IEnumerable<ViewMesh> meshes)
    {
        var list = meshes.Where(m => m.Triangles > 0).ToList();
        if (list.Count == 0) return null;
        var min = new Vector3(float.MaxValue);
        var max = new Vector3(float.MinValue);
        foreach (var m in list)
        {
            var b = m.Geometry.Bound;
            min = Vector3.Min(min, new Vector3(b.Minimum.X, b.Minimum.Y, b.Minimum.Z));
            max = Vector3.Max(max, new Vector3(b.Maximum.X, b.Maximum.Y, b.Maximum.Z));
        }
        return new Shape(scene, list, min, max, list.Sum(m => m.Triangles));
    }

    private static string KeyOf(PartSource s) => s.From + "\n" + string.Join("\n", s.Pieces);

    /// <summary>The shape of a new part's source, read the first time.</summary>
    private async Task<Shape> ShapeAsync(PartSource s)
    {
        if (_shapes.TryGetValue(KeyOf(s), out var known)) return known;
        string glb;
        if (!s.FromGame) glb = await Vehicles.FilePartAsync(s.From);
        else if (s.Pieces.Count == 0) glb = await Vehicles.ConvertAsync(s.From);
        else if (_vehicle!.Models[0] == s.From) glb = _scene!.Glb;
        else
        {
            var vehicle = (await Vehicles.AllAsync()).FirstOrDefault(v => v.Models.Contains(s.From)) ?? throw new ToolException($"{s.From} is not in the game.");
            glb = (await Vehicles.SceneAsync(vehicle)).Glb;
        }
        var scene = glb == _scene!.Glb ? _view! : await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(glb)));
        var shape = MakeShape(scene, s.Pieces.Count == 0 ? scene.Meshes : scene.Meshes.Where(m => s.Pieces.Contains(m.Piece)))
            ?? throw new ToolException($"{s.Label} has no geometry.");
        return _shapes[KeyOf(s)] = shape;
    }

    // ---------- parts on the screen ----------

    private Shape? ShapeOf(PartState p) => _shapes.GetValueOrDefault(p.IsStock ? StockKey(p.Bone) : KeyOf(p.Source!));

    /// <summary>A part's centre before its pose.</summary>
    private Vector3 Pivot(PartState p) => ShapeOf(p) is { } s ? Vector3.Transform((s.Min + s.Max) / 2, p.Fit) : Vector3.Zero;

    private Matrix4x4 Place(PartState p) => p.Fit * p.Pose.Matrix(Pivot(p));

    /// <summary>A part's box as it stands now.</summary>
    private (Vector3 Min, Vector3 Max) BoxOf(IEnumerable<PartState> parts)
    {
        var min = new Vector3(float.MaxValue);
        var max = new Vector3(float.MinValue);
        foreach (var p in parts)
        {
            if (ShapeOf(p) is not { } s) continue;
            var place = Place(p);
            for (int i = 0; i < 8; i++)
            {
                var c = Vector3.Transform(new Vector3((i & 1) == 0 ? s.Min.X : s.Max.X, (i & 2) == 0 ? s.Min.Y : s.Max.Y, (i & 4) == 0 ? s.Min.Z : s.Max.Z), place);
                min = Vector3.Min(min, c);
                max = Vector3.Max(max, c);
            }
        }
        return (min, max);
    }

    private Drawn Draw(int id, Shape shape)
    {
        var d = new Drawn(shape, shape.Meshes.Select(m => new MeshGeometryModel3D
        {
            Geometry = m.Geometry,
            Material = Material(shape.Scene, m.MaterialIndex, false),
            CullMode = SDX.Direct3D11.CullMode.None,
            IsTransparent = m.Transparent
        }).ToList());
        foreach (var v in d.Views) _viewport?.Items.Add(v);
        return _drawn[id] = d;
    }

    private PhongMaterial Material(ViewScene scene, int index, bool selected)
    {
        if (_materials.TryGetValue((scene, index, selected), out var m)) return m;
        m = SceneBuilder.CreateMaterial(scene.Materials[index], textured: true, reused: true);
        if (selected) m.EmissiveColor = SelectedGlow;
        return _materials[(scene, index, selected)] = m;
    }

    private static readonly SDX.Color4 SelectedGlow = new(0.28f, 0.2f, 0.02f, 1);

    /// <summary>A plain colour near what a chosen finish looks like in the game; null: as the part's own model has it.</summary>
    private SDX.Color4? Plain(PartState p)
    {
        if (p.IsStock || (p.Finish == null && p.Source!.FromGame)) return null;
        var finish = p.Finish ?? p.Replaces.FirstOrDefault() ?? p.Bone;
        if (finish.StartsWith('#') && finish != PaintFinish)
            return Finishes.First(f => f.Ids.Contains(finish[1..])).Colour;
        if (PartNames.Group(finish) == "Glass") return new SDX.Color4(0.08f, 0.1f, 0.12f, 0.5f);
        if (PartNames.Group(finish) == "Lights")
            return finish.StartsWith("tail") || finish.StartsWith("brake") ? new SDX.Color4(0.45f, 0.03f, 0.03f, 1) : new SDX.Color4(0.7f, 0.72f, 0.75f, 1);
        // the most common material of the piece it looks like; the body for paint
        var shape = finish == PaintFinish
            ? new[] { "bonnet", "bodyshell", "boot" }.Select(n => _shapes.GetValueOrDefault(StockKey(n))).FirstOrDefault(s => s != null) ?? _shapes.Values.First()
            : _shapes.GetValueOrDefault(StockKey(finish));
        if (shape == null) return null;
        return shape.Meshes.GroupBy(m => m.MaterialIndex).MaxBy(g => g.Sum(m => m.Triangles)) is { } best
            ? shape.Scene.Materials[best.Key].BaseColorImage != null ? new SDX.Color4(0.35f, 0.35f, 0.36f, 1) : shape.Scene.Materials[best.Key].BaseColor with { Alpha = 1 }
            : null;
    }

    private static PhongMaterial PlainMaterial(SDX.Color4 colour, bool selected) => new()
    {
        DiffuseColor = colour, AmbientColor = new SDX.Color4(0.25f, 0.25f, 0.25f, 1), SpecularColor = new SDX.Color4(0.3f, 0.3f, 0.3f, 1),
        SpecularShininess = 40, EmissiveColor = selected ? SelectedGlow : new SDX.Color4(0, 0, 0, 1)
    };

    private static SDX.Matrix X(Matrix4x4 m) => new(m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44);

    /// <summary>Brings the viewport, the list and the panel to the project's state.</summary>
    private void Sync()
    {
        if (_project == null) return;
        foreach (var id in _drawn.Keys.Where(id => id > 0 && _project[id] == null).ToList())
        {
            foreach (var v in _drawn[id].Views) _viewport?.Items.Remove(v);
            _drawn.Remove(id);
        }
        _selection.RemoveAll(id => _project[id] == null);

        foreach (var p in _project.Parts)
        {
            if (ShapeOf(p) is not { } shape) continue;
            if (!_drawn.TryGetValue(p.Id, out var d)) d = Draw(p.Id, shape);
            var place = Place(p);
            bool selected = _selection.Contains(p.Id);
            var colour = Plain(p);
            var skin = $"{selected} {colour}";
            for (int i = 0; i < d.Views.Count; i++)
            {
                var view = d.Views[i];
                if (d.Place != place) view.HxTransform3D = X(place);
                view.Visibility = p.Hidden ? Visibility.Collapsed : Visibility.Visible;
                if (d.Skin == skin) continue;
                view.IsTransparent = colour == null ? shape.Meshes[i].Transparent : colour.Value.Alpha < 1;
                view.Material = colour == null ? Material(shape.Scene, shape.Meshes[i].MaterialIndex, selected) : PlainMaterial(colour.Value, selected);
            }
            d.Skin = skin;
            d.Place = place;
        }
        // the wheels, after the viewport was made anew
        foreach (var (id, d) in _drawn.Where(x => x.Key < 0 && x.Value.Skin.Length == 0))
        {
            for (int i = 0; i < d.Views.Count; i++) d.Views[i].Material = Material(d.Shape.Scene, d.Shape.Meshes[i].MaterialIndex, false);
            d.Skin = "wheel";
        }

        if (!_rows.Select(r => r.Id).SequenceEqual(Listed().Select(p => p.Id))) FillRows();
        else foreach (var r in _rows) r.Show(_project[r.Id]!);
        SyncRowSelection();
        ShowSelected();
        UpdateGizmo();
        UpdateButtons();
    }

    private void UpdateGizmo()
    {
        var p = Primary;
        _gizmo.Update(p == null || p.Hidden ? null : Pivot(p) + p.Pose.Move, _orbit);
    }

    private void UpdateButtons()
    {
        bool ready = !_busy && !_working && _project != null;
        AddButton.IsEnabled = ready;
        UndoButton.IsEnabled = ready && _project!.CanUndo;
        RedoButton.IsEnabled = ready && _project!.CanRedo;
        ResetAllButton.IsEnabled = ready && _project!.IsChanged;
        SaveButton.IsEnabled = InstallButton.IsEnabled = ready && (_project!.IsChanged || AddOnName != null) && ModInstaller.IsValidName(NameBox.Text.Trim())
            && (AddOnName is not { } addOn || Vehicles.AddOnProblem(addOn, _project.Vehicle) == null);
        ModeBar.Visibility = _project != null ? Visibility.Visible : Visibility.Collapsed;
        HintText.Text = _project == null ? "" : "Click: select  ·  Ctrl+click: select more  ·  Drag: look around  ·  Shift+drag: pan  ·  Ctrl while dragging an arrow: snap";
    }

    // ---------- list ----------

    private IEnumerable<PartState> Listed()
    {
        if (_project == null) return Array.Empty<PartState>();
        var text = SearchBox.Text.Trim();
        var group = GroupBox.SelectedItem as string ?? PartNames.Main;
        return _project.Parts.Where(p =>
        {
            if (text.Length > 0) return p.Label.Contains(text, StringComparison.OrdinalIgnoreCase) || p.Bone.Contains(text, StringComparison.OrdinalIgnoreCase);
            if (!p.IsStock || group == PartNames.Everything) return true;
            if (group == PartNames.Changed) return p.IsChanged;
            var own = PartNames.Group(p.Bone);
            return group == PartNames.Main ? own != PartNames.Mechanical : group == own;
        }).OrderBy(p => p.IsStock).ThenBy(p => p.Label, StringComparer.CurrentCultureIgnoreCase);
    }

    private void FillRows()
    {
        _syncing = true;
        _rows.Clear();
        foreach (var p in Listed())
        {
            var row = new PartRow { Id = p.Id, Bone = p.IsStock ? p.Bone : p.Source!.From, Label = p.Label };
            row.Show(p);
            _rows.Add(row);
        }
        _syncing = false;
        SyncRowSelection();
    }

    private void SyncRowSelection()
    {
        _syncing = true;
        var now = PartList.SelectedItems.Cast<PartRow>().Select(r => r.Id).ToHashSet();
        if (!now.SetEquals(_rows.Select(r => r.Id).Where(_selection.Contains)))
        {
            PartList.SelectedItems.Clear();
            foreach (var r in _rows.Where(r => _selection.Contains(r.Id))) PartList.SelectedItems.Add(r);
            if (_selection.Count > 0 && _rows.FirstOrDefault(r => r.Id == _selection[^1]) is { } last) PartList.ScrollIntoView(last);
        }
        _syncing = false;
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FillRows();

    private void GroupBox_SelectionChanged(object sender, SelectionChangedEventArgs e) => FillRows();

    private void PartList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncing) return;
        foreach (PartRow r in e.RemovedItems) _selection.Remove(r.Id);
        foreach (PartRow r in e.AddedItems) if (!_selection.Contains(r.Id)) _selection.Add(r.Id);
        // a part selected in the viewport that the list doesn't show goes too
        var rows = _rows.Select(r => r.Id).ToHashSet();
        _selection.RemoveAll(id => !rows.Contains(id));
        _project?.Seal();
        Sync();
    }

    private void PartList_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e) => FrameSelected();

    private void Eye_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not FrameworkElement { Tag: int id } || _project?[id] is not { } p) return;
        Change(new[] { id }, x => x with { Hidden = !p.Hidden });
    }

    // ---------- selection ----------

    private PartState? Primary => _selection.Count > 0 ? _project?[_selection[^1]] : null;

    private IEnumerable<PartState> Selected => _selection.Select(id => _project?[id]).OfType<PartState>();

    private void Select(int id, bool more = false)
    {
        if (more && _selection.Remove(id)) { }
        else
        {
            if (!more) _selection.Clear();
            if (id != 0) _selection.Add(id);
        }
        _project?.Seal();
        Sync();
    }

    private void Viewport_Clicked(Vector2 at, bool more)
    {
        if (_project == null || _busy) return;
        var ray = _orbit.Ray(at);
        var hit = _project.Parts.Where(p => !p.Hidden && ShapeOf(p) != null)
            .Select(p => (p.Id, Far: ShapeOf(p)!.Meshes.Min(m => Picking.Hit(ray, m.Geometry, Place(p)))))
            .Where(h => h.Far != null).OrderBy(h => h.Far).FirstOrDefault();
        if (hit.Id == 0 && more) return;
        Select(hit.Id, more);
    }

    /// <summary>The stock pieces that hang on <paramref name="p"/> (its window, mirror, glass...), all the way down.</summary>
    private List<int> Attached(PartState p)
    {
        if (!p.IsStock || _scene == null) return new();
        var on = _scene.Pieces.ToLookup(x => x.On, x => x.Name);
        var names = new HashSet<string>();
        var todo = new Stack<string>(new[] { p.Bone });
        while (todo.Count > 0)
            foreach (var child in on[todo.Pop()])
                if (names.Add(child)) todo.Push(child);
        // the new parts put on any of them too
        return _project!.Parts.Where(x => x.IsStock ? names.Contains(x.Bone) && !x.Hidden : names.Contains(x.Bone) || x.Bone == p.Bone).Select(x => x.Id).ToList();
    }

    /// <summary>The parts an edit moves: the selected ones, and what hangs on them.</summary>
    private List<int> Moved()
    {
        var ids = _selection.ToList();
        if (TakeAlong.IsChecked == true && TakeAlong.Visibility == Visibility.Visible) ids.AddRange(Selected.SelectMany(Attached));
        return ids.Distinct().ToList();
    }

    private void FrameSelected()
    {
        if (_project == null) return;
        if (_selection.Count == 0)
        {
            _orbit.Frame(_view!.Bounds);
            return;
        }
        var (min, max) = BoxOf(Selected);
        _orbit.GoTo(new SDX.BoundingBox(new SDX.Vector3(min.X, min.Y, min.Z), new SDX.Vector3(max.X, max.Y, max.Z)));
    }

    private void Frame_Click(object sender, RoutedEventArgs e) => FrameSelected();

    // ---------- the gizmo ----------

    private void SetMode(GizmoMode mode)
    {
        _gizmo.Mode = mode;
        SelectMode.IsChecked = mode == GizmoMode.None;
        MoveMode.IsChecked = mode == GizmoMode.Move;
        TurnMode.IsChecked = mode == GizmoMode.Turn;
        SizeMode.IsChecked = mode == GizmoMode.Size;
        UpdateGizmo();
    }

    private void Mode_Click(object sender, RoutedEventArgs e) =>
        SetMode(ReferenceEquals(sender, MoveMode) ? GizmoMode.Move : ReferenceEquals(sender, TurnMode) ? GizmoMode.Turn : ReferenceEquals(sender, SizeMode) ? GizmoMode.Size : GizmoMode.None);

    private bool BeginDrag(Vector2 at)
    {
        if (Primary is not { Hidden: false } p || _busy || !_gizmo.Begin(at, _orbit, p.Pose)) return false;
        _dragStart = Moved().Select(id => _project![id]!).ToDictionary(x => x.Id);
        _project!.Seal();
        return true;
    }

    private void Drag(Vector2 at, bool snap)
    {
        if (!_gizmo.Dragging || Primary is not { } p || !_dragStart.TryGetValue(p.Id, out var start)) return;
        SetPose(start, _gizmo.Drag(at, _orbit, snap), _dragStart, "drag");
    }

    private void EndDrag()
    {
        _gizmo.End();
        _project?.Seal();
        Sync();
    }

    /// <summary>Gives <paramref name="lead"/> a pose and takes the others of <paramref name="from"/> along.</summary>
    private void SetPose(PartState lead, PartPose pose, IReadOnlyDictionary<int, PartState> from, string key)
    {
        var pivot = Pivot(lead);
        Change(from.Keys, p => p with { Pose = p.Id == lead.Id ? pose : from[p.Id].Pose.Follow(lead.Pose, pose, pivot, Pivot(p)) }, key);
    }

    /// <summary>Changes the selected part's pose, and the others' with it.</summary>
    private void EditPose(Func<PartPose, PartPose> edit, string key = "")
    {
        if (Primary is not { } p) return;
        SetPose(p, edit(p.Pose), Moved().Select(id => _project![id]!).ToDictionary(x => x.Id), key);
    }

    private void Change(IEnumerable<int> ids, Func<PartState, PartState> change, string key = "")
    {
        if (_project == null || _busy) return;
        _project.Change(ids, change, key);
        Edited();
    }

    private void Edited()
    {
        _savedAs = null;
        ResultBar.IsOpen = false;
        Sync();
    }

    // ---------- the selected part's panel ----------

    private const string PaintFinish = "#00";
    /// <summary>A converted car's livery: printed with its own picture (parts.rs <c>livery</c>).</summary>
    private const string LiveryFinish = "livery";

    private sealed record Finish(string Name, string[] Ids, SDX.Color4 Colour);

    /// <summary>The surfaces of the game's vehicles that are plain, by the id in their vertex colours; the first a vehicle has is used.</summary>
    private static readonly Finish[] Finishes =
    {
        new("Body paint", new[] { "00" }, default),
        new("Black plastic", new[] { "07", "09", "0a" }, new SDX.Color4(0.09f, 0.09f, 0.09f, 1)),
        new("Metal", new[] { "17", "0f", "12", "11", "1f" }, new SDX.Color4(0.56f, 0.57f, 0.59f, 1)),
        new("Rubber", new[] { "1e" }, new SDX.Color4(0.05f, 0.05f, 0.05f, 1))
    };

    private sealed record Choice(string Text, string? Value)
    {
        public override string ToString() => Text;
    }

    private void FillBones()
    {
        _syncing = true;
        BoneBox.ItemsSource = _project!.Parts.Where(p => p.IsStock).OrderBy(p => p.Label).Select(p => new Choice(p.Label, p.Bone)).ToList();
        var finishes = new List<Choice> { new("Automatic", null) };
        foreach (var f in Finishes)
            if (f.Ids.FirstOrDefault(_scene!.Surfaces.ContainsKey) is { } id) finishes.Add(new(f.Name, "#" + id));
        finishes.AddRange(_project.Parts.Where(p => p.IsStock && PartNames.Group(p.Bone) is "Bodywork" or "Exhaust and engine" or "Interior" && !p.Bone.Contains("glass"))
            .OrderBy(p => p.Label).Select(p => new Choice($"Like {char.ToLowerInvariant(p.Label[0])}{p.Label[1..]}", p.Bone)));
        // a converted car's livery parts: their own picture, only for parts that have one
        if (_project.Parts.Any(p => p.Finish == LiveryFinish)) finishes.Insert(1, new("The car's livery picture", LiveryFinish));
        FinishBox.ItemsSource = finishes;
        _syncing = false;
    }

    private void ShowSelected()
    {
        var p = Primary;
        PartPanel.Visibility = p != null ? Visibility.Visible : Visibility.Collapsed;
        NothingText.Visibility = p == null && _project != null ? Visibility.Visible : Visibility.Collapsed;
        if (p == null) return;
        _syncing = true;
        PartTitle.Text = _selection.Count > 1 ? $"{_selection.Count} parts" : p.Label;
        var (min, max) = BoxOf(new[] { p });
        var size = (max - min) * 100;
        PartDetail.Text = _selection.Count > 1 ? string.Join(", ", Selected.Select(x => x.Label))
            : $"{size.X:0.#} × {size.Y:0.#} × {size.Z:0.#} cm  ·  {ShapeOf(p)?.Triangles:N0} triangles";
        RemoveButton.Content = Selected.All(x => x.Hidden) ? "Put back" : "Remove";

        var turn = p.Pose.Degrees;
        var values = new[] { p.Pose.Move.X * 100, p.Pose.Move.Y * 100, p.Pose.Move.Z * 100, turn.X, turn.Y, turn.Z, p.Pose.Size.X * 100, p.Pose.Size.Y * 100, p.Pose.Size.Z * 100 };
        for (int i = 0; i < 9; i++)
        {
            double v = Math.Round(values[i], i < 3 ? 2 : 1) + 0.0;   // no "-0"
            if (Fields[i].Value != v) Fields[i].Value = v;
        }
        int attached = Selected.SelectMany(Attached).Distinct().Count(id => !_selection.Contains(id));
        TakeAlong.Visibility = attached > 0 ? Visibility.Visible : Visibility.Collapsed;
        TakeAlong.Content = attached == 1 ? "Take the attached part along" : $"Take {attached} attached parts along";

        NewPartPanel.Visibility = p.IsStock || _selection.Count > 1 ? Visibility.Collapsed : Visibility.Visible;
        if (!p.IsStock)
        {
            var finishes = (List<Choice>)FinishBox.ItemsSource;
            FinishBox.SelectedItem = finishes.FirstOrDefault(c => c.Value == p.Finish) ?? finishes[0];
            BoneBox.SelectedItem = ((List<Choice>)BoneBox.ItemsSource).FirstOrDefault(c => c.Value == p.Bone);
        }
        _syncing = false;
    }

    private NumberBox[] Fields => _fields ??= new[] { MX, MY, MZ, TX, TY, TZ, SX, SY, SZ };
    private NumberBox[]? _fields;

    private void Field_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_syncing || Primary is not { } p) return;
        int field = Array.IndexOf(Fields, sender), axis = field % 3;
        if (double.IsNaN(args.NewValue))
        {
            Sync();   // an emptied box: back to what it was
            return;
        }
        float v = (float)args.NewValue;
        static Vector3 With(Vector3 a, int i, float x) => new(i == 0 ? x : a.X, i == 1 ? x : a.Y, i == 2 ? x : a.Z);
        EditPose(o =>
        {
            switch (field / 3)
            {
                case 0: return o with { Move = With(o.Move, axis, v / 100) };
                case 1: return o with { Turn = PartPose.FromDegrees(With(o.Degrees, axis, v)) };
                default:
                    v = Math.Clamp(v / 100, -100, 100);
                    if (MathF.Abs(v) < 0.01f) return o;
                    float old = axis == 0 ? o.Size.X : axis == 1 ? o.Size.Y : o.Size.Z;
                    return o with { Size = KeepShape.IsChecked == true ? o.Size * MathF.Abs(v / old) : With(o.Size, axis, v) };
            }
        }, $"field {p.Id} {field}");
        if (Primary == p) Sync();   // refused: the box shows the old value again
    }

    private void Quarter_Click(object sender, RoutedEventArgs e)
    {
        var axis = ((sender as FrameworkElement)?.Tag as string) switch { "0" => Vector3.UnitX, "1" => Vector3.UnitY, _ => Vector3.UnitZ };
        EditPose(o => o with { Turn = Quaternion.Normalize(Quaternion.Concatenate(o.Turn, Quaternion.CreateFromAxisAngle(axis, MathF.PI / 2))) });
    }

    /// <summary>Mirrors the selected parts where they are: across the vehicle's length.</summary>
    private void Flip_Click(object sender, RoutedEventArgs e) =>
        Change(_selection.ToList(), p => p with { Pose = p.Pose with { Size = p.Pose.Size * new Vector3(-1, 1, 1), Turn = MirrorTurn(p.Pose.Turn) } });

    /// <summary>The turn a mirror across x = 0 makes of <paramref name="q"/>.</summary>
    private static Quaternion MirrorTurn(Quaternion q) => new(q.X, -q.Y, -q.Z, q.W);

    private void Reset_Click(object sender, RoutedEventArgs e) =>
        Change(Moved(), p => p with { Pose = PartPose.None, Hidden = p.IsStock ? false : p.Hidden });

    private void Remove_Click(object sender, RoutedEventArgs e) => RemoveSelected();

    private void RemoveSelected()
    {
        if (_project == null || _busy || _selection.Count == 0) return;
        if (Selected.All(p => p.Hidden)) Change(_selection.ToList(), p => p with { Hidden = false });
        else
        {
            _project.Remove(Moved());
            Edited();
        }
    }

    /// <summary>A part as an added one, so that it can be there twice.</summary>
    private PartState AsAdded(PartState p) => p.IsStock
        ? new PartState { Bone = p.Bone, Label = p.Label, Pose = p.Pose, Source = new PartSource { From = _vehicle!.Models[0], Pieces = new[] { p.Bone }, Label = p.Label, FromGame = true } }
        : p with { Replaces = Array.Empty<string>() };

    private void Copy(Func<PartState, PartState> change)
    {
        if (_project == null || _busy || _selection.Count == 0) return;
        var ids = new List<int>();
        foreach (var p in Selected.ToList())
        {
            var copy = change(AsAdded(p)) with { Hidden = false };
            if (p.IsStock) _shapes[KeyOf(copy.Source!)] = ShapeOf(p)!;
            ids.Add(_project.Add(copy, Array.Empty<int>()));
        }
        _selection.Clear();
        _selection.AddRange(ids);
        Edited();
    }

    private void Duplicate_Click(object sender, RoutedEventArgs e) =>
        Copy(p => p with { Label = p.Label + " copy", Pose = p.Pose with { Move = p.Pose.Move + new Vector3(0, 0.1f, 0) } });

    private void OtherSide_Click(object sender, RoutedEventArgs e) => Copy(p =>
    {
        // the same thing seen in a mirror at the vehicle's middle: move its centre over, then flip it there
        var pivot = Pivot(p);
        var pose = p.Pose;
        return p with
        {
            Label = p.Label + " (other side)",
            Pose = new PartPose { Move = new Vector3(-2 * pivot.X - pose.Move.X, pose.Move.Y, pose.Move.Z), Turn = MirrorTurn(pose.Turn), Size = pose.Size * new Vector3(-1, 1, 1) }
        };
    });

    private void FinishBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing && Primary is { IsStock: false } p && FinishBox.SelectedItem is Choice c) Change(new[] { p.Id }, x => x with { Finish = c.Value });
    }

    private void BoneBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing && Primary is { IsStock: false } p && BoneBox.SelectedItem is Choice { Value: { } bone }) Change(new[] { p.Id }, x => x with { Bone = bone });
    }

    // ---------- new parts ----------

    private async void AddFile_Click(object sender, RoutedEventArgs e) => await AddFileAsync(replace: false);
    private async void AddVehicle_Click(object sender, RoutedEventArgs e) => await AddFromVehicleAsync(replace: false);
    private async void ReplaceFile_Click(object sender, RoutedEventArgs e) => await AddFileAsync(replace: true);
    private async void ReplaceVehicle_Click(object sender, RoutedEventArgs e) => await AddFromVehicleAsync(replace: true);

    private async Task AddFileAsync(bool replace)
    {
        if (_project == null || _busy) return;
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in new[] { ".glb", ".gltf", ".obj", ".zip" }) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) await AddFileAsync(file.Path, replace);
    }

    private async Task AddFileAsync(string path, bool replace)
    {
        try
        {
            path = await Task.Run(() => ModelFile.Open(path));
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not open the zip", ex.Message);
            return;
        }
        var source = new PartSource { From = path, Label = Path.GetFileNameWithoutExtension(path) };
        await PutAsync(source, replace, (shape, old) => old is { } box
            ? PartFit.File(shape.Min, shape.Max, box.Min, box.Max)
            : PartFit.File(shape.Min, shape.Max, AboveRoof(0.5f).Min, AboveRoof(0.5f).Max));
    }

    /// <summary>A box over the roof, where a part that replaces nothing shows up.</summary>
    private (Vector3 Min, Vector3 Max) AboveRoof(float size)
    {
        var b = _view!.Bounds;
        var at = new Vector3((b.Minimum.X + b.Maximum.X) / 2, b.Maximum.Y + size * 0.7f, (b.Minimum.Z + b.Maximum.Z) / 2);
        return (at - new Vector3(size / 2), at + new Vector3(size / 2));
    }

    private async Task AddFromVehicleAsync(bool replace)
    {
        if (_project == null || _busy) return;
        var dialog = new PartPickerDialog(withPart: true, replace ? Primary?.Bone : null, replace ? null : _vehicle);
        if (await dialog.PickAsync() && dialog.Part is { } part) await AddPickedAsync(part, replace);
    }

    private async Task AddPickedAsync(PickedPart part, bool replace)
    {
        bool own = part.Vehicle.Name == _vehicle!.Name;
        var source = new PartSource
        {
            From = part.Entry ?? part.Vehicle.Models[0], Pieces = part.Entry == null ? new[] { part.Name } : Array.Empty<string>(),
            Label = own ? part.Title : $"{part.Title} ({part.Vehicle.Title})", FromGame = true
        };
        SceneAttach? at = null;
        if (part.Entry != null)
        {
            try
            {
                var scene = own ? _scene! : await Vehicles.SceneAsync(part.Vehicle);
                var hash = (await Vehicles.HashesAsync(new[] { part.Name })).GetValueOrDefault(part.Name);
                at = scene.Attach.FirstOrDefault(a => a.Model == hash);
            }
            catch (Exception ex)
            {
                App.Log($"parts: place of {part.Name}: {ex.Message}");   // it then goes to the old part's centre
            }
        }
        var place = Matrix4x4.Identity;
        if (at is { Place.Length: 16 })
        {
            var f = at.Place;
            place = new Matrix4x4(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);
        }
        await PutAsync(source, replace, (shape, old) =>
        {
            if (own || old == null) return place;   // where its vehicle has it
            var box = Box(shape, place);
            return place * PartFit.Piece(box.Min, box.Max, old.Value.Min, old.Value.Max);
        }, own ? at?.Bone : null);
    }

    private static (Vector3 Min, Vector3 Max) Box(Shape s, Matrix4x4 place)
    {
        var corners = Enumerable.Range(0, 8).Select(i => Vector3.Transform(new Vector3((i & 1) == 0 ? s.Min.X : s.Max.X, (i & 2) == 0 ? s.Min.Y : s.Max.Y, (i & 4) == 0 ? s.Min.Z : s.Max.Z), place)).ToList();
        return (corners.Aggregate(Vector3.Min), corners.Aggregate(Vector3.Max));
    }

    /// <summary>Reads a new part and puts it on the vehicle, in place of the selected ones when <paramref name="replace"/>.</summary>
    private async Task PutAsync(PartSource source, bool replace, Func<Shape, (Vector3 Min, Vector3 Max)?, Matrix4x4> fit, string? bone = null)
    {
        var project = _project!;
        var old = replace ? Selected.ToList() : new();
        SetBusy($"Opening {source.Label}…");
        Shape shape;
        try
        {
            shape = await ShapeAsync(source);
        }
        catch (Exception ex)
        {
            App.Log($"parts: {source.From}: {ex}");
            await App.ShowMessageAsync("Could not open the part", ex.Message);
            return;
        }
        finally
        {
            SetBusy(null);
        }
        if (_project != project) return;
        int id = project.Add(new PartState
        {
            Bone = (bone != null && project.Parts.Any(p => p.IsStock && p.Bone == bone) ? bone : null) ?? old.FirstOrDefault()?.Bone ?? BodyBone(),
            Label = source.Label, Source = source, Fit = fit(shape, old.Count > 0 ? BoxOf(old) : null)
        }, old.Select(p => p.Id).ToList());
        _selection.Clear();
        _selection.Add(id);
        if (_gizmo.Mode == GizmoMode.None) SetMode(GizmoMode.Move);
        Edited();
    }

    /// <summary>The piece that stands for the whole body.</summary>
    private string BodyBone() =>
        new[] { "bodyshell", "chassis", "body" }.FirstOrDefault(n => _project!.Parts.Any(p => p.IsStock && p.Bone == n))
        ?? _scene!.Pieces.Where(p => !p.Wheel).MaxBy(p => p.Triangles)!.Name;

    // ---------- undo and keys ----------

    private void Undo_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || _gizmo.Dragging) return;
        _project?.Undo();
        Edited();
    }

    private void Redo_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || _gizmo.Dragging) return;
        _project?.Redo();
        Edited();
    }

    private void ResetAll_Click(object sender, RoutedEventArgs e)
    {
        _project?.ResetAll();
        Edited();
    }

    private void Page_PreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_project == null || e.OriginalSource is TextBox) return;
        bool ctrl = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        switch (e.Key)
        {
            case VirtualKey.Z when ctrl: Undo_Click(this, e); break;
            case VirtualKey.Y when ctrl: Redo_Click(this, e); break;
            case VirtualKey.D when ctrl: Duplicate_Click(this, e); break;
            case VirtualKey.Delete: RemoveSelected(); break;
            case VirtualKey.Q when !ctrl: SetMode(GizmoMode.None); break;
            case VirtualKey.G or VirtualKey.W when !ctrl: SetMode(GizmoMode.Move); break;
            case VirtualKey.R or VirtualKey.E when !ctrl: SetMode(GizmoMode.Turn); break;
            case VirtualKey.S when !ctrl: SetMode(GizmoMode.Size); break;
            case VirtualKey.F when !ctrl: FrameSelected(); break;
            case VirtualKey.Escape: Select(0); break;
            default: return;
        }
        e.Handled = true;
    }

    // ---------- the mod ----------

    /// <summary>The model name of the new car the mod makes (the vehicle staying as it is), or null when it changes the vehicle.</summary>
    private string? AddOnName => AddOnCheck.IsChecked == true ? AddOnBox.Text.Trim() : null;

    private void SetAddOn(string? name)
    {
        AddOnBox.Text = name ?? "";
        AddOnCheck.IsChecked = name != null;
        ShowAddOn();
    }

    private void AddOn_Changed(object sender, RoutedEventArgs e)
    {
        _savedAs = null;
        ShowAddOn();
    }

    private void ShowAddOn()
    {
        bool on = AddOnCheck.IsChecked == true;
        AddOnBox.Visibility = AddOnText.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (on && _project != null)
        {
            var donor = _project.Vehicle;
            AddOnText.Text = Vehicles.AddOnProblem(AddOnBox.Text.Trim(), donor) is { } problem
                ? problem
                : $"Spawn it as {AddOnBox.Text.Trim()}";
        }
        UpdateButtons();
    }

    private void NameBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        // TextChanged comes after the name was put in: a mod just opened or saved keeps its folder while the name is its own
        if (_savedAs != null && NameBox.Text.Trim() == Path.GetFileName(_savedAs)) return;
        _savedAs = null;
        UpdateButtons();
    }

    private void Result(InfoBarSeverity severity, string title, string message = "")
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private void Working(string? text)
    {
        _working = text != null;
        WorkBar.Visibility = WorkText.Visibility = _working ? Visibility.Visible : Visibility.Collapsed;
        WorkText.Text = text ?? "";
        UpdateButtons();
    }

    private void Progress(string line) => DispatcherQueue.TryEnqueue(() => { if (_working && line.Trim().Length > 0) WorkText.Text = line.Trim(); });

    private async void Save_Click(object sender, RoutedEventArgs e)
    {
        if (await SaveAsync() is not { } folder) return;
        if (_notes.Count == 0) Result(InfoBarSeverity.Success, "Saved", folder);
        else Result(InfoBarSeverity.Warning, "Saved, but something is missing", string.Join("\n", _notes));
    }

    private async void Install_Click(object sender, RoutedEventArgs e) => await InstallAsync();

    private async Task InstallAsync()
    {
        var expected = ModInstaller.FolderOf(NameBox.Text.Trim());
        var folder = _savedAs == expected && File.Exists(Path.Combine(expected, "vicerpf-mod.json")) ? expected : await SaveAsync();
        if (folder == null) return;
        var addOn = AddOnName;
        Working("Installing… 00:00\nRebuilding the affected game archives…");
        var clock = System.Diagnostics.Stopwatch.StartNew();
        var stage = "Rebuilding the affected game archives…";
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        timer.Tick += (_, _) =>
        {
            if (_working)
            {
                var elapsed = clock.Elapsed.TotalHours >= 1
                    ? clock.Elapsed.ToString(@"hh\:mm\:ss")
                    : clock.Elapsed.ToString(@"mm\:ss");
                WorkText.Text = $"Installing… {elapsed}\n{stage}";
            }
        };
        timer.Start();
        try
        {
            void InstallProgress(string line)
            {
                if (line.Trim() is { Length: > 0 } clean) stage = clean;
                Progress(line);
            }

            if (await ModInstaller.InstallAsync(folder, InstallProgress) is { } wrong) Result(InfoBarSeverity.Error, "Not installed", wrong);
            else Result(InfoBarSeverity.Success, "Installed", addOn != null ? $"Start the game and spawn {addOn}." : "Start the game and find the vehicle.");
        }
        catch (Exception ex)
        {
            Result(InfoBarSeverity.Error, "Not installed", ex.Message);
        }
        finally
        {
            timer.Stop();
            Working(null);
        }
    }

    /// <summary>Makes the mod's folder anew. Returns it, or null when that failed (and an old one was kept).</summary>
    private async Task<string?> SaveAsync()
    {
        var addOn = AddOnName;
        if (_project is not { } project || _working || (!project.IsChanged && addOn == null)) return null;
        var name = NameBox.Text.Trim();
        if (addOn != null && Vehicles.AddOnProblem(addOn, project.Vehicle) is { } badName)
        {
            Result(InfoBarSeverity.Error, "Not saved", badName);
            return null;
        }
        if (!ModInstaller.IsValidName(name))
        {
            Result(InfoBarSeverity.Error, "Not saved", "Use a mod name made of letters, numbers, - or _.");
            return null;
        }
        var missing = project.Parts
            .Where(p => p.Source is { FromGame: false } && (!p.Hidden || p.Whole) && !File.Exists(p.Source.From))
            .Select(p => $"{p.Label}: {p.Source!.From}")
            .ToList();
        if (missing.Count > 0)
        {
            var message = "A converted source file is missing:\n" + string.Join("\n", missing);
            App.Log($"parts: save preflight: {message}");
            Result(InfoBarSeverity.Error, "Not saved", message);
            return null;
        }
        var folder = ModInstaller.FolderOf(name);
        var own = Path.Combine(folder, PartProject.FileName);
        if (Directory.Exists(folder) && Directory.EnumerateFileSystemEntries(folder).Any())
        {
            string? other = null;
            try
            {
                other = File.Exists(own) && PartProject.Read(own).Vehicle == project.Vehicle ? null : "It holds another mod.";
            }
            catch { other = "It holds another mod."; }
            if (other != null && !await App.ConfirmAsync("Replace the mod?", $"{folder}\n\n{other}", "Replace")) return null;
        }
        Working("Building…");
        var build = Path.Combine(App.Settings.WorkFolder, "parts", "build", name);
        try
        {
            if (Directory.Exists(build)) Directory.Delete(build, true);
            Directory.CreateDirectory(build);
            var plan = project.Plan(Pivot, _vehicle!.Parts);
            // a converted car's livery (its own pictures, from Forza) goes into a texture of its own
            if (project.Parts.Any(p => !p.IsStock && !p.Hidden && p.Finish == LiveryFinish))
                plan["livery"] = await Liveries.ConvertedPlanAsync(folder, build);
            var notes = await Vehicles.BuildPartsAsync(plan, build);
            if (addOn != null)
            {
                Working($"Making it a new car, {addOn}…");
                await Vehicles.MakeAddOnAsync(build, project.Vehicle, addOn);
            }
            Working("Checking…");
            if (await ModInstaller.PackageAsync(build, name, Progress) is { } wrong)
            {
                App.Log($"parts: check: {wrong}");
                Result(InfoBarSeverity.Error, "The game would not take this", wrong);
                return null;
            }
            await Task.Run(() => project.Save(Path.Combine(build, PartProject.FileName), _paint, addOn));
            await ProjectFolder.ReplaceAsync(folder, false, stage => Task.Run(() => MoveFolder(build, stage)));
            App.Log($"parts: saved {project.Vehicle} to {folder}");
            _notes = notes;
            foreach (var n in notes) App.Log($"parts: {n}");
            return _savedAs = folder;
        }
        catch (Exception ex)
        {
            App.Log($"parts: save: {ex}");
            var path = ex switch
            {
                FileNotFoundException { FileName: { Length: > 0 } file } => $"\nPath: {file}",
                DirectoryNotFoundException { Message: var message } => $"\nPath detail: {message}",
                _ => ""
            };
            var access = ex is UnauthorizedAccessException ||
                ex is IOException io && (io.HResult == unchecked((int)0x80070005) ||
                    io.Message.Contains("access is denied", StringComparison.OrdinalIgnoreCase) ||
                    io.Message.Contains("denied", StringComparison.OrdinalIgnoreCase));
            var blocked = access
                ? "Windows denied a write while saving. Check antivirus or Windows Controlled Folder Access and allow Vice City Studio to write to Documents.\n"
                : "";
            Result(InfoBarSeverity.Error, "Not saved", $"{blocked}{ex.Message}{path}\nBuild folder: {build}\nMod folder: {folder}");
            return null;
        }
        finally
        {
            Working(null);
        }
    }

    /// <summary>Directory.Move doesn't go from drive to drive.</summary>
    private static void MoveFolder(string from, string to)
    {
        Directory.CreateDirectory(to);
        foreach (var f in Directory.EnumerateFiles(from, "*", SearchOption.AllDirectories))
        {
            var target = Path.Combine(to, Path.GetRelativePath(from, f));
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.Move(f, target, overwrite: true);
        }
        Directory.Delete(from, true);
    }

    private async void OpenProject_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || !CheckGame()) return;
        var mods = await Task.Run(SavedPartsMods.All);
        if (mods.Count == 0)
        {
            await App.ShowMessageAsync("No saved parts mods", "Mods and converted cars saved in the Part Editor show up here.");
            return;
        }
        if (await SavedPartsModDialog.PickAsync(XamlRoot, "Open a saved parts mod or converted car", mods) is not { } mod || !await MayLeaveAsync()) return;
        await OpenProjectAsync(mod.Folder);
    }

    private async Task OpenProjectAsync(string folder)
    {
        try
        {
            var (name, paint, parts) = PartProject.Read(Path.Combine(folder, PartProject.FileName));
            var vehicle = (await Vehicles.AllAsync()).FirstOrDefault(v => v.Name == name) ?? throw new ToolException($"{name} is not in the game.");
            if (!await OpenAsync(vehicle, paint, more: true)) return;
            SetBusy("Opening the parts…");
            var lost = new List<string>();
            foreach (var p in parts.Where(p => !p.IsStock))
            {
                try { await ShapeAsync(p.Source!); }
                catch (Exception ex) { lost.Add($"{p.Label}: {ex.Message}"); }
            }
            int missing = _project!.Restore(parts.Where(p => p.IsStock || _shapes.ContainsKey(KeyOf(p.Source!))).ToArray());
            if (missing > 0) lost.Add($"{missing} of the vehicle's parts were not found.");
            NameBox.Text = Path.GetFileName(folder);
            SetAddOn(PartProject.AddOnOf(Path.Combine(folder, PartProject.FileName)));
            FillBones();
            Sync();
            _savedAs = lost.Count == 0 ? folder : null;
            if (OnWheels) await ShowViewAsync();
            if (lost.Count > 0) await App.ShowMessageAsync("Some parts are missing", string.Join("\n", lost));
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not open the mod", ex.Message);
        }
        finally
        {
            SetBusy(null);
        }
    }
}
