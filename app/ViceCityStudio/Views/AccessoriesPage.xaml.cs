using System.Text.Json;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

public sealed record AccessoryRow(string Name, string Mode, string Faces, string Points, string Contacts);

/// <summary>Build individual replacements without editing a character or the open mod.</summary>
public sealed partial class AccessoriesPage : Page
{
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private PersonView? _view;
    private ViewScene? _scene;
    private readonly NumberBox[] _scale, _move;
    private readonly FileField _source, _reference, _atlas, _normal, _packed, _second;
    private readonly Dictionary<string, (FileField Mesh, ComboBox Factor)> _layers = new();
    private AccessoryResult? _result;
    private bool _loading, _busy;
    private int _display;
    private string? _shown;
    private string FitId => Fit.SelectedIndex == 0 ? "mr1" : "fr1";
    private bool Watch => Kind.SelectedIndex == 0;
    private AccessorySlot? Target => Slot.SelectedItem as AccessorySlot;

    public AccessoriesPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += () => FrameModel();
        _scale = Triplet(Scales, 1, "Scale");
        _move = Triplet(Offsets, 0, "Move");
        _source = Field(SourcePanel, "Source GLB");
        _atlas = Field(MapsPanel, "Diffuse atlas · required", true);
        _normal = Field(MapsPanel, "Normal · RG", true);
        _packed = Field(MapsPanel, "Specular · packed", true);
        _second = Field(MapsPanel, "Specular 2 · packed", true);
        _reference = Field(ReferencePanel, "Contact reference · optional GLB");
        foreach (var key in Accessories.Keys)
        {
            var row = new Grid { ColumnSpacing = 6 };
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var host = new StackPanel();
            var factor = new ComboBox
            {
                ItemsSource = new[] { "Default", "1×", "2×", "3×", "4×" }, SelectedIndex = 0,
                VerticalAlignment = VerticalAlignment.Bottom, MinWidth = 92
            };
            AutomationProperties.SetName(factor, $"{key} capacity multiplier");
            Grid.SetColumn(factor, 1);
            row.Children.Add(host);
            row.Children.Add(factor);
            LayerFields.Children.Add(row);
            _layers[key] = (Field(host, key), factor);
            factor.SelectionChanged += (_, _) => Changed();
        }
        Kind.ItemsSource = Accessories.Categories;
        Fit.ItemsSource = new[] { "Male · mr1", "Female · fr1" };
        Placement.ItemsSource = new[] { "Fit to replacement", "Keep body coordinates (metres)" };
        Kind.SelectedIndex = Fit.SelectedIndex = Placement.SelectedIndex = 0;
        Kind.SelectionChanged += CategoryChanged;
        Fit.SelectionChanged += CategoryChanged;
        Slot.SelectionChanged += (_, _) => { if (!_loading) UpdateSlot(); };
        Placement.SelectionChanged += (_, _) => Changed();
        Body.TextChanging += (_, _) => Changed();
        Exact.Click += (_, _) => Changed();
        KeepPicture.Click += (_, _) => Changed();
        Turn.ValueChanged += (_, _) => Changed();
        Colours.ValueChanged += (_, _) => Changed();
        Loaded += PageLoaded;
        Unloaded += (_, _) => ReleaseViewport();
    }

    private NumberBox[] Triplet(Grid grid, double initial, string name)
    {
        return Enumerable.Range(0, 3).Select(i =>
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            var box = new NumberBox { Value = initial, SmallChange = 0.001, MinWidth = 0 };
            AutomationProperties.SetName(box, $"{name} {"XYZ"[i]}");
            box.ValueChanged += (_, _) => Changed();
            Grid.SetColumn(box, i);
            grid.Children.Add(box);
            return box;
        }).ToArray();
    }

    private sealed class FileField(StackPanel host, Button button, TextBlock caption, Image? preview, Button clear)
    {
        public string? File { get; private set; }
        public void Set(string? file)
        {
            File = file;
            caption.Text = file == null ? "Choose file…" : Path.GetFileName(file);
            ToolTipService.SetToolTip(button, file ?? "Browse");
            clear.IsEnabled = file != null;
            if (preview != null)
            {
                preview.Source = file == null ? null : new BitmapImage(new Uri(file)) { DecodePixelWidth = 80 };
                preview.Visibility = Visible(file != null);
            }
        }
        public void Enable(bool enabled) => host.Visibility = Visible(enabled);
    }

    private FileField Field(StackPanel parent, string title, bool png = false)
    {
        var host = new StackPanel { Spacing = 3 };
        host.Children.Add(new TextBlock { Text = title, FontSize = 12 });
        var row = new Grid { ColumnSpacing = 4 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var image = png ? new Image { Width = 34, Height = 34 } : null;
        if (image != null) row.Children.Add(image);
        var caption = new TextBlock { TextTrimming = TextTrimming.CharacterEllipsis };
        var button = new Button { Content = caption, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left };
        var clear = new Button { Content = new SymbolIcon(Symbol.Cancel), Padding = new Thickness(6) };
        Grid.SetColumn(button, 1);
        Grid.SetColumn(clear, 2);
        AutomationProperties.SetName(button, $"Choose {title}");
        AutomationProperties.SetName(clear, $"Clear {title}");
        ToolTipService.SetToolTip(clear, $"Clear {title}");
        row.Children.Add(button);
        row.Children.Add(clear);
        host.Children.Add(row);
        parent.Children.Add(host);
        var field = new FileField(host, button, caption, image, clear);
        field.Set(null);
        button.Click += async (_, _) =>
        {
            try
            {
                if (await PickAsync(png ? ".png" : ".glb") is { } path) { field.Set(path); Changed(); }
            }
            catch (Exception ex) { Error(ex); }
        };
        clear.Click += (_, _) => { field.Set(null); Changed(); };
        return field;
    }

    private static async Task<string?> PickAsync(string extension)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(extension);
        return (await picker.PickSingleFileAsync())?.Path;
    }

    private static Visibility Visible(bool yes) => yes ? Visibility.Visible : Visibility.Collapsed;

    private void Error(Exception ex)
    {
        Notice.Severity = InfoBarSeverity.Error;
        Notice.Title = "Accessory Editor";
        Notice.Message = ex.Message;
        Notice.IsOpen = true;
    }

    private void Changed()
    {
        if (_loading || _busy) return;
        _display++;
        Notice.IsOpen = ShowFolder.IsEnabled = false;
        _result = null;
        _shown = null;
        Levels.ItemsSource = null;
        Levels.Visibility = CameraTools.Visibility = Visibility.Collapsed;
        Welcome.Visibility = Visibility.Visible;
        _view?.Clear();
        _scene = null;
        Details.Text = "Preview checks packed geometry. Build files writes a new work folder without installing anything.";
    }

    private void Busy(bool busy, string text = "")
    {
        _busy = busy;
        Tools.IsEnabled = Editor.IsEnabled = !busy;
        Inspect.IsEnabled = Build.IsEnabled = !busy && Target != null;
        Progress.Visibility = Visible(busy);
        if (busy) Details.Text = text;
    }

    private string? _game;
    private async void PageLoaded(object sender, RoutedEventArgs e)
    {
        if (_busy) return;
        if (Slot.ItemsSource == null || _game != App.Settings.GameFolder)
            await LoadSlotsAsync();
        else if (Levels.SelectedItem is AccessoryRow row)
            await DisplayAsync(row.Name);
    }

    private void Weights_Click(object sender, RoutedEventArgs e)
    {
        string model = Kind.SelectedIndex == 3 ? $"hand_{FitId}_000_nude_cull" : $"head_{FitId}_base_000_m_full";
        var donors = Body.Text.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (!donors.Contains(model)) Body.Text = string.Join(", ", donors.Append(model));
        Adjust.IsExpanded = true;
    }

    private async void CategoryChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loading) return;
        _reference.Set(null);
        for (int i = 0; i < 3; i++) { _scale[i].Value = 1; _move[i].Value = 0; }
        Turn.Value = 0;
        Body.Text = "";
        foreach (var (mesh, factor) in _layers.Values) { mesh.Set(null); factor.SelectedIndex = 0; }
        await LoadSlotsAsync();
    }

    private async Task LoadSlotsAsync(AccessoryPlan? plan = null)
    {
        Changed();
        _loading = true;
        Busy(true, "Reading compatible replacement slots…");
        try
        {
            if (plan != null)
            {
                var fit = plan.Replaces.Split('_').FirstOrDefault(s => s is "mr1" or "fr1")
                    ?? throw new ToolException("Choose a plan for mr1 or fr1.");
                Kind.SelectedIndex = Accessories.Category(plan.Replaces);
                Fit.SelectedIndex = fit == "mr1" ? 0 : 1;
            }
            Slot.ItemsSource = null;
            Room.Text = "";
            MapsPanel.Visibility = Visible(Watch);
            Jewelry.Visibility = Visible(!Watch);
            Weights.Visibility = Visible(Kind.SelectedIndex is 3 or 4);
            Weights.Content = Kind.SelectedIndex == 3 ? "Add hand weights" : "Add head weights";
            Guide.Text = Watch
                ? "Choose a watch slot, a local model and its atlas. Supply lighter meshes under Level overrides if needed."
                : "Choose a slot and a model. Add a reference in the same coordinates to count triangle contacts.";
            if (!App.Settings.GameFolderValid) throw new ToolException("Choose a game folder in Setup first.");
            var (slots, skipped) = await Accessories.SlotsAsync(FitId, Kind.SelectedIndex);
            _game = App.Settings.GameFolder;
            Slot.ItemsSource = slots;
            Slot.SelectedItem = plan == null ? slots.FirstOrDefault() : slots.Find(s => s.Model == plan.Replaces);
            if (plan != null && Target == null) throw new ToolException($"No compatible slot for {plan.Replaces}.");
            if (plan?.Watch?.Specular2 != null && Target?.Specular2 == false)
                throw new ToolException("This slot has no Specular 2 map. Choose a compatible watch.");
            if (plan != null) Populate(plan);
            if (skipped > 0) Guide.Text += $" {skipped} incompatible slot(s) hidden.";
        }
        catch (Exception ex) { Slot.SelectedItem = null; Error(ex); }
        finally
        {
            _loading = false;
            UpdateSlot(false);
            Busy(false);
        }
    }

    private void UpdateSlot(bool changed = true)
    {
        if (changed) Changed();
        Inspect.IsEnabled = Build.IsEnabled = !_busy && Target != null;
        _second.Enable(Target?.Specular2 == true);
        if (Target is not { } slot)
        {
            Room.Text = "No compatible slot selected. Try a different fit or category.";
            return;
        }
        Room.Text = slot.Model + "\n" + (slot.Levels is { } levels
            ? "Stock faces   " + string.Join("   ", levels.Select(p => $"{p.Key} {p.Value.Triangles:N0}")) +
              (slot.Specular2 ? "" : "\nThis model has no Specular 2 slot.")
            : $"Stock capacity at the highest level   {slot.Room:N0} faces");
        foreach (var (key, (mesh, factor)) in _layers)
        {
            bool available = slot.Levels == null || slot.Levels.ContainsKey(key);
            mesh.Enable(available);
            factor.IsEnabled = available;
        }
        if (!Notice.IsOpen) Details.Text = Watch ? "Exact levels only. The watch uses its own four-bone rig." :
            "Preview shows neutral geometry. Contact counts need a reference in the same space.";
    }

    private void Populate(AccessoryPlan p)
    {
        _source.Set(p.Source);
        _atlas.Set(p.Watch?.Atlas);
        _normal.Set(p.Watch?.Normal);
        _packed.Set(p.Watch?.Specular);
        _second.Set(p.Watch?.Specular2);
        _reference.Set(p.AccessoryLod?.Reference);
        for (int i = 0; i < 3; i++)
        {
            _scale[i].Value = p.Scale?[i] ?? 1;
            _move[i].Value = p.Move?[i] ?? 0;
        }
        Turn.Value = p.Turn;
        Colours.Value = p.Colours;
        Body.Text = string.Join(", ", p.Body ?? []);
        KeepPicture.IsChecked = p.KeepPicture;
        Exact.IsChecked = p.AccessoryLod?.Exact == true;
        Placement.SelectedIndex = p.AccessoryLod?.BodySpace == true ? 1 : 0;
        foreach (var (key, (mesh, factor)) in _layers)
        {
            var layer = p.AccessoryLod?.Levels?.GetValueOrDefault(key);
            mesh.Set(layer?.Source);
            factor.SelectedIndex = layer?.Factor ?? 0;
        }
        Advanced.IsExpanded = p.AccessoryLod?.Levels?.Count > 0;
    }

    private AccessoryPlan Plan()
    {
        var target = Target ?? throw new ToolException("Choose a compatible slot first.");
        static string? Check(string? file, string ext)
        {
            if (file != null && (!File.Exists(file) || !Path.GetExtension(file).Equals(ext, StringComparison.OrdinalIgnoreCase)))
                throw new ToolException($"Choose an existing {ext} file for {file}.");
            return file;
        }
        var source = Check(_source.File, ".glb") ?? throw new ToolException("Choose the source GLB.");
        var levels = new Dictionary<string, AccessoryLayer>();
        foreach (var (key, (mesh, factor)) in _layers)
        {
            if ((target.Levels != null && !target.Levels.ContainsKey(key)) || (mesh.File == null && factor.SelectedIndex <= 0)) continue;
            levels[key] = new(Check(mesh.File, ".glb"), factor.SelectedIndex > 0 ? factor.SelectedIndex : null);
        }
        var options = new AccessoryOptions(levels, !Watch && Exact.IsChecked == true, Check(_reference.File, ".glb"), !Watch && Placement.SelectedIndex == 1);
        if (Watch)
        {
            var maps = new WatchMaps(Check(_atlas.File, ".png") ?? throw new ToolException("Choose an opaque diffuse atlas."),
                Check(_normal.File, ".png"), Check(_packed.File, ".png"), target.Specular2 ? Check(_second.File, ".png") : null);
            return new(source, target.Model, maps, options, null, null, 0);
        }
        if (_scale.Any(s => !double.IsFinite(s.Value) || s.Value <= 0) || _move.Any(s => !double.IsFinite(s.Value)) || !double.IsFinite(Turn.Value)
            || !double.IsFinite(Colours.Value) || Colours.Value % 1 != 0)
            throw new ToolException("Use positive scales, numeric offsets and rotation, and a whole colour count.");
        return new(source, target.Model, null, options, _scale.Select(b => b.Value).ToArray(), _move.Select(b => b.Value).ToArray(),
            Turn.Value, (int)Colours.Value, Body.Text.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries), KeepPicture.IsChecked == true);
    }

    private async void Open_Click(object sender, RoutedEventArgs e)
    {
        try { if (await PickAsync(".json") is { } path) await LoadSlotsAsync(await Accessories.ReadAsync(path)); }
        catch (Exception ex) { Error(ex); }
    }

    private async void Save_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var plan = Plan();
            var picker = new FileSavePicker { SuggestedFileName = plan.Replaces };
            WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
            picker.FileTypeChoices.Add("Accessory plan", new List<string> { ".json" });
            if (await picker.PickSaveFileAsync() is { } file)
            {
                await File.WriteAllTextAsync(file.Path, JsonSerializer.Serialize(plan, Accessories.Json));
                Details.Text = $"Plan saved to {file.Path}";
            }
        }
        catch (Exception ex) { Error(ex); }
    }

    private async void Folder_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            if (_result != null) await Windows.System.Launcher.LaunchFolderAsync(await Windows.Storage.StorageFolder.GetFolderFromPathAsync(_result.Folder));
        }
        catch (Exception ex) { Error(ex); }
    }

    private async void Inspect_Click(object sender, RoutedEventArgs e) => await RunAsync(false);
    private async void Build_Click(object sender, RoutedEventArgs e) => await RunAsync(true);

    private async Task RunAsync(bool export)
    {
        if (_busy) return;
        Changed();
        try
        {
            var plan = Plan();
            Busy(true, export ? "Writing and checking the native files…" : "Packing and reading back the levels…");
            var result = await Accessories.BuildAsync(plan, export);
            // NumberBox and text events may be queued while controls are populated.
            // Only reject a result if the actual plan changed during the build.
            if (JsonSerializer.Serialize(plan, Accessories.Json) != JsonSerializer.Serialize(Plan(), Accessories.Json))
                throw new ToolException("The inputs changed during the build. Preview again.");
            _result = result;
            var rows = new List<AccessoryRow> { new("Source", "Fitted", "—", "—", "—") };
            foreach (var key in Accessories.Keys.Concat(result.Levels.Keys).Distinct())
            {
                if (!result.Levels.TryGetValue(key, out var level)) continue;
                var fit = level.Fit;
                rows.Add(new(key, level.Manual ? "Manual" : fit.Attempt == 0 ? "Exact" : "Reduced",
                    $"{level.Triangles:N0} / {fit.TriangleCap:N0}", $"{fit.UsedVertices:N0} / {fit.VertexCap:N0}", level.ReferencePairs?.ToString("N0") ?? "—"));
            }
            Levels.ItemsSource = rows;
            Levels.Visibility = Visibility.Visible;
            Levels.SelectedIndex = 1;
            if (export)
            {
                Notice.Severity = InfoBarSeverity.Success;
                Notice.Title = $"{result.Files} native files built";
                var prints = result.Prints == 0 ? "" : $" {result.Prints} print sheet(s) saved separately.";
                Notice.Message = $"Choose Show files to inspect the raw folder.{prints} Nothing was installed.";
                Notice.IsOpen = true;
            }
        }
        catch (Exception ex) { Details.Text = "Check the inputs and try again."; Error(ex); }
        finally
        {
            Busy(false);
            ShowFolder.IsEnabled = _result != null;
        }
    }

    private async void Level_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (Levels.SelectedItem is AccessoryRow row) await DisplayAsync(row.Name);
    }

    private async Task DisplayAsync(string key)
    {
        if (_result is not { } result || !IsLoaded) return;
        var serial = ++_display;
        _shown = null;
        var file = key == "Source" ? Path.Combine(result.Folder, "source.glb") : Path.Combine(result.Folder, "levels", key + ".glb");
        try
        {
            var scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(file)));
            if (serial != _display || !IsLoaded) return;
            EnsureViewport();
            _view!.Show(scene);
            bool frame = _scene == null;
            _scene = scene;
            _shown = key;
            if (frame) FrameModel();
            Welcome.Visibility = Visibility.Collapsed;
            CameraTools.Visibility = Visibility.Visible;
            string description;
            if (result.Levels.TryGetValue(key, out var level))
            {
                var fit = level.Fit;
                description = $"{fit.Input:N0} input faces   ·   {fit.Retained:N0} / {fit.Components:N0} parts retained   ·   {level.Factor}× budget";
                if (level.ReferencePairs.HasValue) description += $"   ·   {level.ReferencePairs:N0} touching triangle pairs";
                description += Watch ? "\nDiffuse preview only. Reflections and movement need in-game testing." : "\nNeutral inspection material. Select Source for the fitted colours.";
                ToolTipService.SetToolTip(Details, string.Join("\n", fit.Buffers.Select((b, i) =>
                    $"Buffer {i + 1}   {b.Triangles:N0}/{b.TriangleCap:N0} faces   {b.Vertices:N0}/{b.VertexCap:N0} points")));
            }
            else
            {
                description = $"{scene.TotalTriangles:N0} faces   ·   {scene.TotalVertices:N0} points before packing";
                if (!Watch) description += "\nPalette   " + string.Join("   ", result.Colours);
                ToolTipService.SetToolTip(Details, null);
            }
            Details.Text = description;
        }
        catch (Exception ex) { if (serial == _display) { _view?.Clear(); _scene = null; Details.Text = "Could not show this level."; Error(ex); } }
    }

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(false, out var grid);
        _view = new PersonView(_viewport, grid);
        ViewportHost.Children.Insert(0, _viewport);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
    }

    private void ReleaseViewport()
    {
        _display++;
        _shown = null;
        if (_viewport == null) return;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(_viewport);
        SceneViewport.Release(_viewport);
        _viewport = null;
        _view = null;
        _scene = null;
    }

    private void FrameModel(bool? front = null)
    {
        if (_scene == null) return;
        var bounds = _scene.Bounds;
        // The orbit helper normally frames a human. Allow jewellery smaller than its minimum radius.
        float room = 1.12f * Math.Clamp((bounds.Maximum - bounds.Minimum).Length() / 0.1f, 0.02f, 1);
        _orbit.Frame(bounds, room: room);
        if (front ?? Watch) _orbit.LookFrom(bounds, 0, 0, room);
    }

    private void Frame_Click(object sender, RoutedEventArgs e) => FrameModel(false);
    private void Front_Click(object sender, RoutedEventArgs e) => FrameModel(true);

#if DEBUG
    // Desktop test driver. Exercise the same plan reader, editable controls and viewport as the buttons.
    internal async Task<string> TestAsync(string[] a)
    {
        for (int i = 0; _busy && i < 600; i++) await Task.Delay(100);
        if (_busy) throw new TimeoutException("Accessory Editor is still busy");
        if (a[1] is "inspect" or "build")
        {
            await LoadSlotsAsync(await Accessories.ReadAsync(a[2]));
            if (Notice.IsOpen || Target == null) throw new InvalidOperationException(Notice.Message);
            await RunAsync(a[1] == "build");
            if (_result == null) throw new InvalidOperationException(Notice.Message);
        }
        else if (a[1] == "body-space")
        {
            Placement.SelectedIndex = 1;
            for (int i = 0; i < 3; i++) { _scale[i].Value = 1; _move[i].Value = 0; }
            if (Kind.SelectedIndex is 3 or 4)
            {
                Body.Text = "";
                Weights_Click(this, new RoutedEventArgs());
            }
            if (ShowFolder.IsEnabled || _result != null) throw new InvalidOperationException("Stale preview");
            await RunAsync(false);
            if (_result == null) throw new InvalidOperationException(Notice.Message);
        }
        else if (a[1] == "level")
        {
            Levels.SelectedItem = ((List<AccessoryRow>)Levels.ItemsSource).Single(r => r.Name == a[2]);
        }
        else throw new ArgumentException("Expected inspect, build or level");
        for (int i = 0; i < 200 && _shown != (Levels.SelectedItem as AccessoryRow)?.Name; i++) await Task.Delay(50);
        if (_scene == null || _shown == null || _shown != (Levels.SelectedItem as AccessoryRow)?.Name)
            throw new InvalidOperationException($"Could not display the selected level. {Notice.Message}");
        if (_result!.Levels.TryGetValue(_shown, out var level) && _scene.TotalTriangles != level.Triangles)
            throw new InvalidOperationException("The displayed face count differs from the report");
        return $"{Target!.Model} {_shown} {_scene.TotalTriangles} triangles, {_scene.Materials.Count(m => m.BaseColorImage != null)} pictures, {_result.Files} files, {_result.Folder}";
    }
#endif
}
