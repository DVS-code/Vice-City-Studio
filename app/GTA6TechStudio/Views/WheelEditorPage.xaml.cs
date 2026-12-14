using System.ComponentModel;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace GTA6TechStudio.Views;

/// <summary>A vehicle of the list; the dot says that its wheels are changed.</summary>
public sealed class WheelVehicle : INotifyPropertyChanged
{
    public VehicleInfo Info { get; init; } = null!;
    private bool _changed;
    public bool Changed
    {
        set { if (value == _changed) return; _changed = value; PropertyChanged?.Invoke(this, new(nameof(Dot))); }
    }
    public Visibility Dot => _changed ? Visibility.Visible : Visibility.Collapsed;
    public event PropertyChangedEventHandler? PropertyChanged;
    public override string ToString() => Info.Title;   // what a screen reader says
}

/// <summary>A rim or tyre to pick.</summary>
public sealed class WheelTile
{
    public WheelModel Model { get; init; } = null!;
    public string? File { get; init; }
    /// <summary>Read when the tile comes into view.</summary>
    public ImageSource? Picture => File == null ? null : new BitmapImage(new Uri(File)) { DecodePixelWidth = 124 };
    public override string ToString() => Model.Name;
}

/// <summary>
/// The wheels of the vehicles: rims, tyres, rim colours, sizes and how they stand. The colours and sizes are in WheelEditorPage.Rows.cs, the 3D view in
/// WheelEditorPage.Model.cs.
/// </summary>
public sealed partial class WheelEditorPage : Page
{
    private WheelMod? _mod;
    private List<WheelVehicle> _vehicles = new();
    private WheelVehicle? _at;
    private string _pictures = "";
    private bool _filling, _opening;

    public WheelEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = Microsoft.UI.Xaml.Navigation.NavigationCacheMode.Required;
        Mod.Save = SaveAsync;
        EditMod.Pages.Add((SaveAsync, ReloadAsync));
        BuildRows();
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += FrameAll;
        // the viewport lives only as long as the page is shown (see ViewportPage)
        Loaded += async (_, _) => { EnsureViewport(); if (_mod == null) await OpenAsync(); };
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
    }

    // ---- opening and saving ----

    private void Busy(string? text)
    {
        BusyPane.Visibility = text != null ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = text ?? "";
        EmptyText.Visibility = text == null && _at == null ? Visibility.Visible : Visibility.Collapsed;
    }

    private async Task OpenAsync()
    {
        if (_opening) return;
        if (!App.Settings.GameFolderValid) { EmptyText.Text = "Set up the game first"; return; }
        _opening = true;
        var last = _at?.Info.Name;
        try
        {
            var mod = await WheelMod.OpenAsync(Busy);
            var all = mod.Take(await Vehicles.AllAsync());
            Busy("Drawing the rims…");
            _pictures = await WheelPictures.FolderAsync();
            _mod = mod;
            _at = null;
            _vehicles = all.Select(v => new WheelVehicle { Info = v }).ToList();
            EmptyText.Text = "Pick a vehicle";
        }
        catch (Exception ex)
        {
            App.Log($"wheels: {ex}");
            EmptyText.Text = ex.Message;
        }
        _opening = false;
        Busy(null);
        Filter();
        Refresh();
        if (_vehicles.FirstOrDefault(v => v.Info.Name == last) is { } again) VehicleList.SelectedItem = again;
    }

    private async Task ReloadAsync()
    {
        if (_mod != null) await OpenAsync();
    }

    private async Task SaveAsync()
    {
        if (_mod is not { Changed: true } mod) return;
        await mod.SaveAsync();
        Refresh();
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

    // ---- the vehicles ----

    private void Filter()
    {
        var text = SearchBox.Text.Trim();
        _filling = true;
        VehicleList.ItemsSource = _vehicles.Where(v => text.Length == 0 || v.Info.Title.Contains(text, StringComparison.CurrentCultureIgnoreCase)
            || v.Info.Name.Contains(text, StringComparison.OrdinalIgnoreCase) || v.Info.ClassLabel.Contains(text, StringComparison.OrdinalIgnoreCase)).ToList();
        VehicleList.SelectedItem = _at;
        _filling = false;
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Filter();

    private async void VehicleList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || VehicleList.SelectedItem is not WheelVehicle v || v == _at) return;
        await ShowAsync(v);
    }

    private async Task ShowAsync(WheelVehicle v)
    {
        _at = v;
        FillModels();
        Refresh();
        await ShowVehicleAsync(v);
    }

    /// <summary>Goes to the vehicle an undone step was on.</summary>
    private async Task GoToAsync(string name)
    {
        if (_vehicles.FirstOrDefault(v => v.Info.Name == name) is { } v && v != _at)
        {
            _filling = true;
            VehicleList.SelectedItem = v;
            _filling = false;
            await ShowAsync(v);
            return;
        }
        MarkModel();
        Refresh();
        ShowWheels();
    }

    private async void Undo_Click(object sender, RoutedEventArgs e) { if (_mod is { CanUndo: true }) await GoToAsync(_mod.Undo()); }
    private async void Redo_Click(object sender, RoutedEventArgs e) { if (_mod is { CanRedo: true }) await GoToAsync(_mod.Redo()); }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        Change(_ => WheelLook.Stock);
        MarkModel();
    }

    private WheelLook Look => _at == null ? WheelLook.Stock : _mod!.LookOf(_at.Info.Name);

    private void Change(Func<WheelLook, WheelLook> change, string? merge = null)
    {
        if (_mod == null || _at == null) return;
        _mod.Set(_at.Info.Name, change(Look), merge);
        Refresh(merge);
        ShowWheels();
    }

    // ---- rims and tyres ----

    private const string AllStyles = "All styles";
    private List<WheelModel> _fitting = new();

    private bool OnTyres => Kind.Items.IndexOf(Kind.SelectedItem) == 1;

    /// <summary>The game's own rim or tyre of the vehicle; null for one that only this vehicle has.</summary>
    private WheelModel? StockModel => _mod!.Catalog.ModelParts.GetValueOrDefault((OnTyres ? _mod.TyreOf(_at!.Info.Name) : _mod.RimOf(_at!.Info.Name)) ?? 0);

    private void Kind_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_at != null) FillModels();
    }

    private void FillModels()
    {
        _filling = true;
        // in place of a rim that only this vehicle has: what cars take
        var like = StockModel ?? _mod!.Catalog.Models.First(m => m.Tyre == OnTyres && m.Family == "car");
        _fitting = _mod!.Catalog.Fitting(like);
        var style = StyleBox.SelectedItem as string ?? AllStyles;
        var styles = _fitting.Select(m => m.Style).Distinct().Order().Prepend(AllStyles).ToList();
        StyleBox.ItemsSource = styles;
        StyleBox.SelectedItem = styles.Contains(style) ? style : AllStyles;
        _filling = false;
        FillStyle();
    }

    private void StyleBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling) FillStyle();
    }

    private void FillStyle()
    {
        _filling = true;
        var style = StyleBox.SelectedItem as string;
        ModelList.ItemsSource = _fitting.Where(m => style == AllStyles || m.Style == style).Select(m => new WheelTile { Model = m, File = WheelPictures.Of(_pictures, m.Model) }).ToList();
        _filling = false;
        MarkModel();
    }

    /// <summary>Marks the rim or tyre the vehicle has now.</summary>
    private void MarkModel()
    {
        if (_at == null || ModelList.ItemsSource is not List<WheelTile> tiles) return;
        var now = (OnTyres ? Look.Tyre : Look.Rim) is { } part ? _mod!.Catalog.ModelParts.GetValueOrDefault(part) : StockModel;
        _filling = true;
        ModelList.SelectedItem = tiles.FirstOrDefault(t => t.Model.Model == now?.Model);
        if (ModelList.SelectedItem != null) ModelList.ScrollIntoView(ModelList.SelectedItem);
        _filling = false;
    }

    private void ModelList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || ModelList.SelectedItem is not WheelTile tile) return;
        uint? part = tile.Model.Model == StockModel?.Model ? null : tile.Model.Part;
        Change(l => OnTyres ? l with { Tyre = part } : l with { Rim = part });
    }
}
