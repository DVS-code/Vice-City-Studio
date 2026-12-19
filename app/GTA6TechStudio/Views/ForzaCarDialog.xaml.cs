using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>Picks a car of the user's Forza Horizon 6, or with <c>wheels</c> a wheel: an aftermarket rim or a car's own.</summary>
public sealed partial class ForzaCarDialog : ContentDialog
{
    private static string _lastSearch = "", _lastWheelSearch = "";
    private readonly bool _wheels;

    private List<ForzaCar> _cars = new();
    private bool _accepted;

    public ForzaCar? Car => List.SelectedItem as ForzaCar;

    public ForzaCarDialog(bool wheels = false)
    {
        InitializeComponent();
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        _wheels = wheels;
        if (wheels)
        {
            Title = "Forza Horizon 6 wheels";
            PrimaryButtonText = "Use this wheel";
            Search.PlaceholderText = "Search rims and cars";
        }
        Search.Text = wheels ? _lastWheelSearch : _lastSearch;
        Read(Forza.CarsFolder(App.Settings.ForzaFolder) ?? Forza.FindCars());
    }

    private void Read(string? folder)
    {
        _cars = folder == null ? new() : _wheels ? Forza.Wheels(folder) : Forza.Cars(folder);
        FolderText.Text = folder ?? "";
        ToolTipService.SetToolTip(FolderText, folder);
        Filter();
    }

    private void Filter()
    {
        var words = Search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var chosen = Car;
        var found = _cars.Where(c => words.All(w => c.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || c.Detail.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
        List.ItemsSource = found;
        List.SelectedItem = chosen;
        Hint.Text = _cars.Count == 0 ? "Forza Horizon 6 wasn't found. Pick its folder below." : found.Count == 0 ? (_wheels ? "Nothing is called that" : "No car is called that") : "";
    }

    private void Search_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (_wheels) _lastWheelSearch = Search.Text; else _lastSearch = Search.Text;
        Filter();
    }

    private void List_SelectionChanged(object sender, SelectionChangedEventArgs e) => IsPrimaryButtonEnabled = Car != null;

    private void List_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (Car == null) return;
        _accepted = true;
        Hide();
    }

    private async void Folder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        if (await picker.PickSingleFolderAsync() is not { } picked) return;
        if (Forza.CarsFolder(picked.Path) is not { } cars)
        {
            Hint.Text = _cars.Count == 0 ? "There are no cars in that folder." : "";
            return;
        }
        App.Settings.ForzaFolder = cars;
        App.Settings.Save();
        Read(cars);
    }

    /// <summary>Shows the dialog; the car that was picked.</summary>
    public async Task<ForzaCar?> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted ? Car : null;
}
