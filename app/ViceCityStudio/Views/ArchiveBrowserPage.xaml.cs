using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using Windows.ApplicationModel.DataTransfer;

namespace GTA6TechStudio.Views;

public sealed class ArchiveFileRow
{
    public string Id { get; init; } = "";
    public ulong Size { get; init; }
    public string SizeText => ArchiveItem.FormatSize(Size);
}

/// <summary>A row of the entry list: a folder inside the archive, or an entry.</summary>
public sealed class EntryRow
{
    public string Name { get; init; } = "";
    public string Type { get; init; } = "";
    public string Size { get; init; } = "";
    public string Glyph { get; init; } = "";
    /// <summary>Set for a folder: its full path (archive/inside/folder).</summary>
    public string? FolderPath { get; init; }
    public ArchiveItem? Item { get; init; }
}

public sealed partial class ArchiveBrowserPage : Page
{
    // Listings of archives already read (path → entries), kept while the app runs.
    private static readonly Dictionary<string, List<ArchiveItem>> Listings = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The archive (or nested archive) being shown, by full path.</summary>
    private string? _archive;
    /// <summary>The folder inside it, full path, equal to _archive at its top.</summary>
    private string? _folder;
    private CancellationTokenSource? _cancel;

    public ArchiveBrowserPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        UpdateActions();
        if (ArchiveList.ItemsSource == null || _listed != App.Settings.GameFolder) await LoadArchivesAsync();
    }

    /// <summary>The game folder the list is of: another one can be chosen in Game Setup.</summary>
    private string? _listed;

    private async Task LoadArchivesAsync()
    {
        if (!App.Settings.GameFolderValid) { StatusText.Text = "Set up the game first (Game Setup)."; return; }
        try
        {
            var node = await Backend.ArchivesAsync();
            var rows = (node["archives"] as JsonArray ?? new JsonArray())
                .Select(a => new ArchiveFileRow { Id = a!["id"]!.GetValue<string>(), Size = a["size"]?.GetValue<ulong>() ?? 0 })
                .ToList();
            ArchiveList.ItemsSource = rows;
            _listed = App.Settings.GameFolder;
            StatusText.Text = $"{rows.Count} archives in {App.Settings.GameFolder}";
        }
        catch (Exception ex)
        {
            StatusText.Text = ex.Message;
        }
    }

    private async void ArchiveList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ArchiveList.SelectedItem is ArchiveFileRow row) await OpenArchiveAsync(row.Id);
    }

    private async Task OpenArchiveAsync(string path)
    {
        _cancel?.Cancel();
        _cancel = new CancellationTokenSource();
        var token = _cancel.Token;
        if (!Listings.ContainsKey(path))
        {
            BusyPanel.Visibility = Visibility.Visible;
            EmptyText.Visibility = Visibility.Collapsed;
            BusyText.Text = $"Reading {path}…";
            EntryList.ItemsSource = null;
            try
            {
                var items = await Vicerpf.ListAsync(path, recursive: false, token);
                Listings[path] = items;
            }
            catch (OperationCanceledException)
            {
                return;
            }
            catch (Exception ex)
            {
                await App.ShowMessageAsync("Could not open the archive", ex.Message);
                return;
            }
            finally
            {
                BusyPanel.Visibility = Visibility.Collapsed;
            }
        }
        if (token.IsCancellationRequested) return;
        _archive = path;
        ShowFolder(path);
    }

    private void ShowFolder(string folder)
    {
        if (_archive == null || !Listings.TryGetValue(_archive, out var items)) return;
        _folder = folder;
        var filter = FilterBox.Text?.Trim() ?? "";
        var prefix = folder + "/";

        var rows = new List<EntryRow>();
        if (filter.Length > 0)
        {
            // Filtering searches the whole archive, not just this folder.
            rows.AddRange(items.Where(i => i.Path.Contains(filter, StringComparison.OrdinalIgnoreCase)).Take(20000).Select(ToRow));
        }
        else
        {
            var subfolders = new SortedSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var item in items)
            {
                if (!item.Path.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
                var rest = item.Path[prefix.Length..];
                int slash = rest.IndexOf('/');
                if (slash >= 0) subfolders.Add(rest[..slash]);
            }
            rows.AddRange(subfolders.Select(f => new EntryRow { Name = f, Type = "Folder", Glyph = "", FolderPath = prefix + f }));
            rows.AddRange(items.Where(i => string.Equals(i.Folder, folder, StringComparison.OrdinalIgnoreCase))
                               .OrderBy(i => i.IsArchive ? 0 : 1).ThenBy(i => i.TypeName).ThenBy(i => i.FileName)
                               .Select(ToRow));
        }

        EntryList.ItemsSource = rows;
        EmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        EmptyText.Text = rows.Count == 0 && filter.Length > 0 ? "Nothing matches the filter." : EmptyText.Text;
        PathBar.ItemsSource = folder.Split('/');
        int unnamed = items.Count(i => i.Name == null);
        NamesHint.IsOpen = items.Count > 0 && unnamed > items.Count / 2;
        StatusText.Text = $"{items.Count:N0} entries in {_archive}" + (unnamed > 0 ? $" ({unnamed:N0} without a name)" : "");
        UpdateActions();
    }

    private static EntryRow ToRow(ArchiveItem i) => new()
    {
        Name = i.FileName,
        Type = i.TypeName,
        Size = i.SizeText,
        Glyph = i.Glyph,
        Item = i
    };

    private EntryRow? Selected => EntryList.SelectedItem as EntryRow;

    private void UpdateActions()
    {
        var item = Selected?.Item;
        bool entry = item != null;
        ViewButton.IsEnabled = item?.IsModel == true;
        EditButton.IsEnabled = entry && GameFiles.CanEdit(item!.Path);
        ConvertButton.IsEnabled = entry && !item!.IsArchive;
        ExtractButton.IsEnabled = entry;
        SwapTargetButton.IsEnabled = SwapSourceButton.IsEnabled = entry && !item!.IsArchive;
        CopyPathButton.IsEnabled = entry || Selected?.FolderPath != null;

        // what the plugins do with a file of this type
        PluginsMenu.Items.Clear();
        if (item != null)
            foreach (var (plugin, action) in Plugins.For(item.Extension))
            {
                var one = new MenuFlyoutItem { Text = plugin.Actions.Count > 1 ? $"{plugin.Name}: {action.Name}" : plugin.Name };
                one.Click += (_, _) => PluginPage.Open(plugin.Id, action.Id, item.Path.Replace('\\', '/'));
                PluginsMenu.Items.Add(one);
            }
        PluginsButton.Visibility = PluginsMenu.Items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void EntryList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        UpdateActions();
        if (Selected?.Item is { } item)
            StatusText.Text = $"{item.Path}  ·  {item.SizeText} ({ArchiveItem.FormatSize(item.Stored)} stored)  ·  hash {item.Hash}" + (item.Encrypted ? "  ·  encrypted" : "");
    }

    private async void EntryList_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        var row = Selected;
        if (row == null) return;
        if (row.FolderPath != null)
        {
            FilterBox.Text = "";
            ShowFolder(row.FolderPath);
        }
        else if (row.Item is { IsArchive: true } nested)
        {
            FilterBox.Text = "";
            await OpenArchiveAsync(nested.Path);
        }
        else if (row.Item is { IsModel: true })
        {
            View_Click(sender, e);
        }
        else if (row.Item is { } item && GameFiles.CanEdit(item.Path))
        {
            Edit_Click(sender, e);
        }
    }

    private async void Up_Click(object sender, RoutedEventArgs e)
    {
        if (_folder == null) return;
        int slash = _folder.LastIndexOf('/');
        if (slash < 0) return;
        var parent = _folder[..slash];
        // Inside this archive, or up to the archive that holds it.
        if (_archive != null && _folder.Length > _archive.Length) ShowFolder(parent);
        else await GoToPathAsync(parent);
    }

    private async void PathBar_ItemClicked(BreadcrumbBar sender, BreadcrumbBarItemClickedEventArgs args)
    {
        if (_folder == null) return;
        var parts = _folder.Split('/');
        var path = string.Join('/', parts.Take(args.Index + 1));
        await GoToPathAsync(path);
    }

    /// <summary>Shows <paramref name="path"/>: a folder of the open archive, or the innermost archive on the path.</summary>
    private async Task GoToPathAsync(string path)
    {
        if (_archive != null && path.StartsWith(_archive, StringComparison.OrdinalIgnoreCase) && path.Length >= _archive.Length)
        {
            ShowFolder(path);
            return;
        }
        // Find the longest leading part that is an .rpf, then the folder inside it.
        var parts = path.Split('/');
        for (int n = parts.Length; n > 0; n--)
        {
            var candidate = string.Join('/', parts.Take(n));
            if (candidate.EndsWith(".rpf", StringComparison.OrdinalIgnoreCase))
            {
                await OpenArchiveAsync(candidate);
                if (path.Length > candidate.Length) ShowFolder(path);
                return;
            }
        }
    }

    private void FilterBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (_folder != null) ShowFolder(_folder);
    }

    // ---------- actions ----------

    private static string ConvertFolder(ArchiveItem item)
    {
        var safe = string.Concat(item.Path.Select(c => Path.GetInvalidFileNameChars().Contains(c) || c == '/' ? '_' : c));
        return Path.Combine(App.Settings.WorkFolder, "convert", safe.Length > 120 ? safe[^120..] : safe);
    }

    private async void View_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is not { IsModel: true } item) return;
        var outFolder = ConvertFolder(item);
        BusyPanel.Visibility = Visibility.Visible;
        BusyText.Text = $"Converting {item.FileName} to glTF…";
        try
        {
            var existing = FindModel(outFolder);
            if (existing == null)
            {
                var result = await Vicerpf.ConvertAsync(item.Path, outFolder);
                existing = FindModel(outFolder);
                if (existing == null)
                {
                    await App.ShowMessageAsync("Could not convert the model", result.Combined);
                    return;
                }
            }
            ViewportPage.Open(existing, item.FileName);
        }
        finally
        {
            BusyPanel.Visibility = Visibility.Collapsed;
        }
    }

    private void Edit_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is { } item) FileEditorPage.Open(item.Path.Replace('\\', '/'));
    }

    private static string? FindModel(string folder)
    {
        if (!Directory.Exists(folder)) return null;
        return Directory.EnumerateFiles(folder, "*.*", SearchOption.AllDirectories)
            .Where(f => f.EndsWith(".glb", StringComparison.OrdinalIgnoreCase) || f.EndsWith(".gltf", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(f => new FileInfo(f).Length)
            .FirstOrDefault();
    }

    private async void Convert_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is not { } item) return;
        var folder = await SetupPage.PickFolderAsync();
        if (folder == null) return;
        BusyPanel.Visibility = Visibility.Visible;
        BusyText.Text = $"Converting {item.FileName}…";
        try
        {
            var result = await Vicerpf.ConvertAsync(item.Path, folder);
            await App.ShowMessageAsync(result.Ok ? "Converted" : "Conversion failed", string.IsNullOrWhiteSpace(result.Combined) ? folder : result.Combined);
        }
        finally
        {
            BusyPanel.Visibility = Visibility.Collapsed;
        }
    }

    private async void Extract_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is not { } item) return;
        var folder = await SetupPage.PickFolderAsync();
        if (folder == null) return;
        BusyPanel.Visibility = Visibility.Visible;
        BusyText.Text = $"Extracting {item.FileName}…";
        try
        {
            // Extract the one entry: its archive with a pattern of its own name.
            var result = await Vicerpf.ExtractAsync(item.Path, folder);
            await App.ShowMessageAsync(result.Ok ? "Extracted" : "Extraction failed", string.IsNullOrWhiteSpace(result.Combined) ? folder : result.Combined);
        }
        finally
        {
            BusyPanel.Visibility = Visibility.Collapsed;
        }
    }

    private void SwapTarget_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is not { } item) return;
        ModelSwapPage.Target = item;
        ShellPage.Current.Navigate(typeof(ModelSwapPage));
    }

    private void SwapSource_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Item is not { } item) return;
        ModelSwapPage.Source = item;
        ShellPage.Current.Navigate(typeof(ModelSwapPage));
    }

    private void CopyPath_Click(object sender, RoutedEventArgs e)
    {
        var text = Selected?.Item?.Path ?? Selected?.FolderPath;
        if (text == null) return;
        var package = new DataPackage();
        package.SetText(text);
        Clipboard.SetContent(package);
    }
}
