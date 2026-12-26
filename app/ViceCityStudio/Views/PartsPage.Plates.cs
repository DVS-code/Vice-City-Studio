using System.Numerics;
using System.Runtime.InteropServices.WindowsRuntime;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>A license plate in the list.</summary>
public sealed class PlateRow
{
    /// <summary>The game's part, or null: what the vehicle has.</summary>
    public uint? Part { get; init; }
    public string Name { get; init; } = "";
    public string Detail { get; init; } = "";
    /// <summary>The part it is drawn as.</summary>
    internal uint? Like { get; init; }
    internal string? Text { get; init; }

    private ImageSource? _picture;
    /// <summary>Drawn when the list first shows the row.</summary>
    public ImageSource Picture => _picture ??= PartsPage.ImageOf(Plates.Picture(Like, Text, 192), 192);
}

/// <summary>The License plates tab: which of the game's plates the vehicle open here has, what is on it, and whether there is one at the front.</summary>
public sealed partial class PartsPage
{
    private VehicleData? _plateData;
    private string? _platesOf;
    private (uint? Style, string? Text, bool Front, int Versions) _plateStock;
    private List<PlateRow> _plateRows = new();
    private readonly Dictionary<string, (string File, (Matrix4x4 Place, bool Over) Is, List<MeshGeometryModel3D> Views)> _platesShown = new();

    private bool OnPlates => ViewBar.SelectedItem == PlatesItem;

    private const string AllPlates = "All plates";

    /// <summary>The places for a plate: the rear one first.</summary>
    private List<PartState> PlatePlaces() => _project?.Parts.Where(IsPlate).OrderBy(p => p.Bone == "plate_r" ? 0 : 1).ToList() ?? new();

    /// <summary>The place that keeps how the vehicle's plates look.</summary>
    private PartState? PlateKeeper => PlatePlaces().FirstOrDefault();

    private PlateLook Look => PlateKeeper?.Plate ?? PlateLook.Stock;

    /// <summary>A plate's pixels to show: nothing is decoded on the way, as the panel has another picture with every letter that is typed.</summary>
    internal static ImageSource ImageOf(byte[] px, int width)
    {
        var image = new WriteableBitmap(width, width / 2);
        using (var to = image.PixelBuffer.AsStream()) to.Write(px);
        image.Invalidate();
        return image;
    }

    /// <summary>Reads what the game has for the vehicle open here.</summary>
    private async Task LoadPlatesAsync()
    {
        if (_vehicle is not { } vehicle || _platesOf == vehicle.Name) return;
        try
        {
            var data = await VehicleData.GetAsync();
            if (_vehicle != vehicle) return;
            (_plateData, _platesOf) = (data, vehicle.Name);
            _plateStock = Plates.StockOf(data, vehicle.Name);
            await ReadyPictureAsync();
            if (_vehicle != vehicle) return;
            FillPlates();
            Sync();
        }
        catch (Exception ex)
        {
            App.Log($"plates: {vehicle.Name}: {ex}");
            if (OnPlates) Result(InfoBarSeverity.Error, "The vehicle's license plates could not be read", ex.Message);
        }
    }

    private void ForgetPlates()
    {
        (_platesOf, _plateStock, _plateTold) = (null, default, null);
        _platesShown.Clear();
    }

    // ---- the list ----

    private void FillPlates()
    {
        if (!OnPlates) return;
        _syncing = true;
        if (_project == null || PlateKeeper == null || _platesOf == null) _plateRows = new();
        else
        {
            var text = SearchBox.Text.Trim();
            var group = GroupBox.SelectedItem as string ?? AllPlates;
            bool small = Plates.IsSmall(_plateStock.Style);
            _plateRows = Plates.Designs.Where(d => !small || d.Small != 0).Where(d => text.Length > 0 ? $"{d.Name} {d.Line} {d.Group}".Contains(text, StringComparison.OrdinalIgnoreCase) : group == AllPlates || d.Group == group)
                .Select(d => new PlateRow { Part = small ? d.Small : d.Part, Like = d.Part, Name = d.Name, Detail = d.Group }).ToList();
            if (text.Length == 0)
                _plateRows.Insert(0, new PlateRow { Name = "As in the game", Like = _plateStock.Style, Text = _plateStock.Text, Detail = Plates.DesignOf(_plateStock.Style)?.Name ?? "" });
        }
        PlateList.ItemsSource = _plateRows;
        _syncing = false;
        ShowPlateRow(true);
    }

    private void ShowPlateRow(bool into)
    {
        var now = _plateRows.FirstOrDefault(r => r.Part == Look.Part);
        if (ReferenceEquals(PlateList.SelectedItem, now)) return;
        bool was = _syncing;
        _syncing = true;
        PlateList.SelectedItem = now;
        _syncing = was;
        if (into && now != null) PlateList.ScrollIntoView(now);
    }

    private void PlateList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncing || PlateList.SelectedItem is not PlateRow row) return;
        ChangePlate(l => l with { Style = row.Part is { } p ? $"{p:X8}" : null });
    }

    // ---- editing ----

    private void ChangePlate(Func<PlateLook, PlateLook> change, string key = "")
    {
        if (PlateKeeper is not { } keeper) return;
        var look = change(Look);
        if (look == Look) return;
        Change(new[] { keeper.Id }, p => p with { Plate = look.IsStock ? null : look }, key);
    }

    private void PlateText_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_syncing) return;
        var text = Plates.Allowed(PlateText.Text);
        if (text != PlateText.Text)
        {
            int at = Math.Min(PlateText.SelectionStart, text.Length);
            _syncing = true;
            PlateText.Text = text;
            PlateText.SelectionStart = at;
            _syncing = false;
        }
        ChangePlate(l => l with { Text = text.Trim().Length == 0 ? null : text }, "plate text");
    }

    /// <summary>Makes an own picture ready to be drawn.</summary>
    private async Task ReadyPictureAsync()
    {
        if (Look.Picture is not { } picture) return;
        try
        {
            if (!await Plates.ReadyAsync(picture, _folder)) Result(InfoBarSeverity.Warning, "The license plate's picture is gone", $"{picture.Title}: pick it again on the License plates tab.");
        }
        catch (Exception ex) { App.Log($"plates: {picture.Title}: {ex}"); }
    }

    private async void PlatePick_Click(object sender, RoutedEventArgs e)
    {
        if (!Held && await Pictures.PickAsync() is { } file) await UsePlatePictureAsync(file);
    }

    private async Task UsePlatePictureAsync(string file)
    {
        if (PlateKeeper == null) return;
        var (project, was) = (_project, Look.Picture);
        SetBusy("Reading the picture…");
        PlatePicture picture;
        try
        {
            picture = await Plates.PickedAsync(file, was, _folder == null ? null : Path.GetFileName(_folder)) with { Long = Look.Long };
            await Plates.ReadyAsync(picture, _folder);
        }
        catch (Exception ex)
        {
            App.Log($"plates: {file}: {ex}");
            Result(InfoBarSeverity.Error, "The picture can't be used", ex.Message);
            return;
        }
        finally { SetBusy(null); }
        if (_project == project) ChangePlate(l => l with { Picture = picture });
    }

    private void PlateNoPicture_Click(object sender, RoutedEventArgs e) => ChangePlate(l => l with { Picture = null, Bare = false });

    private async void PlateFill_Click(object sender, RoutedEventArgs e) => await FillPlateAsync(PlateFill.IsChecked == true);

    private async Task FillPlateAsync(bool full)
    {
        if (Look.Picture is not { } picture) return;
        var to = picture with { Stretch = full };
        try { await Plates.ReadyAsync(to, _folder); }
        catch (Exception ex) { App.Log($"plates: {picture.Title}: {ex}"); }
        ChangePlate(l => l.Picture == picture ? l with { Picture = to } : l);
    }

    private void PlateFront_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncing || PlateFront.SelectedIndex < 0) return;
        ChangePlate(l => l with { Front = PlateFront.SelectedIndex switch { 1 => true, 2 => false, _ => null } });
    }

    private void PlateBare_Click(object sender, RoutedEventArgs e) => ChangePlate(l => l with { Bare = PlateBare.IsChecked == true });

    private void PlateNoFrame_Click(object sender, RoutedEventArgs e) => ChangePlate(l => l with { NoFrame = PlateNoFrame.IsChecked == true });

    private async void PlateLong_Click(object sender, RoutedEventArgs e) => await LongPlateAsync(PlateLong.IsChecked == true);

    /// <summary>Makes the plate a long one or the game's own size. The game's frame doesn't fit a long one: it goes.</summary>
    private async Task LongPlateAsync(bool on)
    {
        var picture = Look.Picture is { } p ? p with { Long = on } : null;
        try { if (picture != null) await Plates.ReadyAsync(picture, _folder); }
        catch (Exception ex) { App.Log($"plates: {picture?.Title}: {ex}"); }
        ChangePlate(l => l with { Long = on, NoFrame = on || l.NoFrame && !l.Long, Picture = l.Picture == null ? null : l.Picture with { Long = on } });
    }

    /// <summary>Where a plate is and how large.</summary>
    private Matrix4x4 PlatePlace(PartState p) => Look.Long ? Matrix4x4.CreateScale(Plates.LongWidth / Plates.Width, Plates.LongHeight / Plates.Height, 1) * Place(p) : Place(p);

    private void PlateReset_Click(object sender, RoutedEventArgs e) => ChangePlate(_ => PlateLook.Stock);

    private async void PlateMove_Click(object sender, RoutedEventArgs e)
    {
        if (PlateKeeper is not { } keeper) return;
        ViewBar.SelectedItem = LightsItem;
        await Task.Yield();
        Select(keeper.Id);
    }

    /// <summary>The tab's panel.</summary>
    private void ShowPlatePanel()
    {
        bool on = OnPlates && _project != null && PlateKeeper != null;
        PlatePanel.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        if (!OnPlates) return;
        PartPanel.Visibility = Visibility.Collapsed;
        NothingText.Visibility = on || _project == null ? Visibility.Collapsed : Visibility.Visible;
        NothingText.Text = "This vehicle has no place for a license plate";
        if (!on) return;
        bool was = _syncing;
        _syncing = true;
        var look = Look;
        PlateTitle.Text = look.Part is { } part ? Plates.DesignOf(part)?.Name ?? "License plate" : "As in the game";
        PlateImage.Source = ImageOf(Plates.Picture(look.Part ?? _plateStock.Style, PlateTextShown(look), 512, look.Picture), 512);
        PlateBare.Visibility = look.Picture != null ? Visibility.Visible : Visibility.Collapsed;
        PlateBare.IsChecked = look.Bare;
        PlateNoFrame.IsChecked = look.NoFrame;
        PlateLong.IsChecked = look.Long;
        PlateBorder.Height = look.Long ? 60 : 142;
        PlateText.IsEnabled = !IsBare(look);
        PlateOwn.Text = look is { Picture: { } bare, Bare: true } ? bare.Title : look.Picture is { } own ? $"{own.Title}. The letters are those of the plate picked on the left." : "The game's picture. An own one covers the whole plate: " + (look.Long ? "52 to 11 fits best." : "twice as wide as high fits best.");
        PlatePick.Content = look.Picture == null ? "Own picture…" : "Other picture…";
        PlateNoPicture.IsEnabled = look.Picture != null;
        PlateFill.Visibility = look.Picture != null ? Visibility.Visible : Visibility.Collapsed;
        PlateFill.IsChecked = look.Picture?.Stretch == true;
        if (Plates.Allowed(PlateText.Text) != (look.Text ?? "")) PlateText.Text = look.Text ?? "";
        PlateText.PlaceholderText = _plateStock.Text?.Trim() is { Length: > 0 } t ? t : "The game's own";
        bool front = PlatePlaces().Any(p => p.Bone == "plate_f");
        PlateFront.Visibility = front ? Visibility.Visible : Visibility.Collapsed;
        PlateFront.SelectedIndex = look.Front switch { true => 1, false => 2, _ => 0 };
        PlateReset.IsEnabled = !look.IsStock;
        var off = PlatePlaces().Where(p => p.Hidden).ToList();
        PlateNote.Text = off.Count == 0 ? "" : off.Count == PlatePlaces().Count ? "The car's license plate is taken off on the Lights and places tab." : $"The {off[0].Label.ToLowerInvariant()} is taken off on the Lights and places tab.";
        PlateNote.Visibility = PlateNote.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        _syncing = was;
        ShowPlateRow(false);
    }

    private bool IsBare(PlateLook look) => look.Bare && look.Picture != null || Plates.IsBare(look.Part ?? _plateStock.Style);

    private string? PlateTextShown(PlateLook look) => IsBare(look) ? "" : look.Text is { } own ? Plates.Placed(own) : _plateStock.Text;

    // ---- in the view ----

    /// <summary>Whether a plate is at this place, as far as it is known here.</summary>
    private bool HasPlate(PartState place) => !place.Hidden && (place.Bone != "plate_f" || (Look.Front ?? _plateStock.Front));

    /// <summary>The plates on the car: on their own tab, and on every other once they are changed.</summary>
    private List<(PartState Place, string File)> PlatesNow()
    {
        if (_project == null || _platesOf == null || !OnPlates && Look.IsStock) return new();
        var places = PlatePlaces().Where(HasPlate).ToList();
        if (places.Count == 0) return new();
        var file = Plates.Model(Look.Part ?? _plateStock.Style, PlateTextShown(Look), Look.Picture);
        return places.Select(p => (p, file)).ToList();
    }

    private void SyncPlates()
    {
        if (_platesOf != _vehicle?.Name)
        {
            // what it has is read first; that comes back here
            if (OnPlates || !Look.IsStock) _ = LoadPlatesAsync();
        }
        if (_viewport is not { } viewport) return;
        var now = PlatesNow();
        foreach (var bone in _platesShown.Keys.Where(b => now.All(n => n.Place.Bone != b || n.File != _platesShown[b].File)).ToList())
        {
            foreach (var v in _platesShown[bone].Views) viewport.Items.Remove(v);
            _platesShown.Remove(bone);
        }
        foreach (var (p, file) in now)
        {
            var is_ = (Place: PlatePlace(p), Over: OnLights);
            bool had = _platesShown.TryGetValue(p.Bone, out var s);
            if (had && s.Is == is_) continue;
            var views = had ? s.Views : Views(file);
            foreach (var v in views)
            {
                v.HxTransform3D = X(is_.Place);
                v.DepthBias = is_.Over ? -110_000 : 0;   // the place's own sign is over the car there
                if (!had) viewport.Items.Add(v);
            }
            _platesShown[p.Bone] = (file, is_, views);
        }
        List<MeshGeometryModel3D> Views(string file) => PlateShapeOf(file).Meshes.Select(m => new MeshGeometryModel3D
        {
            Geometry = m.Geometry, Material = Material(PlateShapeOf(file).Scene, m.MaterialIndex, false), CullMode = SDX.Direct3D11.CullMode.None, IsHitTestVisible = false
        }).ToList();
    }

    private Shape PlateShapeOf(string file)
    {
        if (_shapes.TryGetValue(file, out var shape)) return shape;
        var scene = SceneBuilder.Build(GltfDocument.Load(file));
        return _shapes[file] = MakeShape(scene, scene.Meshes)!;
    }

    private string? _plateTold;

    /// <summary>Tells the other vehicle tools when the plates look or stand otherwise.</summary>
    private void TellPlates()
    {
        if (_platesOf == null) return;
        var now = string.Join("\n", PlatesChanged().Select(m => $"{m.Glb} {string.Join(" ", m.Matrix)}"));
        if (now == (_plateTold ?? "")) return;
        _plateTold = now;
        TellFitted();
    }

    /// <summary>The changed plates as the other vehicle tools draw them.</summary>
    private IEnumerable<FittedModel> PlatesChanged() => Look.IsStock ? Array.Empty<FittedModel>()
        : PlatesNow().Select(n => new FittedModel($"license plate {n.Place.Bone}", n.File, Array.Empty<string>(), PartProject.Values(PlatePlace(n.Place)), null));

#if DEBUG
    /// <summary>plates | on, off, pick &lt;part or name&gt;, text &lt;text&gt;, front game/on/off, find &lt;text&gt;, group &lt;name&gt;, reset, move</summary>
    internal async Task<string> TestPlatesAsync(string[] a)
    {
        switch (a[1])
        {
            case "on":
                ViewBar.SelectedItem = PlatesItem;
                for (int i = 0; i < 300 && _platesOf == null; i++) await Task.Delay(100);
                break;
            case "off": ViewBar.SelectedItem = PartsItem; break;
            case "pick":
                PlateList.SelectedItem = _plateRows.First(r => a[2] == "game" ? r.Part == null : $"{r.Part:X8}" == a[2] || r.Name.Contains(a[2], StringComparison.OrdinalIgnoreCase));
                break;
            case "text": PlateText.Text = a[2]; break;
            case "front": PlateFront.SelectedIndex = a[2] switch { "on" => 1, "off" => 2, _ => 0 }; break;
            case "find": SearchBox.Text = a[2]; break;
            case "group": GroupBox.SelectedItem = a[2]; break;
            case "picture": await UsePlatePictureAsync(a[2]); break;
            case "fill": await FillPlateAsync(a[2] == "on"); break;
            case "no-picture": PlateNoPicture_Click(this, null!); break;
            case "bare": ChangePlate(l => l with { Bare = a[2] == "on" }); break;
            case "no-frame": ChangePlate(l => l with { NoFrame = a[2] == "on" }); break;
            case "long": await LongPlateAsync(a[2] == "on"); break;
            case "reset": PlateReset_Click(this, null!); break;
            case "move": PlateMove_Click(this, null!); break;
            case "frame" when PlateKeeper is { } k:
                var at = Pivot(k) + k.Pose.Move;
                _orbit.Frame(new SDX.BoundingBox(new(at.X - 0.3f, at.Y - 0.2f, at.Z - 0.1f), new(at.X + 0.3f, at.Y + 0.2f, at.Z + 0.1f)));
                break;
        }
        await Task.Delay(600);
        return $"{(OnPlates ? "plates" : "other")}: {PlateTitle.Text} | look {Look} | stock {_plateStock.Style:X8} '{_plateStock.Text}' front {_plateStock.Front} of {_plateStock.Versions} | {_plateRows.Count} rows, "
            + $"shown {string.Join(", ", _platesShown.Select(s => $"{s.Key} {Path.GetFileName(s.Value.File)}"))} | told {(_vehicle is { } v ? CarUpgrades.On(v.Name, _project!.IsConverted ? _folder : null)?.Add.Count : null)} | {PlateNote.Text}";
    }
#endif
}
