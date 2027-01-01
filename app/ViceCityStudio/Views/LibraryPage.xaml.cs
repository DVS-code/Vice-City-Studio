using System.Collections.ObjectModel;
using System.Net;
using System.Net.Http;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

public sealed class LibraryRow
{
    public LibraryMod Mod { get; init; } = null!;
    /// <summary>On this PC: "Downloaded" (a plugin: "Installed"), or "Update" when the site has another version. Empty when it isn't.</summary>
    public string State { get; init; } = "";
    public Visibility StateShown => State.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public ImageSource? Picture => Mod.Picture is { } p ? new BitmapImage(new Uri(p)) { DecodePixelWidth = 500 } : null;
    public string Glyph => Mod.Category switch
    {
        "cars" => "\uE804", "parts" => "\uE70F", "liveries" => "\uE790", "menus" => "\uE7F4", "characters" => "\uE716", "animations" => "\uE805", Community.PluginCategory => "\uEA86", _ => "\uE7B8"
    };
    public string Numbers => $"{Mod.Downloads:N0} {(Mod.Downloads == 1 ? "download" : "downloads")}" + (Mod.Ratings > 0 ? $"  ·  ★ {Mod.Rating:0.0}" : "");
}

/// <summary>The community's mods on vicecitymodz.com: browse, download, install, rate and upload.</summary>
public sealed partial class LibraryPage : Page
{
    private const string Mine = "mine";
    private static readonly (string Id, string Label)[] Sorts = { ("trending", "Trending"), ("latest", "Latest"), ("downloads", "Downloads"), ("rating", "Rating") };
    private static string List => Path.Combine(AppSettings.DataFolder, "library.json");

    private readonly ObservableCollection<LibraryRow> _rows = new();
    private readonly DispatcherTimer _typing = new() { Interval = TimeSpan.FromMilliseconds(400) };
    private CancellationTokenSource _looking = new();
    private CancellationTokenSource? _work;
    private int _page;
    private readonly bool _ready;

    public LibraryPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;   // a download goes on while another page is open
        CategoryBox.Items.Add(new ComboBoxItem { Content = "All", Tag = "" });
        foreach (var (id, label) in Community.Categories) CategoryBox.Items.Add(new ComboBoxItem { Content = label, Tag = id });
        CategoryBox.Items.Add(new ComboBoxItem { Content = Community.LabelOf(Community.PluginCategory), Tag = Community.PluginCategory });
        CategoryBox.Items.Add(new ComboBoxItem { Content = "My uploads", Tag = Mine });
        foreach (var (id, label) in Sorts) SortBox.Items.Add(new ComboBoxItem { Content = label, Tag = id });
        CategoryBox.SelectedIndex = SortBox.SelectedIndex = 0;
        ModGrid.ItemsSource = _rows;
        _typing.Tick += async (_, _) => { _typing.Stop(); await LoadAsync(); };
        _ready = true;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e is { Parameter: ShowPlugins, NavigationMode: NavigationMode.New } && Tag(CategoryBox) != Community.PluginCategory)
        {
            CategoryBox.SelectedItem = CategoryBox.Items.OfType<ComboBoxItem>().First(i => i.Tag as string == Community.PluginCategory);   // loads them
            return;
        }
        // back within a few minutes: the list and where it was scrolled to stay
        if (_rows.Count > 0 && DateTime.UtcNow - _loaded < TimeSpan.FromMinutes(5))
        {
            // a plugin may have been removed since
            for (int i = 0; i < _rows.Count; i++)
                if (_rows[i].Mod.Plugin != null && Row(_rows[i].Mod, NoneHere) is var now && now.State != _rows[i].State) { _rows[i] = now; ResultBar.IsOpen = false; }
            return;
        }
        await LoadAsync();
    }

    private DateTime _loaded;
    private static readonly Dictionary<long, Library.Here> NoneHere = new();

    /// <summary>What the page opens with, for <see cref="ShellPage.Navigate"/>: the plugins.</summary>
    public sealed record ShowPlugins;

    private static string Tag(ComboBox box) => (box.SelectedItem as ComboBoxItem)?.Tag as string ?? "";

    /// <summary>The key of this PC, null when nobody is logged in or Windows doesn't give it.</summary>
    private static string? Key()
    {
        try { return CommunityKey.Read(); }
        catch (Exception ex) { App.Log($"library: key: {ex.Message}"); return null; }
    }

    private void Show(InfoBarSeverity severity, string title, string message = "")
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private static string Say(Exception ex) => ex is HttpRequestException or OperationCanceledException or TimeoutException ? "The site can't be reached. Check your connection and try again." : ex.Message;

    private static LibraryRow Row(LibraryMod mod, IReadOnlyDictionary<long, Library.Here> here) =>
        new() { Mod = mod, State = mod.Plugin is { } id ? Plugins.Installed(id) is not { } p ? "" : p.Version == mod.Version ? "Installed" : "Update"
            : !here.TryGetValue(mod.Id, out var h) ? "" : h.Sha256 == mod.Sha256 ? "Downloaded" : "Update" };

    // ---------- the list ----------

    private async Task LoadAsync(bool more = false)
    {
        _looking.Cancel();
        var stop = (_looking = new CancellationTokenSource()).Token;
        bool mine = Tag(CategoryBox) == Mine;
        MoreButton.IsEnabled = false;
        EmptyPanel.Visibility = Visibility.Collapsed;
        if (!more) Busy.IsActive = true;
        try
        {
            var key = Key();
            int page = more ? _page + 1 : 1;
            var (mods, rest) = await Community.BrowseAsync(key, mine ? "" : Tag(CategoryBox), Tag(SortBox), SearchBox.Text.Trim(), page, mine, stop);
            if (stop.IsCancellationRequested) return;
            var here = await Task.Run(() => Library.Read(List));
            if (stop.IsCancellationRequested) return;
            if (!more) { _rows.Clear(); Scroller.ChangeView(null, 0, null, true); }
            foreach (var m in mods.Where(m => _rows.All(r => r.Mod.Id != m.Id))) _rows.Add(Row(m, here));
            _page = page;
            if (!more) _loaded = DateTime.UtcNow;
            MoreButton.Visibility = rest ? Visibility.Visible : Visibility.Collapsed;
            if (_rows.Count == 0) Empty("Nothing here yet.");
        }
        catch (Exception ex)
        {
            if (stop.IsCancellationRequested) return;
            if (mine && ex is SiteException { Status: HttpStatusCode.Unauthorized })
            {
                _rows.Clear();
                MoreButton.Visibility = Visibility.Collapsed;
                if (await ShareDialog.LoginAsync(XamlRoot)) await LoadAsync();
                else Empty("Log in to see your uploads.");
                return;
            }
            App.Log($"library: {ex}");
            if (_rows.Count == 0 || !more) { _rows.Clear(); MoreButton.Visibility = Visibility.Collapsed; Empty(Say(ex)); }
            else Show(InfoBarSeverity.Error, "Can't load more", Say(ex));
        }
        finally
        {
            if (!stop.IsCancellationRequested) { Busy.IsActive = false; MoreButton.IsEnabled = true; }
        }
    }

    private void Empty(string text)
    {
        EmptyText.Text = text;
        EmptyPanel.Visibility = Visibility.Visible;
    }

    private async void Choice_Changed(object sender, SelectionChangedEventArgs e) { if (_ready) await LoadAsync(); }

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        _typing.Stop();
        _typing.Start();
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await LoadAsync();
    private async void More_Click(object sender, RoutedEventArgs e) => await LoadAsync(true);
    private void Website_Click(object sender, RoutedEventArgs e) => Updates.Open(Community.Site);

    // ---------- one mod ----------

    private async void ModGrid_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is LibraryRow row) await OpenAsync(row);
    }

    internal async Task OpenAsync(LibraryRow row)
    {
        var mod = row.Mod;
        bool login = false;
        var about = new StackPanel { Spacing = 14, Width = 460 };
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot, Title = mod.Name, Content = new ScrollViewer { Content = about, Padding = new Thickness(0, 0, 14, 0) },
            PrimaryButtonText = row.State switch { "" => mod.Plugin != null ? "Install" : "Download", "Update" => "Update", "Installed" => "Open", _ => "Install in game" }, SecondaryButtonText = "Open its page", CloseButtonText = "Close",
            DefaultButton = ContentDialogButton.Primary, IsPrimaryButtonEnabled = _work == null
        };
        if (row.Picture is { } picture) about.Children.Add(new Border { CornerRadius = new CornerRadius(8), Child = new Image { Source = picture, MaxHeight = 280 } });
        about.Children.Add(new TextBlock
        {
            Text = $"{mod.Author}  ·  {Community.LabelOf(mod.Category)}  ·  {(mod.Version != null ? $"v{mod.Version}  ·  " : "")}{Math.Max(0.1, mod.Size / 1048576.0):N1} MB  ·  {row.Numbers}",
            Opacity = 0.7, TextWrapping = TextWrapping.Wrap
        });
        if (mod.Description.Length > 0) about.Children.Add(new TextBlock { Text = mod.Description, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true });
        if (mod.Plugin != null)
            about.Children.Add(new TextBlock { Text = "Runs as a program on your PC.", Foreground = (Brush)Application.Current.Resources["SystemFillColorCautionBrush"], TextWrapping = TextWrapping.Wrap });
        else if (mod.Scripts || mod.Actions)
            about.Children.Add(new TextBlock
            {
                Text = string.Join(" ", new[] { mod.Scripts ? "Runs scripts in the game." : null, mod.Actions ? "Has buttons that open links or start programs." : null }.OfType<string>()),
                Foreground = (Brush)Application.Current.Resources["SystemFillColorCautionBrush"], TextWrapping = TextWrapping.Wrap
            });
        if (!mod.Mine)
        {
            if (Key() is { } key) about.Children.Add(Stars(mod, key));
            else
            {
                var link = new HyperlinkButton { Content = "Log in to rate", Padding = new Thickness(0) };
                link.Click += (_, _) => { login = true; dialog.Hide(); };
                about.Children.Add(link);
            }
        }

        ContentDialogResult pressed;
        try { pressed = await dialog.ShowAsync(); }
        catch (System.Runtime.InteropServices.COMException) { return; }   // another dialog is open
        if (login) { if (await ShareDialog.LoginAsync(XamlRoot)) await LoadAsync(); }
        else if (pressed == ContentDialogResult.Secondary) Updates.Open(Community.PageOf(mod.Id));
        else if (pressed == ContentDialogResult.Primary && mod.Plugin is { } plugin)
        {
            if (row.State != "Installed") await InstallPluginAsync(mod);
            else if (Plugins.Installed(plugin) is { Enabled: true }) PluginPage.Open(plugin);
            else ShellPage.Current.Navigate(typeof(PluginsPage));   // it is turned off there
        }
        else if (pressed == ContentDialogResult.Primary && row.State == "Downloaded" && Library.Read(List).TryGetValue(mod.Id, out var here)) await InstallAsync(mod.Name, here.Folder);
        else if (pressed == ContentDialogResult.Primary) await DownloadAsync(mod);
    }

    private RatingControl Stars(LibraryMod mod, string key)
    {
        var stars = new RatingControl { IsClearEnabled = false, Caption = "Your rating", HorizontalAlignment = HorizontalAlignment.Left };
        if (mod.MyStars > 0) stars.Value = mod.MyStars;
        stars.ValueChanged += async (_, _) =>
        {
            if (stars.Value < 1) return;
            try
            {
                var (average, count) = await Community.RateAsync(key, mod.Id, (int)Math.Round(stars.Value), CancellationToken.None);
                stars.Caption = $"{average:0.0} ({count:N0})";
                for (int i = 0; i < _rows.Count; i++)
                    if (_rows[i].Mod.Id == mod.Id) _rows[i] = new LibraryRow { State = _rows[i].State, Mod = _rows[i].Mod with { Rating = average, Ratings = count, MyStars = (int)Math.Round(stars.Value) } };
            }
            catch (Exception ex) { App.Log($"library: rate: {ex.Message}"); stars.Caption = Say(ex); }
        };
        return stars;
    }

    // ---------- downloading and installing ----------

    private void Work(string text, double? part = null)
    {
        WorkPanel.Visibility = Visibility.Visible;
        WorkText.Text = text;
        WorkBar.IsIndeterminate = part == null;
        if (part is { } p) WorkBar.Value = p;
    }

    private void Stop_Click(object sender, RoutedEventArgs e) => _work?.Cancel();

    private async Task DownloadAsync(LibraryMod mod)
    {
        if (_work != null) return;
        var old = Library.Read(List).GetValueOrDefault(mod.Id);
        if (old != null && !await App.ConfirmAsync($"Update {mod.Name}?", $"This replaces the mod's folder. What you changed in it is lost:\n\n{old.Folder}", "Update", careful: true)) return;
        var stop = (_work = new CancellationTokenSource()).Token;
        var zip = Path.Combine(AppSettings.DataFolder, "share", $"{Guid.NewGuid():N}.zip");
        string? folder = null;
        ResultBar.IsOpen = false;
        StopButton.IsEnabled = true;
        try
        {
            Work($"Downloading {mod.Name}…", 0);
            Directory.CreateDirectory(Path.GetDirectoryName(zip)!);
            await Community.DownloadAsync(mod, Key(), zip, new Progress<double>(p => { if (_work != null && folder == null && !WorkBar.IsIndeterminate) Work($"Downloading {mod.Name}… {p:P0}", p); }), stop);
            Work($"Unpacking {mod.Name}…");
            await EditMod.RunAsync(async () => folder = await Task.Run(() =>
                Library.Unpack(zip, App.Settings.ProjectsFolder, mod.Name, old?.Folder, n => ModInstaller.ProjectOf(n) != null || IsInstalled(n), stop)));
            Library.Note(List, mod.Id, new Library.Here(folder!, mod.Sha256));
            for (int i = 0; i < _rows.Count; i++)
                if (_rows[i].Mod.Id == mod.Id) _rows[i] = new LibraryRow { Mod = _rows[i].Mod with { Downloads = _rows[i].Mod.Downloads + (old == null ? 1 : 0) }, State = "Downloaded" };
            if (CarWheels.SameFolder(folder!, EditMod.Folder))
            {
                // the editors still show the old one, and would save it over this
                await EditMod.ReloadAsync();
                EditMod.Raise();
            }
            Show(InfoBarSeverity.Success, $"{mod.Name} is downloaded", folder!);
        }
        catch (Exception ex)
        {
            if (!stop.IsCancellationRequested) { App.Log($"library: download: {ex}"); Show(InfoBarSeverity.Error, $"{mod.Name} was not downloaded", Say(ex)); }
        }
        finally
        {
            _work.Dispose();
            _work = null;
            WorkPanel.Visibility = Visibility.Collapsed;
            try { File.Delete(zip); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        if (folder != null && App.Settings.GameFolderValid) await InstallAsync(mod.Name, folder);
    }

    /// <summary>Downloads a plugin, asks, and puts it among the others.</summary>
    internal async Task InstallPluginAsync(LibraryMod mod)
    {
        if (_work != null) return;
        var stop = (_work = new CancellationTokenSource()).Token;
        var zip = Path.Combine(AppSettings.DataFolder, "share", $"{Guid.NewGuid():N}.zip");
        ResultBar.IsOpen = false;
        StopButton.IsEnabled = true;
        try
        {
            Work($"Downloading {mod.Name}…", 0);
            Directory.CreateDirectory(Path.GetDirectoryName(zip)!);
            bool here = false;
            await Community.DownloadAsync(mod, Key(), zip, new Progress<double>(p => { if (_work != null && !here) Work($"Downloading {mod.Name}… {p:P0}", p); }), stop);
            here = true;
            WorkPanel.Visibility = Visibility.Collapsed;
            if (await PluginsPage.AskAndInstallAsync(zip, mod.Plugin) is not { } plugin) return;
            for (int i = 0; i < _rows.Count; i++)
                if (_rows[i].Mod.Id == mod.Id) _rows[i] = new LibraryRow { Mod = _rows[i].Mod with { Downloads = _rows[i].Mod.Downloads + (_rows[i].State.Length == 0 ? 1 : 0) }, State = "Installed" };
            Show(InfoBarSeverity.Success, $"{plugin.Name} is installed", "It is in the menu, under Plugins.");
        }
        catch (Exception ex)
        {
            if (!stop.IsCancellationRequested) { App.Log($"library: plugin: {ex}"); Show(InfoBarSeverity.Error, $"{mod.Name} was not installed", Say(ex)); }
        }
        finally
        {
            _work.Dispose();
            _work = null;
            WorkPanel.Visibility = Visibility.Collapsed;
            try { File.Delete(zip); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    private static bool IsInstalled(string name) => ModActions.IsInstalled(name)
        || App.Settings.ModsFolderError == null && Directory.Exists(Path.Combine(App.Settings.ModsFolder, "vicerpf", "packages", name));

    private async Task InstallAsync(string title, string folder)
    {
        if (_work != null) return;
        if (!App.Settings.GameFolderValid) { Show(InfoBarSeverity.Warning, "Set up the game first", "Choose your game folder in Game Setup."); return; }
        var says = ModActions.Says(folder);
        if (!await App.ConfirmAsync($"Install {title} in the game?", (says != null ? says + "\n\n" : "") + "Close the game first. Only install what you trust.", "Install")) return;
        _work = new CancellationTokenSource();
        StopButton.IsEnabled = false;   // an install is whole or not at all: it isn't stopped half way
        try
        {
            Work($"Checking {title}…");
            var wrong = await ModInstaller.ReadyAsync(folder);
            if (wrong == null)
            {
                Work($"Installing {title}…");
                using var hold = EditMod.Hold();
                wrong = await ModInstaller.InstallAsync(folder, line => DispatcherQueue.TryEnqueue(() => { if (_work != null) Work(line.Split('\n')[0]); }));
            }
            if (wrong == null) Show(InfoBarSeverity.Success, $"{title} is installed", "It is in the Mod Manager.");
            else { App.Log($"library: install: {wrong}"); Show(InfoBarSeverity.Error, ModInstaller.Failed(wrong, $"{title} was not installed"), wrong); }
        }
        catch (Exception ex) { App.Log($"library: install: {ex}"); Show(InfoBarSeverity.Error, $"{title} was not installed", ex.Message); }
        finally
        {
            _work.Dispose();
            _work = null;
            WorkPanel.Visibility = Visibility.Collapsed;
        }
    }

    // ---------- uploading ----------

    private async void Upload_Click(object sender, RoutedEventArgs e)
    {
        var root = App.Settings.ProjectsFolder;
        var mods = await Task.Run(() => !Directory.Exists(root) ? new List<DirectoryInfo>() : new DirectoryInfo(root).EnumerateDirectories()
            .Where(d => !d.Name.StartsWith('.') && (ModActions.HasGameFiles(d.FullName) || ModActions.Any(d.FullName))).OrderByDescending(d => d.LastWriteTime).ToList());
        string? folder = null;
        if (mods.Count > 0)
        {
            var list = new ListView { SelectionMode = ListViewSelectionMode.Single, MaxHeight = 420, MinWidth = 420 };
            foreach (var m in mods) list.Items.Add(new ListViewItem { Content = m.Name });
            list.SelectedIndex = 0;
            var dialog = new ContentDialog
            {
                XamlRoot = XamlRoot, Title = "Upload a mod", Content = list, PrimaryButtonText = "Next", SecondaryButtonText = "Another folder…", CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Primary
            };
            ContentDialogResult pressed;
            try { pressed = await dialog.ShowAsync(); }
            catch (System.Runtime.InteropServices.COMException) { return; }   // another dialog is open
            if (pressed == ContentDialogResult.None) return;
            if (pressed == ContentDialogResult.Primary && list.SelectedIndex >= 0) folder = mods[list.SelectedIndex].FullName;
        }
        folder ??= await SetupPage.PickFolderAsync();
        if (folder == null) return;
        await ShareDialog.ShowAsync(XamlRoot, folder, new DirectoryInfo(folder).Name);
        await LoadAsync();
    }
}
