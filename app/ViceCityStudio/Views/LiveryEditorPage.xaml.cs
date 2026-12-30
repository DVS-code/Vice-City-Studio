using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>
/// A car's livery: pictures laid on its paint in five views (each side, above, in front, behind), built into the
/// edit mod as the car's own models with the livery printed on them (backend/src/livery.rs).
/// </summary>
public sealed partial class LiveryEditorPage : Page
{
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private readonly List<MeshGeometryModel3D> _meshes = new();
    private List<VehicleInfo> _vehicles = new();
    private VehicleInfo? _vehicle;
    /// <summary>The converted car the livery goes on (its mod is then the one edited), or null for the game's own.</summary>
    private SavedPartsMod? _car;
    /// <summary>The mod that was open before a converted car's own took its place here: gone back to for a car of the game's own.</summary>
    private (string Mod, string Car)? _before;
    private LiveryProject? _project;
    private bool _dirty, _filling;
    private CancellationTokenSource? _redraw;
    private Task _drawing = Task.CompletedTask;
    /// <summary>The painted surfaces with the livery on them, in the 3D view, and the livery's picture.</summary>
    private MeshGeometryModel3D? _skin;
    /// <summary>A converted car's own livery: shown until there is a picture, as the build puts the new livery in its place.</summary>
    private readonly List<MeshGeometryModel3D> _own = new();
    private string? _picture;
    private SDX.BoundingBox _bounds;
    private LineGeometryModel3D? _grid;

    public LiveryEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _orbit = new OrbitCamera(InputSurface);
        Mod.Bind(this, SaveAsync, ReloadAsync);
        ViewBox.ItemsSource = LiveryLayer.Views.Select(v => v.Title).ToList();
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
        ModelBox.Picked += async () =>
        {
            if (_vehicle is not { } vehicle) return;
            if (_dirty || _stickersDirty) await SaveAsync();
            await OpenVehicleAsync(vehicle);
        };
        UpdateButtons();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        await LoadAsync();
    }

    private async Task LoadAsync()
    {
        if (!App.Settings.GameFolderValid)
        {
            CarText.Text = "Set up the game first.";
            return;
        }
        try
        {
            _vehicles = (await Vehicles.AllAsync()).Where(v => v.IsCar && v.Models.Count > 0).ToList();
            FillVehicles();
            // the vehicle open in the other vehicle tools
            var wanted = _dirty ? null : _vehicles.FirstOrDefault(v => v.Name == ConvertedCars.Vehicle);
            if (wanted != null && wanted.Name != _vehicle?.Name)
            {
                if (VehicleList.Items.Contains(wanted)) { VehicleList.SelectedItem = wanted; VehicleList.ScrollIntoView(wanted); }
                if (_vehicle != wanted) await OpenVehicleAsync(wanted);
            }
            // the converted car was picked or saved anew elsewhere
            else if (!_dirty && _vehicle is { } open && ConvertedCars.Shown(open.Name, await ConvertedCars.OfAsync(open)) != _car) await OpenVehicleAsync(open);
            else if (_vehicle is { } same && (await CarLook.OfAsync(same, _car)).Key is var key && key != _lookShown)
            {
                _lookShown = key;
                if (LayoutMode.IsChecked != true) await ShowCarAsync();
                await DrawAsync();
            }
            // the 3D view was let go when the page was left
            else if (_vehicle != null && _viewport == null && LayoutMode.IsChecked != true)
            {
                await ShowCarAsync();
                if (ShowsStickers) await ShowStickersAsync();
            }
        }
        catch (Exception ex)
        {
            Mod.Show(InfoBarSeverity.Error, "Could not list the cars", ex.Message);
        }
    }

    private void FillVehicles()
    {
        var words = SearchBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        VehicleList.ItemsSource = _vehicles.Where(v => words.All(w => v.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || v.Name.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
    }

    private void Search_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FillVehicles();

    private async void Vehicle_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (VehicleList.SelectedItem is not VehicleInfo vehicle || vehicle == _vehicle) return;
        await OpenVehicleAsync(vehicle);
    }

    /// <summary>What the livery is for: every car of the model (<paramref name="Shop"/> null), or those that wear a livery of the shops.</summary>
    private sealed record Goal(string Title, ShopLivery? Shop) { public override string ToString() => Title; }

    /// <summary>The shop livery that is replaced, or null: the livery is printed on every car of the model.</summary>
    private ShopLivery? _shop;

    /// <summary>The game's own livery the car is shown with, or null: the pictures laid on it here.</summary>
    private ShopLivery? _look;

    /// <summary>Lists the liveries the shops sell for the car: to look at, and to replace, those the mod replaces marked. A converted car has none.</summary>
    private async Task FillForAsync(VehicleInfo vehicle, int open)
    {
        var goals = new List<Goal> { new("Every car of this model", null) };
        var looks = new List<Goal> { new("Your pictures", null) };
        if (_car == null)
        {
            try
            {
                var sold = await ShopLiveries.SoldAsync(vehicle.Name);
                looks.AddRange(sold.Select(l => new Goal(l.Name!, l)));
                foreach (var l in sold.Where(l => l.TakesPicture))
                    goals.Add(new($"Shop livery: {l.Name}{(File.Exists(LiveryProject.FileOf(EditMod.Folder, vehicle.Name, l.Look)) ? " (yours)" : "")}", l));
            }
            catch (Exception ex) { App.Log($"livery: {vehicle.Name}: {ex.Message}"); }
        }
        if (open != _opens) return;
        _filling = true;
        ForBox.ItemsSource = goals;
        ForBox.SelectedItem = goals.FirstOrDefault(g => g.Shop?.Look == _shop?.Look) ?? goals[0];
        ForBox.Visibility = goals.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        LookBox.ItemsSource = looks;
        LookBox.Visibility = looks.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        PickLook();
        _filling = false;
    }

    /// <summary>Has the list say what the car is shown with.</summary>
    private void PickLook()
    {
        bool filling = _filling;
        _filling = true;
        var looks = LookBox.Items.OfType<Goal>().ToList();
        LookBox.SelectedItem = looks.FirstOrDefault(g => g.Shop?.Look == _look?.Look) ?? looks.FirstOrDefault();
        _filling = filling;
    }

    private async void Look_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || LookBox.SelectedItem is not Goal goal || goal.Shop?.Look == _look?.Look) return;
        _look = goal.Shop;
        await DrawAsync();
    }

    private async void For_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || ForBox.SelectedItem is not Goal goal || goal.Shop?.Look == _shop?.Look || _vehicle is not { } vehicle) return;
        try
        {
            // what was done to the other one is kept, in the mod
            if (_dirty) await SaveAsync();
            _shop = goal.Shop;
            await OpenVehicleAsync(vehicle);
        }
        catch (Exception ex) { Mod.Show(InfoBarSeverity.Error, "Could not open the livery", ex.Message); }
    }

    private int _opens;
    /// <summary>A livery is being printed: no second one meanwhile.</summary>
    private bool _building;

    private async Task OpenVehicleAsync(VehicleInfo vehicle)
    {
        int open = ++_opens;
        Busy.IsActive = true;
        PreviewText.Visibility = Visibility.Collapsed;
        try
        {
            // the car that was open keeps what was done to it, before its mod gives way to another
            if ((_dirty || _stickersDirty) && _vehicle != null) await SaveAsync();
            if (open != _opens) return;
            ConvertedCars.Vehicle = vehicle.Name;
            var car = await ModelBox.ShowAsync(vehicle);
            if (open != _opens) return;
            _car = car;
            if (_car != null || _vehicle?.Name != vehicle.Name) _shop = _look = null;
            _guide = null;
            if (_car != null && _car.Name != EditMod.Name)
            {
                // its livery is printed on the models in its own mod; nothing is open meanwhile, so the switch reads nothing again
                _vehicle = null;
                _project = null;
                var from = _before is { } was && was.Car == EditMod.Name ? was.Mod : EditMod.Name;
                if (!await Mod.SwitchToAsync(_car.Name)) throw new InvalidOperationException($"{_car.Name} could not be opened, and the livery goes into it.");
                _before = (from, _car.Name);
                if (open != _opens) return;
            }
            else if (_car == null && _before is { } before)
            {
                _before = null;
                if (before.Car == EditMod.Name)
                {
                    // a livery for the game's own car must not go into the converted one's mod
                    _vehicle = null;
                    _project = null;
                    if (!await Mod.SwitchToAsync(before.Mod)) throw new InvalidOperationException($"{before.Mod} could not be opened again.");
                    if (open != _opens) return;
                }
            }
            _vehicle = vehicle;
            _picture = null;
            BuildCard.Visibility = Visibility.Collapsed;
            var project = await LiveryProject.LoadAsync(EditMod.Folder, vehicle.Name, _shop?.Look);
            if (open != _opens) return;
            _project = project;
            _dirty = false;
            // one that is to be replaced is shown as the game has it until there is a picture
            if (_shop != null) _look = project.Layers.Any(l => l.Enabled) ? null : _shop;
            FillLayers(_project.Layers.FirstOrDefault());
            _ = FillForAsync(vehicle, open);
            _lookShown = (await CarLook.OfAsync(vehicle, _car)).Key;
            if (open != _opens) return;
            if (LayoutMode.IsChecked != true) await ShowCarAsync();
            if (ShowsStickers) await ShowStickersAsync();
            await DrawAsync();
        }
        catch (Exception ex)
        {
            App.Log($"livery: {vehicle.Name}: {ex}");
            LayoutImage.Source = null;
            PreviewText.Text = ex.Message;
            PreviewText.Visibility = Visibility.Visible;
        }
        finally { if (open == _opens) { Busy.IsActive = false; UpdateButtons(); } }
    }

    // ---------- the layout ----------

    /// <summary>Draws the layout again a moment after the last change.</summary>
    private void Redraw()
    {
        _redraw?.Cancel();
        var cancel = _redraw = new CancellationTokenSource();
        _ = Later();
        async Task Later()
        {
            try { await Task.Delay(250, cancel.Token); } catch (TaskCanceledException) { return; }
            await DrawAsync();
        }
    }

    private async Task DrawAsync()
    {
        if (_vehicle == null || _project == null) return;
        await _drawing;
        var vehicle = _vehicle;
        var task = Draw();
        _drawing = task;
        await task;
        async Task Draw()
        {
            try
            {
                Busy.IsActive = true;
                var look = _look;
                Liveries.Guide guide;
                string png, picture;
                bool shown = true;
                if (look != null) (guide, png, picture, shown) = await Liveries.ShopPreviewAsync(vehicle, look, _project.Windows);
                else (guide, png, picture) = await Liveries.PreviewAsync(vehicle, _project, EditMod.Folder, _car);
                if (vehicle != _vehicle || look != _look) return;
                CarText.Text = shown ? CountText : $"{look!.Name} leaves the car in its own paint.";
                _guide = guide;
                ShowLayout(guide, png);
                _picture = picture;
                PaintSkin();
                PreviewText.Visibility = Visibility.Collapsed;
            }
            catch (Exception ex)
            {
                App.Log($"livery: preview: {ex}");
                if (_look is { } not)
                {
                    // the car stays, without the livery that was on it
                    _picture = null;
                    PaintSkin();
                    CarText.Text = $"{not.Name} can't be shown.";
                    LayoutImage.Source = null;
                }
                PreviewText.Text = ex.Message;
                PreviewText.Visibility = Visibility.Visible;
            }
            finally { Busy.IsActive = false; }
        }
    }

    private static readonly Dictionary<string, string> ViewNames = new() { ["left"] = "Left", ["right"] = "Right", ["top"] = "Top", ["front"] = "Front", ["back"] = "Back" };

    /// <summary>The layout's picture with its views' names.</summary>
    private void ShowLayout(Liveries.Guide guide, string png)
    {
        LayoutCanvas.Width = LayoutImage.Width = guide.Width;
        LayoutCanvas.Height = LayoutImage.Height = guide.Height;
        LayoutImage.Source = new BitmapImage(new Uri(png));
        LayoutCanvas.Children.Clear();
        foreach (var v in guide.Views)
        {
            var name = new TextBlock { Text = ViewNames.GetValueOrDefault(v.Name, v.Name), FontSize = 22, Opacity = 0.55, Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.White) };
            Canvas.SetLeft(name, v.Car[0]);
            Canvas.SetTop(name, v.Car[1] - 36);
            LayoutCanvas.Children.Add(name);
        }
    }

    private async void ViewMode_Checked(object sender, RoutedEventArgs e)
    {
        if (LayoutHost == null || PreviewHost == null) return;
        bool car = LayoutMode.IsChecked != true, stickers = ShowsStickers;
        LayoutHost.Visibility = car ? Visibility.Collapsed : Visibility.Visible;
        PreviewHost.Visibility = car ? Visibility.Visible : Visibility.Collapsed;
        StickerPanel.Visibility = stickers ? Visibility.Visible : Visibility.Collapsed;
        PicturesCard.Visibility = TemplateButton.Visibility = BuildButton.Visibility = RemoveButton.Visibility = BuildSeparator.Visibility = stickers ? Visibility.Collapsed : Visibility.Visible;
        StickerCard.Visibility = Visibility.Collapsed;
        if (stickers) LayerCard.Visibility = BuildCard.Visibility = Visibility.Collapsed;
        else FillLayerCard();
        AddButton.Label = stickers ? "Add sticker" : "Add picture";
        UpdateButtons();
        if (car) await ShowCarAsync();
        if (stickers && ShowsStickers) await ShowStickersAsync();
    }

    /// <summary>The wheels and upgrades the car is shown with (<see cref="CarLook.Key"/>), as the Part Editor has them.</summary>
    private string? _lookShown;

    private async Task ShowCarAsync()
    {
        if (_vehicle == null) return;
        try
        {
            EnsureViewport();
            var vehicle = _vehicle;
            var look = await CarLook.OfAsync(vehicle, _car);
            var (scene, guide) = (await Vehicles.SceneAsync(vehicle, null, _car, look), await Liveries.GuideAsync(vehicle, _car, _project?.Windows == true));
            var (car, skin, glass) = await Task.Run(() => (CarSurface.InColours(SceneBuilder.Build(GltfDocument.Load(scene.Glb))), SceneBuilder.Build(GltfDocument.Load(guide.Skin)), File.Exists(guide.Glass) ? SceneBuilder.Build(GltfDocument.Load(guide.Glass)) : null));
            if (vehicle != _vehicle) return;
            Render(car, skin, guide.Own);
            TakeGlass(glass);
            _lookShown = look.Key;
        }
        catch (Exception ex) { Mod.Show(InfoBarSeverity.Warning, "Could not show the car", ex.Message); }
    }

    private Services.Render.RenderSwitch? _render;

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out _grid);
        PreviewHost.Children.Insert(0, _viewport);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        _render = new(PreviewHost, _viewport, _orbit);
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _render?.Dispose();
        _render = null;
        _orbit.Attach(null);
        PreviewHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
        _meshes.Clear();
        _own.Clear();
        _onGlass.Clear();
        _panes.Clear();
        _skin = null;
    }

    private void Render(ViewScene view, ViewScene skin, List<string> own)
    {
        _own.Clear();
        foreach (var mesh in _meshes) _viewport?.Items.Remove(mesh);
        _meshes.Clear();
        if (_viewport == null) return;
        foreach (var mesh in view.Meshes)
        {
            var material = SceneBuilder.CreateMaterial(view.Materials[mesh.MaterialIndex], textured: true, reused: true);
            var model = new MeshGeometryModel3D { Geometry = mesh.Geometry, Material = material, IsTransparent = mesh.Transparent,
                CullMode = view.Materials[mesh.MaterialIndex].DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back };
            _meshes.Add(model);
            if (own.Contains(view.Materials[mesh.MaterialIndex].Name)) _own.Add(model);
            _viewport.Items.Add(model);
        }
        _skin = new MeshGeometryModel3D { Geometry = skin.Meshes[0].Geometry, IsTransparent = true, CullMode = SDX.Direct3D11.CullMode.None, DepthBias = -50 };
        _meshes.Add(_skin);
        _viewport.Items.Add(_skin);
        PaintSkin();
        var wheels = view.Meshes.Where(m => m.Piece.StartsWith("wheel ", StringComparison.OrdinalIgnoreCase)).Select(m => m.Geometry.Bound).ToList();
        if (_grid != null) _grid.HxTransform3D = wheels.Count > 0 ? SceneViewport.Under(wheels) : SDX.Matrix.Translation(0, view.Bounds.Minimum.Y, 0);
        _orbit.Frame(_bounds = view.Bounds, front: true);
    }

    /// <summary>Puts the livery's picture as it is now on the car in 3D.</summary>
    private void PaintSkin()
    {
        if (_skin == null) return;
        bool any = _picture != null && (_look != null || _project?.Layers.Any(l => l.Enabled) == true);
        _skin.Visibility = any ? Visibility.Visible : Visibility.Collapsed;
        foreach (var mesh in _own) mesh.Visibility = any ? Visibility.Collapsed : Visibility.Visible;
        if (!any) return;
        _skin.Material = new PhongMaterial
        {
            DiffuseColor = new SDX.Color4(1, 1, 1, 1), AmbientColor = new SDX.Color4(0.25f, 0.25f, 0.25f, 1f),
            SpecularColor = new SDX.Color4(0.15f, 0.15f, 0.15f, 1f), SpecularShininess = 30f,
            DiffuseMap = new TextureModel(new MemoryStream(File.ReadAllBytes(_picture!)), autoCloseStream: false),
        };
    }

    // ---------- the pictures ----------

    /// <summary>The picture chosen in the list, as it is now.</summary>
    private LiveryLayer? Selected => LayerList.SelectedItem is LiveryLayer row ? _project?.Layers.FirstOrDefault(l => l.Id == row.Id) ?? row : null;

    /// <summary>What the livery is made of so far.</summary>
    private string CountText => _project == null ? "" : $"{_vehicle?.Title}: {_project.Layers.Count} picture{(_project.Layers.Count == 1 ? "" : "s")}."
            + (_project.Built.Count > 0 ? " Built into this mod." : "");

    private void FillLayers(LiveryLayer? select)
    {
        if (_project == null) return;
        _filling = true;
        LayerList.ItemsSource = null;
        LayerList.ItemsSource = _project.Layers.ToList();
        LayerList.SelectedItem = select == null ? null : _project.Layers.FirstOrDefault(l => l.Id == select.Id);
        _filling = false;
        CarText.Text = CountText;
        FillLayerCard();
        UpdateButtons();
    }

    private void Layer_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling) return;
        FillLayerCard();
        UpdateButtons();
    }

    private void FillLayerCard()
    {
        var l = Selected;
        LayerCard.Visibility = l == null || ShowsStickers ? Visibility.Collapsed : Visibility.Visible;
        if (l == null) return;
        _filling = true;
        ViewBox.SelectedIndex = Math.Max(0, Array.FindIndex(LiveryLayer.Views, v => v.Key == l.View));
        CoverSwitch.IsOn = l.Cover;
        XSlider.Value = l.X * 100;
        YSlider.Value = l.Y * 100;
        SizeSlider.Value = l.Size * 100;
        TurnSlider.Value = l.Turn;
        StrengthSlider.Value = l.Strength * 100;
        MirrorBox.IsChecked = l.Mirror;
        ShowBox.IsChecked = l.Enabled;
        foreach (var s in new[] { XSlider, YSlider, SizeSlider, TurnSlider }) s.IsEnabled = !l.Cover && l.View != LiveryLayer.Whole;
        CoverSwitch.IsEnabled = MirrorBox.IsEnabled = l.View != LiveryLayer.Whole;
        Headers();
        _filling = false;
    }

    /// <summary>The sliders' names with their values.</summary>
    private void Headers()
    {
        XSlider.Header = $"Along: {XSlider.Value:0}%";
        YSlider.Header = $"Up and down: {YSlider.Value:0}%";
        SizeSlider.Header = $"Width: {SizeSlider.Value:0} cm";
        TurnSlider.Header = $"Turn: {TurnSlider.Value:0}°";
        StrengthSlider.Header = $"Strength: {StrengthSlider.Value:0}%";
    }

    /// <summary>The selected picture as the card has it now.</summary>
    private void TakeCard()
    {
        if (_filling || _project == null || Selected is not { } l) return;
        Headers();
        var now = l with
        {
            View = LiveryLayer.Views[Math.Max(0, ViewBox.SelectedIndex)].Key,
            Cover = CoverSwitch.IsOn,
            X = (float)(XSlider.Value / 100), Y = (float)(YSlider.Value / 100), Size = (float)(SizeSlider.Value / 100),
            Turn = (float)TurnSlider.Value, Strength = (float)(StrengthSlider.Value / 100),
            Mirror = MirrorBox.IsChecked == true, Enabled = ShowBox.IsChecked == true,
        };
        // where the views are on it, as the car is now
        if (now.View == LiveryLayer.Whole && now.Sheet == null) now = now with { Sheet = _guide?.Sheet };
        if (now == l) return;
        _project.Layers[_project.Layers.FindIndex(x => x.Id == l.Id)] = now;
        _dirty = true;
        if (now.Where != l.Where) FillLayers(now);
        else UpdateButtons();
        Redraw();
    }

    private void LayerField_Changed(object sender, RoutedEventArgs e) => TakeCard();
    private void LayerField_Changed(object sender, SelectionChangedEventArgs e) => TakeCard();
    private void LayerSlider_Changed(object sender, RangeBaseValueChangedEventArgs e) => TakeCard();

    private async void AddPicture_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null || await Pictures.PickAsync() is not { } file) return;
        if (ShowsStickers) { await AddStickerAsync(file); return; }
        await AddPictureAsync(file);
    }

    /// <summary>Adds a picture: for the whole car if it has the template's shape, else for the sides.</summary>
    private async Task AddPictureAsync(string file)
    {
        var layer = new LiveryLayer { File = file, Title = Path.GetFileName(file) };
        try
        {
            var (w, h) = await Pictures.SizeAsync(file);
            // the layout may still be being drawn: without it a template would be taken for any picture
            if (_guide == null) await _drawing;
            if (_guide == null) await DrawAsync();
            if (_guide is { } g && w >= g.Width && Math.Abs(w * (double)g.Height / (h * (double)g.Width) - 1) < 0.002)
                layer = layer with { View = LiveryLayer.Whole, Sheet = g.Sheet };
        }
        catch (Exception ex) { App.Log($"livery: {file}: {ex.Message}"); }   // the drawing says what is wrong with it
        if (_project != null) AddLayer(layer);
    }

    /// <summary>The layout that is shown, of the car that is open.</summary>
    private Liveries.Guide? _guide;

    private async void Template_Click(object sender, RoutedEventArgs e)
    {
        if (_guide is not { } guide || _vehicle is not { } vehicle) return;
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"{_car?.Name ?? vehicle.Name}-livery" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("PNG picture", new List<string> { ".png" });
        if (await picker.PickSaveFileAsync() is { } file) await SaveTemplateAsync(guide, file.Path);
    }

    private async Task SaveTemplateAsync(Liveries.Guide guide, string file)
    {
        try
        {
            await Liveries.TemplateAsync(guide, file);
            Mod.Show(InfoBarSeverity.Success, "Template saved", "Paint on it and add it with Add picture.");
        }
        catch (Exception ex)
        {
            App.Log($"livery: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Template not saved", ex.Message);
        }
    }

    private void AddLayer(LiveryLayer layer)
    {
        _project!.Layers.Add(layer);
        _dirty = true;
        // the car is shown with it, not with the game's livery
        _look = null;
        PickLook();
        FillLayers(layer);
        Redraw();
    }

    private void DeleteLayer_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null || Selected is not { } l) return;
        int i = _project.Layers.FindIndex(x => x.Id == l.Id);
        _project.Layers.RemoveAt(i);
        _dirty = true;
        FillLayers(_project.Layers.ElementAtOrDefault(Math.Min(i, _project.Layers.Count - 1)));
        Redraw();
    }

    private void Up_Click(object sender, RoutedEventArgs e) => Move(1);
    private void Down_Click(object sender, RoutedEventArgs e) => Move(-1);

    private async void Windows_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null) return;
        _project.Windows = WindowsBox.IsChecked == true;
        _dirty = true;
        UpdateButtons();
        // the surfaces that show it are others now
        if (LayoutMode.IsChecked != true) await ShowCarAsync();
        await DrawAsync();
    }

    /// <summary>Moves the selected picture over (+1) or under (-1) its neighbour.</summary>
    private void Move(int by)
    {
        if (_project == null || Selected is not { } l) return;
        int i = _project.Layers.FindIndex(x => x.Id == l.Id), j = i + by;
        if (j < 0 || j >= _project.Layers.Count) return;
        (_project.Layers[i], _project.Layers[j]) = (_project.Layers[j], _project.Layers[i]);
        _dirty = true;
        FillLayers(l);
        Redraw();
    }

    // ---------- build ----------

    private async void Build_Click(object sender, RoutedEventArgs e) => await BuildAsync();

    private async Task<string> BuildAsync()
    {
        if (_vehicle == null || _project == null || _building) return "no car";
        _building = true;
        BuildButton.IsEnabled = false;
        Busy.IsActive = true;
        // what is changed while it is printed stays unsaved
        _dirty = false;
        try
        {
            if (_shop is { } shop)
            {
                var wrap = await Liveries.WrapAsync(_vehicle, _project, shop, EditMod.Folder);
                foreach (var line in wrap.Lines) App.Log($"livery: {line}");
                BuildText.Text = $"Your livery is in {EditMod.Name}, in the place of {shop.Name}.";
                BuildCard.Visibility = Visibility.Visible;
                Mod.Show(InfoBarSeverity.Success, "Livery built", $"After installing, choose {shop.Name} for the {_vehicle.Title} at a tuning shop.");
                EditMod.Raise();
                FillLayers(Selected);
                _ = FillForAsync(_vehicle, _opens);
                return $"built {string.Join(" | ", wrap.Lines)}; files {string.Join(", ", wrap.Files)}";
            }
            var built = await Liveries.BuildAsync(_vehicle, _project, EditMod.Folder, _car);
            if (_car != null && await ModInstaller.PackageAsync(EditMod.Folder, EditMod.Name) is { } wrong) throw new InvalidOperationException(wrong);
            const string closeOnly = "This car can carry a livery only on its closest model.";
            foreach (var line in built.Lines) App.Log($"livery: {line}");
            BuildText.Text = built.Added == 0 ? "Nothing was printed." : $"{built.Files.Count(f => f.EndsWith(".zft"))} models and the picture are in {EditMod.Name}." + (built.CloseOnly ? " It shows only up close." : "");
            BuildCard.Visibility = Visibility.Visible;
            if (built.Added == 0) Mod.Show(InfoBarSeverity.Warning, "No livery was printed", "None of the pictures is on the car's paint.");
            else if (built.CloseOnly) Mod.Show(InfoBarSeverity.Warning, "Livery built, seen only up close", closeOnly);
            else if (built.Missed > 0.03) Mod.Show(InfoBarSeverity.Warning, "Livery built, with gaps", $"{built.Missed:P0} of the paint is without it: the car has more triangles than a livery can cover.");
            else Mod.Show(InfoBarSeverity.Success, "Livery built", $"{_vehicle.Title}: {built.Files.Count(f => f.EndsWith(".zft"))} models and the picture are in {EditMod.Name}.");
            EditMod.Raise();
            FillLayers(Selected);
            return $"built {built.Added} triangles{(built.CloseOnly ? " (close only)" : "")}: {string.Join(" | ", built.Lines)}; files {string.Join(", ", built.Files)}";
        }
        catch (Exception ex)
        {
            App.Log($"livery: build: {ex}");
            _dirty = true;
            Mod.Show(InfoBarSeverity.Error, "Could not build the livery", ex.Message);
            return "error: " + ex.Message;
        }
        finally { _building = false; Busy.IsActive = false; UpdateButtons(); }
    }

    private async void RemoveLivery_Click(object sender, RoutedEventArgs e)
    {
        if (_vehicle == null || _project == null) return;
        var ask = new ContentDialog
        {
            XamlRoot = XamlRoot, Title = $"Take {_vehicle.Title}'s livery out of {EditMod.Name}?",
            Content = _shop == null ? "Install the mod again afterwards to make the car plain." : $"Install the mod again afterwards to have the shop's {_shop.Name} back.",
            PrimaryButtonText = "Remove", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Close,
        };
        if (await ask.ShowAsync() != ContentDialogResult.Primary) return;
        await Liveries.RemoveAsync(_project, EditMod.Folder);
        _dirty = false;
        EditMod.Raise();
        await OpenVehicleAsync(_vehicle);
    }

    private async Task SaveAsync()
    {
        await SaveStickersAsync();
        Mod.Unsaved = _dirty;
        if (_project == null || _vehicle == null || !_dirty) return;
        _dirty = false;
        try { await _project.SaveAsync(EditMod.Folder); }
        catch { _dirty = true; throw; }
        Mod.Unsaved = _dirty || _stickersDirty;
        FillLayers(Selected);
    }

    /// <summary>Another mod is open: its own conversion of this car is shown if it is one, else the game's car.</summary>
    private async Task ReloadAsync()
    {
        _stickers = null;
        _stickersDirty = false;
        // also when the game's own was picked for its car while another mod was open
        var own = await Task.Run(() => SavedPartsMods.Read(EditMod.Folder));
        if (own is { Converted: true }) ConvertedCars.Pick(own.Vehicle, own);
        if (_vehicle is not { } vehicle) return;
        if (!IsLoaded)
        {
            // another page's doing: read again when this one is shown
            _vehicle = null;
            _project = null;
            _dirty = false;
            VehicleList.SelectedItem = null;
            return;
        }
        if (_car != null && own?.Vehicle != vehicle.Name) ConvertedCars.Pick(vehicle.Name, (SavedPartsMod?)null);
        await OpenVehicleAsync(vehicle);
    }

    private void UpdateButtons()
    {
        bool open = _project != null;
        AddButton.IsEnabled = open && (!ShowsStickers || _game != null && WindowBar.Items.Count > 0);
        TemplateButton.IsEnabled = open && _guide != null;
        WindowsBox.IsEnabled = open;
        // the shops' liveries are on the paint only
        WindowsBox.Visibility = _shop == null ? Visibility.Visible : Visibility.Collapsed;
        WindowsBox.IsChecked = _project?.Windows == true;
        BuildButton.IsEnabled = open && !_building && _project!.Layers.Any(l => l.Enabled);
        RemoveButton.IsEnabled = open && (_project!.Built.Count > 0 || File.Exists(LiveryProject.FileOf(EditMod.Folder, _project.Vehicle, _project.Look)));
        UpButton.IsEnabled = Selected != null && _project!.Layers.FindIndex(x => x.Id == Selected.Id) < _project.Layers.Count - 1;
        DownButton.IsEnabled = Selected != null && _project!.Layers.FindIndex(x => x.Id == Selected.Id) > 0;
        DeleteButton.IsEnabled = Selected != null;
        Mod.Unsaved = _dirty || _stickersDirty;
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "car":
            {
                var v = _vehicles.FirstOrDefault(x => x.Name == a[2]) ?? throw new InvalidOperationException($"no car {a[2]}");
                VehicleList.SelectedItem = v;
                for (int i = 0; i < 600 && (_vehicle != v || Busy.IsActive); i++) await Task.Delay(100);
                await _drawing;
                return $"{_vehicle?.Name}: {_project?.Layers.Count} pictures, models {string.Join(", ", v.Models)}";
            }
            case "template":   // livery|template|<file to write>
                await _drawing;
                await SaveTemplateAsync(_guide!, a[2]);
                return string.Join(" ", _guide!.Sheet.Select(b => string.Join(",", b.Select(v => v.ToString("0.0000", System.Globalization.CultureInfo.InvariantCulture)))));
            case "pick":   // livery|pick|<file>: as Add picture does
                await AddPictureAsync(a[2]);
                await Task.Delay(900);
                await _drawing;
                return $"{_project!.Layers.Count} pictures; selected {Selected?.Where}";
            case "add":
            {
                // add|file|view|x|y|size cm|turn|cover|strength|mirror
                var l = new LiveryLayer { File = a[2], Title = Path.GetFileName(a[2]) };
                AddLayer(l);
                var view = Array.FindIndex(LiveryLayer.Views, v => v.Key == (a.Length > 3 ? a[3] : "sides"));
                ViewBox.SelectedIndex = Math.Max(0, view);
                if (a.Length > 4) XSlider.Value = double.Parse(a[4]);
                if (a.Length > 5) YSlider.Value = double.Parse(a[5]);
                if (a.Length > 6) SizeSlider.Value = double.Parse(a[6]);
                if (a.Length > 7) TurnSlider.Value = double.Parse(a[7]);
                if (a.Length > 8) CoverSwitch.IsOn = a[8] == "cover";
                if (a.Length > 9) StrengthSlider.Value = double.Parse(a[9]);
                if (a.Length > 10) { MirrorBox.IsChecked = a[10] == "mirror"; TakeCard(); }
                await Task.Delay(900);
                await _drawing;
                return $"{_project!.Layers.Count} pictures; selected {Selected?.Where}";
            }
            case "model":
                if (a.Length > 2) { ModelBox.TestPick(a[2]); await Task.Delay(300); }
                for (int i = 0; i < 900 && (_vehicle == null || Busy.IsActive); i++) await Task.Delay(100);
                return $"{_vehicle?.Name}: {ModelBox.TestState()}; mod {EditMod.Name}, {_project?.Layers.Count} pictures, {PreviewText.Visibility} {PreviewText.Text}";
            case "select": LayerList.SelectedIndex = int.Parse(a[2]); return Selected?.Where ?? "none";
            case "up": Move(1); return string.Join(", ", _project!.Layers.Select(l => l.Name));
            case "down": Move(-1); return string.Join(", ", _project!.Layers.Select(l => l.Name));
            case "delete": DeleteLayer_Click(this, null!); return $"{_project!.Layers.Count} pictures";
            case "hide": ShowBox.IsChecked = false; TakeCard(); return Selected?.Where ?? "none";
            case "windows": WindowsBox.IsChecked = a[2] == "1"; Windows_Click(this, null!); await Task.Delay(300); await _drawing; return $"windows {_project!.Windows}";
            case "layout": await Task.Delay(800); await _drawing; return LayoutImage.Source is BitmapImage b ? b.UriSource.LocalPath : "no layout";
            case "3d": CarMode.IsChecked = true; for (int i = 0; i < 100 && _skin == null; i++) await Task.Delay(100); await Task.Delay(1500); return $"{_meshes.Count} meshes, livery {_skin?.Visibility}, {_skin?.Geometry.Indices.Count / 3} triangles";
            case "turn": _orbit.TestLook(_bounds, float.Parse(a[2], System.Globalization.CultureInfo.InvariantCulture), 1.05f); await Task.Delay(500); return "turned";
            case "2d": LayoutMode.IsChecked = true; return "layout";
            case "stickers":
                if (a.Length > 2) return await TestStickersAsync(a);
                StickerMode.IsChecked = true;
                for (int i = 0; i < 300 && (_onGlass.Count == 0 || Busy.IsActive); i++) await Task.Delay(100);
                return await TestStickersAsync(new[] { "", "", "state" });
            case "save": _dirty = true; await SaveAsync(); return File.ReadAllText(LiveryProject.FileOf(EditMod.Folder, _vehicle!.Name, _shop?.Look));
            case "for":   // livery|for[|<part of a title>]: what the livery is for, and what there is to choose
                for (int i = 0; i < 300 && ForBox.Items.Count == 0; i++) await Task.Delay(100);
                if (a.Length > 2)
                {
                    ForBox.SelectedItem = ForBox.Items.Cast<Goal>().First(g => g.Title.Contains(a[2], StringComparison.OrdinalIgnoreCase));
                    for (int i = 0; i < 300 && (Busy.IsActive || i < 5); i++) await Task.Delay(100);
                    await _drawing;
                }
                return $"{ForBox.Visibility}, {(ForBox.SelectedItem as Goal)?.Title}; {_project?.Look} {_project?.Layers.Count} pictures; windows {WindowsBox.Visibility}; {string.Join(" / ", ForBox.Items.Cast<Goal>().Select(g => g.Title))}";
            case "look":   // livery|look[|<part of a name>]: what the car is shown with, and what there is to choose
                for (int i = 0; i < 300 && LookBox.Items.Count == 0; i++) await Task.Delay(100);
                if (a.Length > 2)
                {
                    LookBox.SelectedItem = LookBox.Items.Cast<Goal>().First(g => g.Title.Contains(a[2], StringComparison.OrdinalIgnoreCase));
                    for (int i = 0; i < 300 && (Busy.IsActive || i < 5); i++) await Task.Delay(100);
                    await _drawing;
                }
                return $"{LookBox.Visibility}, {(LookBox.SelectedItem as Goal)?.Title}, skin {_skin?.Visibility}, {PreviewText.Visibility} {PreviewText.Text}; {string.Join(" / ", LookBox.Items.Cast<Goal>().Select(g => g.Title))}";
            case "build": return await BuildAsync();
            case "remove": await Liveries.RemoveAsync(_project!, EditMod.Folder); EditMod.Raise(); await OpenVehicleAsync(_vehicle!); return $"{_project!.Layers.Count} pictures, files {_project.Built.Count}";
            case "state": return $"{_vehicle?.Name} {_project?.Layers.Count ?? 0} pictures, built {_project?.Built.Count ?? 0}, texture {_project?.Texture} in {_project?.Store}, dirty {_dirty}";
        }
        return "?";
    }
#endif
}
