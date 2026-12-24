using System.Diagnostics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

public sealed partial class ConverterPage : Page
{
    private static string? _targetName;
    private static string? _targetGlb;
    private ConversionResult? _result;
    /// <summary>What was converted, and who it was made for.</summary>
    private (string Title, string Person) _made;

    public ConverterPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Enabled;
    }

    /// <summary>Set by the Character Browser: the character to replace and its assembled GLB.</summary>
    public static void SetTarget(string name, string glb)
    {
        _targetName = name;
        _targetGlb = glb;
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        var s = App.Settings;
        GameText.Text = s.GameFolderValid ? $"{s.GameFolder}  ·  {s.Host}" : "Choose your game folder in Game Setup.";
        if (_targetGlb != null)
        {
            TargetBox.Text = _targetName;
            TargetStatus.Text = $"Skeleton loaded from {_targetName}.";
        }
        if (string.IsNullOrWhiteSpace(OutBox.Text))
            OutBox.Text = Path.Combine(s.ProjectsFolder, "converted");
        Inputs_Changed(this, null!);
    }

    private void Target_TextChanged(object sender, TextChangedEventArgs e)
    {
        if (TargetBox.Text.Trim() != _targetName)
        {
            _targetGlb = null;
            TargetStatus.Text = "";
        }
        Inputs_Changed(sender, null!);
    }

    private void Inputs_Changed(object sender, RoutedEventArgs e)
    {
        ConvertButton.IsEnabled = !Busy.IsActive && File.Exists(SourceBox.Text.Trim().Trim('"')) && !string.IsNullOrWhiteSpace(OutBox.Text) && !string.IsNullOrWhiteSpace(TargetBox.Text);
    }

    private async void LoadTarget_Click(object sender, RoutedEventArgs e)
    {
        if (Busy.IsActive) return;
        SetBusy(true);
        try { await LoadTargetAsync(); }
        catch (Exception ex) { TargetStatus.Text = ex.Message; }
        finally { SetBusy(false); }
    }

    /// <summary>The character in the box and its model, read from the game unless it is the one already here.</summary>
    private async Task<(string Name, string Glb)> LoadTargetAsync()
    {
        var name = TargetBox.Text.Trim();
        if (name == _targetName && _targetGlb is { } have && File.Exists(have)) return (name, have);
        if (!App.Settings.GameFolderValid) throw new InvalidOperationException("Choose your game folder in Game Setup.");
        if (name.Length == 0) throw new InvalidOperationException("Choose who to replace.");
        TargetStatus.Text = $"Assembling {name}…";
        try
        {
            var glb = await Backend.CharacterGlbAsync(name, null, 0, hair: false);
            // another name can have been typed meanwhile
            if (TargetBox.Text.Trim() == name)
            {
                (_targetName, _targetGlb) = (name, glb);
                TargetStatus.Text = $"Skeleton loaded from {name}.";
            }
            return (name, glb);
        }
        catch
        {
            TargetStatus.Text = "";
            throw;
        }
    }

    private void SetBusy(bool on)
    {
        Busy.IsActive = on;
        LoadButton.IsEnabled = !on;
        Inputs_Changed(this, null!);
    }

    private void BrowseCharacters_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(CharactersPage));

    private async void BrowseSource_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".glb");
        picker.FileTypeFilter.Add(".gltf");
        picker.FileTypeFilter.Add(".zip");
        var file = await picker.PickSingleFileAsync();
        if (file != null) SourceBox.Text = file.Path;
    }

    private void PreviewSource_Click(object sender, RoutedEventArgs e)
    {
        var path = SourceBox.Text.Trim().Trim('"');
        if (File.Exists(path)) ViewportPage.Open(path, Path.GetFileName(path));
    }

    private async void BrowseBoneMap_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".json");
        var file = await picker.PickSingleFileAsync();
        if (file != null) BoneMapBox.Text = file.Path;
    }

    private void ClearBoneMap_Click(object sender, RoutedEventArgs e) => BoneMapBox.Text = "";

    private async void BrowseOut_Click(object sender, RoutedEventArgs e)
    {
        var folder = await SetupPage.PickFolderAsync();
        if (folder != null) OutBox.Text = folder;
    }

    private void Show(InfoBarSeverity severity, string title, string message)
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private async void Convert_Click(object sender, RoutedEventArgs e) => await ConvertAsync();

    private async Task ConvertAsync()
    {
        var source = SourceBox.Text.Trim().Trim('"');
        var outFolder = OutBox.Text.Trim().Trim('"');
        var mapPath = BoneMapBox.Text.Trim().Trim('"');
        SetBusy(true);
        ResultBar.IsOpen = false;
        try
        {
            var map = string.IsNullOrWhiteSpace(mapPath) ? null : CharacterConverter.LoadBoneMap(mapPath);
            var target = await LoadTargetAsync();
            _result = await Task.Run(() => CharacterConverter.Convert(source, target.Glb, outFolder, $"{Path.GetFileNameWithoutExtension(source)}_{target.Name}", map));
            _made = (Path.GetFileNameWithoutExtension(source), target.Name);
            MappingList.ItemsSource = _result.Mappings;
            MappingExpander.Visibility = Visibility.Visible;
            int folded = _result.Mappings.Count(m => m.Rule != "named");
            var notes = _result.Warnings.Count > 0 ? "\n" + string.Join("\n", _result.Warnings) : "";
            Show(InfoBarSeverity.Success, "Converted",
                $"{Path.GetFileName(_result.OutputGlb)}: {_result.Vertices:N0} vertices, {_result.Triangles:N0} triangles, scale {_result.Scale:0.###}, " +
                $"{_result.Mappings.Count - folded} joints on GTA VI bones, {folded} folded into a parent.{notes}");
            WearButton.IsEnabled = PoseButton.IsEnabled = OpenOutButton.IsEnabled = true;
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Could not convert", ex.Message);
            OpenOutButton.IsEnabled = Directory.Exists(outFolder);
        }
        finally
        {
            SetBusy(false);
        }
    }

    private async void Wear_Click(object sender, RoutedEventArgs e) => await WearAsync();

    /// <summary>Into the Outfit Editor, worn by who it was made for.</summary>
    private async Task WearAsync()
    {
        if (_result is not { } result || Busy.IsActive) return;
        SetBusy(true);
        try
        {
            if (!(await Outfits.PeopleAsync(null)).Any(p => p.Name.Equals(_made.Person, StringComparison.OrdinalIgnoreCase)))
            {
                Show(InfoBarSeverity.Warning, "Not put on", $"{_made.Person} has no outfits to change in the game.");
                return;
            }
            OutfitsPage.WearNext(result.OutputGlb, _made.Title, _made.Person);
            ShellPage.Current.Navigate(typeof(OutfitsPage));
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Not put on", ex.Message);
        }
        finally
        {
            SetBusy(false);
        }
    }

    private void Pose_Click(object sender, RoutedEventArgs e)
    {
        // alone: it stands exactly where the character it replaces does
        if (_result != null) ViewportPage.Open(_result.OutputGlb, Path.GetFileName(_result.OutputGlb));
    }

    private void OpenOut_Click(object sender, RoutedEventArgs e)
    {
        var folder = OutBox.Text.Trim().Trim('"');
        if (Directory.Exists(folder)) Process.Start(new ProcessStartInfo("explorer.exe", folder) { UseShellExecute = true });
    }

#if DEBUG
    /// <summary>converter|TARGET|FILE|OUT[|MAP] converts, converter|pose shows the result.</summary>
    internal async Task<string> TestAsync(string[] a)
    {
        if (a[1] == "wear")
        {
            if (!WearButton.IsEnabled) return "Put on an outfit is off";
            await WearAsync();
            return $"{ResultBar.Title}: {ResultBar.Message}";
        }
        if (a[1] == "pose")
        {
            Pose_Click(this, null!);
            await Task.Delay(6000);
            return "ok";
        }
        (TargetBox.Text, SourceBox.Text, OutBox.Text, BoneMapBox.Text) = (a[1], a[2], a[3], a.Length > 4 ? a[4] : "");
        await Task.Delay(200);
        if (!ConvertButton.IsEnabled) return "Convert is off";
        await ConvertAsync();
        return $"{TargetStatus.Text} {ResultBar.Title}: {ResultBar.Message}; convert {ConvertButton.IsEnabled}, pose {PoseButton.IsEnabled}";
    }
#endif
}
