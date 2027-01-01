using System.Text.Json.Nodes;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

public sealed class ModRow
{
    public string Order { get; init; } = "";
    public string Name { get; init; } = "";
    public string Detail { get; init; } = "";
    /// <summary>The files other installed mods change too, in short, and what comes of each.</summary>
    public string Shared { get; init; } = "";
    public string SharedDetail { get; init; } = "";
    /// <summary>The mod's own folder, when it is among the app's.</summary>
    public string? Folder { get; init; }
    public Visibility DeleteVisibility => Folder != null ? Visibility.Visible : Visibility.Collapsed;
    public Visibility SharedVisibility => Shared.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
}

public sealed partial class ModManagerPage : Page
{
    public ModManagerPage()
    {
        InitializeComponent();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        await RefreshAsync();
    }

    private void Log(string line) => DispatcherQueue.TryEnqueue(() =>
    {
        LogBox.Text += line + "\n";
        LogBox.SelectionStart = LogBox.Text.Length;
    });

    private void SetBusy(bool busy, string text = "")
    {
        Busy.IsActive = busy;
        StatusText.Text = text;
        ModList.IsEnabled = !busy;
    }

    private async Task RefreshAsync()
    {
        var s = App.Settings;
        if (Vicerpf.LoaderInstalled)
        {
            LoaderBar.Severity = InfoBarSeverity.Success;
            LoaderBar.Title = "Mod loader installed";
            LoaderBar.Message = $"{s.ModsFolder}  ·  host: {s.Host}";
            LoaderButton.Content = "Update mod loader";
        }
        else
        {
            LoaderBar.Severity = InfoBarSeverity.Warning;
            LoaderBar.Title = "Mod loader not installed";
            LoaderBar.Message = $"Rebuilt archives only load with vicerpf_mods.dll in {s.ModsFolder}.";
            LoaderButton.Content = "Install mod loader";
        }

        if (!s.GameFolderValid)
        {
            StatusText.Text = "Set up the game first (Game Setup).";
            return;
        }

        SetBusy(true, "Reading the installed mods…");
        var result = await Vicerpf.ModListAsync();
        var rows = new List<ModRow>();
        var own = ModActions.AllInstalled();
        static string OwnText((string Name, int Actions, int Scripts) m) => string.Join("  ·  ", new[] { m.Actions > 0 ? $"{m.Actions} button actions" : null, m.Scripts > 0 ? $"{m.Scripts} scripts" : null }.Where(x => x != null));
        int order = 1;
        var told = ToolRunner.ParseJsonLines(result.StdOut).ToList();
        var names = told.Select(o => o["name"]?.GetValue<string>()).OfType<string>().Concat(own.Select(m => m.Name)).Distinct().ToList();
        var folders = await Task.Run(() => names.ToDictionary(n => n, ModInstaller.ProjectOf));
        SetBusy(false, s.ModsFolder);
        var shared = told.Where(o => o["conflict"] != null).Select(o => (File: o["conflict"]!.ToString(), Mods: o["mods"]!.AsArray().Select(m => m!.ToString()).ToList(), Outcome: o["outcome"]!.ToString())).ToList();
        (string, string) SharedOf(string name)
        {
            var mine = shared.Where(c => c.Mods.Contains(name)).ToList();
            if (mine.Count == 0) return ("", "");
            var others = string.Join(", ", mine.SelectMany(c => c.Mods).Where(m => m != name).Distinct());
            var lines = mine.Take(12).Select(c => $"{c.File}: {c.Outcome}").ToList();
            if (mine.Count > lines.Count) lines.Add($"… and {mine.Count - lines.Count} more");
            return ($"{(mine.Count == 1 ? Path.GetFileName(mine[0].File) : $"{mine.Count} files")} also changed by {others}", string.Join("\n", lines));
        }
        foreach (var obj in told)
        {
            // One object per mod; conflicts and notes come as other objects.
            var name = obj["name"]?.GetValue<string>();
            if (name == null) continue;
            var version = obj["version"]?.ToString();
            // vicerpf gives counts as numbers; older builds gave lists.
            static string? Count(JsonNode? node, string noun) => node switch
            {
                JsonArray list => $"{list.Count} {noun}",
                JsonValue value when value.TryGetValue<int>(out var n) => $"{n} {noun}",
                _ => null
            };
            var files = Count(obj["files"], "files");
            var archives = Count(obj["archives"], "archives");
            var build = obj["build"]?.ToString();
            var detail = string.Join("  ·  ", new[] { version != null ? $"v{version}" : null, files, archives,
                own.FirstOrDefault(m => m.Name == name) is { Name: not null } mine ? OwnText(mine) : null, build != null ? $"for {build}" : null }.Where(x => !string.IsNullOrEmpty(x)));
            var (also, outcomes) = SharedOf(name);
            rows.Add(new ModRow { Order = (obj["order"]?.ToString() ?? order.ToString()), Name = name, Detail = detail, Shared = also, SharedDetail = outcomes, Folder = folders[name] });
            order++;
        }
        foreach (var m in own.Where(m => rows.All(r => r.Name != m.Name))) rows.Add(new ModRow { Order = $"{order++}", Name = m.Name, Detail = OwnText(m), Folder = folders[m.Name] });
        ModList.ItemsSource = rows;
        EmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        OlderBar.IsOpen = told.Any(o => o["name"] != null) && Vicerpf.BuiltByOlder();
        if (rows.Count == 0 && !string.IsNullOrWhiteSpace(result.Combined) && !result.StdOut.TrimStart().StartsWith('{'))
            Log(result.Combined);
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await RefreshAsync();

    private async void InstallLoader_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var path = Vicerpf.InstallLoader();
            Log($"Mod loader copied to {path}");
        }
        catch (Exception ex)
        {
            Log(ex.Message);
        }
        await RefreshAsync();
    }

    private async void InstallFolder_Click(object sender, RoutedEventArgs e)
    {
        var folder = await SetupPage.PickFolderAsync();
        if (folder == null) return;
        if (ModActions.Says(folder) is { } says && !await App.ConfirmAsync("Install this mod?", says, "Install")) return;
        bool files = ModActions.HasGameFiles(folder) || !ModActions.Any(folder);
        if (files && !File.Exists(Path.Combine(folder, "vicerpf-mod.json")))
        {
            var name = new DirectoryInfo(folder).Name;
            if (!await App.ConfirmAsync("No manifest", $"{folder} has no vicerpf-mod.json. Write one now, naming the mod \"{name}\"?", "Write manifest"))
                return;
            var init = await Vicerpf.ModInitAsync(folder, name, Log);
            if (!init.Ok) { StatusText.Text = "The mod's list of files could not be written: see the output."; return; }
        }
        // installing checks the mod too, and changes nothing when it doesn't pass
        SetBusy(true, "Installing (rebuilding archives)…");
        string? error;
        try
        {
            error = CarWheels.SameFolder(folder, EditMod.Folder) ? await EditMod.SaveAllAsync() : null;
            error ??= await ModInstaller.InstallAsync(folder, Log);
        }
        catch (Exception ex) { App.Log($"install {folder}: {ex}"); error = ex.Message; }
        if (error != null) Log(error);
        await RefreshAsync();
        StatusText.Text = error == null ? "Installed." : $"{ModInstaller.Failed(error)}: see the output.";
    }

    private async void ShareFolder_Click(object sender, RoutedEventArgs e)
    {
        if (await SetupPage.PickFolderAsync() is { } folder) await ShareDialog.ShowAsync(XamlRoot, folder, new DirectoryInfo(folder).Name);
    }

    private async void Share_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string name }) return;
        if (ModInstaller.ProjectOf(name) is { } folder) await ShareDialog.ShowAsync(XamlRoot, folder, name);
        else await RefreshAsync();
    }

    private async void Uninstall_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string name }) return;
        if (!await App.ConfirmAsync("Uninstall", $"Remove {name} and rebuild the archives of the other mods?{ModInstaller.ParkedNote(name)}", "Uninstall")) return;
        SetBusy(true, $"Uninstalling {name}…");
        var result = await Vicerpf.ModUninstallAsync(name, Log);
        await RefreshAsync();
        StatusText.Text = result.Ok ? $"{name} removed." : result.Combined.Contains("the game is running") ? "Close the game first: nothing was changed." : "Uninstall failed: nothing was changed.";
    }

    private async void Delete_Click(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string name }) await DeleteAsync(name);
    }

    private async Task DeleteAsync(string name)
    {
        if (ModInstaller.ProjectOf(name) is not { } folder) { await RefreshAsync(); return; }
        var (count, size) = await Task.Run(() =>
        {
            var files = new DirectoryInfo(folder).EnumerateFiles("*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint }).ToList();
            return (files.Count, files.Sum(f => f.Length));
        });
        if (!await App.ConfirmAsync($"Uninstall and delete {name}?", $"This takes the mod out of the game and deletes its folder, with everything you made in it:\n\n{folder}\n{count:N0} files, {size / 1e6:N1} MB\n\n"
            + "It does not go to the Recycle Bin and can't be undone. Your other mods stay installed." + ModInstaller.ParkedNote(name), "Uninstall and delete", careful: true)) return;
        SetBusy(true, $"Removing {name}…");
        var wrong = await ModInstaller.RemoveAsync(name, Log);
        if (wrong != null) Log(wrong);
        await RefreshAsync();
        StatusText.Text = wrong ?? $"{name} uninstalled and deleted.";
    }

#if DEBUG
    /// <summary>mods|rows, mods|delete|&lt;name&gt;, mods|install|&lt;name of a folder in the projects folder&gt;</summary>
    internal async Task<string> TestAsync(string[] a)
    {
        for (int i = 0; i < 300 && Busy.IsActive; i++) await Task.Delay(100);
        if (a[1] == "delete") await DeleteAsync(a[2]);
        if (a[1] == "full") App.Settings.FullCopies = a[2] == "1";
        if (a[1] == "redeploy") Redeploy_Click(this, null!);
        for (int i = 0; i < 3000 && Busy.IsActive; i++) await Task.Delay(100);
        if (a[1] == "install")
        {
            var wrong = await ModInstaller.InstallAsync(ModInstaller.FolderOf(a[2]), Log);
            await RefreshAsync();
            return $"{wrong ?? "installed"}; older notice {OlderBar.IsOpen}";
        }
        // private|<mod folder>|<user>|<home>: what sharing it would tell
        if (a[1] == "private") return string.Join("; ", Community.Private(a[2], a[3], a[4])) is { Length: > 0 } tells ? tells : "nothing private";
        if (a[1] == "clothes") return string.Join("; ", (await GtaVClothes.ReadAsync(a[2], s => s, "?")).Take(5).Select(g => g.Title));
        if (a[1] == "rows") await RefreshAsync();
        return $"{(OlderBar.IsOpen ? "(older) " : "")}[{string.Join(", ", (ModList.ItemsSource as List<ModRow> ?? new()).Select(r => $"{r.Name} {(r.Folder == null ? "no folder" : "in " + Path.GetFileName(r.Folder))}"))}] {StatusText.Text}";
    }
#endif

    private async void Redeploy_Click(object sender, RoutedEventArgs e)
    {
        SetBusy(true, "Rebuilding every installed mod…");
        bool done = false;
        try { done = (await Vicerpf.ModRedeployAsync(Log)).Ok; }
        catch (Exception ex) { App.Log($"redeploy: {ex}"); Log(ex.Message); }
        await RefreshAsync();
        StatusText.Text = done ? "Redeployed." : "Redeploy failed: see the output.";
    }

    private async void Reads_Click(object sender, RoutedEventArgs e)
    {
        if (!File.Exists(Vicerpf.LoaderLog))
        {
            Log($"No loader log yet ({Vicerpf.LoaderLog}). Install the mod loader, start the game through " +
                $"{App.Settings.Host}, then come back: the log lists what the game read from your mods.");
            return;
        }
        SetBusy(true, "Reading the loader's log…");
        var result = await Vicerpf.ModReadsAsync();
        SetBusy(false);
        Log(string.IsNullOrWhiteSpace(result.Combined) ? "No reads recorded yet: start the game with the loader installed." : result.Combined);
    }
}
