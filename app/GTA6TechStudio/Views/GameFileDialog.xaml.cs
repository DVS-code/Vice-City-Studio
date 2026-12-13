using GTA6TechStudio.Services;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace GTA6TechStudio.Views;

/// <summary>Finds a game file to edit, by name.</summary>
public sealed partial class GameFileDialog : ContentDialog
{
    private static int _group = 1;
    private readonly IReadOnlyCollection<string>? _types;
    private List<GameFileRow> _files = new();
    private bool _taken;

    public string? Entry => (FileList.SelectedItem as GameFileRow)?.Path;

    /// <param name="types">Only files of these types, also those the editors can't open.</param>
    public GameFileDialog(IReadOnlyCollection<string>? types = null)
    {
        _types = types is { Count: > 0 } ? types : null;
        InitializeComponent();
        XamlRoot = App.MainWindow!.Content.XamlRoot;
        GroupBox.ItemsSource = GameFiles.Groups.Select(g => g.Name).ToList();
        GroupBox.SelectedIndex = _group;
        if (types != null)
        {
            Title = "Choose a game file";
            PrimaryButtonText = "Choose";
        }
        if (_types != null) GroupBox.Visibility = Microsoft.UI.Xaml.Visibility.Collapsed;
        Loaded += async (_, _) =>
        {
            CountText.Text = "Listing the game's files…";
            try { _files = _types == null ? await GameFiles.AllAsync() : await GameFiles.OfTypesAsync(_types); Filter(); }
            catch (Exception ex) { CountText.Text = ex.Message; }
            Busy.IsActive = false;
        };
    }

    /// <summary>The path of the chosen file; null when none was.</summary>
    public async Task<string?> PickAsync() => (await ShowAsync() == ContentDialogResult.Primary || _taken) ? Entry : null;

    private void Filter()
    {
        if (_files.Count == 0) return;
        var words = SearchBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var has = _types == null ? GameFiles.Groups[_group].Has : _ => true;
        var rows = _files.Where(f => has(f.Path) && words.All(w => f.Path.Contains(w, StringComparison.OrdinalIgnoreCase)))
            // files with a name come before those only known by their hash, names that match before paths that do
            .OrderBy(f => f.Name.Length > 16 && f.Name[..16].All(Uri.IsHexDigit) ? 1 : 0)
            .ThenBy(f => words.Length > 0 && f.Name.Contains(words[0], StringComparison.OrdinalIgnoreCase) ? 0 : 1)
            .ThenBy(f => f.Name, StringComparer.OrdinalIgnoreCase).ToList();
        FileList.ItemsSource = rows.Take(3000).ToList();
        CountText.Text = rows.Count > 3000 ? $"{rows.Count:N0} files, the first 3,000 shown" : $"{rows.Count:N0} files";
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Filter();

    private void GroupBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        _group = Math.Max(0, GroupBox.SelectedIndex);
        Filter();
    }

    private void FileList_SelectionChanged(object sender, SelectionChangedEventArgs e) => IsPrimaryButtonEnabled = Entry != null;

    private void FileList_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (Entry == null) return;
        _taken = true;
        Hide();
    }
}
