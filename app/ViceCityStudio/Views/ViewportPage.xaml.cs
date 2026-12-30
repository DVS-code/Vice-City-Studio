using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>A request to show a model: a file and the title to give it.</summary>
public sealed record ViewerRequest(string Path, string Title, string? Slot = null);

/// <summary>A row of the model tree: a loaded model (with its meshes as children) or one mesh.</summary>
public sealed class SceneNodeItem : INotifyPropertyChanged
{
    public string Title { get; init; } = "";
    public string Detail { get; init; } = "";
    public string Glyph { get; init; } = "";
    public bool Expanded { get; init; }
    public ObservableCollection<SceneNodeItem> Children { get; } = new();
    public LoadedModel? Model { get; init; }
    public MeshGeometryModel3D? Mesh { get; init; }

    private bool _visible = true;
    public bool Visible
    {
        get => _visible;
        set { if (_visible == value) return; _visible = value; OnChanged(); }
    }

    public event PropertyChangedEventHandler? PropertyChanged;
    private void OnChanged([CallerMemberName] string? name = null) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}

public sealed class MaterialRow
{
    public string Name { get; init; } = "";
    public string Detail { get; init; } = "";
    public Brush Swatch { get; init; } = new SolidColorBrush(Microsoft.UI.Colors.Gray);
    public ImageSource? Thumbnail { get; init; }
}

/// <summary>A model in the scene: its decoded data and the viewport objects drawn for it.</summary>
public sealed class LoadedModel
{
    public string Title { get; init; } = "";
    public string Path { get; init; } = "";
    public ViewScene Scene { get; init; } = null!;
    public GltfDocument Document { get; init; } = null!;
    /// <summary>A model opened with the same slot takes this one's place; null: stays until removed.</summary>
    public string? Slot { get; init; }
    public GroupModel3D Group { get; } = new();
    public LineGeometryModel3D? Bones { get; set; }
    public List<MeshGeometryModel3D> Meshes { get; } = new();
}

public sealed partial class ViewportPage : Page
{
    // Models stay loaded when the page is left and come back with it.
    private static readonly List<LoadedModel> Models = new();
    private static readonly Queue<ViewerRequest> Pending = new();

    private Viewport3DX? _viewport;
    private LineGeometryModel3D? _grid;
    private readonly ObservableCollection<SceneNodeItem> _tree = new();
    private LoadedModel? _selected;
    private readonly OrbitCamera _orbit;
    private bool _loadingQueue;

    public ViewportPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
        ModelTree.ItemsSource = _tree;
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += FrameSelected;
        // Helix drops its swap chain when the viewport leaves the window and never sets it again, which leaves a white
        // rectangle on coming back. So the viewport lives only as long as the page is shown; models and camera stay.
        Loaded += Page_Loaded;
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
    }

    /// <summary>The slot of whole vehicles, their parts and characters: they all stand on the same spot, so one at a time.</summary>
    public const string GameSlot = "game";

    /// <summary>
    /// Shows <paramref name="path"/> in the viewer (navigating there). With <paramref name="slot"/> it takes the place
    /// of the model opened with that slot before.
    /// </summary>
    public static void Open(string path, string title, string? slot = null)
    {
        Pending.Enqueue(new ViewerRequest(path, title, slot));
        ShellPage.Current.Navigate(typeof(ViewportPage));
    }

    /// <summary>Adds a model to load the next time the viewer is shown.</summary>
    public static void Queue(string path, string title) => Pending.Enqueue(new ViewerRequest(path, title));

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        GridToggle.IsChecked = App.Settings.ShowGrid;
        if (IsLoaded) await LoadPendingAsync();
    }

    private async void Page_Loaded(object sender, RoutedEventArgs e)
    {
        EnsureViewport();
        await LoadPendingAsync();
    }

    private async Task LoadPendingAsync()
    {
        if (_loadingQueue) return;
        _loadingQueue = true;
        try
        {
            while (Pending.Count > 0)
            {
                var request = Pending.Dequeue();
                await LoadAsync(request.Path, request.Title, request.Slot);
            }
        }
        finally
        {
            _loadingQueue = false;
        }
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _grid = null;
        _render?.Dispose();
        _render = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

    private Services.Render.RenderSwitch? _render;

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(GridToggle.IsChecked == true, out _grid);
        ViewportHost.Children.Insert(0, _viewport);

        // Models loaded while the page was away (or before it was first built).
        foreach (var model in Models)
        {
            ApplyMaterials(model);   // a texture's stream is closed once the last viewport has read it
            _viewport.Items.Add(model.Group);
            if (model.Bones != null) _viewport.Items.Add(model.Bones);
        }
        // Helix puts its own camera values in when it first loads; ours go back once it has a size.
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        _render = new(ViewportHost, _viewport, _orbit);
        RebuildTree();
        UpdateStats();
    }

    // ---------- loading ----------

    private async Task LoadAsync(string path, string title, string? slot = null)
    {
        SetBusy(true, $"Loading {title}…");
        App.Log($"viewer: loading {path}");
        try
        {
            var (doc, scene) = await Task.Run(() =>
            {
                var d = GltfDocument.Load(path);
                return (d, SceneBuilder.Build(d));
            });
            if (slot != null)
                foreach (var old in Models.Where(m => m.Slot == slot).ToList()) Remove(old);
            var model = new LoadedModel { Title = title, Path = path, Scene = scene, Document = doc, Slot = slot };
            AddToViewport(model);
            Models.Add(model);
            _selected = model;
            RebuildTree();
            ShowProperties(model);
            _orbit.Frame(scene.Bounds);
            UpdateStats();
        }
        catch (Exception ex)
        {
            App.Log($"viewer: could not open {path}: {ex}");
            await App.ShowMessageAsync("Could not open the model", $"{path}\n\n{ex.Message}");
        }
        finally
        {
            SetBusy(false);
        }
    }

    private void AddToViewport(LoadedModel model)
    {
        var materials = Materials(model.Scene);
        foreach (var mesh in model.Scene.Meshes)
        {
            var source = model.Scene.Materials[mesh.MaterialIndex];
            var view = new MeshGeometryModel3D
            {
                Geometry = mesh.Geometry,
                Material = materials(mesh),
                CullMode = source.DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back,
                IsTransparent = mesh.Transparent,
                RenderWireframe = WireToggle.IsChecked == true,
                WireframeColor = Color.FromArgb(255, 80, 160, 255)
            };
            model.Meshes.Add(view);
            model.Group.Children.Add(view);
        }

        if (model.Scene.Bones.Count > 0)
        {
            var builder = new LineBuilder();
            var byNode = model.Scene.Bones.ToDictionary(b => b.Node);
            foreach (var bone in model.Scene.Bones)
            {
                if (bone.Parent < 0 || !byNode.TryGetValue(bone.Parent, out var parent)) continue;
                builder.AddLine(new SDX.Vector3(parent.Position.X, parent.Position.Y, parent.Position.Z),
                                new SDX.Vector3(bone.Position.X, bone.Position.Y, bone.Position.Z));
            }
            model.Bones = new LineGeometryModel3D
            {
                Geometry = builder.ToLineGeometry3D(),
                Color = Color.FromArgb(255, 255, 170, 0),
                Thickness = 1.5,
                DepthBias = -100,
                Visibility = BonesToggle.IsChecked == true ? Visibility.Visible : Visibility.Collapsed
            };
        }

        // With the page left meanwhile there is no viewport; the next one takes the model from the list.
        _viewport?.Items.Add(model.Group);
        if (model.Bones != null) _viewport?.Items.Add(model.Bones);
    }

    private void RebuildTree()
    {
        _tree.Clear();
        foreach (var model in Models)
        {
            var root = new SceneNodeItem
            {
                Title = model.Title,
                Detail = $"{model.Scene.Meshes.Count} meshes",
                Glyph = "",
                Expanded = model == _selected,
                Model = model,
                Visible = model.Group.Visibility == Visibility.Visible
            };
            for (int i = 0; i < model.Scene.Meshes.Count; i++)
            {
                var mesh = model.Scene.Meshes[i];
                root.Children.Add(new SceneNodeItem
                {
                    Title = mesh.Name,
                    Detail = $"{mesh.Triangles:N0} tris",
                    Glyph = "",
                    Model = model,
                    Mesh = model.Meshes[i],
                    Visible = model.Meshes[i].Visibility == Visibility.Visible
                });
            }
            _tree.Add(root);
        }
        EmptyHint.Visibility = Models.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        ExportButton.IsEnabled = Models.Count > 0;
    }

    private void ShowProperties(LoadedModel? model)
    {
        if (model == null)
        {
            PropTitle.Text = PropSource.Text = PropStats.Text = "";
            MaterialList.ItemsSource = null;
            return;
        }
        PropTitle.Text = model.Title;
        PropSource.Text = model.Path;
        PropStats.Text = $"{model.Scene.Meshes.Count} meshes · {model.Scene.TotalVertices:N0} verts · {model.Scene.TotalTriangles:N0} tris · " +
                         $"{model.Scene.Bones.Count} bones · {model.Scene.Materials.Count} materials";
        MaterialList.ItemsSource = model.Scene.Materials.Select(m =>
        {
            BitmapImage? thumb = null;
            if (m.BaseColorImage != null)
            {
                thumb = new BitmapImage { DecodePixelWidth = 64 };
                var stream = new MemoryStream(m.BaseColorImage).AsRandomAccessStream();
                _ = thumb.SetSourceAsync(stream);
            }
            var c = m.BaseColor;
            return new MaterialRow
            {
                Name = m.Name,
                Detail = (m.BaseColorImage != null ? "base colour texture" : "colour only") + (m.NormalImage != null ? " · normal map" : "") +
                         (m.AlphaMode != "OPAQUE" ? $" · {m.AlphaMode.ToLowerInvariant()}" : ""),
                Swatch = new SolidColorBrush(Color.FromArgb(255, (byte)(c.Red * 255), (byte)(c.Green * 255), (byte)(c.Blue * 255))),
                Thumbnail = thumb
            };
        }).ToList();
    }

    private void UpdateStats()
    {
        var visible = Models.Where(m => m.Group.Visibility == Visibility.Visible).ToList();
        int meshes = visible.Sum(m => m.Meshes.Count(x => x.Visibility == Visibility.Visible));
        long verts = visible.Sum(m => (long)m.Scene.TotalVertices);
        long tris = visible.Sum(m => (long)m.Scene.TotalTriangles);
        StatsText.Text = $"Meshes: {meshes:N0}  |  Verts: {verts:N0}  |  Tris: {tris:N0}";
    }

    private void SetBusy(bool busy, string text = "")
    {
        Busy.IsActive = busy;
        BusyText.Text = text;
    }

    // ---------- toolbar ----------

    private async void Open_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".glb");
        picker.FileTypeFilter.Add(".gltf");
        picker.FileTypeFilter.Add(".zip");
        var file = await picker.PickSingleFileAsync();
        if (file != null) await LoadAsync(file.Path, file.Name);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        var model = _selected ?? Models.LastOrDefault();
        if (model == null) return;
        var picker = new FileSavePicker { SuggestedFileName = Sanitize(model.Title) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("glTF binary", new List<string> { ".glb" });
        var file = await picker.PickSaveFileAsync();
        if (file == null) return;
        try
        {
            await Task.Run(() => model.Document.SaveGlb(file.Path));
            await App.ShowMessageAsync("Exported", $"Saved {file.Path}\n\nTextures are embedded. Open it in Blender with File › Import › glTF 2.0.");
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Export failed", ex.Message);
        }
    }

    private static string Sanitize(string name) =>
        string.Concat(name.Select(c => Path.GetInvalidFileNameChars().Contains(c) ? '_' : c));

    private void CloseSelected_Click(object sender, RoutedEventArgs e)
    {
        var model = _selected;
        if (model == null) return;
        Remove(model);
        _selected = Models.LastOrDefault();
        RebuildTree();
        ShowProperties(_selected);
        UpdateStats();
    }

    private void CloseAll_Click(object sender, RoutedEventArgs e)
    {
        foreach (var model in Models.ToList()) Remove(model);
        _selected = null;
        RebuildTree();
        ShowProperties(null);
        UpdateStats();
    }

    private void Remove(LoadedModel model)
    {
        _viewport?.Items.Remove(model.Group);
        if (model.Bones != null) _viewport?.Items.Remove(model.Bones);
        Models.Remove(model);
    }

    private void ViewToggle_Click(object sender, RoutedEventArgs e)
    {
        bool wire = WireToggle.IsChecked == true;
        bool bones = BonesToggle.IsChecked == true;
        if (_grid != null) _grid.Visibility = GridToggle.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        if (App.Settings.ShowGrid != (GridToggle.IsChecked == true))
        {
            App.Settings.ShowGrid = GridToggle.IsChecked == true;
            App.Settings.Save();
        }

        foreach (var model in Models)
        {
            if (model.Bones != null) model.Bones.Visibility = bones ? Visibility.Visible : Visibility.Collapsed;
            if (ReferenceEquals(sender, TexturesToggle)) ApplyMaterials(model);
            foreach (var mesh in model.Meshes) mesh.RenderWireframe = wire;
        }
    }

    private void ApplyMaterials(LoadedModel model)
    {
        var materials = Materials(model.Scene);
        for (int i = 0; i < model.Meshes.Count; i++)
            model.Meshes[i].Material = materials(model.Scene.Meshes[i]);
    }

    /// <summary>The material of each mesh, made once for those that share it.</summary>
    private Func<ViewMesh, PhongMaterial> Materials(ViewScene scene)
    {
        var made = new Dictionary<(int, bool), PhongMaterial>();
        bool textured = TexturesToggle.IsChecked == true;
        return mesh =>
        {
            var key = (mesh.MaterialIndex, mesh.Coloured);
            if (!made.TryGetValue(key, out var m)) made[key] = m = SceneBuilder.CreateMaterial(scene.Materials[mesh.MaterialIndex], textured, coloured: mesh.Coloured);
            return m;
        };
    }

    private void Frame_Click(object sender, RoutedEventArgs e) => FrameSelected();

    private void FrameSelected()
    {
        var model = _selected ?? Models.LastOrDefault();
        if (model != null) _orbit.Frame(model.Scene.Bounds);
    }

    private void ModelTree_ItemInvoked(TreeView sender, TreeViewItemInvokedEventArgs args)
    {
        if (args.InvokedItem is SceneNodeItem { Model: { } model })
        {
            _selected = model;
            ShowProperties(model);
        }
    }

    private void NodeVisibility_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not CheckBox { Tag: SceneNodeItem item } box) return;
        var visibility = box.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        if (item.Mesh != null) item.Mesh.Visibility = visibility;
        else if (item.Model != null)
        {
            item.Model.Group.Visibility = visibility;
            if (item.Model.Bones != null && BonesToggle.IsChecked == true) item.Model.Bones.Visibility = visibility;
        }
        UpdateStats();
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        for (int i = 0; i < 600 && (_loadingQueue || Busy.IsActive || Models.Count == 0); i++) await Task.Delay(100);
        if (a[1] == "look") { float F(int i) => float.Parse(a[i], System.Globalization.CultureInfo.InvariantCulture); _orbit.Frame(new SDX.BoundingBox(new SDX.Vector3(F(2), F(3), F(4)), new SDX.Vector3(F(5), F(6), F(7)))); }
        await Task.Delay(500);
        return StatsText.Text;
    }
#endif
}
