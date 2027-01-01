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

    public bool Light { get; init; }
    /// <summary>The colour a lamp shines in.</summary>
    public SolidColorBrush? Lamp { get; private set; }
    public Visibility Lamps => Light ? Visibility.Visible : Visibility.Collapsed;
    public string Eye => Hidden ? "" : "";
    public double Fade => Hidden ? 0.4 : 1;
    public Visibility Dot => Changed ? Visibility.Visible : Visibility.Collapsed;

    public event PropertyChangedEventHandler? PropertyChanged;

    /// <param name="lamp">the colour a lamp shines in</param>
    public void Show(PartState p, Windows.UI.Color? lamp)
    {
        if (lamp is { } c && Lamp?.Color != c)
        {
            Lamp = new SolidColorBrush(c);
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Lamp)));
        }
        if (Hidden == p.Hidden && Changed == p.IsEdited) return;
        Hidden = p.Hidden;
        Changed = p.IsEdited;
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
    private static (SplitCar Car, string Name)? _pendingCar;
    /// <summary>Whether the parts a mod changed go on the car (true) or into the upgrades, Forza's own on the car; null: whichever suits it.</summary>
    private static bool? _pendingMods;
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
    private string? SavedAs
    {
        get => _savedTo;
        set { _savedTo = value; if (value == null) _edits++; }
    }
    private string? _savedTo;
    /// <summary>Counts the changes, so that one made while the mod is saved isn't taken as saved.</summary>
    private int _edits;
    /// <summary>A vehicle is being opened, or a mod saved or installed: nothing is changed meanwhile.</summary>
    private bool Held => _busy || _working;
    /// <summary>What was asked to be opened waits for that.</summary>
    private bool _openLater;
    /// <summary>The mod's folder this car was saved to or opened from, also after it was changed since.</summary>
    private string? _folder;
    /// <summary>The name the mod was given here; another one in the box is the user's.</summary>
    private string _givenName = "";
    /// <summary>The count of changes when a saved mod was opened; -1 for a car that never was saved.</summary>
    private int _openedAt = -1;
    /// <summary>Hears what is done while another page has the car saved.</summary>
    private Action<string>? _hears;
    /// <summary>The engine sound of the converted car, when it isn't the game car's.</summary>
    private EngineSound? _engine;
    private static EngineSound? _pendingEngine;
    private string? _engineSaid;   // whose sound changed with it
    private List<string> _notes = new();   // what the last save could not do

    public PartsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        PartList.ItemsSource = _rows;
        FillGroups();

        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += () => { if (!ClickBehind()) FrameSelected(); };
        _orbit.Changed += UpdateGizmo;
        _orbit.Hovered += p => _gizmo.Hover(p, _orbit);
        _orbit.Clicked += Viewport_Clicked;
        _orbit.Grab = BeginDrag;
        _orbit.Dragged = Drag;
        _orbit.Dropped = EndDrag;
        InputSurface.PointerPressed += (_, _) => Focus(FocusState.Programmatic);
        SetMode(GizmoMode.Move);

        EditMod.Open[typeof(PartsPage)] = () => HasEdits && SavedAs == null && _openedAt != _edits ? _vehicle?.Title ?? "Part Editor" : null;
        EditMod.SaveCar = SaveOpenAsync;
        EditMod.HoldCarWheels = HoldWheels;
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
    public static void Open(VehicleInfo vehicle, SplitCar car, string name, string? addOn = null, EngineSound? engine = null, bool? mods = null)
    {
        _pending = vehicle;
        _pendingMods = mods;
        _pendingEngine = engine;
        _pendingPaint = null;
        _pendingCar = (car, name);
        _pendingAddOn = addOn;
        _pendingProject = null;
        ShellPage.Current.Navigate(typeof(PartsPage));
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e.Parameter is Wheels) await ShowViewAsync(WheelsItem);
        if (IsLoaded) await OpenPendingAsync();
        if (!OnWheels) await ShowWheelsAsync();   // they may have been changed elsewhere
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        TellFitted();   // what is on may have been edited since it was put on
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
        if (Held)
        {
            _openLater = _pending != null || _pendingProject != null;
            return;
        }
        if (_pendingProject is { } folder)
        {
            _pendingProject = null;
            if (CheckGame() && await MayLeaveAsync()) await OpenProjectAsync(folder);
            return;
        }
        if (_pending == null && _project == null && !_busy && ConvertedCars.Vehicle is { } shown && App.Settings.GameFolderValid
            && (await Vehicles.AllAsync()).FirstOrDefault(v => v.Name == shown && v.Models.Count > 0) is { } last && _pending == null && _project == null && !_busy)
        {
            // nothing is open here: the vehicle the other tools have open
            if (ConvertedCars.Shown(shown, await ConvertedCars.OfAsync(last)) is { } saved) await OpenProjectAsync(saved.Folder);
            else await OpenAsync(last, null);
            return;
        }
        if (_pending is not { } vehicle) return;
        var car = _pendingCar;
        if (car != null && !await MayLeaveAsync())
        {
            // a conversion takes long: it isn't lost for that
            Result(InfoBarSeverity.Informational, "The converted car waits", "It opens when you save this vehicle or come back to this page.");
            return;
        }
        if (_pending != vehicle || _pendingCar != car) return;
        _pending = null;
        _pendingCar = null;
        if (car == null && _vehicle?.Name == vehicle.Name && HasEdits) return;   // its edits are still here
        var addOn = _pendingAddOn;
        _pendingAddOn = null;
        if (car == null && !await MayLeaveAsync() || !await OpenAsync(vehicle, _pendingPaint, more: car != null) || car == null) return;
        await PutCarAsync(car.Value.Car, _pendingMods);
        if (_project != null) (_project.SeatsDown, _project.DriverAhead) = (car.Value.Car.SeatsDown, car.Value.Car.DriverAhead);
        ConvertedCars.Unsaved = vehicle.Name;
        NameBox.Text = _givenName = car.Value.Name;
        SetAddOn(addOn);
        // a converted car comes out clean: the game car's rust and odd panels are its own, not the new body's
        CleanCheck.IsChecked = true;
        _engine = _pendingEngine;
        _pendingEngine = null;
        var wheels = await FitWheelsAsync(vehicle, car.Value.Car.Stance);
        var rims = await PutRimsAsync(vehicle, car.Value.Car.OwnWheel);
        if (rims && car.Value.Car.OwnTyre) await PutTyreAsync(vehicle, car.Value.Car.OwnWheel!);
        if (OnWheels) await ShowViewAsync(); else await ShowWheelsAsync();
        // the tabs say it in full
        var tabs = new[] { _upgradeNote == null ? null : "Upgrades", _lampNote == null ? null : "Lights and places" }.OfType<string>().ToList();
        if (car.Value.Car.Stance == null) await CheckedAsync(InfoBarSeverity.Warning, "Converted", "The model's wheels were not found: check that the arches are over the wheels.");
        else if (car.Value.Car.Warning is { } warning) await CheckedAsync(InfoBarSeverity.Warning, "Converted", warning);
        else if (tabs.Count > 0) await CheckedAsync(InfoBarSeverity.Informational, "Converted", $"See what came with the car on the {PartNames.List(tabs)} tab{(tabs.Count > 1 ? "s" : "")}.");
        else if (await CheckAsync() != null || wheels || rims) await CheckedAsync(InfoBarSeverity.Informational, "Converted", rims ? "It has its own rims: the Wheels tab changes them." : wheels ? "The wheels were set to fill its arches: the Wheels tab changes them." : "");
    }

    /// <summary>Sets the vehicle's wheels to stand where a converted car's stood, as far as the game's own options go. The body isn't stretched to
    /// meet them.</summary>
    private static async Task<bool> FitWheelsAsync(VehicleInfo vehicle, List<WheelStance>? stance)
    {
        if (stance == null) return false;
        try
        {
            var wheels = await CarWheels.LiveAsync();
            wheels.Set(vehicle.Name, wheels.Fitted(vehicle.Name, stance));
            return wheels.IsChanged(vehicle.Name);
        }
        catch (Exception ex)
        {
            // the car is right without
            App.Log($"parts: the wheels of the converted car: {ex.Message}");
            return false;
        }
    }

    /// <summary>See <see cref="EditMod.HoldCarWheels"/>. While the car is being saved its wheels go with it.</summary>
    private Func<Task>? HoldWheels()
    {
        if (_working || _folder != null || _project is not { IsConverted: true } || _vehicle is not { } vehicle || CarWheels.Live is not { } live || live.Carry(vehicle.Name) is not { } held) return null;
        live.Forget(vehicle.Name);
        return async () =>
        {
            try
            {
                if (!(await CarWheels.LiveAsync()).Take(held)) App.Log($"parts: the wheels of {vehicle.Name}: \"{EditMod.Name}\" has other rims in their place");
            }
            catch (Exception ex) { App.Log($"parts: the wheels of {vehicle.Name}: {ex.Message}"); }
        };
    }

    /// <summary>Puts a converted car's own rims on, in the place of a rim that no vehicle of the game wears; without one left the car keeps the
    /// game car's.</summary>
    private async Task<bool> PutRimsAsync(VehicleInfo vehicle, string? wheel)
    {
        if (wheel == null) return false;
        SetBusy("Putting its own rims on…");
        try
        {
            var wheels = await CarWheels.LiveAsync();
            var catalog = wheels.Catalog;
            var like = catalog.ModelParts.GetValueOrDefault(wheels.RimOf(vehicle.Name) ?? 0) ?? catalog.Models.First(m => !m.Tyre && m.Family == "car");
            // the same car converted again: its rim goes into its own place
            var before = wheels.Imported.FirstOrDefault(i => !i.Tyre && i.From == Path.GetFileName(wheel))?.Model;
            var now = before == null ? null : catalog.Fitting(like).FirstOrDefault(m => m.Model == before);
            bool again = now != null;
            var slot = now ?? wheels.FreeSlot(like);
            if (slot == null || !again && wheels.VehiclesWith(slot.Model).Any(v => v != Vehicles.Joaat(vehicle.Name)))
            {
                App.Log("parts: the converted car's own rims: no rim of the game is free");
                return false;
            }
            var (_, _, colours) = await wheels.ImportAsync(wheel, slot, false, t => BusyText.Text = t, Path.Combine(App.Settings.WorkFolder, "parts", "rims", vehicle.Name));
            var look = wheels.LookOf(vehicle.Name) with { Rim = slot.Part };
            for (int l = 0; l < colours.Length; l++)
                if (colours[l] is { } colour && catalog.Near(l, colour) is { } near)
                    look = look.WithPaint(l, near.Part, (wheels.FinishOf(vehicle.Name, l) ?? catalog.Finishes[0]).Parts[l]);
            wheels.Set(vehicle.Name, look);
            return true;
        }
        catch (Exception ex)
        {
            // the car is right without
            App.Log($"parts: the rims of the converted car: {ex.Message}");
            return false;
        }
        finally
        {
            SetBusy(null);
        }
    }

    /// <summary>Puts a converted car's own tyre on, in the place of the one the fewest vehicles of the game have: there is none that no
    /// vehicle has, so those get it too.</summary>
    private async Task PutTyreAsync(VehicleInfo vehicle, string wheel)
    {
        SetBusy("Putting its own tyres on…");
        try
        {
            var wheels = await CarWheels.LiveAsync();
            var catalog = wheels.Catalog;
            var like = catalog.ModelParts.GetValueOrDefault(wheels.TyreOf(vehicle.Name) ?? 0) ?? catalog.Models.First(m => m.Tyre && m.Family == "car");
            // the same car converted again: its tyre goes into its own place
            var before = wheels.Imported.FirstOrDefault(i => i.Tyre && i.From == Path.GetFileName(wheel))?.Model;
            var slot = catalog.Fitting(like).FirstOrDefault(m => m.Model == before) ?? wheels.FreeSlot(like);
            if (slot == null)
            {
                App.Log("parts: the converted car's own tyre: no tyre of the game can be replaced");
                return;
            }
            await wheels.ImportAsync(wheel, slot, false, t => BusyText.Text = t, Path.Combine(App.Settings.WorkFolder, "parts", "tyres", vehicle.Name));
            wheels.Set(vehicle.Name, wheels.LookOf(vehicle.Name) with { Tyre = slot.Part });
            App.Log($"parts: the converted car's own tyre is {slot.Model}, which {wheels.VehiclesWith(slot.Model).Count(v => v != Vehicles.Joaat(vehicle.Name))} other vehicles have");
        }
        catch (Exception ex)
        {
            // the car is right without
            App.Log($"parts: the tyre of the converted car: {ex.Message}");
        }
        finally
        {
            SetBusy(null);
        }
    }

    /// <summary>Puts a converted car on: the vehicle keeps its wheels and what holds them.</summary>
    /// <param name="mods">the parts a mod changed are on the car, not among the upgrades; null: if they can't all be upgrades</param>
    private async Task PutCarAsync(SplitCar converted, bool? mods = null)
    {
        SetBusy("Putting the car on…");
        try
        {
            var project = _project!;
            var car = converted.Parts;
            string? Like(params string[] pieces) => pieces.Select(n => project.Parts.Where(p => p.IsStock && p.OnCar && p.Bone.StartsWith(n)).MinBy(p => p.Bone.Length)?.Bone).FirstOrDefault(n => n != null);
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
                GaugesFinish => GaugesFinish,
                "glass" => Like(Window(on), "windscreen", "window"),
                _ when finish.StartsWith(LampFinish) => finish,
                _ => PartFinishes.Named(finish).Value
            } ?? PartFinishes.Named("plastic").Value;
            var assigned = Assign(converted, mods ?? (bool?)converted.Told?["shell"] == true, (part, seat) =>
            {
                // a lamp's glass is called after the lamp it lights up with
                bool lamp = part.Finish.StartsWith(LampFinish) && part.On != null;
                var tint = car.Count(p => p.On == part.On && p.Upgrade == part.Upgrade && p.Finish.StartsWith(LampFinish)) > 1 ? $" ({part.Finish[LampFinish.Length..]})" : "";
                var source = new PartSource { From = part.File, Label = lamp ? PartNames.Friendly(part.On!) + tint : CarOptions.NameOf(part) };
                return new PartState { Bone = seat, Label = source.Label, Source = source, Finish = Look(part.Finish, part.On), Whole = true };
            });
            // what isn't on the car is read when it is fitted
            if ((await ShapesAsync(assigned.Select(a => a.Part).Where(p => p.OnCar))).FirstOrDefault().Wrong is { } bad) System.Runtime.ExceptionServices.ExceptionDispatchInfo.Throw(bad);
            project.Forza = converted.Told?.DeepClone();
            project.Cabin = converted.Cabin;
            var added = assigned.Select(a => a.Part).ToList();
            // the suspension stays; the struts of what goes, the game car's hood, trunk and wing, go too
            project.PutCar(added, p => PartNames.Group(p.Bone) == PartNames.Mechanical && !p.Bone.StartsWith("deform") && !p.Bone.Contains("liner") && !IsBodyStrut(p.Bone),
                await LightsForAsync(added.Where(p => p.OnCar).ToList(), converted.Lights));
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

    private Services.Render.RenderSwitch? _render;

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
        _render = new(ViewportHost, _viewport, _orbit);
        PutGrid();
        Sync();
    }

    private static SDX.Vector3 Sharp(Vector3 v) => new(v.X, v.Y, v.Z);

    /// <summary>The grid goes under the wheels, or under the lowest part of a vehicle without any.</summary>
    private void PutGrid()
    {
        if (_grid == null || _view == null) return;
        var wheels = _drawn.Where(d => d.Key < 0).Select(d => new SDX.BoundingBox(Sharp(d.Value.Shape.Min), Sharp(d.Value.Shape.Max))).ToList();
        _grid.HxTransform3D = wheels.Count > 0 ? SceneViewport.Under(wheels) : SDX.Matrix.Translation(0, _view.Bounds.Minimum.Y, 0);
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _grid = null;
        ForgetNight();
        _render?.Dispose();
        _render = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
        _materials.Clear();
        _beams.Clear();
        _platesShown.Clear();
        foreach (var d in _drawn.Values) d.Skin = "";
    }

    private void SetBusy(string? text)
    {
        _busy = text != null;
        Busy.IsActive = _busy;
        BusyText.Text = text ?? "";
        EmptyPanel.Visibility = !_busy && _project == null ? Visibility.Visible : Visibility.Collapsed;
        UpdateButtons();
        OpenWaiting();
    }

    private void OpenWaiting()
    {
        if (!_openLater || Held) return;
        _openLater = false;
        DispatcherQueue.TryEnqueue(async () => await OpenPendingAsync());
    }

    // ---------- opening ----------

    /// <summary>Whether there is anything to save: changes to the vehicle, or a name as a car of its own.</summary>
    private bool HasEdits => _project is { } p && (p.HasChanges || AddOnName != null);

    private async Task<bool> MayLeaveAsync() =>
        !HasEdits || SavedAs != null ||
        await App.ConfirmAsync("Discard the changes?", $"The changes to {_vehicle?.Title} are not saved.", "Discard");

    private async void OpenVehicle_Click(object sender, RoutedEventArgs e)
    {
        if (Held || !CheckGame()) return;
        var dialog = new PartPickerDialog(withPart: false);
        if (await dialog.PickAsync() && dialog.Vehicle is { } v && await MayLeaveAsync()) await OpenAsync(v, null);
    }

    // ---- the Wheels tab: the Wheel Editor, on the vehicle open here ----

    /// <summary>The Wheel Editor of the Wheels tab, once it has been shown.</summary>
    internal WheelEditorPage? WheelPage => WheelFrame.Content as WheelEditorPage;

    private bool OnWheels => ViewBar.SelectedItem == WheelsItem;

    private async void ViewBar_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args) => await ShowViewAsync();

    /// <summary>
    /// The car as it stands here, for the Wheels tab: a converted car's body, moved, added and hidden parts, upgrades and all, not the game's own vehicle again.
    /// </summary>
    private WheelCar? CarForWheels()
    {
        if (_project is not { } project || _vehicle is not { } vehicle) return null;
        var shown = project.Parts.Where(p => !p.Light && InView(p) && ShapeOf(p) != null).ToList();
        return new WheelCar(vehicle.Name, (project.Parts, _paint, shown.Count, string.Join("\n", _worn.Values)), () =>
        {
            var body = new GroupModel3D();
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

    internal Task ShowWheelsTabAsync() => ShowViewAsync(WheelsItem);

    /// <summary>Shows the parts, the lamps or the wheels; the wheels of the car open here, else the Wheel Editor's list.</summary>
    private async Task ShowViewAsync(SelectorBarItem? tab = null)
    {
        if (tab != null && ViewBar.SelectedItem != tab)
        {
            // the bar's own SelectionChanged comes back here
            ViewBar.SelectedItem = tab;
            return;
        }
        bool on = OnWheels;
        PartsView.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        WheelFrame.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        foreach (var b in new FrameworkElement[] { AddButton, UndoButton, RedoButton, PartsSeparator, ResetAllButton }) b.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        if (!on)
        {
            if (OnLights || OnPlates || OnAnims) AddButton.Visibility = Visibility.Collapsed;
            await Task.WhenAll(ShowTabAsync(), ShowWheelsAsync());
            return;
        }
        // one Wheel Editor for the whole app: it registers its saving once, by its type
        if (WheelPage == null) WheelFrame.Navigate(typeof(WheelEditorPage));
        await OpenCarsModAsync();
        await WheelPage!.FollowAsync(CarForWheels());
    }

    /// <summary>The wheels of a converted car that was saved go into its own mod, as its livery does. Those it was shown with until
    /// now, changed in the mod that was open, go along.</summary>
    private async Task OpenCarsModAsync()
    {
        if (_folder is not { } folder || _vehicle is not { } vehicle || CarWheels.SameFolder(folder, EditMod.Folder) || SavedPartsMods.Read(folder) is not { Converted: true } car) return;
        try
        {
            if (await CarWheels.ModOfAsync(vehicle.Name, car) is { } from && from == CarWheels.Live)
            {
                var changes = VehicleChanges.Open(folder);
                await from.CopyToAsync(folder, changes, vehicle.Name);
                await changes.SaveAsync();
                from.Forget(vehicle.Name);
            }
            await WheelPage!.OpenModAsync(car.Name);
        }
        catch (Exception ex)
        {
            App.Log($"parts: wheels of {folder}: {ex}");
            await App.ShowMessageAsync("The car's mod could not be opened", $"Its wheels are saved into \"{EditMod.Name}\" for now.\n{ex.Message}");
        }
    }

    /// <summary>The changed wheels the view shows (<see cref="ShownWheels.Key"/>), or null for the game's.</summary>
    private string? _wheelsShown;
    private int _wheelRound;

    /// <summary>Shows the car with its wheels as they were changed on the Wheels tab.</summary>
    private async Task ShowWheelsAsync()
    {
        if (_vehicle is not { } vehicle || _scene is not { } scene) return;
        int round = ++_wheelRound;
        bool Old() => round != _wheelRound || _scene != scene;
        try
        {
            var wheels = await CarWheels.OfAsync(vehicle, _folder == null ? null : SavedPartsMods.Read(_folder));
            if (Old() || wheels?.Key == _wheelsShown) return;
            var view = wheels == null ? null : await CarWheels.SceneAsync(vehicle, wheels);
            if (Old()) return;
            var shapes = view == null
                ? scene.Pieces.Where(p => p.Wheel).Select(p => _shapes.GetValueOrDefault(StockKey(p.Name)))
                : view.Meshes.GroupBy(m => m.Piece).Select(g => MakeShape(view, g));
            foreach (var id in _drawn.Keys.Where(id => id < 0).ToList())
            {
                foreach (var v in _drawn[id].Views) _viewport?.Items.Remove(v);
                _drawn.Remove(id);
            }
            foreach (var s in shapes.OfType<Shape>().ToList()) Draw(-1 - _drawn.Count, s);
            _wheelsShown = wheels?.Key;
            PutGrid();
            Sync();
        }
        catch (Exception ex) { App.Log($"parts: wheels of {vehicle.Name}: {ex}"); }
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
            var view = await Task.Run(() => CarSurface.InColours(SceneBuilder.Build(GltfDocument.Load(scene.Glb))));
            var options = await OptionsOfAsync(vehicle, scene);

            foreach (var d in _drawn.Values)
                foreach (var v in d.Views) _viewport?.Items.Remove(v);
            foreach (var d in _platesShown.Values)
                foreach (var v in d.Views) _viewport?.Items.Remove(v);
            ForgetPlates();
            _drawn.Clear();
            _shapes.Clear();
            _picks.Clear();
            _loose.Clear();
            _materials.Clear();
            _selection.Clear();

            _vehicle = vehicle;
            _scene = scene;
            _view = view;
            ShutAll();
            _paint = paint;
            (_options, _boneNames) = (options, null);
            foreach (var p in scene.Pieces)
                if (MakeShape(view, view.Meshes.Where(m => m.Piece == p.Name)) is { } shape) _shapes[StockKey(p.Name)] = shape;
            _project = new PartProject(vehicle.Name, vehicle.Models, scene.Pieces.Where(p => !p.Wheel).Select(p => p.Name), scene.Lights, options);
            SavedAs = _folder = null;
            _openedAt = -1;
            ConvertedCars.Vehicle = vehicle.Name;
            ConvertedCars.Unsaved = null;
            CarText.Text = vehicle.Title;
            ForgetLamps();
            ForgetUpgrades();
            FillGroups();
            NameBox.Text = _givenName = $"{vehicle.Name}-parts";
            SetAddOn(null);
            CleanCheck.IsChecked = false;
            ShowPaint();
            _engine = null;
            ResultBar.IsOpen = false;
            FillBones();

            // the wheels are other models in the game: shown, not edited
            foreach (var w in scene.Pieces.Where(p => p.Wheel)) Draw(-1 - _drawn.Count, _shapes[StockKey(w.Name)]);
            _wheelsShown = null;
            PutGrid();
            FillRows();
            Sync();
            _orbit.Frame(view.Bounds);
            if (!more)
            {
                WearAgain();
                Sync();
            }
            if (OnWheels && !more) await ShowViewAsync();
            else if (!more) _ = ShowWheelsAsync();
            if (OnLights) _ = LoadLampsAsync();
            if (OnPlates) _ = LoadPlatesAsync();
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
            if (!more) ReadFitted();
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
    /// <summary>Reads the models of parts, a few at once. Tells which could not be read.</summary>
    private async Task<List<(PartState Part, Exception Wrong)>> ShapesAsync(IEnumerable<PartState> parts)
    {
        var all = parts.ToList();
        var project = _project;
        var wrong = new List<(PartState Part, Exception Wrong)>();
        using var gate = new SemaphoreSlim(4);
        async Task Read(IEnumerable<PartState> some)
        {
            await gate.WaitAsync();
            try
            {
                foreach (var p in some)
                {
                    if (_project != project) return;
                    try
                    {
                        if (p.IsStock) await ReadShapeAsync(p);
                        else await ShapeAsync(p.Source!);
                    }
                    catch (Exception ex) { wrong.Add((p, ex)); }
                }
            }
            finally { gate.Release(); }
        }
        // those of one file one after the other: they come out of the same
        await Task.WhenAll(all.GroupBy(p => p.IsStock ? "\n" + p.Bone : p.Source!.From).ToList().Select(Read));
        return wrong.OrderBy(w => all.IndexOf(w.Part)).ToList();
    }

    private async Task<Shape> ShapeAsync(PartSource s)
    {
        if (_shapes.TryGetValue(KeyOf(s), out var known)) return known;
        string glb;
        if (!s.FromGame) glb = await Vehicles.FilePartAsync(s.From);
        else if (s.Pieces.Count == 0) glb = await InCarsPaintAsync(s.From);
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

    private Shape? ShapeOf(PartState p) => p.Light ? SymbolOf(p) : _shapes.GetValueOrDefault(p.IsStock ? StockKey(p.Bone) : KeyOf(p.Source!));

    /// <summary>The lamps are in the view on their own tab; of the tuning options those that are fitted, in place of what they hide.</summary>
    private bool InView(PartState p) => !p.Hidden && (p.Light ? OnLights && (!_night || _selection.Contains(p.Id) || IsPlate(p)) : p.Option != null ? _fitted.Contains(p.Option) : !_covered.Contains(p.Bone) && !(p.Unit != null && _replaced.Contains(p.Unit)));

    /// <summary>A part's centre before its pose.</summary>
    private Vector3 Pivot(PartState p) => p.Light ? p.Fit.Translation : ShapeOf(p) is { } s ? Vector3.Transform((s.Min + s.Max) / 2, p.Fit) : Vector3.Zero;

    private Matrix4x4 Place(PartState p) => (p.Light ? WayOf(p) * p.Fit : p.Fit) * p.Pose.Matrix(Pivot(p));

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
        if (p.Finish == GaugesFinish) return new SDX.Color4(0.02f, 0.02f, 0.022f, 1);
        var finish = p.Option != null && p.Finish is null or LiveryFinish ? PaintFinish : p.Finish ?? p.Replaces.FirstOrDefault() ?? p.Bone;
        if (LampFinishes.FirstOrDefault(f => f.Ids[0] == finish) is { } lamp) return lamp.Colour;
        if (finish == PaintFinish && _project?.Colour is { } colour)
        {
            var (r, g, b) = VehiclePaint.Bytes(colour);
            return new SDX.Color4(r / 255f, g / 255f, b / 255f, 1);
        }
        if (finish.StartsWith('#') && finish != PaintFinish)
            return PartFinishes.Of(finish) is { } known ? Rgb(known.Colour) : new SDX.Color4(0.09f, 0.09f, 0.09f, 1);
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
        Dress();
        _tunes = _project.Tunes();
        _lampsOn.Clear();
        if (_night) _lampsOn.UnionWith(LitLamps().Select(l => l.Part.Bone));
        _selection.RemoveAll(id => _project[id] is not { } p || p.Option != null && !_fitted.Contains(p.Option) || OnAnims);
        KeepPieces();

        foreach (var p in _project.Parts)
        {
            if (ShapeOf(p) is not { } shape) continue;
            if (_drawn.TryGetValue(p.Id, out var d) && d.Shape != shape)
            {
                // cut, or whole again
                foreach (var v in d.Views) _viewport?.Items.Remove(v);
                d = null;
            }
            d ??= Draw(p.Id, shape);
            var place = Place(p) * OpenOf(p);
            bool selected = _selection.Contains(p.Id);
            var colour = _night && IsPlate(p) ? PlateAtNight(p) : p.Light ? ColourOf(p) : Plain(p);
            var face = LitFace(p);
            var skin = $"{selected} {colour} {face}";
            for (int i = 0; i < d.Views.Count; i++)
            {
                var view = d.Views[i];
                if (d.Place != place) view.HxTransform3D = X(place);
                view.Visibility = InView(p) ? Visibility.Visible : Visibility.Collapsed;
                if (d.Skin == skin) continue;
                if (face is { } shine)
                {
                    (view.IsTransparent, view.Material) = (false, new DiffuseMaterial { DiffuseColor = shine, EnableUnLit = true });
                    continue;
                }
                view.IsTransparent = colour == null ? shape.Meshes[i].Transparent : colour.Value.Alpha < 1;
                view.Material = p.Light ? Glow(colour!.Value, selected) : colour == null ? Material(shape.Scene, shape.Meshes[i].MaterialIndex, selected) : PlainMaterial(colour.Value, selected);
                if (p.Light) view.DepthBias = _night && IsPlate(p) ? 0 : -100_000;   // over the glass it is behind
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
        else foreach (var r in _rows) ShowRow(r, _project[r.Id]!);
        FillUpgrades();
        SyncBeams();
        _ = SyncNightAsync();
        SyncPlates();
        SyncRowSelection();
        ShowSelected();
        ShowPlatePanel();
        ShowAnimPanel();
        UpdateGizmo();
        UpdateButtons();
        if (_fitted.Count > 0) ReadFitted();
        TellPlates();
        ShowPieces();
    }

    private void UpdateGizmo()
    {
        var p = Primary;
        _gizmo.Update(p == null || p.Hidden || OnAnims || p.Light && _gizmo.Mode == GizmoMode.Size ? null : Pivot(p) + p.Pose.Move, _orbit);
    }

    private void UpdateButtons()
    {
        bool ready = !_busy && !_working && _project != null;
        AddButton.IsEnabled = ready && (!OnUpgrades || OptionOf(_upgrade) != null);
        UndoButton.IsEnabled = ready && _project!.CanUndo;
        RedoButton.IsEnabled = ready && _project!.CanRedo;
        ResetAllButton.IsEnabled = ready && (OnPlates ? !Look.IsStock : OnLights ? _project!.Parts.Any(p => p.Light ? p.IsEdited : p.Glow != null || p.FullLens)
            : OnUpgrades ? !_project!.IsConverted && _project.Parts.Any(p => p.Option != null && p.IsChanged) : _project!.IsChanged);
        SaveButton.IsEnabled = InstallButton.IsEnabled = ready && HasEdits && ModInstaller.IsValidName(NameBox.Text.Trim())
            && (AddOnName is not { } addOn || Vehicles.AddOnProblem(addOn, _project.Vehicle) == null);
        ModeBar.Visibility = _project != null && !OnPlates && !OnAnims ? Visibility.Visible : Visibility.Collapsed;
        HintText.Text = _project == null ? "" : OnPlates ? "Drag: look around  ·  Shift+drag: pan" : "Click: select  ·  Ctrl+click: select more  ·  Drag: look around  ·  Shift+drag: pan  ·  Ctrl while dragging an arrow: snap";
    }

    // ---------- list ----------

    private IEnumerable<PartState> Listed()
    {
        if (_project == null || OnUpgrades || OnPlates) return Array.Empty<PartState>();
        var text = SearchBox.Text.Trim();
        var group = GroupBox.SelectedItem as string ?? PartNames.Main;
        if (OnLights)
            return _project.Parts.Where(p => p.Light && (text.Length > 0 ? p.Label.Contains(text, StringComparison.OrdinalIgnoreCase) || p.Bone.Contains(text, StringComparison.OrdinalIgnoreCase)
                    : group == AllLamps || VehicleLamps.KindOf(p.Bone).Name == group))
                .OrderBy(p => Array.IndexOf(VehicleLamps.Kinds, VehicleLamps.KindOf(p.Bone)) is var i and >= 0 ? i : 99).ThenBy(p => p.Label, StringComparer.CurrentCultureIgnoreCase);
        return _project.Parts.Where(p => p.OnCar).Where(p =>
        {
            if (text.Length > 0) return p.Label.Contains(text, StringComparison.OrdinalIgnoreCase) || p.Bone.Contains(text, StringComparison.OrdinalIgnoreCase);
            if (group == PartNames.Changed) return p.IsChanged;
            if (!p.IsStock || group == PartNames.Everything) return true;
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
            var row = new PartRow { Light = p.Light, Id = p.Id, Bone = p.IsStock ? p.Bone : p.Source!.From, Label = p.Label };
            ShowRow(row, p);
            _rows.Add(row);
        }
        _syncing = false;
        SyncRowSelection();
    }

    private void ShowRow(PartRow row, PartState p)
    {
        static byte B(float v) => (byte)(Math.Clamp(v, 0, 1) * 255);
        row.Show(p, p.Light && ColourOf(p) is var c ? Windows.UI.Color.FromArgb(255, B(c.Red), B(c.Green), B(c.Blue)) : null);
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

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FillList();

    private void FillList()
    {
        if (OnPlates) FillPlates(); else if (OnUpgrades) FillUpgrades(); else FillRows();
    }

    private void GroupBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing) FillList();
    }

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
        Change(OtherSides(new[] { p }).Select(o => o.Other.Id).Append(id).ToList(), x => x with { Hidden = !p.Hidden });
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
        if (_project == null || Held || OnPlates) return;
        if (_pieces && ClickPiece(at, more)) return;
        if (OnLights)
        {
            int lamp = LampAt(at);
            if (lamp == 0) lamp = LampThrough(at);
            if (lamp != 0 || !more) Select(lamp, more);
            return;
        }
        if (OnUpgrades)
        {
            ClickUpgrade(at, more);
            return;
        }
        var ray = _orbit.Ray(at);
        var hit = _project.Parts.Where(p => !p.Light && InView(p) && ShapeOf(p) != null)
            .Select(p => (Part: p, Far: ShapeOf(p)!.Meshes.Min(m => Picking.Hit(ray, m.Geometry, Place(p)))))
            .Where(h => h.Far != null).OrderBy(h => h.Far).Select(h => h.Part).FirstOrDefault();
        if (hit?.Option != null)
        {
            if (more) return;
            Select(0);
            NothingText.Text = $"{NameOfWorn(KeyOf(hit)!)} is fitted to the car. Change it on the Upgrades tab.";
            return;
        }
        if (hit == null && more) return;
        Select(hit?.Id ?? 0, more);
    }

    /// <summary>The stock pieces that hang on <paramref name="p"/> (its window, mirror, glass...), all the way down.</summary>
    private List<int> Attached(PartState p)
    {
        if (IsPlate(p)) return PlateLights(p).ToList();
        if (!p.IsStock || !p.OnCar || _scene == null) return new();
        var on = _scene.Pieces.ToLookup(x => x.On, x => x.Name);
        var names = new HashSet<string>();
        var todo = new Stack<string>(new[] { p.Bone });
        while (todo.Count > 0)
            foreach (var child in on[todo.Pop()])
                if (names.Add(child)) todo.Push(child);
        // the new parts put on any of them too
        return _project!.Parts.Where(x => x.Light ? names.Contains(x.Bone) || x.Bone == p.Bone : x.IsStock ? names.Contains(x.Bone) && !x.Hidden : names.Contains(x.Bone) || x.Bone == p.Bone).Select(x => x.Id).ToList();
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
        if (_picks.Count > 0)
        {
            var picked = PickedBoxes().ToList();
            _orbit.GoTo(new SDX.BoundingBox(Sharp(picked.Select(b => b.Min).Aggregate(Vector3.Min)), Sharp(picked.Select(b => b.Max).Aggregate(Vector3.Max))));
            return;
        }
        if (_selection.Count == 0)
        {
            _orbit.Frame(_view!.Bounds);
            return;
        }
        var (min, max) = BoxOf(Selected);
        // a light's place is a small thing: the lamp around it is what to see
        if (Selected.Any(p => p.Light)) (min, max) = (min - new Vector3(0.35f), max + new Vector3(0.35f));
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
        bool pieces = _pieces;
        (_pieces, PiecesMode.IsChecked) = (false, false);
        if (pieces) Sync();
        UpdateGizmo();
    }

    private void Mode_Click(object sender, RoutedEventArgs e) =>
        SetMode(ReferenceEquals(sender, MoveMode) ? GizmoMode.Move : ReferenceEquals(sender, TurnMode) ? GizmoMode.Turn : ReferenceEquals(sender, SizeMode) ? GizmoMode.Size : GizmoMode.None);

    private bool BeginDrag(Vector2 at)
    {
        if (Primary is not { Hidden: false } p || Held || !_gizmo.Begin(at, _orbit, p.Pose)) return false;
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
        PartState Moved(PartState p)
        {
            var to = p.Id == lead.Id ? pose : from[p.Id].Pose.Follow(lead.Pose, pose, pivot, Pivot(p));
            return p with { Pose = p.Light ? to with { Size = Vector3.One } : to };
        }
        var across = OtherSides(from.Values).ToDictionary(o => o.Other.Id, o => MirroredPose(Moved(o.Of), o.Other));
        Change(from.Keys.Concat(across.Keys).ToList(), p => across.TryGetValue(p.Id, out var other) ? p with { Pose = other } : Moved(p), key);
    }

    /// <summary>Changes the selected part's pose, and the others' with it.</summary>
    private void EditPose(Func<PartPose, PartPose> edit, string key = "")
    {
        if (Primary is not { } p) return;
        SetPose(p, edit(p.Pose), Moved().Select(id => _project![id]!).ToDictionary(x => x.Id), key);
    }

    private void Change(IEnumerable<int> ids, Func<PartState, PartState> change, string key = "")
    {
        if (_project == null || Held) return;
        _project.Change(ids, change, key);
        Edited();
    }

    private void Edited()
    {
        SavedAs = null;
        ResultBar.IsOpen = false;
        Sync();
    }

    // ---------- the selected part's panel ----------

    private static readonly string PaintFinish = PartFinishes.Named("paint").Value;
    /// <summary>A converted car's livery: printed with its own picture (parts.rs <c>livery</c>).</summary>
    private const string LiveryFinish = "livery";

    /// <summary>Where a converted car's gauges are: the game draws the vehicle's own working dials there (backend parts/dials.rs).</summary>
    private const string GaugesFinish = "gauges";

    /// <summary>Lamp glass, which lights up with the lamp the part is attached to (parts.rs <c>lens_tint</c>).</summary>
    private const string LampFinish = "lamp:";

    /// <summary>A strut of the bodywork: a half of one that holds a hood or trunk lid up (<c>strut_female_*</c> on the lid, <c>strut_male_*</c> on the body)
    /// or a wing (<c>strut_01_male</c>: comet7, emerus, furia, thrax), and the brace over the engine (<c>strut_brace</c>: dominator9, vigero3).
    /// The suspension's are named otherwise.</summary>
    private static bool IsBodyStrut(string bone) => System.Text.RegularExpressions.Regex.IsMatch(bone, @"^strut_((\d+_)?(fe)?male|brace)", System.Text.RegularExpressions.RegexOptions.IgnoreCase);

    private static readonly Finish[] LampFinishes =
    {
        new("Lamp glass, clear", new[] { "lamp:clear" }, new SDX.Color4(0.75f, 0.8f, 0.85f, 0.35f)),
        new("Lamp glass, amber", new[] { "lamp:amber" }, new SDX.Color4(0.95f, 0.4f, 0.03f, 0.55f)),
        new("Lamp glass, red", new[] { "lamp:red" }, new SDX.Color4(0.65f, 0.02f, 0.02f, 0.55f))
    };

    private sealed record Finish(string Name, string[] Ids, SDX.Color4 Colour);

    private static SDX.Color4 Rgb(int c) => new((c >> 16 & 255) / 255f, (c >> 8 & 255) / 255f, (c & 255) / 255f, 1);

    private sealed record Choice(string Text, string? Value)
    {
        public override string ToString() => Text;
    }

    private void FillBones()
    {
        _syncing = true;
        BoneBox.ItemsSource = _project!.Parts.Where(p => p.IsStock && p.OnCar).OrderBy(p => p.Label).Select(p => new Choice(p.Label, p.Bone)).ToList();
        var finishes = new List<Choice> { new("Automatic", null) };
        finishes.AddRange(PartFinishes.All.Where(f => PartFinishes.Has(f, _scene!.Surfaces)).Select(f => new Choice(f.Name, f.Value)));
        // what a part has though the vehicle has nothing like it (it is plastic then)
        finishes.AddRange(_project!.Parts.Select(p => PartFinishes.Of(p.Finish)).OfType<PartFinish>().Distinct().Where(f => finishes.All(c => c.Value != f.Value)).Select(f => new Choice(f.Name, f.Value)).ToList());
        if (_scene!.Lights.Count > 0) finishes.AddRange(LampFinishes.Select(f => new Choice(f.Name, f.Ids[0])));
        finishes.AddRange(_project.Parts.Where(p => p.IsStock && p.OnCar && PartNames.Group(p.Bone) is "Bodywork" or "Exhaust and engine" or "Interior" && !p.Bone.Contains("glass"))
            .OrderBy(p => p.Label).Select(p => new Choice($"Like {char.ToLowerInvariant(p.Label[0])}{p.Label[1..]}", p.Bone)));
        // a converted car's livery parts: their own picture, only for parts that have one
        if (_project.Parts.Any(p => p.Finish == LiveryFinish)) finishes.Insert(1, new("The car's livery picture", LiveryFinish));
        if (_project.Parts.Any(p => p.Finish == GaugesFinish)) finishes.Add(new("Working gauges", GaugesFinish));
        FinishBox.ItemsSource = finishes;
        _syncing = false;
    }

    private void ShowSelected()
    {
        var p = Primary;
        var upgrade = OnUpgrades ? _upgrade : null;
        PartPanel.Visibility = p != null || upgrade != null ? Visibility.Visible : Visibility.Collapsed;
        NothingText.Visibility = p == null && upgrade == null && _project != null ? Visibility.Visible : Visibility.Collapsed;
        NothingText.Text = OnUpgrades ? _options.Count == 0 ? "The game has no tuning parts for this vehicle" : "Pick an upgrade on the left to see it on the car" + (_upgradeNote == null ? "" : $"\n\n{_upgradeNote}")
            : !OnLights ? "Click a part to edit it" : "Click a lamp, an exhaust or a license plate to edit it" + (_lampNote == null ? "" : $"\n\n{_lampNote}");
        UpgradePanel.Visibility = upgrade != null ? Visibility.Visible : Visibility.Collapsed;
        PosePanel.Visibility = p != null ? Visibility.Visible : Visibility.Collapsed;
        if (upgrade == null)
        {
            ShowPutInto(p != null && !OnLights && PartProject.IsExtra(p) ? o => PutExtraInto(p.Unit!, o) : null);
            ReplaceUpgrade.Visibility = Visibility.Collapsed;
            RemoveButton.IsEnabled = ResetButton.IsEnabled = true;
            ResetButton.Content = "Reset";
        }
        else ShowUpgrade(upgrade);
        if (p == null)
        {
            DuplicateButton.Visibility = OtherSideButton.Visibility = LampPick.Visibility = NewPartPanel.Visibility = Visibility.Collapsed;
            return;
        }
        _syncing = true;
        bool gone = Selected.All(x => x.Hidden);
        if (upgrade == null)
        {
            PartTitle.Text = _selection.Count > 1 ? $"{_selection.Count} {(!p.Light ? "parts" : Selected.Any(IsPlace) ? "places" : "lamps")}" : p.Label;
            var (min, max) = BoxOf(new[] { p });
            var size = (max - min) * 100;
            PartDetail.Text = _selection.Count > 1 ? string.Join(", ", Selected.Select(x => x.Label))
                : p.OnCar && !p.Hidden && _covered.Contains(p.Bone) ? $"Not drawn while {NameOfWorn(_worn.Values.First(k => HiddenFor(k).Contains(p.Bone)))} is fitted (Upgrades tab)"
                : $"{size.X:0.#} × {size.Y:0.#} × {size.Z:0.#} cm  ·  {ShapeOf(p)?.Triangles:N0} triangles";
        }
        else if (_selection.Count == 1 && In(upgrade).Count(x => !x.Hidden) > 1) PartDetail.Text = $"{p.Label}, one part of it. Click it in the list for all.";
        RemoveButton.Content = IsPlate(p) ? gone ? "Put back" : "Take off" : p.Light ? gone ? "Switch on" : "Switch off" : gone ? "Put back" : "Remove";
        if (p.Light && _selection.Count == 1)
        {
            var at = (Pivot(p) + p.Pose.Move) * 100;
            PartDetail.Text = $"{MathF.Abs(at.X):0.#} cm {(at.X < 0 ? "left" : "right")}, {MathF.Abs(at.Y):0.#} {(at.Y < 0 ? "down" : "up")}, {MathF.Abs(at.Z):0.#} to the {(at.Z < 0 ? "front" : "back")}";
        }
        bool light = Selected.Any(x => x.Light);
        foreach (var b in new UIElement[] { DuplicateButton, FlipButton, KeepShape, SX, SY, SZ, SizeText }) b.Visibility = light ? Visibility.Collapsed : Visibility.Visible;
        // the two are in one place
        if (upgrade == null) ReplaceButton.Visibility = PutIntoButton.Visibility == Visibility.Visible ? Visibility.Collapsed : DuplicateButton.Visibility;
        Grid.SetColumn(OtherSideButton, light ? 0 : 1);
        Grid.SetColumnSpan(OtherSideButton, light ? 2 : 1);
        OtherSideButton.Content = light ? "Mirror to other side" : "Copy to other side";
        OtherSideButton.Visibility = light && Selected.All(x => OtherLamp(x) == null) ? Visibility.Collapsed : Visibility.Visible;
        LampPick.Visibility = light ? Visibility.Visible : Visibility.Collapsed;
        if (p.Light) ShowLamp(p);

        var turn = p.Pose.Degrees;
        var values = new[] { p.Pose.Move.X * 100, p.Pose.Move.Y * 100, p.Pose.Move.Z * 100, turn.X, turn.Y, turn.Z, p.Pose.Size.X * 100, p.Pose.Size.Y * 100, p.Pose.Size.Z * 100 };
        for (int i = 0; i < 9; i++)
        {
            double v = Math.Round(values[i], i < 3 ? 2 : 1) + 0.0;   // no "-0"
            if (Fields[i].Value != v) Fields[i].Value = v;
        }
        int attached = Selected.SelectMany(Attached).Distinct().Count(id => !_selection.Contains(id));
        TakeAlong.Visibility = attached > 0 ? Visibility.Visible : Visibility.Collapsed;
        TakeAlong.Content = IsPlate(p) ? "Take its light along" : attached == 1 ? "Take the attached part along" : $"Take {attached} attached parts along";

        NewPartPanel.Visibility = p.IsStock || _selection.Count > 1 ? Visibility.Collapsed : Visibility.Visible;
        BoneBox.Visibility = p.OnCar ? Visibility.Visible : Visibility.Collapsed;
        if (!p.IsStock)
        {
            var finishes = (List<Choice>)FinishBox.ItemsSource;
            var finish = PartFinishes.Of(p.Finish)?.Value ?? p.Finish;
            FinishBox.SelectedItem = finishes.FirstOrDefault(c => c.Value == finish) ?? finishes[0];
            BoneBox.SelectedItem = ((List<Choice>)BoneBox.ItemsSource).FirstOrDefault(c => c.Value == p.Bone);
            ShowGlow(p);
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

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (OnLights) ChangeLamps(p => p.AsItWas());
        else if (OnUpgrades) ResetUpgrade();
        else Change(Moved(), p => p.AsItWas());
    }

    private void Remove_Click(object sender, RoutedEventArgs e) => RemoveSelected();

    private void RemoveSelected()
    {
        if (_picks.Count > 0)
        {
            _ = CutAsync(keep: false);
            return;
        }
        if (_project == null || Held || _selection.Count == 0) return;
        if (OnLights)
        {
            bool off = Selected.Any(p => !p.Hidden);
            ChangeLamps(p => p with { Hidden = off });
        }
        else if (Selected.All(p => p.Hidden)) Change(_selection.ToList(), p => p with { Hidden = false });
        else
        {
            _project.Remove(Moved());
            Edited();
        }
    }

    /// <summary>A part as an added one, so that it can be there twice.</summary>
    private PartState AsAdded(PartState p) => p.IsStock
        ? p.Option != null
            ? new PartState
            {
                Bone = p.Bone, Option = p.Option, Label = p.Label, Pose = p.Pose, Fit = p.Fit,
                Source = new PartSource { From = _options.SelectMany(o => o.Models).First(m => m.Name == p.Option).Entry, Label = p.Label, FromGame = true }
            }
            : new PartState { Bone = p.Bone, Label = p.Label, Pose = p.Pose, Source = new PartSource { From = _vehicle!.Models[0], Pieces = new[] { p.Bone }, Label = p.Label, FromGame = true } }
        : p with { Replaces = Array.Empty<string>() };

    private void Copy(Func<PartState, PartState> change)
    {
        if (_project == null || Held || _selection.Count == 0 || Selected.Any(p => p.Light)) return;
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
        Copy(p => p.Light ? p : p with { Label = p.Label + " copy", Pose = p.Pose with { Move = p.Pose.Move + new Vector3(0, 0.1f, 0) } });

    private void OtherSide_Click(object sender, RoutedEventArgs e)
    {
        if (Selected.Any(p => p.Light)) MirrorLights();
        else CopyToOtherSide();
    }

    /// <summary>Puts the lamps on the other side where the selected ones are, seen in a mirror.</summary>
    private void MirrorLights()
    {
        if (_project == null) return;
        var to = new Dictionary<int, PartState>();
        foreach (var p in Selected.Where(p => p.Light).ToList())
            if (OtherLamp(p) is { } other) to[other.Id] = other with { Pose = MirroredPose(p, other), Hidden = p.Hidden, Tune = p.Tune };
        Change(to.Keys.ToList(), p => to[p.Id]);
    }

    private void CopyToOtherSide() => Copy(p =>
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
        if (_project == null || Held) return;
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in new[] { ".glb", ".gltf", ".obj", ".zip" }) picker.FileTypeFilter.Add(t);
        if (await picker.AskFileAsync() is { } file) await AddFileAsync(file.Path, replace);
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
        await PutAsync(source, replace, (shape, old) => old is { } box && !(OnUpgrades && Fits(shape, box))
            ? PartFit.File(shape.Min, shape.Max, box.Min, box.Max)
            : old != null || IsInPlace(shape) ? Matrix4x4.Identity
            : PartFit.File(shape.Min, shape.Max, AboveRoof(0.5f).Min, AboveRoof(0.5f).Max));
    }

    /// <summary>Whether a model was made where it goes on the car: somewhere on it, and not around its own middle as most are.</summary>
    private bool IsInPlace(Shape shape)
    {
        var (car, room) = (_view!.Bounds, new Vector3(0.25f));
        var (min, max) = (new Vector3(car.Minimum.X, car.Minimum.Y, car.Minimum.Z) - room, new Vector3(car.Maximum.X, car.Maximum.Y, car.Maximum.Z) + room);
        return Vector3.Max(shape.Min, min) == shape.Min && Vector3.Min(shape.Max, max) == shape.Max && ((shape.Min + shape.Max) / 2).Length() > 0.4f;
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
        if (_project == null || Held) return;
        var dialog = new PartPickerDialog(withPart: true, replace ? OnUpgrades ? SlotWord() : Primary?.Bone : null, replace && !OnUpgrades ? null : _vehicle);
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
        if (at is { Place.Length: 16 }) place = PartProject.Matrix(at.Place);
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
        var option = OnUpgrades ? OptionOf(_upgrade) : null;
        if (OnUpgrades && option == null) return;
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
        if (option != null)
        {
            var box = await PlaceInAsync(option);
            if (_project != project) return;
            project.Fill(option, new[] { new PartState { Label = source.Label, Source = source, Fit = fit(shape, box) } }, beside: !replace);
            Picked(option.Slot, option.Key);
            return;
        }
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
        if (Held || _gizmo.Dragging) return;
        _project?.Undo();
        Edited();
    }

    private void Redo_Click(object sender, RoutedEventArgs e)
    {
        if (Held || _gizmo.Dragging) return;
        _project?.Redo();
        Edited();
    }

    private void ResetAll_Click(object sender, RoutedEventArgs e)
    {
        if (OnPlates) ChangePlate(_ => PlateLook.Stock); else if (OnLights) _project?.ResetLights(); else if (OnUpgrades) _project?.ResetOptions(); else _project?.ResetAll();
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
            case VirtualKey.S when !ctrl && !OnLights: SetMode(GizmoMode.Size); break;
            case VirtualKey.F when !ctrl: FrameSelected(); break;
            case VirtualKey.P when !ctrl: SetPieces(!_pieces); break;
            case VirtualKey.Escape: _picks.Clear(); Select(0); break;
            default: return;
        }
        e.Handled = true;
    }

    // ---------- the mod ----------

    /// <summary>The model name of the new car the mod makes (the vehicle staying as it is), or null when it changes the vehicle.</summary>
    private string? AddOnName => AddOnCheck.IsChecked == true ? AddOnBox.Text.Trim() : null;

    private void SetAddOn(string? name, string? title = null)
    {
        AddOnBox.Text = name ?? "";
        TitleBox.Text = title ?? "";
        AddOnCheck.IsChecked = name != null;
        _addOnShown = (AddOnName, TitleBox.Text.Trim());
        ShowAddOn();
    }

    private (string? Name, string Title) _addOnShown;

    private void Clean_Click(object sender, RoutedEventArgs e) => SavedAs = null;

    // ---------- the colour the game paints the car ----------

    private bool _paintFilling;

    private void Paint_Opening(object? sender, object e)
    {
        var (r, g, b) = _project?.Colour is { } own ? VehiclePaint.Bytes(own) : VehiclePaint.Screen(_paint ?? "808080");
        _paintFilling = true;
        PaintPicker.Color = Windows.UI.Color.FromArgb(255, r, g, b);
        (r, g, b) = VehiclePaint.Bytes(_project?.Shine ?? _project?.Colour ?? "808080");
        ShinePicker.Color = Windows.UI.Color.FromArgb(255, r, g, b);
        if (CoatBox.Items.Count == 0) foreach (var name in PaintCoat.All.Select(f => f.Name).Prepend("The game's")) CoatBox.Items.Add(name);
        CoatBox.SelectedIndex = Array.FindIndex(PaintCoat.All, f => f.Id == _project?.Coat) + 1;
        _paintFilling = false;
    }

    private void Coat_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_paintFilling && CoatBox.SelectedIndex >= 0) SetCoat(CoatBox.SelectedIndex == 0 ? null : PaintCoat.All[CoatBox.SelectedIndex - 1].Id);
    }

    /// <summary>What the paint of every one of these cars in the game is like, or as each has it.</summary>
    private void SetCoat(string? coat)
    {
        if (_project == null || _working) return;
        _project.Coat = coat;
        SavedAs = null;
        ShowPaint();
        UpdateButtons();
    }

    private void Paint_Changed(ColorPicker sender, ColorChangedEventArgs a)
    {
        if (!_paintFilling) SetPaint($"{a.NewColor.R:X2}{a.NewColor.G:X2}{a.NewColor.B:X2}");
    }

    private void Shine_Changed(ColorPicker sender, ColorChangedEventArgs a)
    {
        if (!_paintFilling) SetShine($"{a.NewColor.R:X2}{a.NewColor.G:X2}{a.NewColor.B:X2}");
    }

    private void ShineReset_Click(object sender, RoutedEventArgs e) => SetShine(null);

    private void SetShine(string? colour)
    {
        if (_project?.Colour == null || _working) return;
        _project.Shine = colour;
        SavedAs = null;
        ShowPaint();
        UpdateButtons();
    }

    private void PaintReset_Click(object sender, RoutedEventArgs e) => SetPaint(null);

    /// <summary>Every one of these cars in the game is of this colour (RRGGBB as on the screen), or of the game's.</summary>
    private void SetPaint(string? colour)
    {
        if (_project == null || _working) return;
        _paint = colour == null ? null : VehiclePaint.Linear(colour);
        _project.Colour = colour;
        if (colour == null) _project.Shine = null;
        SavedAs = null;
        ShowPaint();
        Sync();
        UpdateButtons();
    }

    private void ShowPaint()
    {
        var own = _project?.Colour;
        PaintResetButton.IsEnabled = ShinePicker.IsEnabled = own != null;
        ShineResetButton.IsEnabled = _project?.Shine != null;
        var (r, g, b) = VehiclePaint.Bytes(own ?? "000000");
        PaintSwatch.Background = own != null ? new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255, r, g, b)) : null;
        PaintText.Text = own != null ? $"Paint colour: #{own}" + (_project!.Shine is { } shine ? $", shine #{shine}" : "") : "Paint colour: the game's";
        if (PaintCoat.Of(_project?.Coat) is { } coat) PaintText.Text += $", {coat.Name.ToLowerInvariant()}";
    }

    private void AddOn_Changed(object sender, RoutedEventArgs e)
    {
        // the boxes tell late of what was put in when the mod was opened
        var now = (AddOnName, TitleBox.Text.Trim());
        if (now != _addOnShown) SavedAs = null;
        _addOnShown = now;
        ShowAddOn();
    }

    private void ShowAddOn()
    {
        bool on = AddOnCheck.IsChecked == true;
        AddOnBox.Visibility = AddOnText.Visibility = TitleBox.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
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
        if ((SavedAs ?? (_openedAt == _edits ? _folder : null)) is { } its && NameBox.Text.Trim() == Path.GetFileName(its)) return;
        SavedAs = null;
        UpdateButtons();
    }

    private void Result(InfoBarSeverity severity, string title, string message = "")
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.ActionButton = null;
        ResultBar.IsOpen = true;
    }

    private void Working(string? text)
    {
        _working = text != null;
        if (text != null) _hears?.Invoke(text);
        WorkBar.Visibility = WorkText.Visibility = _working ? Visibility.Visible : Visibility.Collapsed;
        WorkText.Text = text ?? "";
        UpdateButtons();
        if (_working) return;
        // a slider moved meanwhile goes back to what is
        if (_project != null) Sync();
        OpenWaiting();
    }

    private void Progress(string line)
    {
        EditMod.Leave(line.Trim());
        if (line.Trim().Length > 0) _hears?.Invoke(line.Trim());
        DispatcherQueue.TryEnqueue(() => { if (_working && line.Trim().Length > 0) WorkText.Text = line.Trim(); });
    }

    private async void Save_Click(object sender, RoutedEventArgs e)
    {
        if (await SaveAsync() is not { } folder) return;
        if (_notes.Count == 0) await CheckedAsync(InfoBarSeverity.Success, "Saved", _engineSaid == null ? folder : $"{folder}\n{_engineSaid}");
        else Result(InfoBarSeverity.Warning, "Saved, but something is missing", string.Join("\n", _notes));
    }

    private async void Install_Click(object sender, RoutedEventArgs e) => await InstallAsync();

    private async Task InstallAsync()
    {
        var expected = ModInstaller.FolderOf(NameBox.Text.Trim());
        // wheels changed on the Wheels tab since the car was saved go into the mod as well
        bool wheels = _project is { } shown && CarWheels.Live?.IsUnsaved(shown.Vehicle) == true;
        var folder = SavedAs == expected && !wheels && File.Exists(Path.Combine(expected, "vicerpf-mod.json")) ? expected : await SaveAsync();
        if (folder == null) return;
        // what is open in the other editors goes into the game as well, also when it is another mod's
        string? also = null;
        if (EditMod.EditorsOpen)
        {
            Working("Saving…");
            string? wrong;
            try { wrong = await EditMod.SaveAllAsync(); }
            catch (Exception ex)
            {
                App.Log($"parts: save the other editors: {ex}");
                wrong = ex.Message;
            }
            finally { Working(null); }
            if (wrong != null) { Result(InfoBarSeverity.Error, $"\"{EditMod.Name}\" was not saved", wrong); return; }
            if (!CarWheels.SameFolder(folder, EditMod.Folder) && EditMod.HasContent) also = EditMod.Folder;
        }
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

            using var hold = EditMod.Hold();
            var problem = also == null ? null : await ModInstaller.InstallAsync(also, InstallProgress);
            if ((problem ?? await ModInstaller.InstallAsync(folder, InstallProgress)) is { } wrong) Result(InfoBarSeverity.Error, ModInstaller.Failed(wrong), wrong);
            else await CheckedAsync(InfoBarSeverity.Success, "Installed", addOn != null ? $"Start the game and spawn {addOn}." : "Start the game and find the vehicle.");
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

    /// <summary>Saves the car for another page's "Install in game", when it isn't saved (<see cref="EditMod.SaveCar"/>).</summary>
    private async Task<(string? Folder, string? Wrong)> SaveOpenAsync(Action<string> say)
    {
        if (Held || _openLater) return (null, "The Part Editor is still working. Try again when it is done.");
        if (_project is not { } project || SavedAs != null || _openedAt == _edits || !HasEdits) return (null, null);
        var was = NameBox.Text;
        if (_folder == null && was.Trim() == _givenName)
        {
            var name = JoinsOpenMod(project.Vehicle) ? EditMod.Name : _givenName;
            // not over a car that was saved before under the name this one was given
            if (name != EditMod.Name)
                for (int i = 2; Directory.Exists(ModInstaller.FolderOf(name)); i++) name = $"{_givenName}-{i}";
            if (name != was)
            {
                NameBox.Text = name;
                await Task.Delay(50);   // the box tells late of what was put in
            }
        }
        _hears = say;
        ResultBar.IsOpen = false;
        try
        {
            if (await SaveAsync() is { } folder)
            {
                Result(_notes.Count == 0 ? InfoBarSeverity.Success : InfoBarSeverity.Warning, _notes.Count == 0 ? "Saved" : "Saved, but something is missing", _notes.Count == 0 ? folder : string.Join("\n", _notes));
                return (folder, null);
            }
            NameBox.Text = was;
            return (null, ResultBar.IsOpen ? ResultBar.Message : "Open it in the Part Editor and save it.");
        }
        finally { _hears = null; }
    }

    /// <summary>Whether a car that has no mod yet belongs in the one that is open: its wheels are there, and nothing but things of cars.</summary>
    private static bool JoinsOpenMod(string vehicle)
    {
        if (File.Exists(Path.Combine(EditMod.Folder, PartProject.FileName)) || CarWheels.Live is not { } live || !live.IsChanged(vehicle) || live.Looks.Keys.Any(k => k != vehicle)) return false;
        var files = EditMod.Files();
        // a name nobody chose says less than the car's own
        if (files.Count == 0) return !ModActions.Any(EditMod.Folder) && !EditMod.Name.StartsWith("my-mod", StringComparison.OrdinalIgnoreCase);
        return files.All(f => f.StartsWith("audio.rpf/", StringComparison.OrdinalIgnoreCase) || f.Contains("vehicle", StringComparison.OrdinalIgnoreCase) || f.Contains("/veh_", StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>Makes the mod's folder anew. Returns it, or null when that failed (and an old one was kept).</summary>
    private async Task<string?> SaveAsync()
    {
        var addOn = AddOnName;
        if (_project is not { } project || _working || !HasEdits) return null;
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
        // what other editors put into this mod stays: not what was another mod's, which is replaced
        bool again = false;
        if (Directory.Exists(folder) && Directory.EnumerateFileSystemEntries(folder).Any())
        {
            string? other = null;
            try { again = File.Exists(own) && PartProject.Read(own).Vehicle == project.Vehicle; }
            catch (Exception ex) { App.Log($"parts: {own}: {ex.Message}"); }
            // the mod that is open, without a car in it yet: the car joins what the other editors put there
            if (!again && !File.Exists(own) && CarWheels.SameFolder(folder, EditMod.Folder)) again = true;
            if (!again) other = "It holds another mod.";
            // the same vehicle, but another car made of it: that one isn't written over unasked
            else if (File.Exists(own) && (_folder == null || !CarWheels.SameFolder(folder, _folder))) (again, other) = (false, $"It holds another car made of the {_vehicle?.Title ?? project.Vehicle}.");
            if (other != null && !await App.ConfirmAsync("Replace the mod?", $"{folder}\n\n{other}", "Replace")) return null;
        }
        IDisposable hold;
        try { hold = EditMod.Hold(); }
        catch (ToolException ex)
        {
            Result(InfoBarSeverity.Error, "Not saved", ex.Message);
            return null;
        }
        Working("Building…");
        int edits = _edits;
        var build = Path.Combine(App.Settings.WorkFolder, "parts", "build", name);
        try
        {
            if (Directory.Exists(build)) Directory.Delete(build, true);
            Directory.CreateDirectory(build);
            // what the other editors have open of this mod stays as well
            bool open = CarWheels.SameFolder(folder, EditMod.Folder);
            if (again && open) await EditMod.SaveEditorsAsync();
            // a part that was moved turns about its middle
            if ((await ShapesAsync(project.Parts.Where(p => p.Option != null && !p.Hidden && !p.IsSpare && !p.Pose.IsNone))).FirstOrDefault().Wrong is { } bad)
                System.Runtime.ExceptionServices.ExceptionDispatchInfo.Throw(bad);
            project.Clean = CleanCheck.IsChecked == true;
            project.Title = addOn != null && TitleBox.Text.Trim() is { Length: > 0 } title ? title : null;
            var plan = project.Plan(Pivot, _vehicle!.Parts.Concat(_vehicle.Loose), _options);
            // a converted car's livery (its own pictures, from Forza) goes into a texture of its own
            if (project.Parts.Any(p => !p.IsStock && p.OnCar && !p.Hidden && p.Finish == LiveryFinish))
                plan["livery"] = await Liveries.ConvertedPlanAsync(folder, build);
            // what is only in the game's data, or a new car that is as the one it is made of, changes no model
            if (addOn != null || !project.IsChanged || project.Parts.Any(p => p.Tune != null || p.Plate != null || p.Hides != null)) plan["data"] = true;
            var said = EditMod.Said;
            EditMod.Said = line => Progress($"Building… {line}");
            Vehicles.PartsBuilt built;
            try
            {
                try { built = await Vehicles.BuildPartsAsync(plan, build); }
                catch (Exception ex) when (Vehicles.FailedPart(ex) != null)
                {
                    App.Log($"parts: save: {ex}");
                    if (!await App.ConfirmAsync("Save without this part?", Vehicles.FailedPart(ex)!, "Save without it")) throw;
                    plan["leaveOut"] = true;
                    built = await Vehicles.BuildPartsAsync(plan, build);
                }
            }
            finally { EditMod.Said = said; }
            var notes = built.Notes;
            notes.AddRange(project.Dark().Select(p => $"{p.Label} stays dark: {PartNames.Friendly(p.Glow!.Circuit)} is off"));
            if (addOn != null)
            {
                Working($"Making it a new car, {addOn}…");
                await Vehicles.MakeAddOnAsync(build, project.Vehicle, addOn, title: project.Title);
            }
            if (project.IsConverted) await Task.Run(() => VehicleLamps.PutOutOldPoints(build, addOn ?? project.Vehicle, project.Vehicle, built.Points));
            if (project.Plate?.Picture is { } platePicture) await Plates.PutPictureAsync(build, platePicture, again ? folder : null);
            await Task.Run(() => PartProject.OwnFiles(build));
            if (again && await Task.Run(() => PartProject.KeepOthers(folder, build)) > 0) await KeepLiveryAsync(project, build, addOn, notes);
            if (again && addOn != null) await Handling.KeepOwnAsync(folder, build, project.Vehicle, addOn);
            ModActions.WriteCar(build, addOn, project.Vehicle);
            // the wheels it is shown with are its own from now on
            var wheels = await CarWheels.ModOfAsync(project.Vehicle, again ? SavedPartsMods.Read(folder) : _folder is { } opened ? SavedPartsMods.Read(opened) : null);
            var changes = new VehicleChanges(build, project.Vehicle, addOn);
            if (wheels != null) await wheels.CopyToAsync(build, changes, project.Vehicle);
            await VehicleLamps.WriteAsync(build, changes, project.Vehicle, addOn ?? project.Vehicle, project.Tunes());
            await CarOptions.WriteAsync(changes, project.Vehicle, _options, project.HidesOf,
                project.Parts.Where(p => project.IsConverted && !p.IsStock && p.OnCar && !p.Hidden).Select(p => p.Bone).ToHashSet());
            await CarOptions.WriteFittedAsync(changes, project.Vehicle, project.AlwaysOn());
            await Plates.WriteAsync(build, changes, project.Vehicle, project.Plate, PlatePlaces().Any(p => p.Bone == "plate_r"), PlatePlaces().Any(p => p.Bone == "plate_f"));
            await VehiclePaint.WriteAsync(build, changes, project.Vehicle, project.Colour, project.Shine, project.Coat, project.Cabin);
            await changes.SaveAsync();
            _engineSaid = null;
            if (_engine != null || again)
            {
                if (_engine != null) Working("Making the engine's sound…");
                try { _engineSaid = await EngineSounds.PutAsync(again ? folder : null, folder, build, project.Vehicle, addOn, _engine); }
                catch (Exception ex)
                {
                    App.Log($"parts: engine sound: {ex}");
                    notes.Add($"The engine sound was left out: {ex.Message}");
                }
            }
            // the exhaust is heard from where the exhausts are now
            if (ExhaustPlace(project, SoundEdits.Places(build, EngineSounds.SoundsOf(build, project.Vehicle))) is { } exhaust)
                try { await SoundEdits.PlaceAsync(build, new(EngineSounds.SoundsOf(build, project.Vehicle), exhaust.X, exhaust.Y, exhaust.Z)); }
                catch (Exception ex)
                {
                    App.Log($"parts: the exhaust's sound: {ex}");
                    notes.Add($"The exhaust is heard from the middle of the car: {ex.Message}");
                }
            Working("Checking…");
            if (await ModInstaller.PackageAsync(build, name, Progress) is { } wrong)
            {
                App.Log($"parts: check: {wrong}");
                Result(InfoBarSeverity.Error, "The game would not take this", wrong);
                return null;
            }
            await Task.Run(() => project.Save(Path.Combine(build, PartProject.FileName), _paint, addOn, again ? folder : null));
            await ProjectFolder.ReplaceAsync(folder, false, stage => Task.Run(() => MoveFolder(build, stage)));
            App.Log($"parts: saved {project.Vehicle} to {folder}");
            if (wheels != null && !open) wheels.Forget(project.Vehicle);
            if (open && !again) await EditMod.ReloadEditorsAsync(null);
            ConvertedCars.Unsaved = null;
            ConvertedCars.Pick(project.Vehicle, folder);
            _notes = notes;
            foreach (var n in notes) App.Log($"parts: {n}");
            _folder = folder;
            _openedAt = -1;
            SavedAs = edits == _edits ? folder : null;
            TellFitted();
            _openLater |= _pendingCar != null;
            return folder;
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
                ? "Windows denied a write while saving. Check antivirus or Windows Controlled Folder Access and allow Vice City Studio to write to your mod projects folder.\n"
                : "";
            Result(InfoBarSeverity.Error, "Not saved", $"{blocked}{ex.Message}{path}\nBuild folder: {build}\nMod folder: {folder}");
            return null;
        }
        finally
        {
            hold.Dispose();
            Working(null);
        }
    }

    /// <summary>The middle of the exhausts that are on, in the model's space, in whole centimetres; null when the car's are as the game has them, and always were (<paramref name="placed"/>: the mod has its sound somewhere already).</summary>
    private Vector3? ExhaustPlace(PartProject project, bool placed)
    {
        var all = project.Parts.Where(p => p.Light && VehicleLamps.KindOf(p.Bone).Id == "exhaust").ToList();
        var on = all.Where(p => !p.Hidden).Select(p => Pivot(p) + p.Pose.Move).ToList();
        if (on.Count == 0 || !placed && !project.IsConverted && !all.Any(p => p.IsEdited)) return null;
        var at = on.Aggregate(Vector3.Zero, (a, b) => a + b) / on.Count;
        return new(MathF.Round(at.X, 2), MathF.Round(-at.Z, 2), MathF.Round(at.Y, 2));
    }

    /// <summary>Prints the car's livery from the Livery Editor on the models just built: the old ones it was on are gone.</summary>
    private async Task KeepLiveryAsync(PartProject project, string build, string? addOn, List<string> notes)
    {
        if (!File.Exists(LiveryProject.FileOf(build, project.Vehicle))) return;
        var livery = await LiveryProject.LoadAsync(build, project.Vehicle);
        if (livery.Built.Count == 0 || !livery.Layers.Any(l => l.Enabled)) return;
        Working("Printing the livery…");
        try
        {
            livery.Built = new();   // of the old models
            await Liveries.BuildAsync(_vehicle!, livery, build, new SavedPartsMod(build, project.Vehicle, true, DateTime.UtcNow, _paint, addOn));
        }
        catch (Exception ex)
        {
            App.Log($"parts: livery again: {ex}");
            notes.Add($"The livery could not be put on again: {ex.Message} Build it in the Livery Editor.");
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
        if (Held || _choosing || !CheckGame()) return;
        _choosing = true;
        try { await ChooseProjectAsync(); }
        finally { _choosing = false; }
    }

    /// <summary>The list of saved mods is being read or shown: Windows takes one dialog at a time.</summary>
    private bool _choosing;

    private async Task ChooseProjectAsync()
    {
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
            var (name, paint, parts, forza) = PartProject.Read(Path.Combine(folder, PartProject.FileName));
            var vehicle = (await Vehicles.AllAsync()).FirstOrDefault(v => v.Name == name) ?? throw new ToolException($"{name} is not in the game.");
            if (!await OpenAsync(vehicle, paint, more: true)) return;
            SetBusy("Opening the parts…");
            var lost = new List<string>();
            // what isn't on the car is read when it is fitted
            foreach (var p in parts.Where(p => p.Option != null && p.Source is { FromGame: false } s && !File.Exists(s.From))) lost.Add($"{p.Label}: {p.Source!.From} is gone.");
            foreach (var (p, ex) in await ShapesAsync(parts.Where(p => !p.IsStock && p.Option == null))) lost.Add($"{p.Label}: {ex.Message}");
            _project!.Forza = forza;
            int missing = _project.Restore(parts.Where(p => p.IsStock || (p.Option == null ? _shapes.ContainsKey(KeyOf(p.Source!)) : p.Source!.FromGame || File.Exists(p.Source.From))).ToArray());
            if (missing > 0) lost.Add($"{missing} of the vehicle's parts were not found.");
            NameBox.Text = Path.GetFileName(folder);
            SetAddOn(PartProject.AddOnOf(Path.Combine(folder, PartProject.FileName)), PartProject.TitleOf(Path.Combine(folder, PartProject.FileName)));
            CleanCheck.IsChecked = PartProject.CleanOf(Path.Combine(folder, PartProject.FileName));
            (_project!.Colour, _project.Shine, _project.Coat) = PartProject.ColourOf(Path.Combine(folder, PartProject.FileName));
            _project.Cabin = PartProject.CabinOf(Path.Combine(folder, PartProject.FileName));
            ShowPaint();
            if (_project != null) (_project.SeatsDown, _project.DriverAhead) = PartProject.SeatsOf(Path.Combine(folder, PartProject.FileName));
            _engine = EngineSounds.Of(folder);
            FillBones();
            Sync();
            SavedAs = lost.Count == 0 ? folder : null;
            _folder = folder;
            _openedAt = _edits;
            WearAgain();
            Sync();
            // the other vehicle tools show the car that is open here
            ConvertedCars.Pick(vehicle.Name, (await ConvertedCars.OfAsync(vehicle)).FirstOrDefault(c => Path.GetFullPath(c.Folder).Equals(Path.GetFullPath(folder), StringComparison.OrdinalIgnoreCase)));
            if (OnWheels) await ShowViewAsync(); else _ = ShowWheelsAsync();
            if (lost.Count > 0) await App.ShowMessageAsync("Some parts are missing", string.Join("\n", lost));
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not open the mod", ex.Message);
        }
        finally
        {
            SetBusy(null);
            ReadFitted();
        }
    }
}
