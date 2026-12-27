using System.Diagnostics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

public sealed class PluginRow
{
    public Plugin Plugin { get; init; } = null!;
    public bool IsOn => Plugin.Enabled;
    public bool CanTurnOn => Plugin.Problem == null;
    public Visibility DescriptionShown => Plugin.Problem == null && Plugin.Description.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public Visibility ProblemShown => Plugin.Problem != null ? Visibility.Visible : Visibility.Collapsed;
    public Visibility OpenShown => Plugin.Enabled ? Visibility.Visible : Visibility.Collapsed;
}

/// <summary>The plugins on this PC: install, turn on and off, remove, start one of one's own.</summary>
public sealed partial class PluginsPage : Page
{
    private const string Warning = "A plugin is a program: it can do anything on this PC that you can. Only turn on plugins from people you trust.";

    public PluginsPage()
    {
        InitializeComponent();
        Loaded += (_, _) => { Plugins.Changed += Refresh; };
        Unloaded += (_, _) => Plugins.Changed -= Refresh;
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        Plugins.Reload();
        Refresh();
    }

    private void Refresh()
    {
        PluginList.ItemsSource = Plugins.All.Select(p => new PluginRow { Plugin = p }).ToList();
        EmptyPanel.Visibility = Plugins.All.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void Show(InfoBarSeverity severity, string title, string message = "")
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private static PluginRow Row(object sender) => (PluginRow)((FrameworkElement)sender).Tag;

    private async void Toggle_Toggled(object sender, RoutedEventArgs e)
    {
        if (sender is not ToggleSwitch { Tag: PluginRow row } toggle || toggle.IsOn == row.Plugin.Enabled) return;
        if (toggle.IsOn && !await App.ConfirmAsync($"Turn on {row.Plugin.Name}?", Warning, "Turn on"))
        {
            toggle.IsOn = false;
            return;
        }
        Plugins.Enable(row.Plugin, toggle.IsOn);
    }

    private void Open_Click(object sender, RoutedEventArgs e) => PluginPage.Open(Row(sender).Plugin.Id);

    private async void Install_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".zip");
        if (await picker.PickSingleFileAsync() is { } file) await InstallAsync(file.Path);
    }

    internal async Task InstallAsync(string zip)
    {
        ResultBar.IsOpen = false;
        try
        {
            if (await AskAndInstallAsync(zip) is { } plugin) Show(InfoBarSeverity.Success, $"{plugin.Name} is installed");
        }
        catch (Exception ex)
        {
            App.Log($"plugin install: {ex}");
            Show(InfoBarSeverity.Error, "Not installed", ex.Message);
        }
    }

    /// <summary>Unpacks a plugin's .zip, asks, and installs it. Null when the user says no.</summary>
    /// <param name="id">the id it has to have; null: any</param>
    internal static async Task<Plugin?> AskAndInstallAsync(string zip, string? id = null)
    {
        var plugin = await Task.Run(() => Plugins.Unpack(zip));
        bool done = false;
        try
        {
            if (id != null && plugin.Id != id) throw new ToolException($"It is another plugin than the library says: {plugin.Id}.");
            var old = Plugins.Installed(plugin.Id);
            var said = string.Join("\n", new[] { plugin.ByLine, plugin.Description, "", Warning }.SkipWhile(t => t.Length == 0));
            if (!await App.ConfirmAsync(old == null ? $"Install {plugin.Name}?" : $"Replace {old.Name} {old.Version} with {plugin.Name} {plugin.Version}?", said, old == null ? "Install" : "Replace")) return null;
            Plugins.FinishInstall(plugin);
            done = true;
            return plugin;
        }
        finally { if (!done) Plugins.CancelInstall(plugin); }
    }

    private void Library_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(LibraryPage), new LibraryPage.ShowPlugins());

    private async void New_Click(object sender, RoutedEventArgs e)
    {
        var box = new TextBox { Header = "Name", PlaceholderText = "My plugin", MaxLength = 60 };
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot, Title = "New plugin", Content = box, PrimaryButtonText = "Create", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary) Create(box.Text);
    }

    internal void Create(string name)
    {
        try
        {
            var plugin = Plugins.Create(name);
            Show(InfoBarSeverity.Success, $"{plugin.Name} is ready", "It is a working example to change. Its folder is in the ⋯ menu.");
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Not created", ex.Message);
        }
    }

    private async void Remove_Click(object sender, RoutedEventArgs e) => await RemoveAsync(Row(sender).Plugin);

    internal async Task RemoveAsync(Plugin plugin)
    {
        if (!await App.ConfirmAsync($"Remove {plugin.Name}?", "Its folder goes to the recycle bin. Mods made with it stay.", "Remove")) return;
        try
        {
            await Plugins.RemoveAsync(plugin);
            Show(InfoBarSeverity.Success, $"{plugin.Name} is removed");
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Not removed", ex.Message);
        }
    }

    private static void OpenFolder(string folder)
    {
        Directory.CreateDirectory(folder);
        Process.Start(new ProcessStartInfo("explorer.exe", $"\"{folder}\"") { UseShellExecute = true });
    }

    private void ItsFolder_Click(object sender, RoutedEventArgs e) => OpenFolder(Row(sender).Plugin.Folder);

    private void Folder_Click(object sender, RoutedEventArgs e) => OpenFolder(Plugins.Folder);

    private void Refresh_Click(object sender, RoutedEventArgs e) => Plugins.Reload();
}
