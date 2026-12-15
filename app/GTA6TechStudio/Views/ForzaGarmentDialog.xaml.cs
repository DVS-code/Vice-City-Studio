using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>Picks a garment of the user's Forza Horizon 6.</summary>
public sealed partial class ForzaGarmentDialog : ContentDialog
{
    private List<ForzaGarment> _all = new();
    private bool _accepted;

    public ForzaGarment? Garment => List.SelectedItem as ForzaGarment;

    /// <param name="category">shown at first</param>
    public ForzaGarmentDialog(string category, bool woman)
    {
        InitializeComponent();
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        Read(Forza.CarsFolder(App.Settings.ForzaFolder) ?? Forza.FindCars());
        var kinds = new[] { "All clothes" }.Concat(_all.Select(g => g.Category).Distinct()).ToList();
        KindBox.ItemsSource = kinds;
        KindBox.SelectedIndex = Math.Max(0, kinds.IndexOf(category));
        BodyBox.SelectedIndex = woman ? 1 : 0;
    }

    private void Read(string? cars)
    {
        _all = cars == null ? new() : Forza.Garments(cars);
        FolderText.Text = cars == null ? "" : Path.GetDirectoryName(Path.GetDirectoryName(cars)) ?? "";
        ToolTipService.SetToolTip(FolderText, FolderText.Text);
        Filter();
    }

    private void Filter()
    {
        var words = Search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var chosen = Garment;
        var found = _all
            .Where(g => KindBox.SelectedIndex <= 0 || g.Category == (string)KindBox.SelectedItem)
            .Where(g => BodyBox.SelectedIndex switch { 0 => g.Body != 'F', 1 => g.Body != 'M', _ => true })
            .Where(g => words.All(w => g.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || g.Detail.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
        List.ItemsSource = found;
        List.SelectedItem = chosen;
        Hint.Text = _all.Count == 0 ? "Forza Horizon 6 wasn't found. Pick its folder below." : found.Count == 0 ? "Nothing is called that" : "";
    }

    private void Search_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Filter();

    private void Filter_SelectionChanged(object sender, SelectionChangedEventArgs e) => Filter();

    private void List_SelectionChanged(object sender, SelectionChangedEventArgs e) => IsPrimaryButtonEnabled = Garment != null;

    private void List_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (Garment == null) return;
        _accepted = true;
        Hide();
    }

    private async void Folder_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        if (await picker.PickSingleFolderAsync() is not { } picked) return;
        if (Forza.CarsFolder(picked.Path) is not { } cars || Forza.Garments(cars).Count == 0)
        {
            Hint.Text = _all.Count == 0 ? "There are no clothes in that folder." : "";
            return;
        }
        App.Settings.ForzaFolder = cars;
        App.Settings.Save();
        Read(cars);
    }

    /// <summary>Shows the dialog; the garment that was picked.</summary>
    public async Task<ForzaGarment?> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted ? Garment : null;
}
