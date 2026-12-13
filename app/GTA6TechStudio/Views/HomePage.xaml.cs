using System.Diagnostics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

public sealed partial class HomePage : Page
{
    public HomePage()
    {
        InitializeComponent();
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        var s = App.Settings;
        if (s.GameFolderValid)
        {
            StatusIcon.Glyph = "";
            var loader = Vicerpf.LoaderInstalled ? "mod loader installed" : "mod loader not installed";
            StatusText.Text = $"{s.GameFolder} · {s.Host} · {loader}";
        }
        else
        {
            StatusIcon.Glyph = "";
            StatusText.Text = "No game folder set";
        }
    }

    private void Tile_Click(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string tag }) ShellPage.Current.Navigate(ShellPage.Pages[tag]);
    }

    private void Setup_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(SetupPage));

    private void WorkFolder_Click(object sender, RoutedEventArgs e)
    {
        Directory.CreateDirectory(App.Settings.WorkFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", App.Settings.WorkFolder) { UseShellExecute = true });
    }

    private void Docs_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(DocsPage));
}
