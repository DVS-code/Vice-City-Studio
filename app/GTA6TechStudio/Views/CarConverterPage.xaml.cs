using System.Text.Json;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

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

    public CarConverterPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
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
    }

#if DEBUG
    public void TestModel(string path) => ModelBox.Text = path;

    public Task TestConvert() => ConvertAsync();
#endif

    private string ModelPath => ModelBox.Text.Trim().Trim('"');

    private void UpdateButtons()
    {
        bool file = File.Exists(ModelPath);
        ViewButton.IsEnabled = file && Path.GetExtension(ModelPath).ToLowerInvariant() is ".glb" or ".gltf" or ".zip";
        ConvertButton.IsEnabled = file && _donor != null && !_busy && App.Settings.GameFolderValid;
    }

    private void SetBusy(string? text)
    {
        _busy = text != null;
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
        foreach (var t in new[] { ".glb", ".gltf", ".obj", ".zip" }) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) ModelBox.Text = file.Path;
    }

    private async void Forza_Click(object sender, RoutedEventArgs e)
    {
        if (await new ForzaCarDialog().PickAsync() is { } car) ModelBox.Text = car.Path;
    }

    private void View_Click(object sender, RoutedEventArgs e) => ViewportPage.Open(ModelPath, Path.GetFileName(ModelPath));

    private async void ModelBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        UpdateButtons();
        ResultBar.IsOpen = false;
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
                Detail = $"{d.Length:0.0} m long, {d.Wheelbase:0.00} m between the axles"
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
        DonorText.Text = $"Replaces the {vehicle.Title}";
        DonorList.SelectedItem = (DonorList.ItemsSource as List<DonorRow>)?.FirstOrDefault(r => r.Vehicle.Name == vehicle.Name);
        UpdateButtons();
    }

    private async void Convert_Click(object sender, RoutedEventArgs e) => await ConvertAsync();

    private async Task ConvertAsync()
    {
        if (_donor is not { } donor || _busy) return;
        SetBusy("Converting…");
        ResultBar.IsOpen = false;
        try
        {
            var path = ModelPath;
            var model = await Task.Run(() => ModelFile.Open(path));
            var name = ModInstaller.NameOf(Path.GetFileNameWithoutExtension(model));
            var car = await Vehicles.SplitAsync(model, donor, new[] { "wheels", "uniform", "bounds", "none" }[Math.Max(0, FitBox.SelectedIndex)],
                TurnBox.SelectedIndex, name);
            _asksFor = false;
            PartsPage.Open(donor, car, $"{name}-on-{donor.Name}");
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
