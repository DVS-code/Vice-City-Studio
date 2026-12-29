using System.Diagnostics;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using System.Text.Json.Nodes;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Pickers;
using Windows.System;

namespace GTA6TechStudio.Views;

/// <summary>A material in the asset editor's list.</summary>
public sealed class AssetMaterialRow : System.ComponentModel.INotifyPropertyChanged
{
    public int At { get; init; }
    public string Name { get; init; } = "";
    public int Triangles { get; init; }
    private string _detail = "";
    private Brush? _colour;
    private ImageSource? _picture;
    public string Detail { get => _detail; set { _detail = value; Tell(nameof(Detail)); } }
    public Brush? Colour { get => _colour; set { _colour = value; Tell(nameof(Colour)); } }
    public ImageSource? Picture { get => _picture; set { _picture = value; Tell(nameof(Picture)); } }
    public event System.ComponentModel.PropertyChangedEventHandler? PropertyChanged;
    private void Tell(string name) => PropertyChanged?.Invoke(this, new(name));
}

/// <summary>
/// The Map Editor's asset editor: one model of the map (or of the user's own) in a ray-traced studio, whose materials and shape can be
/// changed. It works on a .glb of its own (the backend's map/asset.rs), a new file for each change that isn't a number, so that
/// undo is going back to the file before.
/// </summary>
public sealed partial class AssetEditor : UserControl
{
    /// <summary>Asked to put the finished model (a .glb) in the map; true: in the place of every copy.</summary>
    public Func<string, bool, Task>? Use { get; set; }
    public event Action? Closed;

    /// <summary>The file, and what of its materials is changed but not written yet: numbers only, by the material's place, then by name.</summary>
    private sealed record State(string Glb, JsonObject Changes);

    private static readonly (string Id, string Field, string Name)[] Pictures =
    {
        ("picture", "picture", "Picture"), ("bumps", "bumps", "Bumps"), ("shine", "shine", "Shine"), ("glow", "glow_picture", "Glow picture")
    };

    private WorldClient? _client;
    private TraceRunner? _runner;
    private State? _state;
    private readonly Stack<State> _undo = new(), _redo = new();
    private TraceModel? _model;
    private Dictionary<ulong, byte[]> _textures = new();
    private JsonArray _materials = new();
    private string _folder = "", _name = "";
    private bool _canUse = true;
    /// <summary>Whether there is an object in the map whose place it can take.</summary>
    public bool CanUse { set { _canUse = value; UseButton.IsEnabled = UseAllButton.IsEnabled = value; } }
    public void Told(string text) => StatusText.Text = text;

    private int _version;
    private int _asked;
    private bool _filling;
    private (int Material, string Field, DateTime When) _last;
    // the eye goes around a point, this far away
    private Vector3 _middle;
    private float _yaw, _pitch, _away;
    private WriteableBitmap? _bitmap;
    private byte[]? _shown;
    private (Windows.Foundation.Point At, bool Right, bool Moved)? _drag;
    private FileSystemWatcher? _watch;

    private readonly Dictionary<string, (Button Change, Button More, MenuFlyoutItem Save, MenuFlyoutItem Remove)> _rows = new();

    public AssetEditor()
    {
        InitializeComponent();
        foreach (var (id, field, name) in Pictures)
        {
            var row = new Grid { ColumnSpacing = 6 };
            foreach (var w in new[] { new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto }) row.ColumnDefinitions.Add(new() { Width = w });
            var change = new Button { Content = "Choose…" };
            change.Click += async (_, _) => await TryAsync(ChoosePictureAsync(field));
            var save = new MenuFlyoutItem { Text = "Save it…" };
            save.Click += async (_, _) => await TryAsync(SaveMaterialPictureAsync(id));
            var remove = new MenuFlyoutItem { Text = "Take it out" };
            remove.Click += async (_, _) => await TryAsync(WriteAsync(field, JsonValue.Create("")));
            var more = new Button { Content = new FontIcon { Glyph = "\uE712", FontSize = 14 }, Padding = new Thickness(8, 7, 8, 7), Flyout = new MenuFlyout { Items = { save, remove } } };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(change, $"Choose: {name}");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(more, $"More: {name}");
            var label = new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(change, 1);
            Grid.SetColumn(more, 2);
            row.Children.Add(label);
            row.Children.Add(change);
            row.Children.Add(more);
            PicturePanel.Children.Add(row);
            _rows[id] = (change, more, save, remove);
        }
    }

    public bool IsOpen => Visibility == Visibility.Visible;

    // ---------- opening and closing ----------

    /// <summary>Opens a model: a stock one by its key, or one of the mod's own by its file.</summary>
    /// <param name="copies">how many of it the map has, when all of them can be replaced</param>
    public async Task OpenAsync(WorldClient client, string name, ulong key, string? own, int copies)
    {
        Close(false);
        (_client, _name, _canUse) = (client, name, true);
        int ask = ++_asked;
        Visibility = Visibility.Visible;
        TitleText.Text = name;
        WrongBar.IsOpen = false;
        StatusText.Text = "Reading the model…";
        LookCard.Visibility = Visibility.Collapsed;
        MaterialList.ItemsSource = null;
        UseButton.IsEnabled = UseAllButton.IsEnabled = PictureButton.IsEnabled = GlbButton.IsEnabled = ReplaceButton.IsEnabled = BlenderButton.IsEnabled = false;
        UseAllButton.Visibility = copies > 1 ? Visibility.Visible : Visibility.Collapsed;
        UseAllButton.Content = $"Use for all {copies.ToString("N0", CultureInfo.CurrentCulture)} of them";
        Busy.IsActive = true;
        _folder = Path.Combine(App.Settings.WorkFolder, "assets", Clean(name));
        // what an earlier visit left
        try { if (Directory.Exists(_folder)) Directory.Delete(_folder, true); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { _folder += "-" + Environment.TickCount64; }
        Directory.CreateDirectory(_folder);
        var file = NextFile();
        if (own != null) File.Copy(own, file, true);
        else await client.AskAsync("asset", new { key, @out = file });
        if (ask != _asked) return;
        await ShowAsync(new(file, new()), true);
        if (ask != _asked) return;
        UseButton.IsEnabled = UseAllButton.IsEnabled = PictureButton.IsEnabled = GlbButton.IsEnabled = ReplaceButton.IsEnabled = BlenderButton.IsEnabled = true;
        BlenderButton.Visibility = Blender.Find() != null ? Visibility.Visible : Visibility.Collapsed;
        if (MaterialList.Items.Count > 0) MaterialList.SelectedIndex = 0;
    }

    /// <summary>Lets go of the graphics card and the files.</summary>
    public void Close(bool tell = true)
    {
        _asked++;
        _watch?.Dispose();
        _watch = null;
        _runner?.Dispose();
        (_runner, _client, _state, _model, _bitmap, _shown) = (null, null, null, null, null, null);
        _textures = new();
        _undo.Clear();
        _redo.Clear();
        View.Source = null;
        Busy.IsActive = false;
        if (Visibility == Visibility.Collapsed) return;
        Visibility = Visibility.Collapsed;
        if (tell) Closed?.Invoke();
    }

    private static string Clean(string name) => new(name.Select(c => char.IsLetterOrDigit(c) || c is '_' or '-' ? c : '_').ToArray());
    private string NextFile() => Path.Combine(_folder, $"{Clean(_name)}-{++_version}.glb");

    private async void Back_Click(object sender, RoutedEventArgs e)
    {
        if (_undo.Count > 0)
        {
            var ask = new ContentDialog
            {
                XamlRoot = XamlRoot, Title = "Leave without using it?", Content = "What you changed isn't in the map yet.", PrimaryButtonText = "Use in the map", SecondaryButtonText = "Leave", CloseButtonText = "Stay",
                DefaultButton = ContentDialogButton.Primary
            };
            var said = await ask.ShowAsync();
            if (said == ContentDialogResult.None) return;
            if (said == ContentDialogResult.Primary) { await TryAsync(UseAsync(false)); return; }
        }
        Close();
    }

    private async Task TryAsync(Task work)
    {
        try { await work; }
        catch (Exception ex) when (ex is ToolException or IOException or UnauthorizedAccessException or JsonException)
        {
            App.Log($"asset editor: {ex.Message}");
            Wrong(ex.Message);
        }
    }

    private void Wrong(string text)
    {
        Busy.IsActive = false;
        WrongBar.Message = text;
        WrongBar.IsOpen = true;
    }

    // ---------- the model ----------

    /// <summary>Reads and shows a file. <paramref name="anew"/>: with the eye where it sees all of it.</summary>
    private async Task ShowAsync(State state, bool anew)
    {
        if (_client is not { } client) return;
        int ask = _asked;
        Busy.IsActive = true;
        var baked = await client.AskAsync("studio-file", new { glb = state.Glb, most = 2048 });
        if (ask != _asked) return;
        var model = TraceModel.Read(_name, baked) ?? throw new ToolException("This model has nothing to draw.");
        var materials = JsonNode.Parse(await client.AskAsync("asset-materials", new { glb = state.Glb }))!.AsArray();
        var scene = TraceScene.Studio(model);
        foreach (var (key, bytes) in _textures) scene.Textures[key] = bytes;
        foreach (var some in scene.Missing().Chunk(64))
        {
            var answer = await client.AskAsync("studio-textures", new { keys = some.Select(k => k.ToString("x16")).ToArray() });
            int at = 0;
            foreach (var key in some)
            {
                int n = BitConverter.ToInt32(answer, at);
                scene.Textures[key] = answer.AsSpan(at + 4, n).ToArray();
                at += 4 + (n + 3 & ~3);
            }
        }
        if (ask != _asked) return;
        (_state, _model, _textures, _materials) = (state, model, scene.Textures, materials);
        if (anew)
        {
            _middle = (model.Lo + model.Hi) / 2;
            (_yaw, _pitch, _away) = (25 * MathF.PI / 180, 18 * MathF.PI / 180, MathF.Max((model.Hi - model.Lo).Length() / 2, 0.05f) * 3.4f);
        }
        var size = model.Hi - model.Lo;
        ShapeText.Text = string.Create(CultureInfo.CurrentCulture, $"{model.TriangleCount:N0} triangles · {size.X:0.##} × {size.Z:0.##} × {size.Y:0.##} m");
        Fill();
        Draw();
        Busy.IsActive = false;
        await FillPicturesAsync(state, ask);
    }

    private static Vector3 Three(JsonNode? n, float rest) => n is JsonArray a ? new(F(a[0]), F(a[1]), F(a[2])) : new(rest);
    /// <summary>A number of the file, or one set here (which JsonValue only gives as what it was made of).</summary>
    private static float F(JsonNode? n) => n is JsonValue v ? v.TryGetValue(out float f) ? f : v.TryGetValue(out double d) ? (float)d : float.Parse(v.ToJsonString(), CultureInfo.InvariantCulture) : 0;

    /// <summary>What a material has: as it is in the file, or as it is changed since.</summary>
    private JsonNode? Of(int material, string field)
    {
        if (_state?.Changes[material.ToString(CultureInfo.InvariantCulture)]?[field] is { } changed) return changed;
        return _materials.FirstOrDefault(m => m!["at"]!.GetValue<int>() == material)?[field];
    }

    private float Number(int material, string field, float rest = 0) => Of(material, field) is { } n ? F(n) : rest;

    /// <summary>The model with what is changed but not written yet.</summary>
    private unsafe TraceModel Changed()
    {
        var model = _model!;
        if (_state!.Changes.Count == 0) return model;
        var materials = model.Materials.ToArray();
        for (int i = 0; i < materials.Length; i++)
        {
            int at = (int)materials[i].Place;
            if (_state.Changes[at.ToString(CultureInfo.InvariantCulture)] is not JsonObject c) continue;
            if (c["colour"] != null) materials[i].Base = new(Three(c["colour"], 1), materials[i].Base.W);
            if (c["rough"] != null) materials[i].Roughness = Number(at, "rough");
            if (c["metal"] != null) materials[i].Metal = Number(at, "metal");
            if (c["bumpiness"] != null) materials[i].Bumps = Number(at, "bumpiness");
            if (c["glow"] != null || c["strength"] != null) materials[i].Glow = Three(Of(at, "glow"), 0) * Number(at, "strength", 1) * Strength;
        }
        return model.With(materials);
    }

    /// <summary>The tracer's light for a strength of 1 in the file, as the backend has it.</summary>
    private const float Strength = 480;

    private void Draw(bool scene = true)
    {
        if (_model == null) return;
        if (_runner == null)
        {
            var runner = new TraceRunner { Plain = true };
            runner.Shown += (picture, w, h, n) => DispatcherQueue.TryEnqueue(() => { if (_runner == runner) Put(picture, w, h, n); });
            runner.Failed += text => DispatcherQueue.TryEnqueue(() => { if (_runner == runner) Wrong(text); });
            _runner = runner;
        }
        if (scene || _scene == null)
        {
            _scene = TraceScene.Studio(Changed());
            foreach (var (key, bytes) in _textures) _scene.Textures[key] = bytes;
        }
        StatusText.Text = "Drawing…";
        var (w, h) = Size();
        _runner.Show(_scene, new(Eye(out var ahead), ahead, Vector3.UnitY, 35), w, h);
    }

    private TraceScene? _scene;

    private Vector3 Eye(out Vector3 ahead)
    {
        var from = new Vector3(MathF.Sin(_yaw) * MathF.Cos(_pitch), MathF.Sin(_pitch), MathF.Cos(_yaw) * MathF.Cos(_pitch));
        ahead = -from;
        return _middle + from * _away;
    }

    private (int W, int H) Size()
    {
        double scale = XamlRoot?.RasterizationScale ?? 1, w = ViewHost.ActualWidth * scale, h = ViewHost.ActualHeight * scale;
        if (w < 8 || h < 8) return (900, 700);
        double k = Math.Min(1, 1600 / Math.Max(w, h));
        return ((int)(w * k), (int)(h * k));
    }

    private void Put(byte[] picture, int w, int h, int samples)
    {
        if (_bitmap == null || _bitmap.PixelWidth != w || _bitmap.PixelHeight != h) View.Source = _bitmap = new WriteableBitmap(w, h);
        using (var to = _bitmap.PixelBuffer.AsStream()) to.Write(picture);
        _bitmap.Invalidate();
        _shown = picture;
        StatusText.Text = samples < (_runner?.Enough ?? 0) ? $"Drawing… {samples * 100 / _runner!.Enough} %" : "Finished";
    }

    private void View_SizeChanged(object sender, SizeChangedEventArgs e) => Draw(false);

    // ---------- the view ----------

    private void Surface_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(Surface);
        Surface.Focus(FocusState.Pointer);
        Surface.CapturePointer(e.Pointer);
        _drag = (p.Position, p.Properties.IsRightButtonPressed || p.Properties.IsMiddleButtonPressed, false);
    }

    private void Surface_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_drag is not { } d || _model == null) return;
        var at = e.GetCurrentPoint(Surface).Position;
        float dx = (float)(at.X - d.At.X), dy = (float)(at.Y - d.At.Y);
        if (!d.Moved && Math.Abs(dx) + Math.Abs(dy) < 5) return;
        _drag = (at, d.Right, true);
        if (d.Right)
        {
            Eye(out var ahead);
            var across = Vector3.Normalize(Vector3.Cross(ahead, Vector3.UnitY));
            float k = 2 * _away * MathF.Tan(35 * MathF.PI / 360) / MathF.Max((float)ViewHost.ActualHeight, 1);
            _middle += (-across * dx + Vector3.Cross(across, ahead) * dy) * k;
        }
        else (_yaw, _pitch) = (_yaw - dx * 0.008f, Math.Clamp(_pitch + dy * 0.008f, -1.5f, 1.5f));
        Draw(false);
    }

    private async void Surface_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        Surface.ReleasePointerCaptures();
        var d = _drag;
        _drag = null;
        if (d is { Moved: false, Right: false }) await PickAsync(d.Value.At.X / Math.Max(ViewHost.ActualWidth, 1), d.Value.At.Y / Math.Max(ViewHost.ActualHeight, 1));
    }

    private void Surface_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        if (_model == null) return;
        _away = Math.Clamp(_away * MathF.Pow(0.9f, e.GetCurrentPoint(Surface).Properties.MouseWheelDelta / 120f), (_model.Hi - _model.Lo).Length() * 0.05f + 0.02f, (_model.Hi - _model.Lo).Length() * 8 + 1);
        Draw(false);
        e.Handled = true;
    }

    private void Surface_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (!Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down)) return;
        if (e.Key == VirtualKey.Z) Undo_Click(sender, e);
        else if (e.Key == VirtualKey.Y) Redo_Click(sender, e);
    }

    /// <summary>Picks the material seen there (0 to 1 across and down).</summary>
    private async Task PickAsync(double x, double y)
    {
        if (_runner is not { } runner || _bitmap is not { } b || _model is not { } model) return;
        if (await runner.AtAsync((int)(x * b.PixelWidth), (int)(y * b.PixelHeight)) is not { } hit || hit.Material < 0 || hit.Material >= model.Materials.Length || model != _model) return;
        int place = (int)model.Materials[hit.Material].Place;
        if (MaterialList.Items.OfType<AssetMaterialRow>().FirstOrDefault(r => r.At == place) is not { } row) return;
        MaterialList.SelectedItem = row;
        MaterialList.ScrollIntoView(row);
    }

    // ---------- the materials ----------

    private int? Selected => (MaterialList.SelectedItem as AssetMaterialRow)?.At;

    private static Windows.UI.Color Screen(Vector3 linear)
    {
        byte B(float v) => (byte)Math.Round(Math.Clamp(v <= 0.0031308f ? v * 12.92f : 1.055f * MathF.Pow(v, 1 / 2.4f) - 0.055f, 0, 1) * 255);
        return Windows.UI.Color.FromArgb(255, B(linear.X), B(linear.Y), B(linear.Z));
    }

    private static Vector3 Linear(Windows.UI.Color c)
    {
        static float F(byte b) { float v = b / 255f; return v <= 0.04045f ? v / 12.92f : MathF.Pow((v + 0.055f) / 1.055f, 2.4f); }
        return new(F(c.R), F(c.G), F(c.B));
    }

    private static JsonArray List(Vector3 v) => new(v.X, v.Y, v.Z);

    /// <summary>The list and the fields, from the file and what is changed.</summary>
    private void Fill()
    {
        int? kept = Selected;
        var rows = MaterialList.ItemsSource as List<AssetMaterialRow>;
        var now = _materials.Where(m => m!["triangles"]!.GetValue<long>() > 0).Select(m => (At: m!["at"]!.GetValue<int>(), Name: m["name"]!.GetValue<string>(), Triangles: (int)m["triangles"]!.GetValue<long>())).ToList();
        if (rows == null || !rows.Select(r => (r.At, r.Triangles)).SequenceEqual(now.Select(n => (n.At, n.Triangles))))
        {
            // the game's materials have no names: only a number and their shader's hash
            string Name(string name, int at) => name.Length == 0 || name.StartsWith("shader", StringComparison.Ordinal) ? $"Material {at + 1}" : name;
            rows = now.Select(n => new AssetMaterialRow { At = n.At, Name = Name(n.Name, n.At), Triangles = n.Triangles }).ToList();
            MaterialList.ItemsSource = rows;
            MaterialList.SelectedItem = rows.FirstOrDefault(r => r.At == kept) ?? rows.FirstOrDefault();
        }
        foreach (var r in rows)
        {
            bool glows = Three(Of(r.At, "glow"), 0) != Vector3.Zero && Number(r.At, "strength", 1) > 0;
            r.Detail = string.Create(CultureInfo.CurrentCulture, $"{r.Triangles:N0} triangles") + (Of(r.At, "kind")?.GetValue<string>() switch { "glass" => " · glass", "cut" or "blend" => " · with holes", _ => "" }) + (glows ? " · glows" : "");
            r.Colour = new SolidColorBrush(Screen(Three(Of(r.At, "colour"), 1)));
        }
        ListTitle.Text = rows.Count == 1 ? "1 material" : $"{rows.Count} materials";
        UndoButton.IsEnabled = _undo.Count > 0;
        RedoButton.IsEnabled = _redo.Count > 0;
        FillLook();
    }

    /// <summary>Small pictures of the materials, for the list.</summary>
    private async Task FillPicturesAsync(State state, int ask)
    {
        if (_client is not { } client || MaterialList.ItemsSource is not List<AssetMaterialRow> rows) return;
        foreach (var r in rows)
        {
            if (Of(r.At, "picture")?.GetValue<bool>() != true) { r.Picture = null; continue; }
            var file = Path.Combine(_folder, $"{Path.GetFileNameWithoutExtension(state.Glb)}-m{r.At}.png");
            try { await client.AskAsync("asset-picture", new { glb = state.Glb, material = r.At, what = "picture", @out = file }); }
            catch (ToolException) { continue; }
            if (ask != _asked || _state?.Glb != state.Glb) return;
            r.Picture = new BitmapImage { DecodePixelWidth = 64, UriSource = new Uri(file) };
        }
    }

    private void MaterialList_SelectionChanged(object sender, SelectionChangedEventArgs e) => FillLook();

    private void FillLook()
    {
        LookCard.Visibility = Selected == null ? Visibility.Collapsed : Visibility.Visible;
        if (Selected is not { } at) return;
        _filling = true;
        LookTitle.Text = ((AssetMaterialRow)MaterialList.SelectedItem).Name;
        var kind = Of(at, "kind")?.GetValue<string>() ?? "opaque";
        KindBox.SelectedIndex = kind switch { "opaque" => 0, "glass" => 2, _ => 1 };
        var colour = Screen(Three(Of(at, "colour"), 1));
        ColourSwatch.Background = new SolidColorBrush(colour);
        ColourPicker.Color = colour;
        RepeatBox.Value = 1;
        bool Has(string what) => Of(at, what)?.GetValue<bool>() == true;
        foreach (var (id, has) in new[] { ("picture", Has("picture")), ("bumps", Has("bumps")), ("shine", Has("shine")), ("glow", Has("glowPicture")) }) _rows[id].More.IsEnabled = has;
        RepeatBox.IsEnabled = Has("picture") || Has("bumps") || Has("shine") || Has("glowPicture");
        BumpSlider.Value = Number(at, "bumpiness", 1) * 100;
        BumpSlider.Visibility = Has("bumps") ? Visibility.Visible : Visibility.Collapsed;
        RoughSlider.Value = Number(at, "rough", 1) * 100;
        MetalSlider.Value = Number(at, "metal", 1) * 100;
        var glow = Three(Of(at, "glow"), 0);
        float strength = glow == Vector3.Zero ? 0 : Number(at, "strength", 1);
        GlowSlider.Value = Slid(strength);
        var lit = Screen(glow == Vector3.Zero ? Vector3.One : glow);
        GlowSwatch.Background = new SolidColorBrush(lit);
        GlowPicker.Color = lit;
        GlowPanel.Visibility = strength > 0 ? Visibility.Visible : Visibility.Collapsed;
        Headers();
        _filling = false;
    }

    // the strengths of the game's lights go from a few to thousands: the slider's steps grow with it (100: 200 times what glTF calls 1)
    private static double Slid(float strength) => strength <= 0 ? 0 : Math.Clamp(Math.Log(1 + strength * 5) / Math.Log(1001) * 100, 1, 100);
    private static float Strong(double slid) => (float)((Math.Pow(1001, slid / 100) - 1) / 5);

    private void Headers()
    {
        BumpSlider.Header = $"Bumpiness: {BumpSlider.Value:0} %";
        RoughSlider.Header = $"Roughness: {RoughSlider.Value:0} %";
        MetalSlider.Header = $"Metal: {MetalSlider.Value:0} %";
        GlowSlider.Header = GlowSlider.Value == 0 ? "Glow: off" : $"Glow: {GlowSlider.Value:0} %";
    }

    /// <summary>Remembers how things are, to be undone to; many small changes of one thing in a row are one step.</summary>
    private void Step(int material, string field)
    {
        var now = DateTime.UtcNow;
        bool same = _last.Material == material && _last.Field == field && (now - _last.When).TotalSeconds < 1.5 && _undo.Count > 0;
        _last = (material, field, now);
        if (!same) _undo.Push(new(_state!.Glb, (JsonObject)_state.Changes.DeepClone()));
        _redo.Clear();
    }

    /// <summary>Changes numbers of the picked material: shown at once, written with the next picture or at the end.</summary>
    private void Set(params (string Field, JsonNode Value)[] values)
    {
        if (_filling || _state == null || Selected is not { } at) return;
        Step(at, values[0].Field);
        var key = at.ToString(CultureInfo.InvariantCulture);
        var one = _state.Changes[key] as JsonObject;
        if (one == null) _state.Changes[key] = one = new JsonObject();
        foreach (var (field, value) in values) one[field] = value;
        Headers();
        foreach (var r in MaterialList.Items.OfType<AssetMaterialRow>().Where(r => r.At == at)) r.Colour = new SolidColorBrush(Screen(Three(Of(at, "colour"), 1)));
        UndoButton.IsEnabled = true;
        RedoButton.IsEnabled = false;
        Draw();
    }

    private void Slider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_filling || Selected is not { } at) return;
        if (sender == BumpSlider) Set(("bumpiness", JsonValue.Create(BumpSlider.Value / 100)!));
        else if (sender == RoughSlider) Set(("rough", JsonValue.Create(RoughSlider.Value / 100)!));
        else if (sender == MetalSlider) Set(("metal", JsonValue.Create(MetalSlider.Value / 100)!));
        else
        {
            var glow = Three(Of(at, "glow"), 0);
            // off keeps the colour out: a material without one doesn't glow
            if (GlowSlider.Value == 0) Set(("glow", List(Vector3.Zero)), ("strength", JsonValue.Create(1.0)!));
            else Set(("glow", List(glow == Vector3.Zero ? Linear(GlowPicker.Color) : glow)), ("strength", JsonValue.Create((double)Strong(GlowSlider.Value))!));
            GlowPanel.Visibility = GlowSlider.Value > 0 ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private void Colour_Changed(ColorPicker sender, ColorChangedEventArgs e)
    {
        if (_filling) return;
        ColourSwatch.Background = new SolidColorBrush(e.NewColor);
        var c = Linear(e.NewColor);
        Set(("colour", new JsonArray(c.X, c.Y, c.Z, Selected is { } at && Of(at, "colour") is JsonArray { Count: > 3 } a ? F(a[3]) : 1f)));
    }

    private void Glow_Changed(ColorPicker sender, ColorChangedEventArgs e)
    {
        if (_filling) return;
        GlowSwatch.Background = new SolidColorBrush(e.NewColor);
        Set(("glow", List(Linear(e.NewColor))));
    }

    private async void KindBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || KindBox.SelectedItem is not ComboBoxItem { Tag: string kind }) return;
        await TryAsync(WriteAsync("kind", JsonValue.Create(kind)!));
    }

    private async void Repeat_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling || double.IsNaN(args.NewValue) || args.NewValue == 1) return;
        await TryAsync(WriteAsync("repeat", JsonValue.Create(args.NewValue)!));
    }

    /// <summary>Changes what isn't a number: the file is written again and read.</summary>
    private async Task WriteAsync(string field, JsonNode? value)
    {
        if (_state == null || Selected is not { } at) return;
        Step(at, field + _version);
        var changes = (JsonObject)_state.Changes.DeepClone();
        var key = at.ToString(CultureInfo.InvariantCulture);
        if (changes[key] is not JsonObject one) changes[key] = one = new JsonObject();
        one[field] = value;
        // a picture that shines needs a light to do so
        if (field == "glow_picture" && value?.GetValue<string>().Length > 0 && Three(Of(at, "glow"), 0) == Vector3.Zero) (one["glow"], one["strength"]) = (List(Vector3.One), 2.0);
        try { await ShowAsync(new(await WrittenAsync(new(_state.Glb, changes)), new()), false); }
        catch { if (_undo.Count > 0) _undo.Pop(); FillLook(); throw; }
    }

    /// <summary>The state as a file with everything in it.</summary>
    private async Task<string> WrittenAsync(State state)
    {
        if (state.Changes.Count == 0) return state.Glb;
        if (_client is not { } client) throw new ToolException("The map was closed.");
        Busy.IsActive = true;
        var file = NextFile();
        await client.AskAsync("asset-change", new { glb = state.Glb, changes = state.Changes, @out = file });
        return file;
    }

    private async Task ChoosePictureAsync(string field)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in new[] { ".png", ".jpg", ".jpeg", ".tga", ".bmp" }) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) await WriteAsync(field, JsonValue.Create(file.Path));
    }

    private async Task SaveMaterialPictureAsync(string what)
    {
        if (_client is not { } client || _state is not { } state || Selected is not { } at) return;
        var picker = new FileSavePicker { SuggestedFileName = $"{Clean(_name)}-{at + 1}-{what}" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("Picture", new List<string> { ".png" });
        if (await picker.PickSaveFileAsync() is { } file) await client.AskAsync("asset-picture", new { glb = state.Glb, material = at, what, @out = file.Path });
    }

    private async void Undo_Click(object sender, RoutedEventArgs e) => await TryAsync(BackAsync(_undo, _redo));
    private async void Redo_Click(object sender, RoutedEventArgs e) => await TryAsync(BackAsync(_redo, _undo));

    private async Task BackAsync(Stack<State> from, Stack<State> to)
    {
        if (_state is not { } now || from.Count == 0) return;
        to.Push(now);
        var state = from.Pop();
        _last = default;
        if (state.Glb != now.Glb) { await ShowAsync(state, false); return; }
        _state = state;
        Fill();
        Draw();
    }

    // ---------- the shape ----------

    private async void Replace_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in Blender.Files.Prepend(".obj").Prepend(".glb")) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) await TryAsync(ReplaceAsync(file.Path));
    }

    /// <summary>Takes another file's model in the place of this one.</summary>
    private async Task ReplaceAsync(string path)
    {
        if (_state is not { } state) return;
        var kind = Path.GetExtension(path).ToLowerInvariant();
        var file = NextFile();
        Busy.IsActive = true;
        if (Blender.Files.Contains(kind)) await Blender.ToGlbAsync(path, file);
        else if (kind == ".obj") await Backend.ObjGlbAsync(path, file);
        else File.Copy(path, file, true);
        _last = default;
        await ShowAsync(new(file, new()), true);
        _undo.Push(state);
        _redo.Clear();
        Fill();
    }

    private async void Blender_Click(object sender, RoutedEventArgs e) => await TryAsync(OpenBlenderAsync());

    private async Task OpenBlenderAsync()
    {
        if (_state is not { } state) return;
        var glb = await WrittenAsync(state);
        Busy.IsActive = false;
        var back = Path.Combine(_folder, "blender", Clean(_name) + ".glb");
        Watch(back);
        Blender.Open(glb, back);
        StatusText.Text = "Save in Blender (Ctrl+S) to see it here.";
    }

    /// <summary>Follows the file Blender writes at each save.</summary>
    private void Watch(string file)
    {
        _watch?.Dispose();
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        var watch = new FileSystemWatcher(Path.GetDirectoryName(file)!, Path.GetFileName(file)) { NotifyFilter = NotifyFilters.FileName | NotifyFilters.LastWrite };
        void Came(object s, FileSystemEventArgs e) => DispatcherQueue.TryEnqueue(async () => { if (_watch == watch && File.Exists(file)) await TryAsync(ReplaceAsync(file)); });
        // it is written aside and then given its name, whole
        watch.Renamed += Came;
        watch.EnableRaisingEvents = true;
        _watch = watch;
    }

    // ---------- the end ----------

    private async void Use_Click(object sender, RoutedEventArgs e) => await TryAsync(UseAsync(false));
    private async void UseAll_Click(object sender, RoutedEventArgs e) => await TryAsync(UseAsync(true));

    private async Task UseAsync(bool all)
    {
        if (_state is not { } state || Use is not { } use) return;
        UseButton.IsEnabled = UseAllButton.IsEnabled = false;
        try
        {
            Busy.IsActive = true;
            await use(await WrittenAsync(state), all);
            Close();
        }
        finally { CanUse = _canUse; Busy.IsActive = false; }
    }

    private async void SaveGlb_Click(object sender, RoutedEventArgs e)
    {
        if (_state is not { } state) return;
        var picker = new FileSavePicker { SuggestedFileName = Clean(_name) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("Model", new List<string> { ".glb" });
        if (await picker.PickSaveFileAsync() is not { } file) return;
        await TryAsync(Save());
        async Task Save() { File.Copy(await WrittenAsync(state), file.Path, true); Busy.IsActive = false; }
    }

    private async void SavePicture_Click(object sender, RoutedEventArgs e)
    {
        if (_shown == null) return;
        var picker = new FileSavePicker { SuggestedFileName = Clean(_name) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("Picture", new List<string> { ".png" });
        if (await picker.PickSaveFileAsync() is { } file) await TryAsync(SavePictureAsync(file.Path));
    }

    private async Task SavePictureAsync(string path)
    {
        if (_shown is not { } picture || _bitmap is not { } b) throw new ToolException("There is no picture yet.");
        await TracePicture.SaveAsync(path, picture, b.PixelWidth, b.PixelHeight);
    }

#if DEBUG
    /// <summary>Commands of the tests, which have no hands.</summary>
    public async Task<string> TestAsync(string[] a, string folder)
    {
        switch (a[0])
        {
            case "wait":
            {
                var begun = Stopwatch.StartNew();
                while (IsOpen && StatusText.Text != "Finished" && !WrongBar.IsOpen && begun.Elapsed.TotalSeconds < int.Parse(a[1])) await Task.Delay(100);
                return $"{begun.Elapsed.TotalSeconds:0.0} s: {StatusText.Text} {(WrongBar.IsOpen ? WrongBar.Message : "")}";
            }
            case "enough": Draw(false); _runner!.Enough = int.Parse(a[1]); return "ok";
            case "picture": await SavePictureAsync(Path.Combine(folder, a[1] + ".png")); return $"{_bitmap!.PixelWidth} x {_bitmap.PixelHeight}";
            case "click": await PickAsync(double.Parse(a[1], CultureInfo.InvariantCulture), double.Parse(a[2], CultureInfo.InvariantCulture)); return $"material {Selected}: {LookTitle.Text}";
            case "pick": MaterialList.SelectedItem = MaterialList.Items.OfType<AssetMaterialRow>().First(r => r.At == int.Parse(a[1])); return LookTitle.Text;
            case "slide":
            {
                var s = a[1] switch { "bump" => BumpSlider, "rough" => RoughSlider, "metal" => MetalSlider, _ => GlowSlider };
                s.Value = double.Parse(a[2], CultureInfo.InvariantCulture);
                return s.Header.ToString()!;
            }
            case "colour" or "glow":
                (a[0] == "glow" ? GlowPicker : ColourPicker).Color = Windows.UI.Color.FromArgb(255, Convert.ToByte(a[1][..2], 16), Convert.ToByte(a[1][2..4], 16), Convert.ToByte(a[1][4..], 16));
                return "ok";
            case "kind": KindBox.SelectedIndex = int.Parse(a[1]); await Task.Delay(1500); return $"{(KindBox.SelectedItem as ComboBoxItem)?.Content}";
            case "repeat": RepeatBox.Value = double.Parse(a[1], CultureInfo.InvariantCulture); await Task.Delay(1500); return "ok";
            case "set": await WriteAsync(a[1], JsonValue.Create(a.Length > 2 ? a[2] : "")); return "ok";
            case "undo": await BackAsync(_undo, _redo); return $"{_undo.Count} to undo, {_redo.Count} to redo";
            case "redo": await BackAsync(_redo, _undo); return $"{_undo.Count} to undo, {_redo.Count} to redo";
            case "replace": await ReplaceAsync(a[1]); return ShapeText.Text;
            case "turn": (_yaw, _pitch, _away) = (float.Parse(a[1], CultureInfo.InvariantCulture) * MathF.PI / 180, float.Parse(a[2], CultureInfo.InvariantCulture) * MathF.PI / 180, _away * float.Parse(a[3], CultureInfo.InvariantCulture)); Draw(false); return "ok";
            case "list": return $"{TitleText.Text}; {ShapeText.Text}; {string.Join(", ", MaterialList.Items.OfType<AssetMaterialRow>().Select(r => $"{r.Name} ({r.Detail}{(r.Picture != null ? ", picture" : "")})"))}; {(UseAllButton.Visibility == Visibility.Visible ? UseAllButton.Content : "one only")}";
            case "use": await UseAsync(a.Length > 1 && a[1] == "all"); return IsOpen ? "still open" : "used";
            case "close": Close(); return "ok";
        }
        return "?";
    }
#endif
}
