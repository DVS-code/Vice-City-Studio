using System.Numerics;
using System.Text.Json;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using Windows.UI;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>A game car to put the model on.</summary>
public sealed class DonorRow
{
    public VehicleInfo Vehicle { get; init; } = null!;
    public string Title => Vehicle.Title;
    public string Match { get; init; } = "";
    public string Detail { get; init; } = "";
}

/// <summary>
/// A car model from outside the game onto a game car: gta6ts-core car-split fits it and sorts it into parts, which the
/// Part Editor then has in place of the car's own body.
/// </summary>
public sealed partial class CarConverterPage : Page
{
    /// <summary>A vehicle chosen elsewhere (the Vehicle Browser), taken the next time the page is shown.</summary>
    public static VehicleInfo? PendingDonor { get; set; }

    /// <summary>A model chosen elsewhere (a plugin's result), taken the next time the page is shown.</summary>
    public static string? PendingModel { get; set; }

    private VehicleInfo? _donor;
    /// <summary>The donor was asked for by name: the next model goes on it too. Otherwise each model gets its best match.</summary>
    private bool _asksFor;
    private bool _busy;
    private int _asked;
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _previewViewport;
    private LineGeometryModel3D? _previewGrid;
    private readonly List<MeshGeometryModel3D> _previewMeshes = new();
    private CarWorkshopSnapshot? _workshop;
    /// <summary>The materials of the model (the Materials step), for the model and turn in <see cref="_materialsOf"/>.</summary>
    private List<CarMaterial>? _materials;
    private List<string> _finishList = new();
    private (string Path, int Turns)? _materialsOf;
    /// <summary>The user's finish per material, where it isn't the converter's guess.</summary>
    private readonly Dictionary<string, string> _finishes = new();
    private int _previewAsked;

    public CarConverterPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
        _orbit = new OrbitCamera(PreviewInput);
        _orbit.FrameRequested += () => { if (_workshop != null) _orbit.Frame(_workshop.Scene.Bounds); };
        Loaded += Page_Loaded;
        Unloaded += (_, _) => { if (!IsLoaded) ReleasePreview(); };
        WorkshopSteps.SelectedItem = WorkshopSteps.Items[0];
    }

    private void Page_Loaded(object sender, RoutedEventArgs e)
    {
        EnsurePreview();
        if (_workshop != null) RenderPreview();
    }

    private Services.Render.RenderSwitch? _render;

    private void EnsurePreview()
    {
        if (_previewViewport != null) return;
        _previewViewport = SceneViewport.Create(App.Settings.ShowGrid, out _previewGrid);
        PreviewHost.Children.Insert(0, _previewViewport);
        _previewViewport.SizeChanged += (_, _) => _orbit.Apply();
        _previewViewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_previewViewport);
        _render = new(PreviewHost, _previewViewport, _orbit);
        PutGrid();
    }

    /// <summary>The grid goes under the model.</summary>
    private void PutGrid()
    {
        if (_previewGrid != null && _workshop != null) _previewGrid.HxTransform3D = SDX.Matrix.Translation(0, _workshop.Scene.Bounds.Minimum.Y, 0);
    }

    private void ReleasePreview()
    {
        if (_previewViewport == null) return;
        var viewport = _previewViewport;
        _previewViewport = null;
        _previewGrid = null;
        _render?.Dispose();
        _render = null;
        _orbit.Attach(null);
        PreviewHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (PendingDonor is { } donor)
        {
            PendingDonor = null;
            Choose(donor);
            _asksFor = true;
        }
        if (PendingModel is { } model)
        {
            PendingModel = null;
            ModelBox.Text = model;
        }
        UpdateButtons();
        _ = ShowSavedAsync();
    }

    // ---------- saved conversions: reopened through the Part Editor's own open ----------

    private async Task ShowSavedAsync()
    {
        List<SavedPartsMod> cars;
        try { cars = await Task.Run(SavedPartsMods.Conversions); }
        catch (Exception ex)
        {
            App.Log($"saved conversions: {ex}");
            cars = new();
        }
        SavedList.Items.Clear();
        foreach (var car in cars.Take(5)) SavedList.Items.Add(SavedPartsModDialog.Row(car));
        if (SavedList.Items.Count > 0) SavedList.SelectedIndex = 0;
        SavedList.Visibility = cars.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        SavedText.Text = cars.Count == 0 ? "None yet" : $"The newest 5 of {cars.Count}";
        SavedText.Visibility = cars.Count is 0 or > 5 ? Visibility.Visible : Visibility.Collapsed;
        OpenSavedButton.IsEnabled = SavedList.SelectedItem != null;
    }

    private SavedPartsMod? SelectedSaved => (SavedList.SelectedItem as ListViewItem)?.Tag as SavedPartsMod;

    private void SavedList_SelectionChanged(object sender, SelectionChangedEventArgs e) => OpenSavedButton.IsEnabled = SelectedSaved != null;

    private void SavedList_DoubleTapped(object sender, Microsoft.UI.Xaml.Input.DoubleTappedRoutedEventArgs e) => OpenSaved_Click(sender, e);

    private void OpenSaved_Click(object sender, RoutedEventArgs e)
    {
        if (SelectedSaved is { } car) PartsPage.OpenSaved(car.Folder);
    }

    private async void AllSaved_Click(object sender, RoutedEventArgs e)
    {
        var mods = await Task.Run(SavedPartsMods.All);
        if (mods.Count == 0)
        {
            await App.ShowMessageAsync("Nothing saved yet", "Convert a car, then save it in the Part Editor: it shows up here.");
            return;
        }
        if (await SavedPartsModDialog.PickAsync(XamlRoot, "Open a saved conversion or parts mod", mods) is { } mod) PartsPage.OpenSaved(mod.Folder);
    }

    // ---------- what the model is made of ----------

    /// <summary>Tells of a model whose doors, bonnet and boot are no objects of their own: they are cut out along the body's gaps, where it has any.</summary>
    private void WarnAboutModel(string path, CarWorkshopSnapshot? read)
    {
        string? warning = null;
        var ext = Path.GetExtension(path).ToLowerInvariant();
        if (ext == ".obj")
            warning = "An .obj has no named parts: its doors, hood and trunk open only where the body has gaps around them.";
        else if (read != null)
        {
            var names = read.Scene.Meshes.Select(m => m.Piece.ToLowerInvariant()).Distinct().ToList();
            bool door = names.Any(n => n.Contains("door")), front = names.Any(n => n.Contains("hood") || n.Contains("bonnet")),
                back = names.Any(n => n.Contains("trunk") || n.Contains("tailgate") || n.Contains("bootlid") || n.Contains("hatch") || n.Contains("boot"));
            var missing = new[] { door ? null : "doors", front ? null : "hood", back ? null : "trunk" }.OfType<string>().ToList();
            if (read.Stats.Parts <= 1)
                warning = "This model is one single part: its doors, hood and trunk open only where the body has gaps around them.";
            else if (missing.Count > 0)
                warning = $"No part named for the {string.Join(", ", missing)}: {(missing.Count == 1 ? "it opens" : "they open")} only where the body has gaps around them.";
        }
        ModelWarning.Message = warning ?? "";
        ModelWarning.IsOpen = warning != null;
    }

#if DEBUG
    public void TestModel(string path) => ModelBox.Text = path;

    public Task TestConvert() => ConvertAsync();

    internal async Task<string> TestAsync(string[] a)
    {
        if (a[1] == "saved") { await ShowSavedAsync(); return $"{SavedList.Items.Count}: {SavedText.Text} [{string.Join(", ", SavedList.Items.OfType<ListViewItem>().Select(i => ((SavedPartsMod)i.Tag).Name))}]"; }
        if (a[1] == "opensaved") { SavedList.SelectedIndex = a.Length > 2 ? int.Parse(a[2]) : 0; OpenSaved_Click(this, null!); return SelectedSaved?.Name ?? "none"; }
        if (a[1] == "warning") { ModelBox.Text = a[2]; await LoadPreviewAsync(ModelPath); return ModelWarning.IsOpen ? ModelWarning.Message : "no warning"; }
        if (a[1] == "packsearch") return await _nfsDialog!.TestSearch(a[2]);
        if (a[1] == "pack")   // workshop|pack|<file>, then workshop|pack|= and the livery's number, or - to cancel
        {
            if (a[2] is "=" or "-")
            {
                _packDialog?.TestAnswer(a[2] == "=" ? int.Parse(a[3]) : null);
                _nfsDialog?.TestAnswer(a[2] == "=");
                await Task.Delay(500);
            }
            else ModelBox.Text = a[2];
            for (int i = 0; i < 600 && _packDialog == null && _nfsDialog == null && (_busy || PreviewBusy.IsActive || i < 5); i++) await Task.Delay(100);
            await Task.Delay(700);
            return $"{(_packDialog == null ? "" : $"asks: {_packDialog.Car?.Name}, {_packDialog.Car?.Liveries} liveries; ")}{(_nfsDialog == null ? "" : "asks for a Need for Speed car; ")}{ModelPath}; {StatsText.Text.Replace('\n', ' ')}; next {NextButton.IsEnabled}; "
                + (ResultBar.IsOpen ? $"{ResultBar.Title}: {ResultBar.Message}" : "") + (ModelWarning.IsOpen ? ModelWarning.Message : "");
        }
        if (a[1] == "textures") { TexturesBox.IsChecked = a[2] == "on"; return $"textures {TexturesBox.IsChecked}, {TexturesBox.Visibility}"; }
        if (a[1] == "tyres") { OwnTyresBox.IsChecked = a[2] == "on"; return $"tyres {OwnTyresBox.IsChecked}"; }
        if (a[1] == "donor") { Choose((await Vehicles.AllAsync()).First(v => v.Name == a[2])); _asksFor = true; return DonorText.Text; }
        if (a.Length > 1 && a[1] == "report" && a.Length > 2)
        {
            ModelBox.Text = a[2];
            await LoadPreviewAsync(ModelPath);
            return StatsText.Text;
        }
        if (a[1] == "step")
        {
            GoToStep(Array.IndexOf(new[] { "Import", "Configure", "Materials", "Build" }, a[2]));
            await Task.Delay(300);
            if (a[2] == "Materials") for (int i = 0; i < 300 && MaterialsText.Text.StartsWith("Reading"); i++) await Task.Delay(100);
            var shown = new (string, FrameworkElement)[] { ("saved", SavedCard), ("import", ImportCard), ("donor", DonorCard), ("fit", FitCard), ("materials", MaterialsCard), ("build", BuildCard) }
                .Where(c => c.Item2.Visibility == Visibility.Visible).Select(c => c.Item1);
            return $"step {Step}: {string.Join(",", shown)}; back {BackButton.IsEnabled}, next {NextButton.IsEnabled}; {WorkshopHint.Text}"
                + (a[2] == "Materials" ? " | " + string.Join("; ", _materials?.Select(m => $"{m.Name}={FinishOf(m.Name)}") ?? Array.Empty<string>()) : "")
                + (a[2] == "Build" ? " | " + BuildText.Text : "");
        }
        if (a[1] == "finish")
        {
            var box = MaterialsPanel.Children.OfType<Grid>().SelectMany(g => g.Children.OfType<ComboBox>()).First(b => ((CarMaterial)b.Tag).Name == a[2]);
            box.SelectedIndex = _finishList.IndexOf(a[3]);
            return string.Join(", ", _finishes.Select(f => $"{f.Key}={f.Value}"));
        }
        if (a[1] == "engine")   // workshop|engine[|<engine pack>|<exhaust pack>], - for the game car's own
        {
            for (int i = 0; i < 300 && EngineText.Text.StartsWith("Looking"); i++) await Task.Delay(100);
            foreach (var (box, at) in new[] { (EngineBox, 2), (ExhaustBox, 3) })
                if (a.Length > at) box.SelectedItem = box.Items.OfType<ComboBoxItem>().First(i => a[at] == "-" ? i.Tag == null : $"{i.Content}".Contains(a[at]));
            string Of(ComboBox b) => $"{(b.SelectedItem as ComboBoxItem)?.Content} of {b.Items.Count} [{string.Join(", ", b.Items.OfType<ComboBoxItem>().Skip(1).Take(3).Select(i => i.Content))}]";
            return $"card {EngineCard.Visibility}; {EngineText.Text}; engine {Of(EngineBox)}; exhaust {Of(ExhaustBox)}; levels {ChosenEngine()?.ExhaustLevels ?? "none"}";
        }
        if (a[1] == "side")   // workshop|side[|keep or mirror]: whether a right-hand-drive car's cabin stays as it is
        {
            if (a.Length > 2) { KeepSideBox.IsChecked = a[2] == "keep"; while (PreviewBusy.IsActive) await Task.Delay(100); }
            return $"{SidePanel.Visibility} keep {KeepSideBox.IsChecked} {Path.GetFileName(Path.GetDirectoryName(ModelFile.Open(ModelPath)))}";
        }
        if (a[1] == "popups")   // workshop|popups[|<up or shut>]: whether pop-up headlights are up
        {
            if (a.Length > 2) { PopUpsBox.IsChecked = a[2] == "up"; while (PreviewBusy.IsActive) await Task.Delay(100); }
            return $"{PopUpsBox.Visibility} up {PopUpsBox.IsChecked} {Path.GetFileName(Path.GetDirectoryName(ModelFile.Open(ModelPath)))}";
        }
        if (a[1] == "mods") { ModsBox.SelectedIndex = int.Parse(a[2]); return $"{ModsBox.Visibility} {(ModsBox.SelectedItem as ComboBoxItem)?.Content ?? ModsBox.SelectedItem}; {UpgradesText.Text}"; }   // workshop|mods|<0 Forza's own parts, 1 the mod's>
        if (a[1] == "mode") { ViewModeBox.SelectedItem = a[2]; await Task.Delay(500); return "ok"; }
        if (a[1] == "addon")   // workshop|addon|<model name>, or workshop|addon|- to replace the donor
        {
            AddOnCheck.IsChecked = a[2] != "-";
            if (a[2] != "-") AddOnBox.Text = a[2];
            await Task.Delay(300);   // TextChanged comes after this returns
            return $"{DonorText.Text}; {AddOnText.Text}; convert {(ConvertButton.IsEnabled ? "on" : "off")}";
        }
        if (a.Length > 1 && a[1] == "swap")
        {
            SwapEndsBox.IsChecked = a.Length < 3 || a[2] != "0";
            return $"turn {SelectedTurns()}";
        }
        return "ok";
    }
#endif

    private string ModelPath => ModelBox.Text.Trim().Trim('"');

    /// <summary>A pack isn't a model yet: its car takes its place once it is read.</summary>
    private bool ModelChosen => File.Exists(ModelPath) && Path.GetExtension(ModelPath).ToLowerInvariant() is not (".rar" or ".7z" or ".yft" or ".fbx");

    private void UpdateButtons()
    {
        bool file = ModelChosen;
        ViewButton.IsEnabled = file && Path.GetExtension(ModelPath).ToLowerInvariant() is ".glb" or ".gltf" or ".zip";
        ConvertButton.IsEnabled = file && _donor != null && !_busy && App.Settings.GameFolderValid
            && (AddOnName is not { } addOn || Vehicles.AddOnProblem(addOn, _donor.Name) == null);
        UpdateSteps();
    }

    // ---- the steps: Import, Configure, Materials, Build (the cards on the left show one step at a time) ----

    private SelectorBarItem[] StepItems => new[] { ImportStep, ConfigureStep, MaterialsStep, BuildStep };

    private int Step => Math.Max(0, Array.IndexOf(StepItems, WorkshopSteps.SelectedItem as SelectorBarItem));

    private void GoToStep(int step) => WorkshopSteps.SelectedItem = StepItems[Math.Clamp(step, 0, 3)];

    private void Back_Click(object sender, RoutedEventArgs e) => GoToStep(Step - 1);

    private void Next_Click(object sender, RoutedEventArgs e) => GoToStep(Step + 1);

    private void UpdateSteps()
    {
        if (BackButton == null) return;
        int step = Step;
        bool model = ModelChosen;
        BackButton.IsEnabled = step > 0 && !_busy;
        NextButton.Visibility = step < 3 ? Visibility.Visible : Visibility.Collapsed;
        NextButton.IsEnabled = !_busy && step switch { 0 => model, 1 => model && _donor != null, _ => true };
    }

    private async Task ShowStepAsync()
    {
        int step = Step;
        SavedCard.Visibility = ImportCard.Visibility = step == 0 ? Visibility.Visible : Visibility.Collapsed;
        DonorCard.Visibility = FitCard.Visibility = step == 1 ? Visibility.Visible : Visibility.Collapsed;
        ShowEngineCard();
        MaterialsCard.Visibility = step == 2 ? Visibility.Visible : Visibility.Collapsed;
        BuildCard.Visibility = step == 3 ? Visibility.Visible : Visibility.Collapsed;
        WorkshopHint.Text = step switch
        {
            1 or 2 when _workshop == null => "Import a model first",
            3 when _donor == null => "Pick the game car first (Configure)",
            _ => ""
        };
        WorkshopHint.Visibility = WorkshopHint.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        UpdateSteps();
        if (step == 2) await LoadMaterialsAsync();
        if (step == 3) BuildText.Text = BuildSummary();
    }

    private string BuildSummary()
    {
        if (!File.Exists(ModelPath)) return "Import a model first.";
        var fit = FitBox.SelectedItem as string ?? "";
        var own = _finishes.Count == 0 ? "the finishes the converter chose" : $"{_finishes.Count} finish{(_finishes.Count == 1 ? "" : "es")} of your own";
        return $"{Path.GetFileName(ModelPath)} in place of the {_donor?.Title ?? "(no game car yet)"}: {fit.ToLowerInvariant()}, turned {SelectedTurns() * 90}°, {own}.";
    }

    /// <summary>Reads the model's materials once per model and turn, and lists them with their finishes.</summary>
    private async Task LoadMaterialsAsync()
    {
        var key = (ModelPath, SelectedTurns());
        if (!File.Exists(key.ModelPath)) { MaterialsText.Text = "Import a model first."; MaterialsPanel.Children.Clear(); return; }
        if (_materialsOf != key || _materials == null)
        {
            MaterialsText.Text = "Reading the materials…";
            MaterialsPanel.Children.Clear();
            try
            {
                var model = await Task.Run(() => ModelFile.Open(key.ModelPath));
                var (list, finishes, warnings, forza) = await Vehicles.MaterialsAsync(model, key.Item2);
                if ((ModelPath, SelectedTurns()) != key) return;
                _materials = list;
                _finishList = finishes;
                _materialsOf = key;
                foreach (var gone in _finishes.Keys.Where(k => list.All(m => m.Name != k)).ToList()) _finishes.Remove(gone);
                MaterialsText.Text = string.Join(" ", warnings);
                ShowUpgrades(forza);
            }
            catch (Exception ex)
            {
                App.Log($"converter materials: {ex}");
                MaterialsText.Text = $"Could not read the materials: {ex.Message}";
                return;
            }
        }
        FillMaterials();
    }

    private static readonly Dictionary<string, string> FinishNames = new()
    {
        ["paint"] = "Paint", ["glass"] = "Glass", ["headlight"] = "Headlight", ["taillight"] = "Tail light", ["brakelight"] = "Brake light",
        ["indicator"] = "Indicator", ["marker"] = "Side marker", ["reverselight"] = "Reversing light", ["foglight"] = "Fog light", ["platelight"] = "Plate light", ["metal"] = "Metal",
        ["chrome"] = "Chrome", ["darkmetal"] = "Dark metal", ["enginemetal"] = "Engine metal", ["enginepaint"] = "Engine paint", ["softtrim"] = "Soft plastic",
        ["leather"] = "Leather", ["fabric"] = "Fabric", ["carpet"] = "Carpet", ["cabin"] = "Leather in the car's own colour", ["rubber"] = "Rubber", ["plastic"] = "Black plastic", ["livery"] = "Livery", ["gauges"] = "Working gauges", ["none"] = "None (left out)"
    };

    private void FillMaterials()
    {
        MaterialsPanel.Children.Clear();
        TexturesBox.Visibility = _materials?.Any(m => m.Picture) == true ? Visibility.Visible : Visibility.Collapsed;
        if (_materials == null) return;
        foreach (var m in _materials.Where(m => !m.Wheel))
        {
            var row = new Grid { ColumnSpacing = 10 };
            foreach (var w in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), new GridLength(110), new GridLength(170) }) row.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
            var c = m.Colour is { Length: >= 3 } k ? k : new[] { 0.5f, 0.5f, 0.5f };
            byte B(float v) => (byte)Math.Clamp(Math.Pow(Math.Clamp(v, 0, 1), 1 / 2.2) * 255, 0, 255);
            row.Children.Add(new Border { Width = 14, Height = 14, CornerRadius = new CornerRadius(3), VerticalAlignment = VerticalAlignment.Center, Background = new SolidColorBrush(Windows.UI.Color.FromArgb(255, B(c[0]), B(c[1]), B(c[2]))) });
            var name = new TextBlock { Text = m.Name.Length == 0 ? "(no name)" : m.Name, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
            Grid.SetColumn(name, 1);
            var count = new TextBlock { Text = $"{m.Triangles:N0} triangles", Opacity = 0.6, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(count, 2);
            var box = new ComboBox { ItemsSource = _finishList.Select(f => FinishNames.GetValueOrDefault(f, f)).ToList(), HorizontalAlignment = HorizontalAlignment.Stretch, Tag = m };
            box.SelectedIndex = Math.Max(0, _finishList.IndexOf(_finishes.GetValueOrDefault(m.Name, m.Guess)));
            AutomationProperties.SetName(box, $"Finish of {m.Name}");
            box.SelectionChanged += (_, _) => SetFinish(m, _finishList[Math.Max(0, box.SelectedIndex)]);
            Grid.SetColumn(box, 3);
            row.Children.Add(name);
            row.Children.Add(count);
            row.Children.Add(box);
            MaterialsPanel.Children.Add(row);
        }
        var wheels = _materials.Where(m => m.Wheel).Select(m => m.Name).ToList();
        if (wheels.Count > 0) MaterialsPanel.Children.Add(new TextBlock { Text = $"{string.Join(", ", wheels)}: the game car's wheels stay", Opacity = 0.6, TextWrapping = TextWrapping.Wrap });
    }

    private void SetFinish(CarMaterial m, string finish)
    {
        if (finish == m.Guess) _finishes.Remove(m.Name);
        else _finishes[m.Name] = finish;
        if ((ViewModeBox.SelectedItem as string) == "Part classes") RenderPreview();
    }

    /// <summary>The finish a material of the preview gets: the user's, the converter's, "wheel", or null when not read yet.</summary>
    private string? FinishOf(string material) =>
        _finishes.TryGetValue(material, out var f) ? f : _materials?.FirstOrDefault(m => m.Name == material) is { } m ? (m.Wheel ? "wheel" : m.Guess) : null;

    private static SDX.Color4 FinishColour(string finish) => finish switch
    {
        "paint" => new(0.75f, 0.12f, 0.1f, 1),
        "glass" => new(0.45f, 0.7f, 0.95f, 1),
        "headlight" or "foglight" or "reverselight" or "platelight" => new(1f, 0.95f, 0.6f, 1),
        "taillight" or "brakelight" => new(0.9f, 0.25f, 0.5f, 1),
        "indicator" or "marker" => new(1f, 0.55f, 0.1f, 1),
        "metal" => new(0.7f, 0.72f, 0.75f, 1),
        "rubber" => new(0.08f, 0.08f, 0.08f, 1),
        "livery" => new(0.95f, 0.95f, 0.95f, 1),
        "gauges" => new(0.2f, 0.75f, 0.4f, 1),
        "wheel" => new(0.95f, 0.6f, 0.1f, 1),
        "none" => new(0.2f, 0.2f, 0.22f, 1),
        // spread out a little, so that they can be told apart
        "chrome" => new(0.85f, 0.9f, 0.95f, 1),
        "darkmetal" => new(0.4f, 0.42f, 0.48f, 1),
        "enginemetal" => new(0.55f, 0.6f, 0.5f, 1),
        "enginepaint" => new(0.2f, 0.35f, 0.3f, 1),
        "leather" => new(0.55f, 0.32f, 0.18f, 1),
        "fabric" => new(0.35f, 0.4f, 0.6f, 1),
        "carpet" => new(0.35f, 0.25f, 0.4f, 1),
        "cabin" => new(0.7f, 0.5f, 0.3f, 1),
        "softtrim" => new(0.22f, 0.24f, 0.3f, 1),
        _ => new(0.3f, 0.32f, 0.35f, 1),
    };

    /// <summary>A pack was chosen while something else ran.</summary>
    private bool _packWaits;

    private void SetBusy(string? text)
    {
        _busy = text != null;
        if (!_busy && _packWaits)
        {
            _packWaits = false;
            DispatcherQueue.TryEnqueue(async () => { if (PackReader(ModelPath) is { } read) await ImportPackAsync(ModelPath, read); });
        }
        Busy.IsActive = _busy;
        BusyText.Text = text ?? "";
        UpdateButtons();
    }

    private void Show(InfoBarSeverity severity, string title, string message)
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private async void Browse_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in new[] { ".glb", ".gltf", ".obj", ".zip", ".rar", ".7z", ".yft", ".fbx" }) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) ModelBox.Text = file.Path;
    }

    private async void Forza_Click(object sender, RoutedEventArgs e)
    {
        if (await new ForzaCarDialog().PickAsync() is { } car) ModelBox.Text = car.Path;
    }

    private FivemCarDialog? _packDialog;
    private NfsCarDialog? _nfsDialog;

    /// <summary>A FiveM pack's car as a glTF. Asks which when there is a choice; null when the user cancels.</summary>
    private async Task<string?> FivemCarAsync(string path)
    {
        using var pack = await Fivem.OpenAsync(path);
        var car = pack.Cars[0];
        int livery = 0;
        if (pack.Cars.Count > 1 || car.Liveries > 0)
        {
            _packDialog = new FivemCarDialog(pack);
            (car, livery) = (await _packDialog.PickAsync(), _packDialog.Livery);
        }
        return car == null ? null : await Fivem.ToGlbAsync(pack, car, livery);
    }

    /// <summary>The same for a pack of Need for Speed cars.</summary>
    private async Task<string?> NfsCarAsync(string path)
    {
        var cars = await Nfs.CarsAsync(path);
        var car = cars[0];
        if (cars.Count > 1)
        {
            _nfsDialog = new NfsCarDialog(path, cars);
            car = await _nfsDialog.PickAsync();
        }
        return car == null ? null : await Nfs.ToGlbAsync(path, car);
    }

    /// <summary>Makes a glTF of a pack's car, which then is the model.</summary>
    private async Task ImportPackAsync(string path, Func<string, Task<string?>> read)
    {
        if (_busy) { _packWaits = true; return; }   // read when what runs is done
        SetBusy($"Reading {Path.GetFileName(path)}…");
        string? glb = null;
        try
        {
            glb = await read(path);
        }
        catch (Exception ex)
        {
            App.Log($"converter, pack: {ex}");
            Show(InfoBarSeverity.Error, $"Could not read {Path.GetFileName(path)}", ex.Message);
            return;
        }
        finally
        {
            _packDialog = null;
            _nfsDialog = null;
            SetBusy(null);
        }
        if (ModelPath == path) ModelBox.Text = glb ?? "";
    }

    /// <summary>What reads a file that is a pack of cars; null when it is a model.</summary>
    private Func<string, Task<string?>>? PackReader(string path) => ForzaCar(path) ? null : Fivem.IsPack(path) ? FivemCarAsync : Nfs.IsPack(path) ? NfsCarAsync : null;

    private void View_Click(object sender, RoutedEventArgs e) => ViewportPage.Open(ModelPath, Path.GetFileName(ModelPath));

    private async void ModelBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        UpdateButtons();
        ResultBar.IsOpen = false;
        _ = LoadPreviewAsync(ModelPath);
        _ = LoadEngineAsync();
        if (PackReader(ModelPath) is { } read)
        {
            await ImportPackAsync(ModelPath, read);
            return;
        }
        if (!File.Exists(ModelPath) || !App.Settings.GameFolderValid) return;
        int asked = ++_asked;
        if (!_asksFor) _donor = null;
        DonorList.ItemsSource = null;
        DonorText.Text = "Looking for the best matches…";
        UpdateButtons();
        try
        {
            var path = ModelPath;
            var model = await Task.Run(() => ModelFile.Open(path));
            var near = await Vehicles.DonorsAsync(model);
            var all = (await Vehicles.AllAsync()).ToDictionary(v => v.Name);
            if (asked != _asked) return;
            DonorList.ItemsSource = near.Where(d => all.ContainsKey(d.Name)).Take(12).Select(d => new DonorRow
            {
                Vehicle = all[d.Name], Match = $"{Math.Clamp(100 - d.Off * 50, 0, 100):0}% match",
                Detail = $"{d.Length:0.0} m long, {d.Wheelbase:0.00} m between the axles{(d.OtherDoors ? d.Doors == 2 ? ", four doors" : ", two doors" : "")}"
            }).ToList();
            if (_donor == null) DonorList.SelectedIndex = 0;
            else Choose(_donor);
        }
        catch (Exception ex)
        {
            App.Log($"converter matches: {ex}");
            if (asked == _asked) DonorText.Text = $"No matches ({ex.Message}). Pick a vehicle yourself.";
        }
    }

    private async Task LoadPreviewAsync(string path)
    {
        var asked = ++_previewAsked;
        _workshop = null;
        if (_materialsOf?.Path != path) { _materials = null; _materialsOf = null; _finishes.Clear(); ShowUpgrades(null); }
        ClearPreview();
        StatsText.Text = "No model loaded";
        PreviewEmpty.Visibility = Visibility.Visible;
        WarnAboutModel(File.Exists(path) ? path : "", null);
        if (!File.Exists(path) || Path.GetExtension(path).ToLowerInvariant() is not (".glb" or ".gltf" or ".zip") || PackReader(path) != null) return;
        PreviewBusy.IsActive = true;
        try
        {
            var opened = await Task.Run(() => ModelFile.Open(path));
            var snapshot = await Task.Run(() => CarWorkshopReport.Read(opened));
            if (asked != _previewAsked) return;
            _workshop = snapshot;
            StatsText.Text = FormatStats(snapshot.Stats);
            // a car of Forza comes in its own parts, whatever its names
            if (!ForzaCar(path)) WarnAboutModel(path, snapshot);
            PreviewEmpty.Visibility = Visibility.Collapsed;
            if (Step == 0) WorkshopHint.Text = $"Imported {Path.GetFileName(path)}. Next: the game car it replaces.";
            // the classes come from the converter: read them for the preview's Part classes
            _ = Task.Run(async () => { try { var (list, f, _, forza) = await Vehicles.MaterialsAsync(opened, SelectedTurnsSafe); DispatcherQueue.TryEnqueue(() => { if (asked == _previewAsked && _materials == null) { _materials = list; ShowUpgrades(forza); _finishList = f; _materialsOf = (path, SelectedTurnsSafe); RenderPreview(); } }); } catch (Exception ex) { App.Log($"converter classes: {ex}"); } });
            EnsurePreview();
            RenderPreview();
            PutGrid();
            _orbit.Frame(snapshot.Scene.Bounds);
        }
        catch (Exception ex)
        {
            if (asked != _previewAsked) return;
            App.Log($"converter preview: {ex}");
            Show(InfoBarSeverity.Error, "Could not read the model", ex.Message);
        }
        finally
        {
            if (asked == _previewAsked) PreviewBusy.IsActive = false;
        }
    }

    private static bool ForzaCar(string path) => Forza.IsCarFile(path);

    private static string FormatStats(CarWorkshopStats s) =>
        $"{s.Triangles:N0} triangles · {s.Vertices:N0} vertices\n" +
        $"{s.Parts:N0} parts · {s.Materials:N0} materials\n" +
        $"{s.Length:0.00} m long · {s.Width:0.00} m wide · {s.Height:0.00} m high\n" +
        $"{s.Wheels} wheels · wheelbase {s.Wheelbase?.ToString("0.00") ?? "—"} m · track {s.Track?.ToString("0.00") ?? "—"} m\n" +
        $"Interior {s.InteriorTriangles:N0} triangles · {s.Units}";

    private void ClearPreview()
    {
        foreach (var mesh in _previewMeshes) _previewViewport?.Items.Remove(mesh);
        _previewMeshes.Clear();
    }

    private void RenderPreview()
    {
        ClearPreview();
        if (_workshop == null || _previewViewport == null) return;
        bool wire = (ViewModeBox.SelectedItem as string) == "Wireframe";
        foreach (var mesh in _workshop.Scene.Meshes)
        {
            var source = _workshop.Scene.Materials[mesh.MaterialIndex];
            var view = new MeshGeometryModel3D
            {
                Geometry = mesh.Geometry,
                Material = PreviewMaterial(source, mesh),
                CullMode = source.DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back,
                IsTransparent = mesh.Transparent,
                RenderWireframe = wire,
                WireframeColor = Color.FromArgb(255, 90, 170, 255)
            };
            _previewMeshes.Add(view);
            _previewViewport.Items.Add(view);
        }
    }

    private PhongMaterial PreviewMaterial(ViewMaterial source, ViewMesh mesh)
    {
        var mode = ViewModeBox.SelectedItem as string ?? "Material";
        var material = SceneBuilder.CreateMaterial(source, mode == "Material", reused: true);
        if (mode == "Part classes" && FinishOf(source.Name) is { } finish)
        {
            material.DiffuseColor = FinishColour(finish);
            material.AmbientColor = new SDX.Color4(0.1f, 0.1f, 0.1f, 1);
        }
        else if (mode == "Part classes")
        {
            unchecked
            {
                int h = mesh.Piece.GetHashCode();
                material.DiffuseColor = new SDX.Color4(0.25f + ((h >> 1) & 3) * 0.12f, 0.3f + ((h >> 4) & 3) * 0.1f,
                    0.35f + ((h >> 7) & 3) * 0.1f, 1);
                material.AmbientColor = new SDX.Color4(0.1f, 0.1f, 0.1f, 1);
            }
        }
        return material;
    }

    private void ViewMode_SelectionChanged(object sender, SelectionChangedEventArgs e) => RenderPreview();

    private async void WorkshopSteps_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args) => await ShowStepAsync();

    /// <summary>The Configure step's own swap-ends box: the same setting as the workshop panel's.</summary>
    private void SwapEndsLeft_Changed(object sender, RoutedEventArgs e)
    {
        if (SwapEndsBox.IsChecked != SwapEndsLeft.IsChecked) SwapEndsBox.IsChecked = SwapEndsLeft.IsChecked;
    }

    private void Orientation_Changed(object sender, RoutedEventArgs e)
    {
        if (SwapEndsLeft != null && SwapEndsLeft.IsChecked != SwapEndsBox.IsChecked) SwapEndsLeft.IsChecked = SwapEndsBox.IsChecked;
        SelectedTurnsSafe = SelectedTurns();
        UpdateButtons();
    }

    /// <summary>The turn chosen when the preview was read, for a worker thread.</summary>
    private int SelectedTurnsSafe;

    private int SelectedTurns()
    {
        int turns = Math.Clamp(TurnBox.SelectedIndex, 0, 3);
        return SwapEndsBox.IsChecked == true ? (turns + 2) % 4 : turns;
    }

    private void DonorList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (DonorList.SelectedItem is DonorRow row) Choose(row.Vehicle);
    }

    private async void Other_Click(object sender, RoutedEventArgs e)
    {
        var dialog = new PartPickerDialog(withPart: false, first: _donor);
        if (await dialog.PickAsync() && dialog.Vehicle is { } v)
        {
            Choose(v);
            _asksFor = true;
        }
    }

    private void Choose(VehicleInfo vehicle)
    {
        _donor = vehicle;
        DonorText.Text = AddOnCheck.IsChecked == true ? $"Built on the {vehicle.Title}, which stays as it is" : $"Replaces the {vehicle.Title}";
        DonorList.SelectedItem = (DonorList.ItemsSource as List<DonorRow>)?.FirstOrDefault(r => r.Vehicle.Name == vehicle.Name);
        AddOn_Changed(this, new RoutedEventArgs());   // the name's rules go by the donor's
    }

    /// <summary>The model name of the new car the converted one becomes, or null when it replaces the donor.</summary>
    private string? AddOnName => AddOnCheck.IsChecked == true ? AddOnBox.Text.Trim() : null;

    private void AddOn_Changed(object sender, RoutedEventArgs e)
    {
        bool on = AddOnCheck.IsChecked == true;
        AddOnBox.Visibility = AddOnText.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (on && AddOnBox.Text.Length == 0 && _donor != null) AddOnBox.Text = SuggestedName(_donor.Name);
        if (_donor != null)
        {
            DonorText.Text = on ? $"Built on the {_donor.Title}, which stays as it is" : $"Replaces the {_donor.Title}";
            AddOnText.Text = Vehicles.AddOnProblem(AddOnBox.Text.Trim(), _donor.Name) ?? $"Spawn it as {AddOnBox.Text.Trim()}.";
        }
        else AddOnText.Text = "Choose the game car it is built on.";
        UpdateButtons();
    }

    /// <summary>A model name from the model's file name that fits in the donor's.</summary>
    private string SuggestedName(string donor)
    {
        var stem = new string(Path.GetFileNameWithoutExtension(ModelPath).ToLowerInvariant().Where(c => c is >= 'a' and <= 'z' or >= '0' and <= '9').ToArray());
        stem = stem.TrimStart('0', '1', '2', '3', '4', '5', '6', '7', '8', '9');
        if (stem.Length == 0) stem = "addon";
        stem = stem[..Math.Min(stem.Length, donor.Length)];
        return stem == donor ? stem[..^1] + "x" : stem;
    }

    // ---------- the engine's sound (Forza's cars) ----------

    private int _engineAsked;
    /// <summary>Forza's own sounds, and not those of a sound mod.</summary>
    private bool _vanillaSounds;

    private async void SoundsBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (SoundsBox.SelectedIndex < 0 || _vanillaSounds == (SoundsBox.SelectedIndex == 1)) return;
        _vanillaSounds = SoundsBox.SelectedIndex == 1;
        await LoadEngineAsync();
    }

    /// <summary>What the car shown is heard with, from <see cref="EngineSounds.LookAsync"/>.</summary>
    private ForzaEngine? _engineFound;

    private void ShowEngineCard()
    {
        EngineCard.Visibility = Step == 1 && ModelChosen ? Visibility.Visible : Visibility.Collapsed;
        UpgradesCard.Visibility = Step == 1 && UpgradesText.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    // ---------- the car's upgrades (Forza's cars) ----------

    /// <summary>Says which upgrades a Forza car brings, and what of it a mod changed.</summary>
    private void ShowUpgrades(System.Text.Json.Nodes.JsonNode? forza)
    {
        var all = Vehicles.UpgradesOf(forza).Where(u => u.Kind != "body").ToList();
        string Counted(IEnumerable<ForzaUpgrade> of) => string.Join(", ", of.GroupBy(u => CarOptions.KindName(u.Kind)).Select(g => g.Count() == 1 ? g.Key.ToLowerInvariant() : $"{g.Key.ToLowerInvariant()} ({g.Count()})"));
        var (own, mods, swaps) = (all.Where(u => !u.Original).ToList(), all.Where(u => u.Modified && !u.Original).ToList(), all.Where(u => u is { Original: true, Slot: not null }).ToList());
        var said = new List<string>();
        if (own.Count > 0) said.Add($"{own.Count} upgrade{(own.Count == 1 ? " comes" : "s come")} with it for the tuning shops: {Counted(own)}.");
        if (mods.Count > 0) said.Add($"From a mod: {Counted(mods)}.");
        if (swaps.Count > 0) said.Add($"A mod changed the car's {Counted(swaps)}; Forza's own {(swaps.Count == 1 ? "is" : "are")} kept too. If the car lacks one, put one on it in the Part Editor's Upgrades tab.");
        UpgradesText.Text = string.Join(" ", said);
        ModsBox.Visibility = swaps.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        ModsBox.SelectedIndex = (bool?)forza?["shell"] == true ? 1 : 0;
        SidePanel.Visibility = (string?)forza?["wheel"] == "right" ? Visibility.Visible : Visibility.Collapsed;
        KeepSideBox.IsChecked = Forza.KeepsSide(ModelPath);
        PopUpsBox.Visibility = forza?["popUps"] != null ? Visibility.Visible : Visibility.Collapsed;
        PopUpsBox.IsChecked = !Forza.LampsShut(ModelPath);
        ShowEngineCard();
    }

    /// <summary>Reads a right-hand-drive car again, with its cabin as it is or mirrored.</summary>
    private async void KeepSide_Changed(object sender, RoutedEventArgs e)
    {
        var keep = KeepSideBox.IsChecked == true;
        if (SidePanel.Visibility != Visibility.Visible || Forza.KeepsSide(ModelPath) == keep) return;
        Forza.KeepSide(ModelPath, keep);
        await LoadPreviewAsync(ModelPath);
    }

    /// <summary>Reads a car with pop-up headlights again, with them up or shut.</summary>
    private async void PopUps_Changed(object sender, RoutedEventArgs e)
    {
        var shut = PopUpsBox.IsChecked != true;
        if (PopUpsBox.Visibility != Visibility.Visible || Forza.LampsShut(ModelPath) == shut) return;
        Forza.ShutTheLamps(ModelPath, shut);
        await LoadPreviewAsync(ModelPath);
    }

    /// <summary>Looks for what the car is heard with, and fills the two lists.</summary>
    private async Task LoadEngineAsync()
    {
        int asked = ++_engineAsked;
        _engineFound = null;
        EngineBox.Items.Clear();
        ExhaustBox.Items.Clear();
        ShowEngineCard();
        var zip = ModelPath;
        if (!ModelChosen) return;
        SoundsBox.Visibility = Forza.HasModdedSounds ? Visibility.Visible : Visibility.Collapsed;
        SoundsBox.SelectedIndex = _vanillaSounds ? 1 : 0;
        EngineText.Text = "Looking for the car's engine sound…";
        try
        {
            var found = await EngineSounds.LookAsync(zip, _vanillaSounds);
            if (asked != _engineAsked) return;
            _engineFound = found;
            Fill(EngineBox, found.Engine, found.Packs, "_Eng");
            Fill(ExhaustBox, found.Exhaust, found.Packs, "_Exh", found.LevelFiles != null ? ", with its upgrades" : "");
            EngineText.Text = About(found);
        }
        catch (Exception ex)
        {
            if (asked != _engineAsked) return;
            App.Log($"converter engine: {ex}");
            EngineText.Text = $"The engine sounds can't be read: {ex.Message}";
        }
    }

    private static void Fill(ComboBox box, EngineChannel? own, List<EnginePack> packs, string kind, string upgrades = "")
    {
        // an engine's place gets engines and an exhaust's exhausts, or whatever there is when there are none
        if (packs.Where(p => p.GtaV || p.Name.EndsWith(kind, StringComparison.OrdinalIgnoreCase)).ToList() is { Count: > 0 } fits) packs = fits;
        box.Items.Add(new ComboBoxItem { Content = "The game car's own" });
        if (own?.File != null) box.Items.Add(new ComboBoxItem { Content = $"This car's own ({own.Name}{upgrades})", Tag = own.File });
        // those most like the car's own come first: the same engine, then the same maker's
        var words = (own?.Name ?? "").Split('_');
        foreach (var p in packs.Where(p => p.File != own?.File)
                     .OrderByDescending(p => p.GtaV).ThenByDescending(p => p.Name.Split('_').Zip(words).TakeWhile(w => w.First.Equals(w.Second, StringComparison.OrdinalIgnoreCase)).Count())
                     .ThenBy(p => p.Name, StringComparer.OrdinalIgnoreCase))
            box.Items.Add(new ComboBoxItem { Content = p.GtaV ? $"{p.Name} (GTA V)" : p.Name, Tag = p.File });
        box.SelectedIndex = own?.File != null ? 1 : 0;
    }

    private static string About(ForzaEngine found)
    {
        bool engine = found.Engine?.File != null, exhaust = found.Exhaust?.File != null;
        var others = found.Packs.Count == 0 ? "" : " You can also choose another engine here.";
        const string room = " Installing it makes a changed copy of the game's sounds, which takes 28 GB on the mods folder's drive.";
        // Forza's exhaust upgrades go on the game's: stock, then its three exhaust upgrades
        var levels = found.LevelFiles != null
            ? $" Its exhaust is Forza's Race exhaust, and with the game's exhaust upgrades it sounds as in Forza: stock {Short(0)}, then {Short(1)}, {Short(2)} and {Short(3)}."
            : exhaust && !found.Packs.Any(p => p.GtaV && p.File == found.Exhaust!.File) ? " Its exhaust is the one of Forza's most upgrade." : "";
        string Short(int i) => found.ExhaustLevels![i].Name ?? "none";
        if (engine && exhaust) return $"The car's own engine and exhaust come with it.{levels}{room}";
        if (found.Engine == null && found.Exhaust == null) return found.Packs.Count == 0 ? "Choose a folder with engine sounds of Forza Horizon 6 or of GTA V cars (.awc)." : $"No engine sound came with this car.{others}";
        if (engine || exhaust) return $"The car's own {(engine ? "engine" : "exhaust")} comes with it, but Forza has no {(engine ? "exhaust" : "engine")} sound for it.{others}{room}";
        return $"The car's own sound isn't in Forza's folder. Choose the folder it is in.{others}";
    }

    private EngineSound? ChosenEngine()
    {
        if (!ModelChosen) return null;
        var (engine, exhaust) = ((EngineBox.SelectedItem as ComboBoxItem)?.Tag as string, (ExhaustBox.SelectedItem as ComboBoxItem)?.Tag as string);
        // the car's own exhaust comes with its upgrades; another pack is the same at every upgrade
        var levels = exhaust != null && exhaust == _engineFound?.Exhaust?.File ? _engineFound.LevelFiles : null;
        if (engine == null && exhaust == null) return null;
        // so do its intake, its speeds and its blow-off valve with the car's own engine
        return engine != null && engine == _engineFound?.Engine?.File
            ? new(engine, exhaust, levels, _engineFound.Intake?.File, _engineFound.Scale, _engineFound.Valve, _vanillaSounds, BlowOff.HasTurbo(engine) ? _engineFound.Turbo : null)
            : new(engine, exhaust, levels, Vanilla: _vanillaSounds);
    }

    private async void EngineFolder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        if (await picker.PickSingleFolderAsync() is not { } picked) return;
        App.Settings.ForzaSounds = picked.Path;
        App.Settings.Save();
        await LoadEngineAsync();
    }

    private async void Convert_Click(object sender, RoutedEventArgs e) => await ConvertAsync();

    private async Task ConvertAsync()
    {
        if (_donor is not { } donor || _busy) return;
        SetBusy($"Reading {Path.GetFileName(ModelPath)}…");
        ResultBar.IsOpen = false;
        try
        {
            var path = ModelPath;
            // as they are set now: another model may be picked while this one is converted
            var (addOn, sound, mods) = (AddOnName, ChosenEngine(), ModsBox.Visibility == Visibility.Visible ? ModsBox.SelectedIndex == 1 : (bool?)null);
            bool rims = OwnRimsBox.IsChecked == true, tyres = OwnTyresBox.IsChecked == true;
            var model = await Task.Run(() => ModelFile.Open(path));
            var name = ModInstaller.NameOf(Path.GetFileNameWithoutExtension(model));
            SetBusy($"Fitting it to the {donor.Title}…");
            var car = await Vehicles.SplitAsync(model, donor, new[] { "wheels", "uniform", "bounds", "none" }[Math.Max(0, FitBox.SelectedIndex)],
                SelectedTurns(), name, _finishes, TexturesBox.IsChecked == true);
            car = rims ? car with { OwnTyre = tyres } : car with { OwnWheel = null };
            _asksFor = false;
            PartsPage.Open(donor, car, addOn != null ? $"{name}-as-{addOn}" : $"{name}-on-{donor.Name}", addOn, sound, mods);
        }
        catch (Exception ex)
        {
            App.Log($"converter: {ex}");
            Show(InfoBarSeverity.Error, "Could not convert it", ex.Message);
        }
        finally
        {
            SetBusy(null);
        }
    }
}
