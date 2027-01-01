using System.Diagnostics;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

public sealed partial class SetupPage : Page
{
    private bool _loading;

    public SetupPage()
    {
        InitializeComponent();
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _loading = true;
        var s = App.Settings;
        GameFolderBox.Text = s.GameFolder;
        CustomModsBox.Text = s.CustomModsFolder;
        VodkaFolderBox.Text = s.VodkaFolder;
        // an empty box uses the vodka.exe AmericasLauncher built, when there is one
        if (AppSettings.LauncherVodka() is { } built) VodkaFolderBox.PlaceholderText = $"{built} (built by AmericasLauncher)";
        WorkFolderBox.Text = s.WorkFolder;
        ProjectsFolderBox.Text = s.ProjectsFolder;
        OwnModelsTakeOverBox.IsChecked = s.OwnModelsTakeOverProps;
        FullCopiesBox.IsChecked = s.FullCopies;
        HostChoice.SelectedIndex = (int)s.Host;
        (ReadPeople.IsChecked, ReadMap.IsChecked) = (!s.ReadLater.Contains(GameIndex.People), !s.ReadLater.Contains(GameIndex.Map));
        _loading = false;
        VersionText.Text = $"Version {Updates.Current}";
        ShowSwatches();
        Refresh();
        if (Vicerpf.BuildingNames) BuildNames_Click(this, null!);
        _ = RefreshArchivesAsync();
        _indexFolders = (s.GameFolder, s.WorkFolder);
        ShowIndex();
        GameIndex.Changed -= IndexChanged;
        GameIndex.Changed += IndexChanged;
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        GameIndex.Changed -= IndexChanged;
    }

    private void IndexChanged() => DispatcherQueue.TryEnqueue(ShowIndex);

    private void Save()
    {
        if (_loading) return;
        App.Settings.Save();
        Refresh();
        ShellPage.Current.RefreshSetupBanner();
        // another game or work folder: read it ahead, once the typing stops
        var folders = (App.Settings.GameFolder, App.Settings.WorkFolder);
        if (folders == _indexFolders) return;
        _indexFolders = folders;
        _indexTimer ??= DispatcherQueue.CreateTimer();
        _indexTimer.Interval = TimeSpan.FromSeconds(2);
        _indexTimer.IsRepeating = false;
        _indexTimer.Tick -= IndexTimer_Tick;
        _indexTimer.Tick += IndexTimer_Tick;
        _indexTimer.Start();
    }

    private Microsoft.UI.Dispatching.DispatcherQueueTimer? _indexTimer;
    private (string, string) _indexFolders;

    private void IndexTimer_Tick(Microsoft.UI.Dispatching.DispatcherQueueTimer sender, object args)
    {
        GameIndex.Start();
        ShowIndex();
    }

    private void ReadAhead_Changed(object sender, RoutedEventArgs e)
    {
        if (_loading) return;
        App.Settings.ReadLater = new[] { (ReadPeople, GameIndex.People), (ReadMap, GameIndex.Map) }.Where(p => p.Item1.IsChecked != true).Select(p => p.Item2).ToList();
        App.Settings.Save();
        ShowIndex();
    }

    private void Index_Click(object sender, RoutedEventArgs e)
    {
        GameIndex.Start();
        ShowIndex();
    }

    /// <summary>Whether the game was read ahead for the folders set.</summary>
    private void ShowIndex()
    {
        if (GameIndex.Running)
        {
            (IndexButton.IsEnabled, IndexText.Text) = (false, "Reading… (see the bar at the top)");
            return;
        }
        IndexButton.IsEnabled = App.Settings.GameFolderValid;
        if (!App.Settings.GameFolderValid) { IndexText.Text = ""; return; }
        List<string> need;
        try { need = GameIndex.Needed(App.Settings.GameFolder, App.Settings.WorkFolder); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { IndexText.Text = ex.Message; return; }
        IndexText.Text = need.Count == 0 ? App.Settings.ReadLater.Count == 2 ? "" : "Read ahead." :
            need.Count == 2 ? "Not read yet" :
            $"Not read yet for the {(need[0] == GameIndex.Map ? "Map Editor" : "Character and Outfit editors")}.";
        IndexButton.IsEnabled = need.Count > 0;
    }

    private async void Quick_Click(object sender, RoutedEventArgs e)
    {
        if (!App.Settings.GameFolderValid && await Task.Run(GameDetection.FindInstall) is { } found) GameFolderBox.Text = found;
        if (App.Settings.GameFolderValid) InstallLoader_Click(sender, e);
        else await App.ShowMessageAsync("Game not found", "Choose your game folder below, then press Set up again.");
    }

    private void Refresh()
    {
        var s = App.Settings;
        bool loaderReady = Vicerpf.LoaderInstalled;
        QuickCard.Visibility = s.GameFolderValid && loaderReady ? Visibility.Collapsed : Visibility.Visible;
        if (s.GameFolderValid)
        {
            GameStatus.Severity = InfoBarSeverity.Success;
            GameStatus.Title = "Game found";
            var host = GameDetection.DetectHost(s.GameFolder);
            GameStatus.Message = host == null ? "game_scarlett_master.exe and packs.rpf are here." : $"game_scarlett_master.exe and packs.rpf are here; {host} is beside them.";
        }
        else
        {
            GameStatus.Severity = InfoBarSeverity.Warning;
            GameStatus.Title = "Not a game folder";
            GameStatus.Message = "Pick the folder that holds game_scarlett_master.exe and the .rpf archives.";
        }

        CustomModsRow.Visibility = s.Host == RuntimeHost.Custom ? Visibility.Visible : Visibility.Collapsed;
        VodkaFolderRow.Visibility = s.Host == RuntimeHost.Vodka ? Visibility.Visible : Visibility.Collapsed;
        ModsFolderText.Text = $"Mods folder: {s.ModsFolder}\nRebuilt archives: {Path.Combine(s.ModsFolder, "rpf")}"
            + (Vicerpf.Room is { } room ? $"\nRoom they really take: {ArchiveItem.FormatSize(room)}" : "");
        if (loaderReady)
        {
            LoaderStatus.Severity = InfoBarSeverity.Success;
            LoaderStatus.Title = "Mod loader installed";
            LoaderStatus.Message = "Installed mods load when the game starts under " + s.Host + ".";
        }
        else if (s.Host == RuntimeHost.Vodka && !s.VodkaFolderValid)
        {
            LoaderStatus.Severity = InfoBarSeverity.Warning;
            LoaderStatus.Title = "VODKA folder needed";
            LoaderStatus.Message = "Choose the folder containing vodka.exe. VODKA loads mods beside that runner.";
        }
        else
        {
            LoaderStatus.Severity = InfoBarSeverity.Informational;
            LoaderStatus.Title = "Mod loader not installed";
            LoaderStatus.Message = s.Host == RuntimeHost.Vodka && !s.VodkaFolderValid
                ? "Choose the folder containing vodka.exe first; VODKA loads mods beside that runner."
                : "Mods need it.";
        }

        static string State(string exe) => ToolRunner.Exists(exe) ? "found" : "MISSING";
        ToolsText.Text =
            $"gta6ts-core.exe   {State("gta6ts-core.exe")}   characters, textures, GLB export (OpenVI / SixNG, GPL-3.0)\n" +
            $"vicerpf.exe       {State("vicerpf.exe")}   archives by name, glTF convert, mods (vicerpf, MIT)\n" +
            $"vicerpf_mods.dll  {State("vicerpf_mods.dll")}   mod loader, Darner-aware build (vicerpf + MinHook, MIT/BSD)\n" +
            $"Tools folder: {ToolRunner.ToolsFolder}";
    }

    private async Task RefreshArchivesAsync()
    {
        if (!App.Settings.GameFolderValid || !ToolRunner.Exists("gta6ts-core.exe"))
        {
            ArchiveSummary.Text = "";
            return;
        }
        try
        {
            var node = await Backend.ArchivesAsync();
            var archives = node["archives"] as JsonArray ?? new JsonArray();
            ulong total = 0;
            foreach (var a in archives) total += a?["size"]?.GetValue<ulong>() ?? 0;
            ArchiveSummary.Text = $"{archives.Count} archives, {ArchiveItem.FormatSize(total)} in all.";
        }
        catch (Exception ex)
        {
            ArchiveSummary.Text = ex.Message;
        }
    }

    // ---------- game folder ----------

    private void GameFolderBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading) return;
        App.Settings.GameFolder = GameFolderBox.Text.Trim().Trim('"');
        if (GameDetection.DetectHost(App.Settings.GameFolder) is RuntimeHost host && App.Settings.Host == RuntimeHost.Darner)
        {
            App.Settings.Host = host;
            _loading = true;
            HostChoice.SelectedIndex = (int)host;
            _loading = false;
        }
        Save();
        _ = RefreshArchivesAsync();
    }

    private async void BrowseGame_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) GameFolderBox.Text = folder;
    }

    private async void Detect_Click(object sender, RoutedEventArgs e)
    {
        var found = await Task.Run(GameDetection.FindInstall);
        if (found != null) GameFolderBox.Text = found;
        else await App.ShowMessageAsync("Not found", "No GTA VI folder was found in the usual places. Browse to it instead.");
    }

    // ---------- host ----------

    private void HostChoice_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loading || HostChoice.SelectedIndex < 0) return;
        App.Settings.Host = (RuntimeHost)HostChoice.SelectedIndex;
        Save();
    }

    private void OwnModelsTakeOver_Click(object sender, RoutedEventArgs e)
    {
        if (_loading) return;
        App.Settings.OwnModelsTakeOverProps = OwnModelsTakeOverBox.IsChecked == true;
        Save();
    }

    private void FullCopies_Click(object sender, RoutedEventArgs e)
    {
        if (_loading) return;
        App.Settings.FullCopies = FullCopiesBox.IsChecked == true;
        Save();
    }

    private void CustomModsBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading) return;
        App.Settings.CustomModsFolder = CustomModsBox.Text.Trim().Trim('"');
        Save();
    }

    private void VodkaFolderBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading) return;
        App.Settings.VodkaFolder = VodkaFolderBox.Text.Trim().Trim('"');
        Save();
    }

    private async void BrowseMods_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) CustomModsBox.Text = folder;
    }

    private async void BrowseVodka_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) VodkaFolderBox.Text = folder;
    }

    private async void InstallLoader_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var path = Vicerpf.InstallLoader();
            Refresh();
            await App.ShowMessageAsync("Mod loader installed",
                $"{path}\n\nUse mods in the offline story mode only.");
        }
        catch (Exception ex)
        {
            await App.ShowMessageAsync("Could not install the mod loader", ex.Message);
        }
    }

    private async void OpenMods_Click(object sender, RoutedEventArgs e)
    {
        if (App.Settings.ModsFolderError is { } problem) { await App.ShowMessageAsync("Choose the mods folder", problem); return; }
        Directory.CreateDirectory(App.Settings.ModsFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", App.Settings.ModsFolder) { UseShellExecute = true });
    }

    private async void OpenLog_Click(object sender, RoutedEventArgs e)
    {
        if (File.Exists(Vicerpf.LoaderLog)) Process.Start(new ProcessStartInfo(Vicerpf.LoaderLog) { UseShellExecute = true });
        else await App.ShowMessageAsync("No log yet", "The loader writes vicerpf_mods.log beside itself when the game starts.");
    }

    // ---------- the app ----------

    private static readonly (string Name, string Color)[] Colors =
    {
        ("Vice pink", "#FF4F9A"), ("Red", "#E5484D"), ("Orange", "#F76B15"), ("Yellow", "#F5C518"), ("Green", "#30A46C"),
        ("Teal", "#12A594"), ("Blue", "#0090FF"), ("Purple", "#8E4EC6"), ("Grey", "#8B8D98")
    };

    private void ShowSwatches()
    {
        Swatches.Children.Clear();
        foreach (var (name, color) in Colors.Append(("Your colour", App.Settings.AccentColor)).DistinctBy(c => c.Item2))
        {
            if (Accent.Parse(color) is not { } c) continue;
            bool on = color == App.Settings.AccentColor;
            var b = new Button
            {
                Width = 32, Height = 32, Padding = new Thickness(0), CornerRadius = new CornerRadius(16), BorderThickness = new Thickness(0), Background = new SolidColorBrush(c),
                Content = on ? new FontIcon { Glyph = "\uE73E", FontSize = 14, Foreground = new SolidColorBrush(Accent.Over(c)) } : null
            };
            // the pointer over it doesn't take its colour away
            foreach (var k in new[] { "ButtonBackgroundPointerOver", "ButtonBackgroundPressed" }) b.Resources[k] = new SolidColorBrush(c) { Opacity = 0.8 };
            ToolTipService.SetToolTip(b, name);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, name);
            b.Click += (_, _) => Use(c);
            Swatches.Children.Add(b);
        }
        WindowsButton.IsEnabled = App.Settings.AccentColor.Length > 0;
    }

    private void Use(Windows.UI.Color? c)
    {
        Accent.Set(c);
        ShowSwatches();
    }

    private void Custom_Opening(object sender, object e) => Picker.Color = Accent.Now;

    private void Custom_Click(object sender, RoutedEventArgs e) => Use(Picker.Color);

    private void Windows_Click(object sender, RoutedEventArgs e) => Use(null);

    private async void Update_Click(object sender, RoutedEventArgs e) => await UpdateDialog.CheckAsync(XamlRoot);

    private void Discord_Click(object sender, RoutedEventArgs e) => Updates.Open(Updates.DiscordPage);

#if DEBUG
    public void TestAccent(string color) => Use(Accent.Parse(color));
#endif

    // ---------- names ----------

    private async void BuildNames_Click(object sender, RoutedEventArgs e)
    {
        if (!App.Settings.GameFolderValid) return;
        NamesButton.IsEnabled = false;
        NamesBusy.IsActive = true;
        NamesLog.Visibility = Visibility.Visible;
        NamesLog.Text = "";
        void Log(string line) => DispatcherQueue.TryEnqueue(() =>
        {
            NamesLog.Text += line + "\n";
            NamesLog.SelectionStart = NamesLog.Text.Length;
        });
        var result = await Vicerpf.BuildNamesAsync(Log);
        NamesBusy.IsActive = false;
        NamesButton.IsEnabled = true;
        if (!result.Ok) Log($"Failed (exit {result.ExitCode}).");
        else Log("Done.");
    }

    // ---------- folders ----------

    private void WorkFolderBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading || string.IsNullOrWhiteSpace(WorkFolderBox.Text)) return;
        App.Settings.WorkFolder = WorkFolderBox.Text.Trim().Trim('"');
        Save();
    }

    private async void ProjectsFolderBox_LostFocus(object sender, RoutedEventArgs e) => await ProjectsFolderAsync();

    private async void ProjectsFolderBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Enter) await ProjectsFolderAsync();
    }

    /// <summary>Goes over to another folder of mods, once its name is whole: what is open is saved into the old one, and read from the new one.</summary>
    private async Task ProjectsFolderAsync()
    {
        var to = ProjectsFolderBox.Text.Trim().Trim('"');
        if (_loading || to == App.Settings.ProjectsFolder) return;
        var was = App.Settings.ProjectsFolder;
        try
        {
            if (!Path.IsPathFullyQualified(to)) throw new ToolException("Choose a whole path, such as D:\\Mods.");
            if (EditMod.EditorsOpen) await EditMod.SaveAllAsync();
            App.Settings.ProjectsFolder = to;
            await EditMod.ReloadAsync();
            Save();
            EditMod.Raise();
        }
        catch (Exception ex)
        {
            App.Settings.ProjectsFolder = was;
            ProjectsFolderBox.Text = was;
            App.Log($"projects folder {to}: {ex.Message}");
            await App.ShowMessageAsync("The folder was not changed", ex.Message);
        }
    }

    private async void BrowseWork_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) WorkFolderBox.Text = folder;
    }

    private async void BrowseProjects_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder == null) return;
        ProjectsFolderBox.Text = folder;
        await ProjectsFolderAsync();
    }

    public static async Task<string?> PickFolderAsync()
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        var folder = await picker.AskFolderAsync();
        return folder?.Path;
    }
}
