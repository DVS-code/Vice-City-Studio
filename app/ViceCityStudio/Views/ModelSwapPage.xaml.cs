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
    /// <summary>Points of the new mesh that lie far from the old one's.</summary>
    private int _far;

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
        AllBox.Visibility = TargetBox.Text.Trim().EndsWith(".zdd", StringComparison.OrdinalIgnoreCase) && SourceKind.SelectedIndex != 1 ? Visibility.Visible : Visibility.Collapsed;
        _ = ShowFolderAsync();
    }

    private int _shown;

    private async Task ShowFolderAsync()
    {
        int asked = ++_shown;
        if (!IsValidName(ModName)) { ModFolderText.Text = "Name: letters, digits, - and _ only."; return; }
        string folder = ModFolder, target = TargetBox.Text.Trim().Trim('/');
        ModFolderText.Text = $"Mod folder: {folder}";
        // a mod can hold thousands of files: looked through once the typing rests
        await Task.Delay(200);
        if (asked != _shown) return;
        var others = "";
        try { others = await Task.Run(() => OthersIn(folder, target)); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"model swap: {ex.Message}"); }
        if (asked == _shown) ModFolderText.Text = $"Mod folder: {folder}{others}";
    }

    /// <summary>Says when a mod already holds other files of the game: they stay.</summary>
    private static string OthersIn(string folder, string target)
    {
        if (!Directory.Exists(folder)) return "";
        var own = Path.Combine(folder, target.Replace('/', Path.DirectorySeparatorChar));
        var count = Directory.EnumerateDirectories(folder).SelectMany(d => Directory.EnumerateFiles(d, "*", SearchOption.AllDirectories))
            .Count(f => !string.Equals(f, own, StringComparison.OrdinalIgnoreCase));
        return count == 0 ? "" : count == 1 ? " (it keeps the other file in it)" : $" (it keeps the {count} other files in it)";
    }

#if DEBUG
    /// <summary>The page's test: builds with these values and says how it went.</summary>
    internal async Task<string> TestBuild(string target, string glb, string mod)
    {
        (TargetBox.Text, ModNameBox.Text, SourceKind.SelectedIndex, SourceFileBox.Text) = (target, mod, 2, glb);
        await Task.Delay(600);
        var folder = ModFolderText.Text;
        Build_Click(this, null!);
        while (!BuildButton.IsEnabled) await Task.Delay(200);
        await Task.Delay(300);
        return $"{ResultBar.Severity}: {ResultBar.Title} {ResultBar.Message} | {folder} | install {InstallButton.IsEnabled}\n{LogBox.Text}";
    }
#endif

    private static void TryDelete(string folder)
    {
        try { Directory.Delete(folder, true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"model swap: {folder} stays: {ex.Message}"); }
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
            // The mod folder: <name>\<archive>\<inside>\<entry>, as laid out in the package. What else the mod holds stays.
            var targetFile = Path.Combine(ModFolder, target.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(targetFile)!);

            _far = 0;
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
            else if (!await CopyEntryAsync(SourceEntryBox.Text.Trim().Trim('/'), targetFile)) return;
            Log($"Wrote {targetFile}");

            // the same garment or head from near and from far
            if (AllBox is { Visibility: Visibility.Visible, IsChecked: true })
            {
                foreach (var end in new[] { "", "+hi", "+lo" }.Where(end => Other(target, end) != target))
                {
                    var (other, from) = (Other(target, end), UsesGltf ? "" : Other(SourceEntryBox.Text.Trim().Trim('/'), end));
                    if (await EntryAsync(other) == null || !UsesGltf && (!IsModelPath(from) || await EntryAsync(from) == null))
                    {
                        Log($"{other.Split('/').Last()} stays: there is no such file for both");
                        continue;
                    }
                    var file = Path.Combine(ModFolder, other.Replace('/', Path.DirectorySeparatorChar));
                    if (!(UsesGltf ? await ImportGltfAsync(other, SourceFileBox.Text.Trim().Trim('"'), file) : await CopyEntryAsync(from, file))) return;
                    Log($"Wrote {file}");
                }
            }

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
            if (_far > 0) Show(InfoBarSeverity.Warning, "Mod built, but parts of it may bend wrongly", "The Outfit Editor fits longer sleeves and whole characters.");
            else Show(InfoBarSeverity.Success, "Mod built and checked", "Install it to rebuild the archives for the mod loader.");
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

    /// <summary>A part's file for another distance: shirt.zdd, shirt+hi.zdd, shirt+lo.zdd.</summary>
    private static string Other(string entry, string end)
    {
        var stem = entry[..^Path.GetExtension(entry).Length];
        if (stem.EndsWith("+hi", StringComparison.OrdinalIgnoreCase) || stem.EndsWith("+lo", StringComparison.OrdinalIgnoreCase)) stem = stem[..^3];
        return stem + end + Path.GetExtension(entry);
    }

    /// <summary>Copies an entry of the game as it is.</summary>
    private async Task<bool> CopyEntryAsync(string source, string output)
    {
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
            return false;
        }
        File.Copy(extracted, output, overwrite: true);
        TryDelete(temp);
        return true;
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
        Log($"Writing {glb} into it");
        var edited = Path.Combine(temp, "edited");
        JsonNode edit;
        try { edit = await Backend.ModelEditAsync(raw, item.Virtual, glb, edited); }
        catch { TryDelete(temp); throw; }
        var r = edit["report"]!;
        if (edit["rebuilt"]?.GetValue<bool>() != true)
        {
            Log($"  {r["moved"]} of {r["vertices"]} points moved, at most {r["maxMove"]?.GetValue<double>():0.###} m");
            if (r["moved"]?.GetValue<int>() == 0)
            {
                TryDelete(temp);
                Show(InfoBarSeverity.Error, "Nothing was changed", "The .glb is the model as it was. Was the edited one exported under another name?");
                return false;
            }
            Keep();
            return true;
        }
        Log($"  The mesh was rebuilt: {r["replaced"]} pieces, {r["vertices"]} points, {r["triangles"]} triangles");
        LogMeshQuality(r);
        if (r["cleared"]?.GetValue<int>() is > 0 and var gone) Log($"  Pieces that aren't in the .glb any more, taken off: {gone}");
        if (r["unnamed"]?.GetValue<int>() is > 0 and var unnamed) Log($"  Pieces with a new material, given the one of the piece nearest to them: {unnamed}");
        if (r["lowerLods"]?.GetValue<int>() is > 0 and var lower) Log($"  Pieces for farther away, which keep their old shape: {lower}");
        if (r["lightened"]?.GetValue<int>() is { } before) Log($"  Made lighter, as the game has only so much room for it: {before} points before");
        // a few points, a collar's say, do no harm, and all of a head turns with the head
        if (!target.Split('/').Last().Contains("head_", StringComparison.OrdinalIgnoreCase) && r["far"]?.GetValue<int>() is { } far && far > r["vertices"]!.GetValue<int>() / 50)
        {
            _far += far;
            Log($"  Far from the old mesh, whose nearest bones they follow: {far} points");
        }
        var refused = r["refused"]?.AsArray().Select(w => w.S()).ToList() ?? new();
        foreach (var why in refused) Log($"  Refused: {why}");
        if (refused.Count == 0)
        {
            Keep();
            return true;
        }
        TryDelete(temp);
        Show(InfoBarSeverity.Error, "The mesh did not go in", refused[0]);
        return false;

        // only now in the mod: what went wrong leaves the mod as it was
        void Keep()
        {
            File.Copy(edited, output, overwrite: true);
            TryDelete(temp);
        }
    }

    private void LogMeshQuality(JsonNode report)
    {
        foreach (var row in report["meshQuality"]?.AsArray() ?? new JsonArray())
        {
            if (row is null) continue;
            var material = string.Join(", ", row["materials"]!.AsArray().Select(x => x.S()));
            var piece = $"level {row["lod"]}, geometry {row["geometry"]} ({material})";
            if (row["before"] is not { } oldMesh || row["after"] is not { } newMesh)
            {
                Log($"  {piece}: could not read both meshes for a topology comparison");
                continue;
            }
            string Count(string name) => $"{oldMesh[name]} → {newMesh[name]}";
            Log($"  {piece}: points {Count("vertices")}, triangles {Count("triangles")}, open edges {Count("boundaryEdges")}, non-manifold edges {Count("nonManifoldEdges")}, winding conflicts {Count("windingConflicts")}");
            if (new[] { "invalidTriangles", "degenerateTriangles", "repeatedTriangles", "oppositeTriangles" }.Any(name => oldMesh[name]?.GetValue<int>() > 0 || newMesh[name]?.GetValue<int>() > 0))
                Log($"    Invalid {Count("invalidTriangles")}, degenerate {Count("degenerateTriangles")}, repeated {Count("repeatedTriangles")}, opposite-facing pairs {Count("oppositeTriangles")}");
        }

        var unmatched = report["unmatchedPrimitives"]?.AsArray();
        if (unmatched is null) return;
        const int shown = 20;
        foreach (var row in unmatched.Take(shown))
        {
            if (row is null) continue;
            var where = $"level {row["lod"]}, glTF mesh {row["mesh"]}, primitive {row["primitive"]}";
            var material = row["material"]?.GetValue<string>() ?? "no material";
            var route = row["action"]?.GetValue<string>() switch
            {
                "otherDrawable" => "belongs to another entry and was skipped",
                "missingMaterialAtLevel" => $"material is absent at this level; assigned to geometry {row["targetGeometry"]}",
                _ => $"no original material name; assigned to geometry {row["targetGeometry"]}"
            };
            Log($"  {where} ({material}, {row["triangles"]} triangles): {route}");
        }
        if (unmatched.Count > shown)
            Log($"  {unmatched.Count - shown} more unmatched primitives in the backend report");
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
            Show(InfoBarSeverity.Informational, "Exported", glb + "\nEdit it in Blender, export it as a .glb under another name, and choose that one here.");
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
        if (!Vicerpf.LoaderInstalled)
        {
            // without it the game doesn't start with a rebuilt archive
            if (!await App.ConfirmAsync("Install the mod loader too?", "The game needs it to start with this mod.", "Install loader")) return;
            try { Vicerpf.InstallLoader(); Log("Mod loader installed."); }
            catch (Exception ex)
            {
                Log(ex.Message);
                Show(InfoBarSeverity.Error, "The mod loader could not be installed", ex.Message);
                return;
            }
        }
        Busy.IsActive = true;
        InstallButton.IsEnabled = false;
        Log("vicerpf mod install (rebuilding archives; big archives take a while)");
        var result = await Vicerpf.ModInstallAsync(ModFolder, Log);
        Busy.IsActive = false;
        InstallButton.IsEnabled = true;
        if (result.Ok) Show(InfoBarSeverity.Success, "Installed", $"Start the game under {App.Settings.Host}. The Mod Manager lists, orders and removes mods.");
        else if (result.StdErr.StartsWith(ModInstaller.WithoutScripts, StringComparison.Ordinal)) Show(InfoBarSeverity.Error, ModInstaller.Failed(result.StdErr), result.StdErr);
        else Show(InfoBarSeverity.Error, "Install failed", "Nothing was changed (installs are all or nothing). See the log.");
    }

    private void OpenFolder_Click(object sender, RoutedEventArgs e)
    {
        if (!IsValidName(ModName)) return;
        Directory.CreateDirectory(ModFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", ModFolder) { UseShellExecute = true });
    }
}
