using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

/// <summary>Edits files of the game: XML and text, the game's words, textures. Edits are kept in a mod's folder.</summary>
public sealed partial class FileEditorPage : Page
{
    private static string? _pending;

    /// <summary>Shows the page with a game file open.</summary>
    public static void Open(string entry)
    {
        _pending = entry;
        ShellPage.Current.Navigate(typeof(FileEditorPage));
    }

    public FileEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        Mod.Save = SaveAllAsync;
        EditMod.Changed += ListFiles;
        EditMod.Pages.Add((SaveAllAsync, ReloadAsync));
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        ListFiles();
        if (_pending is { } entry)
        {
            _pending = null;
            await OpenAsync(entry);
        }
    }

    private IEnumerable<IFileView> Views => Tabs.TabItems.OfType<TabViewItem>().Select(t => (IFileView)t.Content);
    private IFileView? Current => (Tabs.SelectedItem as TabViewItem)?.Content as IFileView;

    private void ListFiles()
    {
        var files = EditMod.Files().Select(f => new GameFileRow { Path = f }).ToList();
        ModFiles.ItemsSource = files;
        NoneText.Visibility = files.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    public async Task<IFileView?> OpenAsync(string entry)
    {
        if (Tabs.TabItems.OfType<TabViewItem>().FirstOrDefault(t => ((IFileView)t.Content).File.Entry.Equals(entry, StringComparison.OrdinalIgnoreCase)) is { } open)
        {
            Tabs.SelectedItem = open;
            return (IFileView)open.Content;
        }
        if (!App.Settings.GameFolderValid) { Mod.Show(InfoBarSeverity.Warning, "Set up the game first", ""); return null; }
        BusyText.Text = $"Opening {entry[(entry.LastIndexOf('/') + 1)..]}…";
        BusyPanel.Visibility = Visibility.Visible;
        EmptyPanel.Visibility = Visibility.Collapsed;
        try
        {
            var file = await GameFiles.OpenAsync(entry);
            UserControl view = file.Kind switch
            {
                FileKind.Table => new TableFileView(file),
                FileKind.Textures => new TextureFileView(file),
                _ => new CodeFileView(file)
            };
            var tab = new TabViewItem
            {
                Header = file.Name, Content = view,
                IconSource = new FontIconSource { Glyph = new GameFileRow { Path = entry }.Glyph }
            };
            ToolTipService.SetToolTip(tab, entry);
            Tabs.TabItems.Add(tab);
            Tabs.SelectedItem = tab;
            var v = (IFileView)view;
            await v.LoadAsync();
            v.StateChanged += () => { tab.Header = (v.Changed ? "● " : "") + file.Name; UpdateButtons(); };
            UpdateButtons();
            return v;
        }
        catch (Exception ex)
        {
            App.Log($"open {entry}: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Can't open this file", ex.Message);
            return null;
        }
        finally
        {
            BusyPanel.Visibility = Visibility.Collapsed;
            ShowEmpty();
        }
    }

    /// <summary>Reads the open files again, from another mod.</summary>
    private async Task ReloadAsync()
    {
        var open = Views.Select(v => v.File.Entry).ToList();
        var at = Current?.File.Entry;
        Tabs.TabItems.Clear();
        foreach (var entry in open) await OpenAsync(entry);
        if (at != null) await OpenAsync(at);
        ShowEmpty();
        UpdateButtons();
    }

    private void ShowEmpty()
    {
        bool none = Tabs.TabItems.Count == 0;
        EmptyPanel.Visibility = none ? Visibility.Visible : Visibility.Collapsed;
        Tabs.Visibility = none ? Visibility.Collapsed : Visibility.Visible;
    }

    private void UpdateButtons()
    {
        UndoButton.IsEnabled = Current?.CanUndo == true;
        RedoButton.IsEnabled = Current?.CanRedo == true;
        RevertButton.IsEnabled = Current is { } c && (c.Changed || File.Exists(c.File.In(EditMod.Folder)) || Directory.Exists(c.File.In(EditMod.Folder)));
        Mod.Unsaved = Views.Any(v => v.Changed);
    }

    private async Task SaveAllAsync()
    {
        foreach (var v in Views.Where(v => v.Changed).ToList())
        {
            try { await v.SaveAsync(); }
            catch
            {
                Tabs.SelectedItem = Tabs.TabItems.OfType<TabViewItem>().First(t => t.Content == v);
                throw;
            }
        }
        UpdateButtons();
    }

    private async void Open_Click(object sender, RoutedEventArgs e)
    {
        if (await new GameFileDialog().PickAsync() is { } entry) await OpenAsync(entry);
    }

    private async void ModFiles_ItemClick(object sender, ItemClickEventArgs e) => await OpenAsync(((GameFileRow)e.ClickedItem).Path);

    private void Tabs_SelectionChanged(object sender, SelectionChangedEventArgs e) => UpdateButtons();

    private async void Tabs_TabCloseRequested(TabView sender, TabViewTabCloseRequestedEventArgs args)
    {
        var view = (IFileView)args.Tab.Content;
        if (view.Changed && !await App.ConfirmAsync($"Close {view.File.Name}?", "Its unsaved changes are lost.", "Close")) return;
        Tabs.TabItems.Remove(args.Tab);
        ShowEmpty();
        UpdateButtons();
    }

    private void Undo_Click(object sender, RoutedEventArgs e) => Current?.Undo();
    private void Redo_Click(object sender, RoutedEventArgs e) => Current?.Redo();

    private async void Revert_Click(object sender, RoutedEventArgs e)
    {
        if (Current is not { } view || !await App.ConfirmAsync($"Back to the original {view.File.Name}?", "All your changes to this file are removed.", "Remove changes")) return;
        EditMod.Revert(view.File);
        Tabs.TabItems.Remove(Tabs.SelectedItem);
        await OpenAsync(view.File.Entry);
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

    private void OpenKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Open_Click(sender, new RoutedEventArgs());
    }

    private void FindKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Current?.Find();
    }

#if DEBUG
    public IFileView? Last => Current;

    public Task<bool> TestSave() => Mod.SaveAsync();
#endif
}
