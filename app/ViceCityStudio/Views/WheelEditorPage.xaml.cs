using System.ComponentModel;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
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
    /// <summary>Set for one from outside the game.</summary>
    public ImportedWheel? Imported { get; init; }
    /// <summary>Read when the tile comes into view.</summary>
    public ImageSource? Picture => File == null ? null : new BitmapImage(new Uri(File)) { DecodePixelWidth = 124 };
    public string Label => Imported == null ? Model.Name : "Yours: " + Path.GetFileNameWithoutExtension(Imported.From);
    public string Tip => Imported == null ? Model.Model : $"Made from {Imported.From}, in the place of the game's {Model.Name} ({Model.Model})";
    /// <summary>For one from outside the game: taking it out of the mod.</summary>
    public FlyoutBase? Menu { get; init; }
    public override string ToString() => Label;
}

/// <summary>The car open in the Part Editor, for the Wheels tab to show.</summary>
/// <param name="Vehicle">the game's vehicle whose wheels it has</param>
/// <param name="State">equal as long as the car looks the same</param>
/// <param name="Make">makes its body, without wheels, and the box it fills with them</param>
public sealed record WheelCar(string Vehicle, object State, Func<(HelixToolkit.WinUI.GroupModel3D Body, SharpDX.BoundingBox Bounds)> Make);

/// <summary>
/// The wheels of the vehicles: rims, tyres, rim colours, sizes and how they stand. The colours and sizes are in WheelEditorPage.Rows.cs, the 3D view in
/// WheelEditorPage.Model.cs.
/// </summary>
public sealed partial class WheelEditorPage : Page
{
    private static string? _pendingVehicle;
    /// <summary>The Part Editor's car while this page is its Wheels tab, and the state of it that the view shows.</summary>
    private WheelCar? _car;
    private object? _shownState;
    private WheelMod? _mod;
    private List<WheelVehicle> _vehicles = new();
    private WheelVehicle? _at;
    private string _pictures = "";
    private bool _filling, _opening;

    public WheelEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = Microsoft.UI.Xaml.Navigation.NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
        BuildRows();
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += FrameAll;
        // the viewport lives only as long as the page is shown (see ViewportPage)
        Loaded += async (_, _) => { EnsureViewport(); if (_mod == null) await OpenAsync(); };
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
    }

    /// <summary>
    /// The Part Editor hosts this page on its Wheels tab: it shows the car open there as it is there (a converted car,
    /// not the vehicle it is made on), without its own title, and without the list of vehicles while there is one
    /// (with none, the list is there to pick from).
    /// </summary>
    public async Task FollowAsync(WheelCar? car)
    {
        _car = car;
        var vehicle = car?.Vehicle;
        Root.Padding = new Thickness(0);
        TitlePanel.Visibility = Visibility.Collapsed;
        VehiclePane.Visibility = vehicle == null ? Visibility.Visible : Visibility.Collapsed;
        VehicleColumn.Width = new GridLength(vehicle == null ? 230 : 0);
        if (_mod != null && _mod != CarWheels.Live && !_opening)
        {
            // the mod's wheels were read anew elsewhere, or their file was taken back
            _pendingVehicle = vehicle;
            await OpenAsync();
            return;
        }
        if (vehicle == null) return;
        if (_mod == null || _opening)
        {
            // OpenAsync selects it once the wheels are read
            _pendingVehicle = vehicle;
            return;
        }
        await GoToAsync(vehicle);
    }

    /// <summary>Makes another mod the one the wheels go into, as typing its name does.</summary>
    internal Task<bool> OpenModAsync(string name) => Mod.SwitchToAsync(name);

    /// <summary>The vehicle shown, by its game name.</summary>
    public string? Vehicle => _at?.Info.Name;

    protected override async void OnNavigatedTo(Microsoft.UI.Xaml.Navigation.NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_mod == null)
        {
            if (IsLoaded) await OpenAsync();
            return;
        }
        if (_pendingVehicle is { } name)
        {
            _pendingVehicle = null;
            await GoToAsync(name);
        }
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
        var last = _pendingVehicle ?? _at?.Info.Name;
        try
        {
            WheelMod mod;
            do
            {
                mod = await CarWheels.LiveAsync(Busy);
                var all = mod.Take(await Vehicles.AllAsync());
                Busy("Drawing the rims…");
                _pictures = await WheelPictures.FolderAsync();
                _mod = mod;
                _at = null;
                _importPictures.Clear();
                foreach (var w in mod.Imported) await PictureAsync(w);
                _vehicles = all.Select(v => new WheelVehicle { Info = v }).ToList();
            }
            // another mod was opened meanwhile (a car's own, by the Wheels tab): the wheels of the last one must not go into it
            while (mod != CarWheels.Live);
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
        last = _pendingVehicle ?? last;   // another may have been opened meanwhile
        _pendingVehicle = null;
        if (last != null && _mod != null) await GoToAsync(last);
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

    /// <summary>Goes to a vehicle: the Part Editor's, or the one an undone step was on.</summary>
    private async Task GoToAsync(string name)
    {
        var v = _vehicles.FirstOrDefault(v => v.Info.Name == name);
        if (v == null)
        {
            // not the one shown before
            _at = null;
            VehicleList.SelectedItem = null;
            ClearView();
            EmptyText.Text = "This vehicle has no wheels to change";
            Busy(null);
            Refresh();
            return;
        }
        if (v != _at)
        {
            _filling = true;
            VehicleList.SelectedItem = v;
            _filling = false;
            await ShowAsync(v);
            return;
        }
        MarkModel();
        Refresh();
        if (CarOf(v) is { } car && !car.State.Equals(_shownState)) await ShowVehicleAsync(v, frame: false);
        else ShowWheels();
    }

    /// <summary>The Part Editor's car when it is this vehicle's.</summary>
    private WheelCar? CarOf(WheelVehicle v) => _car?.Vehicle == v.Info.Name ? _car : null;

    private async void Undo_Click(object sender, RoutedEventArgs e) { if (_mod is { CanUndo: true }) await SteppedAsync(_mod.Undo(), "Undone"); }
    private async void Redo_Click(object sender, RoutedEventArgs e) { if (_mod is { CanRedo: true }) await SteppedAsync(_mod.Redo(), "Redone"); }

    /// <summary>After a step on <paramref name="vehicle"/>: shows it, but the Part Editor's car stays when the step was on another one.</summary>
    private async Task SteppedAsync(string vehicle, string what)
    {
        if (_car is { } car && car.Vehicle != vehicle)
        {
            Mod.Show(InfoBarSeverity.Informational, $"{what} on the {_vehicles.FirstOrDefault(v => v.Info.Name == vehicle)?.Info.Title ?? vehicle}", "");
            vehicle = car.Vehicle;
        }
        await GoToAsync(vehicle);
    }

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
    private const string Yours = "Yours";
    /// <summary>The pictures of the imports, by model.</summary>
    private readonly Dictionary<string, string?> _importPictures = new();

    /// <summary>The game's own rim or tyre of the vehicle; null for one that only this vehicle has.</summary>
    private WheelModel? StockModel => _mod!.Catalog.ModelParts.GetValueOrDefault((OnTyres ? _mod.TyreOf(_at!.Info.Name) : _mod.RimOf(_at!.Info.Name)) ?? 0);

    private void Kind_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        ImportText.Text = OnTyres ? "Import a tyre" : "Import a rim";
        ImportForza.IsEnabled = !OnTyres; // Forza's tyres are not read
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
        if (_fitting.Any(m => _mod.ImportOf(m.Model) != null)) styles.Insert(1, Yours);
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
        ModelList.ItemsSource = _fitting.Select(m => (Model: m, Imported: _mod!.ImportOf(m.Model))).Where(m => style == AllStyles || (style == Yours ? m.Imported != null : m.Model.Style == style))
            .OrderBy(m => m.Imported == null).Select(m => new WheelTile
            {
                Model = m.Model, Imported = m.Imported,
                File = m.Imported != null ? _importPictures.GetValueOrDefault(m.Model.Model) : WheelPictures.Of(_pictures, m.Model.Model),
                Menu = m.Imported is { } w ? RemoveMenu(w) : null
            }).ToList();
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

    // ---- rims and tyres from outside the game ----

    private async Task PictureAsync(ImportedWheel w)
    {
        try { _importPictures[w.Model] = await _mod!.PictureAsync(w); }
        catch (Exception ex) { App.Log($"wheel picture {w.Model}: {ex.Message}"); _importPictures[w.Model] = null; }
    }

    private MenuFlyout RemoveMenu(ImportedWheel w)
    {
        var item = new MenuFlyoutItem { Text = "Take it out of the mod", Icon = new FontIcon { Glyph = "\uE74D" } };
        item.Click += (_, _) => Unimport(w);
        var menu = new MenuFlyout();
        if (w.Source != null && File.Exists(w.Source))
        {
            var turn = new MenuFlyoutItem { Text = "Turn it round", Icon = new FontIcon { Glyph = "\uE7AD" } };
            turn.Click += async (_, _) => await TurnAsync(w);
            menu.Items.Add(turn);
        }
        menu.Items.Add(item);
        return menu;
    }

    /// <summary>Builds an import again from its file with the other side out (when the side the face was taken for is the inside).</summary>
    internal async Task<string?> TurnAsync(ImportedWheel w)
    {
        if (_mod == null) return "no vehicle";
        var slot = _mod.Catalog.Models.FirstOrDefault(m => m.Model == w.Model && m.Tyre == w.Tyre);
        if (slot == null || w.Source == null || !File.Exists(w.Source)) return "no file";
        ImportButton.IsEnabled = false;
        WheelsBusy.IsActive = true;
        try
        {
            var (now, _, _) = await _mod.ImportAsync(w.Source, slot, !w.Flip, text => Mod.Show(InfoBarSeverity.Informational, text, ""));
            await PictureAsync(now);
            FillModels();
            MarkModel();
            ShowWheels();
            Mod.Show(InfoBarSeverity.Success, "Turned round", $"Your {(w.Tyre ? "tyre" : "rim")} has the other side out now. Install the mod again to see it in the game.");
            return null;
        }
        catch (Exception ex)
        {
            App.Log($"wheel turn {w.Model}: {ex}");
            Mod.Show(InfoBarSeverity.Error, "It could not be turned round", ex.Message);
            return ex.Message;
        }
        finally
        {
            ImportButton.IsEnabled = true;
            WheelsBusy.IsActive = _wheelsBusy;
        }
    }

    private void Unimport(ImportedWheel w)
    {
        if (_mod == null) return;
        _mod.Unimport(w);
        _importPictures.Remove(w.Model);
        FillModels();
        Refresh();
        ShowWheels();
        Mod.Show(InfoBarSeverity.Informational, "Taken out", $"The game's own {(w.Tyre ? "tyre" : "rim")} is back in its place. Save, then install the mod.");
    }

    private async Task<bool> AskShared(string text)
    {
        var dialog = new ContentDialog { Title = "Other vehicles get it too", Content = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap }, PrimaryButtonText = "Go on", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Close, XamlRoot = XamlRoot };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    private async void ImportForza_Click(object sender, RoutedEventArgs e)
    {
        if (await new ForzaCarDialog(wheels: true).PickAsync() is { } wheel) await ImportAsync(wheel.Path);
    }

    private async void Import_Click(object sender, RoutedEventArgs e)
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in new[] { ".glb", ".zip" }) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) await ImportAsync(file.Path);
    }

    /// <summary>
    /// Puts the rim or tyre of a file on the vehicle shown: built into the mod in the place of a model of the game that fits there and that no
    /// vehicle has. Says what went wrong, or null.
    /// </summary>
    /// <param name="shared">asked when the model is some vehicles' of the game too, with their names; true goes on (a test's answer, else a dialog's)</param>
    internal async Task<string?> ImportAsync(string file, bool flip = false, Func<string, Task<bool>>? shared = null)
    {
        if (_mod == null || _at == null) return "no vehicle";
        var at = _at;
        bool tyre = OnTyres;
        var like = StockModel ?? _mod.Catalog.Models.First(m => m.Tyre == tyre && m.Family == "car");
        // a rim imported for this vehicle before goes again into its own place
        var now = (tyre ? Look.Tyre : Look.Rim) is { } p ? _mod.Catalog.ModelParts.GetValueOrDefault(p) : null;
        var slot = now != null && _mod.ImportOf(now.Model) != null ? now : _mod.FreeSlot(like);
        if (slot == null)
        {
            Mod.Show(InfoBarSeverity.Error, "No room", $"Every {(tyre ? "tyre" : "rim")} of the game that fits this vehicle is a vehicle's own or holds an import already. Take an import out of the mod first.");
            return "no free model";
        }
        var others = _mod.VehiclesWith(slot.Model).Where(v => v != Vehicles.Joaat(_at.Info.Name)).Select(v => _vehicles.FirstOrDefault(x => Vehicles.Joaat(x.Info.Name) == v)?.Info.Title ?? $"0x{v:X8}").Order().ToList();
        if (others.Count > 0)
        {
            var names = string.Join(", ", others.Take(8)) + (others.Count > 8 ? $" and {others.Count - 8} more" : "");
            var text = $"Every {(tyre ? "tyre" : "rim")} of the game that fits is on some vehicle already. Yours takes the place of the {slot.Name} ({slot.Model}), so these get it too: {names}.";
            if (!await (shared ?? AskShared)(text)) return "not shared";
        }
        ImportButton.IsEnabled = false;
        WheelsBusy.IsActive = true;
        try
        {
            var (w, notes, _) = await _mod.ImportAsync(file, slot, flip, text => Mod.Show(InfoBarSeverity.Informational, text, ""));
            await PictureAsync(w);
            // it goes on the vehicle it was picked for
            if (_at != at) await ShowAsync(at);
            FillModels();
            var part = slot.Part == StockModel?.Part ? (uint?)null : slot.Part;
            Change(l => tyre ? l with { Tyre = part } : l with { Rim = part });
            MarkModel();
            ShowWheels();
            Mod.Show(InfoBarSeverity.Success, tyre ? "Your tyre is on" : "Your rim is on",
                $"In place of the game's {slot.Name}{(others.Count switch { 0 => "", 1 => $", which the {others[0]} has too", _ => $", which {others.Count} other vehicles have too" })}. Save, then install the mod."
                + (notes.Count > 0 ? " " + string.Join(". ", notes) + "." : ""));
            return null;
        }
        catch (Exception ex)
        {
            App.Log($"wheel import {file}: {ex}");
            Mod.Show(InfoBarSeverity.Error, tyre ? "The tyre could not be made" : "The rim could not be made", ex.Message);
            return ex.Message;
        }
        finally
        {
            ImportButton.IsEnabled = true;
            WheelsBusy.IsActive = _wheelsBusy;
        }
    }
}
