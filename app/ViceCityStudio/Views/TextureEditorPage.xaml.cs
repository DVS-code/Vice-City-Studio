using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

/// <summary>A texture-focused editor: the file conversion and picture editing stay in the shared texture view.</summary>
public sealed partial class TextureEditorPage : Page
{
    private static readonly string[] Types = { "ztd", "ptd", "ytd", "ttpf" };
    private List<GameFileRow> _all = new();
    private TextureFileView? _view;
    private GameFile? _file;
    private bool _opening;

    public TextureEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        EditMod.Changed += ListFiles;
        Mod.Bind(this, SaveAsync, ReloadAsync);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        await LoadFilesAsync();
        UpdateButtons();
    }

    private async Task LoadFilesAsync()
    {
        if (!App.Settings.GameFolderValid)
        {
            _all = new();
            TextureList.ItemsSource = null;
            EmptyListText.Text = "Set up the game first";
            EmptyListText.Visibility = Visibility.Visible;
            return;
        }
        try
        {
            _all = (await GameFiles.OfTypesAsync(Types)).OrderBy(f => f.Path, StringComparer.OrdinalIgnoreCase).ToList();
            ListFiles();
            EmptyListText.Text = _all.Count == 0 ? "No texture files" : "No matching files";
        }
        catch (Exception ex)
        {
            _all = new();
            TextureList.ItemsSource = null;
            EmptyListText.Text = ex.Message;
            Mod.Show(InfoBarSeverity.Error, "Could not list textures", ex.Message);
        }
    }

    private void ListFiles()
    {
        var words = SearchBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var rows = _all.Where(f => words.All(w => f.Path.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
        TextureList.ItemsSource = rows;
        EmptyListText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => ListFiles();

    private async void TextureList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_opening || TextureList.SelectedItem is not GameFileRow row) return;
        await OpenAsync(row.Path, ask: true);
    }

    private int _opens;

    private async Task<bool> OpenAsync(string entry, bool ask)
    {
        if (_file?.Entry.Equals(entry, StringComparison.OrdinalIgnoreCase) == true) return true;
        var open = ++_opens;
        if (ask && _view?.Changed == true && !await App.ConfirmAsync("Open another texture file?", "Its unsaved changes are kept only when you save them first.", "Open"))
        {
            _opening = true;
            TextureList.SelectedItem = _all.FirstOrDefault(f => f.Path.Equals(_file?.Entry, StringComparison.OrdinalIgnoreCase));
            _opening = false;
            return false;
        }
        if (!App.Settings.GameFolderValid) return false;
        BusyPanel.Visibility = Visibility.Visible;
        EmptyPanel.Visibility = Visibility.Collapsed;
        BusyText.Text = $"Opening {Path.GetFileName(entry)}…";
        try
        {
            var file = await GameFiles.OpenAsync(entry);
            if (file.Kind != FileKind.Textures) throw new ToolException($"{entry} is not a texture file.");
            var view = new TextureFileView(file);
            await view.LoadAsync();
            if (open != _opens) return false; // another was picked meanwhile
            view.StateChanged += UpdateButtons;
            _file = file;
            _view = view;
            TextureHost.Content = view;
            _opening = true;
            TextureList.SelectedItem = _all.FirstOrDefault(f => f.Path.Equals(entry, StringComparison.OrdinalIgnoreCase));
            _opening = false;
            UpdateButtons();
            return true;
        }
        catch (Exception ex)
        {
            App.Log($"open texture {entry}: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Could not open textures", ex.Message);
            return false;
        }
        finally
        {
            if (open == _opens) BusyPanel.Visibility = Visibility.Collapsed;
            EmptyPanel.Visibility = _view == null ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private async Task ReloadAsync()
    {
        var entry = _file?.Entry;
        _file = null;
        _view = null;
        TextureHost.Content = null;
        EmptyPanel.Visibility = Visibility.Visible;
        await LoadFilesAsync();
        if (entry != null) await OpenAsync(entry, ask: false);
        UpdateButtons();
    }

    private void UpdateButtons()
    {
        UndoButton.IsEnabled = _view?.CanUndo == true;
        RedoButton.IsEnabled = _view?.CanRedo == true;
        RevertButton.IsEnabled = _file is { } f && (File.Exists(f.In(EditMod.Folder)) || Directory.Exists(f.In(EditMod.Folder)));
        Mod.Unsaved = _view?.Changed == true;
    }

    private async Task SaveAsync()
    {
        if (_view?.Changed != true) return;
        await _view.SaveAsync();
        UpdateButtons();
    }

    private async void Reload_Click(object sender, RoutedEventArgs e)
    {
        if (_view?.Changed == true && !await App.ConfirmAsync("Read the file again?", "Its unsaved changes are lost.", "Read again")) return;
        await ReloadAsync();
    }

    private void Undo_Click(object sender, RoutedEventArgs e) { _view?.Undo(); UpdateButtons(); }

    private void Redo_Click(object sender, RoutedEventArgs e) { _view?.Redo(); UpdateButtons(); }

    private async void Revert_Click(object sender, RoutedEventArgs e)
    {
        if (_file is not { } file || !await App.ConfirmAsync($"Back to the original {file.Name}?", "All your changes to this file are removed.", "Remove changes")) return;
        EditMod.Revert(file);
        _file = null; // the same file, but read again
        await OpenAsync(file.Entry, ask: false);
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

    private void FindKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        _view?.Find();
    }

#if DEBUG
    public async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "list":
                await LoadFilesAsync();
                return $"{_all.Count} texture files";
            case "open":
                return await OpenAsync(a[2], ask: false) ? $"{_file!.Entry} {_view!.File.Form}" : "not open";
            case "save":
                EditMod.Name = a[2];
                await Mod.SaveAsync();
                return string.Join(", ", EditMod.Files());
            case "reload":
                await ReloadAsync();
                return _file?.Entry ?? "none";
        }
        return "ok";
    }
#endif
}
