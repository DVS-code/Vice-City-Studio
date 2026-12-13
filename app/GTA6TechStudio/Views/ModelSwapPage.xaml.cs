using System.Diagnostics;
using System.Text.Json.Nodes;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

public sealed partial class ModelSwapPage : Page
{
    /// <summary>Set by the Archive Browser before navigating here.</summary>
    public static ArchiveItem? Target { get; set; }
    public static ArchiveItem? Source { get; set; }

    private bool _built;

    public ModelSwapPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (Target != null) { TargetBox.Text = Target.Path; Target = null; }
        if (Source != null) { SourceEntryBox.Text = Source.Path; SourceKind.SelectedIndex = 0; Source = null; }
        if (string.IsNullOrWhiteSpace(ModNameBox.Text) && !string.IsNullOrWhiteSpace(TargetBox.Text))
            ModNameBox.Text = "swap-" + Path.GetFileNameWithoutExtension(TargetBox.Text.Split('/').Last());
        Inputs_Changed(this, null!);
    }

    private bool UsesFile => SourceKind.SelectedIndex is 1 or 2;
    private bool UsesGltf => SourceKind.SelectedIndex == 2;
    private string ModName => ModNameBox.Text.Trim();
    private string ModFolder => Path.Combine(App.Settings.ProjectsFolder, ModName);

    private void SourceKind_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        SourceEntryBox.Visibility = UsesFile ? Visibility.Collapsed : Visibility.Visible;
        SourceFileRow.Visibility = UsesFile ? Visibility.Visible : Visibility.Collapsed;
        RebuiltBox.Visibility = UsesGltf ? Visibility.Visible : Visibility.Collapsed;
        SourceFileBox.PlaceholderText = UsesGltf
            ? "The edited .glb of this model"
            : "A file of the same kind";
        Inputs_Changed(sender, null!);
    }

    private void Inputs_Changed(object sender, RoutedEventArgs e)
    {
        _built = false;
        InstallButton.IsEnabled = false;
        bool source = UsesFile ? File.Exists(SourceFileBox.Text.Trim().Trim('"')) : SourceEntryBox.Text.Contains('/');
        bool valid = TargetBox.Text.Contains(".rpf/", StringComparison.OrdinalIgnoreCase) && source && IsValidName(ModName)
                     && (!UsesGltf || IsModelPath(TargetBox.Text));
        BuildButton.IsEnabled = valid && App.Settings.GameFolderValid;
        ModFolderText.Text = IsValidName(ModName) ? $"Mod folder: {ModFolder}" : "Name: letters, digits, - and _ only.";
    }

    private static bool IsModelPath(string path) =>
        Path.GetExtension(path.Trim()).ToLowerInvariant() is ".zdr" or ".zdd" or ".zft";

    private static bool IsValidName(string name) =>
        name.Length > 0 && name.All(c => char.IsLetterOrDigit(c) || c is '-' or '_');

    private async void BrowseSource_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        var file = await picker.PickSingleFileAsync();
        if (file != null) SourceFileBox.Text = file.Path;
    }

    private void Log(string line) => DispatcherQueue.TryEnqueue(() =>
    {
        LogBox.Text += line + "\n";
        LogBox.SelectionStart = LogBox.Text.Length;
    });

    private void Show(InfoBarSeverity severity, string title, string message)
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private async void Build_Click(object sender, RoutedEventArgs e)
    {
        var target = TargetBox.Text.Trim().Trim('/');
        LogBox.Text = "";
        ResultBar.IsOpen = false;
        Busy.IsActive = true;
        BuildButton.IsEnabled = false;
        try
        {
            // The mod folder: <name>\<archive>\<inside>\<entry>, as laid out in the package.
            if (Directory.Exists(ModFolder))
            {
                if (!await App.ConfirmAsync("Replace the mod folder?", $"{ModFolder} exists. Its contents are replaced.", "Replace")) return;
                Directory.Delete(ModFolder, recursive: true);
            }
            var targetFile = Path.Combine(ModFolder, target.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(targetFile)!);

            if (UsesGltf)
            {
                if (!await ImportGltfAsync(target, SourceFileBox.Text.Trim().Trim('"'), targetFile)) return;
            }
            else if (UsesFile)
            {
                var file = SourceFileBox.Text.Trim().Trim('"');
                Log($"Copying {file}");
                File.Copy(file, targetFile, overwrite: true);
            }
            else
            {
                var source = SourceEntryBox.Text.Trim().Trim('/');
                var temp = Path.Combine(App.Settings.WorkFolder, "swap-extract", Guid.NewGuid().ToString("N")[..8]);
                Log($"Extracting {source}");
                var extract = await Vicerpf.ExtractAsync(source, temp, log: Log);
                var name = source.Split('/').Last();
                var extracted = Directory.Exists(temp)
                    ? Directory.EnumerateFiles(temp, "*", SearchOption.AllDirectories)
                        .FirstOrDefault(f => string.Equals(Path.GetFileName(f), name, StringComparison.OrdinalIgnoreCase))
                      ?? Directory.EnumerateFiles(temp, "*", SearchOption.AllDirectories).FirstOrDefault()
                    : null;
                if (extracted == null)
                {
                    Show(InfoBarSeverity.Error, "Could not extract the replacement", extract.Combined);
                    return;
                }
                File.Copy(extracted, targetFile, overwrite: true);
                try { Directory.Delete(temp, true); } catch { }
            }
            Log($"Wrote {targetFile}");

            Log("vicerpf mod init");
            var init = await Vicerpf.ModInitAsync(ModFolder, ModName, Log);
            if (!init.Ok)
            {
                Show(InfoBarSeverity.Error, "mod init failed", init.Combined);
                return;
            }
            Log("vicerpf mod check");
            var check = await Vicerpf.ModCheckAsync(ModFolder, Log);
            if (!check.Ok)
            {
                Show(InfoBarSeverity.Error, "The mod does not pass the check", "See the log: vicerpf names what the entry cannot take.");
                return;
            }
            _built = true;
            InstallButton.IsEnabled = true;
            Show(InfoBarSeverity.Success, "Mod built and checked", "Install it to rebuild the archives for the mod loader.");
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Build failed", ex.Message);
        }
        finally
        {
            Busy.IsActive = false;
            BuildButton.IsEnabled = true;
        }
    }

    /// <summary>The entry's listing (its virtual block size), from its archive's table of contents.</summary>
    private static async Task<ArchiveItem?> EntryAsync(string entry)
    {
        var archive = entry[..entry.LastIndexOf('/')];
        var items = await Vicerpf.ListAsync(archive, recursive: false);
        return items.FirstOrDefault(i => string.Equals(i.Path, entry, StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>Extracts <paramref name="target"/>, writes the edited glTF's vertices into it, saves it as <paramref name="output"/>.</summary>
    private async Task<bool> ImportGltfAsync(string target, string glb, string output)
    {
        var item = await EntryAsync(target);
        if (item == null || item.Virtual == 0)
        {
            Show(InfoBarSeverity.Error, "Not a model entry", $"{target} was not found as a resource in its archive.");
            return false;
        }
        var temp = Path.Combine(App.Settings.WorkFolder, "gltf-import", Guid.NewGuid().ToString("N")[..8]);
        Log($"Extracting {target}");
        var extract = await Vicerpf.ExtractAsync(target[..target.LastIndexOf('/')], temp, item.FileName, Log);
        var raw = Directory.Exists(temp)
            ? Directory.EnumerateFiles(temp, item.FileName, SearchOption.AllDirectories).FirstOrDefault()
            : null;
        if (raw == null)
        {
            Show(InfoBarSeverity.Error, "Could not extract the model", extract.Combined);
            return false;
        }
        if (RebuiltBox.IsChecked == true)
        {
            Log($"Writing the mesh of {glb} into it (new topology)");
            var r = await Backend.ModelReplaceAsync(raw, item.Virtual, glb, output);
            Log($"  {r["replaced"]} geometries rebuilt: {r["vertices"]} vertices, {r["triangles"]} triangles in {r["meshlets"]} meshlets; " +
                $"{r["kept"]} kept as they were, {r["lowerLods"]} lower detail levels left as they were");
            foreach (var why in r["refused"]?.AsArray() ?? new JsonArray()) Log($"  refused: {why}");
            try { Directory.Delete(temp, true); } catch { }
            if (r["replaced"]?.GetValue<int>() == 0)
            {
                Show(InfoBarSeverity.Error, "The mesh did not go in", "See the log: no geometry took the new mesh.");
                return false;
            }
            return true;
        }
        Log($"Writing the vertices of {glb} into it");
        var report = await Backend.ModelImportAsync(raw, item.Virtual, glb, output);
        Log($"  {report["vertices"]} vertices: {report["matched"]} matched to the glTF ({report["byOrder"]} geometries in order, " +
            $"{report["byUv"]} by UV), {report["followed"]} following their neighbours, {report["moved"]} moved " +
            $"(at most {report["maxMove"]} m), {report["normals"]} normals");
        try { Directory.Delete(temp, true); } catch { }
        if (report["moved"]?.GetValue<int>() == 0) Log("  No vertex moved: the glTF is the model as it was.");
        return true;
    }

    private async void ExportGltf_Click(object sender, RoutedEventArgs e)
    {
        var target = TargetBox.Text.Trim().Trim('/');
        if (!IsModelPath(target) || !App.Settings.GameFolderValid) return;
        var folder = Path.Combine(App.Settings.ProjectsFolder, "_gltf");
        Busy.IsActive = true;
        try
        {
            Log($"Converting {target} to glTF");
            var result = await Vicerpf.ConvertAsync(target, folder, Log);
            var glb = Path.Combine(folder, target.Replace('/', Path.DirectorySeparatorChar)) + ".glb";
            if (!File.Exists(glb))
            {
                Show(InfoBarSeverity.Error, "Could not convert the model", result.Combined);
                return;
            }
            SourceKind.SelectedIndex = 2;
            SourceFileBox.Text = glb;
            Show(InfoBarSeverity.Informational, "Exported", glb + "\nEdit it (keep its vertex count), save it as .glb, then Build and check.");
            Process.Start(new ProcessStartInfo("explorer.exe", "/select,\"" + glb + "\"") { UseShellExecute = true });
        }
        finally
        {
            Busy.IsActive = false;
        }
    }

    private async void Install_Click(object sender, RoutedEventArgs e)
    {
        if (!_built) return;
        if (!Vicerpf.LoaderInstalled &&
            await App.ConfirmAsync("Install the mod loader too?",
                $"The mod loader is not in {App.Settings.ModsFolder}. Without it the game stops on a rebuilt archive.", "Install loader"))
        {
            try { Vicerpf.InstallLoader(); Log("Mod loader installed."); }
            catch (Exception ex) { Log(ex.Message); }
        }
        Busy.IsActive = true;
        InstallButton.IsEnabled = false;
        Log("vicerpf mod install (rebuilding archives; big archives take a while)");
        var result = await Vicerpf.ModInstallAsync(ModFolder, Log);
        Busy.IsActive = false;
        InstallButton.IsEnabled = true;
        if (result.Ok) Show(InfoBarSeverity.Success, "Installed", $"Start the game under {App.Settings.Host}. The Mod Manager lists, orders and removes mods.");
        else Show(InfoBarSeverity.Error, "Install failed", "Nothing was changed (installs are all or nothing). See the log.");
    }

    private void OpenFolder_Click(object sender, RoutedEventArgs e)
    {
        if (!IsValidName(ModName)) return;
        Directory.CreateDirectory(ModFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", ModFolder) { UseShellExecute = true });
    }
}
