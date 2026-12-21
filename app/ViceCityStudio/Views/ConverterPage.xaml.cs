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
        if (_targetName != null && TargetBox.Text != _targetName)
        {
            TargetBox.Text = _targetName;
            TargetStatus.Text = _targetGlb != null ? $"Skeleton loaded from {_targetName}." : "";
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
            TargetStatus.Text = string.IsNullOrWhiteSpace(TargetBox.Text) ? "" : "Press Load skeleton";
        }
        Inputs_Changed(sender, null!);
    }

    private void Inputs_Changed(object sender, RoutedEventArgs e)
    {
        ConvertButton.IsEnabled = File.Exists(SourceBox.Text.Trim().Trim('"')) && !string.IsNullOrWhiteSpace(OutBox.Text);
    }

    private async void LoadTarget_Click(object sender, RoutedEventArgs e)
    {
        var name = TargetBox.Text.Trim();
        if (name.Length == 0 || !App.Settings.GameFolderValid) return;
        Busy.IsActive = true;
        TargetStatus.Text = $"Assembling {name}…";
        try
        {
            _targetGlb = await Backend.CharacterGlbAsync(name, null, 0, hair: false);
            _targetName = name;
            TargetStatus.Text = $"Skeleton loaded from {name}.";
        }
        catch (Exception ex)
        {
            TargetStatus.Text = ex.Message;
        }
        finally
        {
            Busy.IsActive = false;
        }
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

    private async void Convert_Click(object sender, RoutedEventArgs e)
    {
        var source = SourceBox.Text.Trim().Trim('"');
        var outFolder = OutBox.Text.Trim().Trim('"');
        var mapPath = BoneMapBox.Text.Trim().Trim('"');
        var name = Path.GetFileNameWithoutExtension(source);
        if (_targetName != null) name += "_" + _targetName;
        var target = _targetGlb;

        ConvertButton.IsEnabled = false;
        Busy.IsActive = true;
        ResultBar.IsOpen = false;
        try
        {
            var map = string.IsNullOrWhiteSpace(mapPath) ? null : CharacterConverter.LoadBoneMap(mapPath);
            _result = await Task.Run(() => CharacterConverter.Convert(source, target, outFolder, name, map));
            MappingList.ItemsSource = _result.Mappings;
            MappingExpander.Visibility = Visibility.Visible;
            int folded = _result.Mappings.Count(m => m.Rule != "named");
            var notes = _result.Warnings.Count > 0 ? "\n" + string.Join("\n", _result.Warnings) : "";
            Show(InfoBarSeverity.Success, "Converted",
                $"{Path.GetFileName(_result.OutputGlb)}: {_result.Vertices:N0} vertices, {_result.Triangles:N0} triangles, scale {_result.Scale:0.###}, " +
                $"{_result.Mappings.Count - folded} joints on GTA VI bones, {folded} folded into a parent.{notes}");
            PoseButton.IsEnabled = OpenOutButton.IsEnabled = true;
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Could not convert", ex.Message);
            OpenOutButton.IsEnabled = Directory.Exists(outFolder);
        }
        finally
        {
            Busy.IsActive = false;
            ConvertButton.IsEnabled = true;
        }
    }

    private void Pose_Click(object sender, RoutedEventArgs e)
    {
        if (_result == null) return;
        // The converted model beside the character it replaces, both at rest.
        if (_targetGlb != null && _targetName != null) ViewportPage.Queue(_targetGlb, _targetName + " (game)");
        ViewportPage.Open(_result.OutputGlb, Path.GetFileName(_result.OutputGlb));
    }

    private void OpenOut_Click(object sender, RoutedEventArgs e)
    {
        var folder = OutBox.Text.Trim().Trim('"');
        if (Directory.Exists(folder)) Process.Start(new ProcessStartInfo("explorer.exe", folder) { UseShellExecute = true });
    }

}
