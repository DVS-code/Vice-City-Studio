using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using Windows.UI;

namespace GTA6TechStudio.Views;

/// <summary>A paint to choose: the game's linear RRGGBB, shown as the screen draws it.</summary>
public sealed class PaintSwatch
{
    public string Hex { get; init; } = "";
    public string Label { get; init; } = "";
    public Brush Brush => new SolidColorBrush(PaintColour.ToScreen(Hex));
    public override string ToString() => Label;   // what a screen reader says
}

/// <summary>Between the game's linear paint bytes and screen (sRGB) colours.</summary>
internal static class PaintColour
{
    public static Color ToScreen(string hex)
    {
        int n = int.Parse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return Color.FromArgb(255, Encode((n >> 16) & 255), Encode((n >> 8) & 255), Encode(n & 255));
    }

    public static string FromScreen(Color c) => $"{Decode(c.R):X2}{Decode(c.G):X2}{Decode(c.B):X2}";

    private static byte Encode(int v) => (byte)Math.Round(255 * SceneBuilder.LinearToScreen(v / 255f));

    private static byte Decode(byte v)
    {
        double s = v / 255.0;
        return (byte)Math.Round(255 * (s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4)));
    }
}

/// <summary>Every vehicle of the game, whole, as ForzaTech Studio opens a car: body, interior, glass, rims and tyres.</summary>
public sealed partial class VehiclesPage : Page
{
    private static List<VehicleInfo>? _all;
    private VehicleInfo? _current;
    private string? _paint;      // linear RRGGBB; null: as the game's first version
    private bool _busy;

    public VehiclesPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (_all == null) await LoadAsync();
        else if (VehicleList.ItemsSource == null) ApplyFilter();
        if (_current == null && ConvertedCars.Vehicle is { } name && (VehicleList.ItemsSource as List<VehicleInfo>)?.FirstOrDefault(v => v.Name == name) is { } vehicle)
        {
            VehicleList.SelectedItem = vehicle;
            VehicleList.ScrollIntoView(vehicle);
        }
        else if (_current != null) await ModelBox.ShowAsync(_current);   // a car may have been saved since
    }

    private async Task LoadAsync(bool again = false)
    {
        if (!App.Settings.GameFolderValid)
        {
            CountText.Text = "Set up the game first";
            return;
        }
        ListBusy.IsActive = true;
        try
        {
            _all = await Vehicles.AllAsync(again);
            ApplyFilter();
            if (_all.Count == 0)
            {
                _all = null;
                await App.ShowMessageAsync("No vehicles found", "Update the name list in Game Setup, then press Reload.");
            }
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not list the vehicles", ex.Message);
        }
        finally
        {
            ListBusy.IsActive = false;
        }
    }

    private void ApplyFilter()
    {
        if (_all == null) return;
        var text = SearchBox.Text?.Trim() ?? "";
        var group = GroupFilter.SelectedIndex > 0 ? GroupFilter.SelectedItem as string : null;
        var list = _all
            .Where(v => group == null || v.Group == group)
            .Where(v => text.Length == 0 || v.Name.Contains(text, StringComparison.OrdinalIgnoreCase) ||
                        v.Title.Contains(text, StringComparison.OrdinalIgnoreCase) || v.ClassLabel.Contains(text, StringComparison.OrdinalIgnoreCase))
            .ToList();
        VehicleList.ItemsSource = list;
        if (_current != null && list.Contains(_current)) VehicleList.SelectedItem = _current;
        CountText.Text = $"{list.Count:N0} of {_all.Count:N0}";
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => ApplyFilter();

    private void GroupFilter_SelectionChanged(object sender, SelectionChangedEventArgs e) => ApplyFilter();

    private async void Reload_Click(object sender, RoutedEventArgs e)
    {
        _all = null;
        await LoadAsync(again: true);
    }

    private async void VehicleList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (VehicleList.SelectedItem is not VehicleInfo vehicle || vehicle == _current) return;
        _current = vehicle;
        _paint = null;
        DetailTitle.Text = vehicle.Title;
        DetailSubtitle.Text = vehicle.Subtitle;

        var details = new List<string>();
        if (vehicle.High != null) details.Add("High (as seen up close)");
        if (vehicle.Medium != null) details.Add("Medium");
        if (vehicle.Low != null) details.Add("Low (as seen from far away)");
        DetailBox.ItemsSource = details;
        DetailBox.SelectedIndex = 0;

        PartList.ItemsSource = vehicle.Parts.Select(p => new VehiclePart { Entry = p, Label = PartNames.Friendly(VehiclePart.LabelOf(vehicle, p).Replace(' ', '_')) }).ToList();
        PartsTitle.Text = vehicle.Parts.Count == 1 ? "1 add-on part" : $"{vehicle.Parts.Count:N0} add-on parts";
        PartsNote.Text = vehicle.Parts.Count == 0
            ? ""
            : "Hoods, splitters, roof racks and other extras";
        PaintList.ItemsSource = null;
        PaintText.Text = "";
        OptionsCard.Visibility = PartsCard.Visibility = Visibility.Visible;
        UpdateButtons();
        _ = ModelBox.ShowAsync(vehicle);

        try
        {
            var paints = await Vehicles.PaintsAsync(vehicle.Name);
            if (_current != vehicle) return;
            PaintList.ItemsSource = paints.Select((p, i) => new PaintSwatch { Hex = p, Label = $"Game paint {i + 1}" }).ToList();
            if (_paint != null) return;   // a colour was picked meanwhile
            if (paints.Count > 0) PaintList.SelectedIndex = 0;
            else PaintText.Text = "The game gives this one no paint of its own.";
        }
        catch (Exception ex)
        {
            if (_current == vehicle) PaintText.Text = ex.Message;
        }
    }

    private void PaintList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (PaintList.SelectedItem is not PaintSwatch paint) return;
        _paint = paint.Hex;
        PaintText.Text = paint.Label;
    }

    private void Picker_ColorChanged(ColorPicker sender, ColorChangedEventArgs args)
    {
        if (_current == null) return;   // the page setting itself up
        PaintList.SelectedItem = null;
        _paint = PaintColour.FromScreen(args.NewColor);
        PaintText.Text = $"#{args.NewColor.R:X2}{args.NewColor.G:X2}{args.NewColor.B:X2}";
    }

    private void PartList_SelectionChanged(object sender, SelectionChangedEventArgs e) => UpdateButtons();

    private void UpdateButtons()
    {
        ViewButton.IsEnabled = EditButton.IsEnabled = ExportButton.IsEnabled = !_busy && _current != null;
        DonorButton.IsEnabled = !_busy && _current is { IsCar: true, High: not null, Medium: not null, Low: not null };
        PartButton.IsEnabled = !_busy && PartList.SelectedItem != null;
    }

    private string? Entry => (DetailBox.SelectedItem as string)?[0] switch
    {
        'H' => _current?.High,
        'M' => _current?.Medium,
        'L' => _current?.Low,
        _ => null
    };

    /// <summary>Runs <paramref name="make"/> with the page busy; null (and a message) when it fails.</summary>
    private async Task<string?> RunAsync(string what, Func<Task<string>> make)
    {
        if (_busy) return null;
        _busy = true;
        ActionBusy.IsActive = true;
        ActionText.Text = what;
        UpdateButtons();
        try
        {
            return await make();
        }
        catch (Exception ex)
        {
            App.Log($"vehicles: {what} {ex.Message}");
            await App.ShowMessageAsync("Could not open the vehicle", ex.Message);
            return null;
        }
        finally
        {
            _busy = false;
            ActionBusy.IsActive = false;
            ActionText.Text = "";
            UpdateButtons();
        }
    }

    private Task<string?> AssembleAsync(VehicleInfo vehicle, string entry)
    {
        var (paint, car) = (_paint, ModelBox.Car);
        ConvertedCars.Vehicle = vehicle.Name;
        return RunAsync($"Assembling {car?.Name ?? vehicle.Title}…", async () => await Vehicles.GlbAsync(vehicle, entry, paint, car, await CarLook.OfAsync(vehicle, car)));
    }

    private async void View_Click(object sender, RoutedEventArgs e)
    {
        if (_current is not { } vehicle || Entry is not { } entry) return;
        if (await AssembleAsync(vehicle, entry) is { } glb) ViewportPage.Open(glb, ModelBox.Car?.Name ?? vehicle.Title, ViewportPage.GameSlot);
    }

    private void Edit_Click(object sender, RoutedEventArgs e)
    {
        if (ModelBox.Car is { } car) PartsPage.OpenSaved(car.Folder);
        else if (_current != null) PartsPage.Open(_current, _paint);
    }

    private void VehicleList_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if ((e.OriginalSource as FrameworkElement)?.DataContext is VehicleInfo) View_Click(sender, e);
    }

    private async void ViewPart_Click(object sender, RoutedEventArgs e)
    {
        if (PartList.SelectedItem is not VehiclePart part || _current is not { } vehicle) return;
        if (await RunAsync($"Converting {part.Label}…", () => Vehicles.ConvertAsync(part.Entry)) is { } glb)
            ViewportPage.Open(glb, $"{vehicle.Title}: {part.Label}", ViewportPage.GameSlot);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (_current is not { } vehicle || Entry is not { } entry) return;
        var picker = new FileSavePicker { SuggestedFileName = ModelBox.Car?.Name ?? vehicle.Name };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("glTF binary", new List<string> { ".glb" });
        var file = await picker.PickSaveFileAsync();
        if (file == null || await AssembleAsync(vehicle, entry) is not { } glb) return;
        try
        {
            await Task.Run(() => File.Copy(glb, file.Path, overwrite: true));
            await App.ShowMessageAsync("Exported", $"Saved {file.Path} (the whole vehicle with its bones, textures embedded).");
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Export failed", ex.Message);
        }
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        for (int i = 0; i < 600 && VehicleList.ItemsSource == null; i++) await Task.Delay(100);
        if (a.Length > 1) VehicleList.SelectedItem = ((List<VehicleInfo>)VehicleList.ItemsSource).First(v => v.Name == a[1]);
        await Task.Delay(1500);
        if (a.Length > 2 && a[2] != "-") ModelBox.TestPick(a[2]);
        if (a.Length > 3) PaintList.SelectedIndex = int.Parse(a[3]);   // browse | <vehicle> | - | <which of its paints>
        if (await AssembleAsync(_current!, Entry!) is not { } glb) return $"{_current?.Name}: nothing";
        return $"{_current?.Name}: {ModelBox.TestState()}; {Path.GetFileName(glb)} {new FileInfo(glb).Length}";
    }
#endif

    private void Donor_Click(object sender, RoutedEventArgs e)
    {
        if (_current == null) return;
        CarConverterPage.PendingDonor = _current;
        ShellPage.Current.Navigate(typeof(CarConverterPage));
    }
}
