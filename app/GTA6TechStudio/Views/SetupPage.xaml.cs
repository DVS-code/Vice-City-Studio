using System.Diagnostics;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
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
        WorkFolderBox.Text = s.WorkFolder;
        ProjectsFolderBox.Text = s.ProjectsFolder;
        HostChoice.SelectedIndex = (int)s.Host;
        _loading = false;
        Refresh();
        _ = RefreshArchivesAsync();
    }

    private void Save()
    {
        if (_loading) return;
        App.Settings.Save();
        Refresh();
        ShellPage.Current.RefreshSetupBanner();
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
        QuickCard.Visibility = s.GameFolderValid && Vicerpf.LoaderInstalled ? Visibility.Collapsed : Visibility.Visible;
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
        ModsFolderText.Text = $"Mods folder: {s.ModsFolder}\nRebuilt archives: {Path.Combine(s.ModsFolder, "rpf")}";
        if (Vicerpf.LoaderInstalled)
        {
            LoaderStatus.Severity = InfoBarSeverity.Success;
            LoaderStatus.Title = "Mod loader installed";
            LoaderStatus.Message = "Installed mods load when the game starts under " + s.Host + ".";
        }
        else
        {
            LoaderStatus.Severity = InfoBarSeverity.Informational;
            LoaderStatus.Title = "Mod loader not installed";
            LoaderStatus.Message = "Mods need it.";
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
        if (GameDetection.DetectHost(App.Settings.GameFolder) is RuntimeHost host && App.Settings.Host != RuntimeHost.Custom)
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

    private void CustomModsBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading) return;
        App.Settings.CustomModsFolder = CustomModsBox.Text.Trim().Trim('"');
        Save();
    }

    private async void BrowseMods_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) CustomModsBox.Text = folder;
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

    private void OpenMods_Click(object sender, RoutedEventArgs e)
    {
        Directory.CreateDirectory(App.Settings.ModsFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", App.Settings.ModsFolder) { UseShellExecute = true });
    }

    private async void OpenLog_Click(object sender, RoutedEventArgs e)
    {
        if (File.Exists(Vicerpf.LoaderLog)) Process.Start(new ProcessStartInfo(Vicerpf.LoaderLog) { UseShellExecute = true });
        else await App.ShowMessageAsync("No log yet", "The loader writes vicerpf_mods.log beside itself when the game starts.");
    }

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

    private void ProjectsFolderBox_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loading || string.IsNullOrWhiteSpace(ProjectsFolderBox.Text)) return;
        App.Settings.ProjectsFolder = ProjectsFolderBox.Text.Trim().Trim('"');
        Save();
    }

    private async void BrowseWork_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) WorkFolderBox.Text = folder;
    }

    private async void BrowseProjects_Click(object sender, RoutedEventArgs e)
    {
        var folder = await PickFolderAsync();
        if (folder != null) ProjectsFolderBox.Text = folder;
    }

    public static async Task<string?> PickFolderAsync()
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        var folder = await picker.PickSingleFolderAsync();
        return folder?.Path;
    }
}
