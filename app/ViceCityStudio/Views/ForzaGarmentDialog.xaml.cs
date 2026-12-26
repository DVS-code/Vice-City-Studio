using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>Picks a garment of the user's Forza Horizon 6, or of a pack of clothes for GTA V.</summary>
public sealed partial class ForzaGarmentDialog : ContentDialog
{
    private List<ForzaGarment> _all = new();
    private bool _accepted;
    private readonly Func<string, string>? _gtaV;
    private readonly string _category;

    public ForzaGarment? Garment => List.SelectedItem as ForzaGarment;

    /// <param name="category">shown at first</param>
    /// <param name="gtaV">for a pack of GTA V clothes: what a slot is called in the list</param>
    public ForzaGarmentDialog(string category, bool woman, Func<string, string>? gtaV = null)
    {
        InitializeComponent();
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        (_category, _gtaV) = (category, gtaV);
        BodyBox.SelectedIndex = woman ? 1 : 0;
        if (gtaV == null) Read(Forza.CarsFolder(App.Settings.ForzaFolder) ?? Forza.FindCars());
        else
        {
            Title = "GTA V and FiveM clothes";
            FolderButton.Content = "Folder…";
            ZipButton.Visibility = Visibility.Visible;
            Filter();
        }
        FillKinds();
    }

    private void FillKinds()
    {
        var kinds = new[] { "All clothes" }.Concat(_all.Select(g => g.Category).Distinct()).ToList();
        KindBox.ItemsSource = kinds;
        KindBox.SelectedIndex = Math.Max(0, kinds.IndexOf(_category));
    }

    /// <summary>Lists the clothes of a pack.</summary>
    internal async Task ReadPackAsync(string pack)
    {
        Hint.Text = "Reading…";
        List.ItemsSource = null;
        FolderButton.IsEnabled = ZipButton.IsEnabled = false;
        try
        {
            _all = await GtaVClothes.ReadAsync(pack, _gtaV!, _category);
            FolderText.Text = Path.GetFileName(pack);
            ToolTipService.SetToolTip(FolderText, pack);
            FillKinds();
            Filter();
        }
        catch (Exception ex)
        {
            App.Log($"clothes: {ex}");
            _all = new();
            Hint.Text = ex is ToolException ? ex.Message : $"It can't be read: {ex.Message}";
        }
        finally { FolderButton.IsEnabled = ZipButton.IsEnabled = true; }
    }

    private async void Zip_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in GtaVClothes.Packs) picker.FileTypeFilter.Add(t);
        if (await picker.PickSingleFileAsync() is { } file) await ReadPackAsync(file.Path);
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
        Hint.Text = _all.Count == 0 ? _gtaV != null ? "Pick the folder or file of a clothes pack below." : "Forza Horizon 6 wasn't found. Pick its folder below." : found.Count == 0 ? "Nothing is called that" : "";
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
        if (_gtaV != null) { await ReadPackAsync(picked.Path); return; }
        if (Forza.CarsFolder(picked.Path) is not { } cars || Forza.Garments(cars).Count == 0)
        {
            Hint.Text = _all.Count == 0 ? "There are no clothes in that folder." : "";
            return;
        }
        App.Settings.ForzaFolder = cars;
        App.Settings.Save();
        Read(cars);
    }

#if DEBUG
    internal string TestState => $"{_all.Count} clothes, {(List.ItemsSource as List<ForzaGarment>)?.Count ?? 0} shown: {string.Join("; ", _all.Take(6).Select(g => $"{g.Title} [{g.Category}, {g.Body}]"))} {Hint.Text}";
#endif

    /// <summary>Shows the dialog; the garment that was picked.</summary>
    public async Task<ForzaGarment?> PickAsync() => await ShowAsync() == ContentDialogResult.Primary || _accepted ? Garment : null;
}
