using System.Diagnostics;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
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
        Hero.Foreground = new SolidColorBrush(Accent.Over(((SolidColorBrush)HeroBack.Background).Color));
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
        if (sender is FrameworkElement { Tag: "Wheels" }) ShellPage.Current.OpenWheels();
        else if (sender is FrameworkElement { Tag: string tag }) ShellPage.Current.Navigate(ShellPage.Pages[tag]);
    }

    private void Setup_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(SetupPage));

    private void WorkFolder_Click(object sender, RoutedEventArgs e)
    {
        Directory.CreateDirectory(App.Settings.WorkFolder);
        Process.Start(new ProcessStartInfo("explorer.exe", App.Settings.WorkFolder) { UseShellExecute = true });
    }

    private void Discord_Click(object sender, RoutedEventArgs e) => Updates.Open(Updates.DiscordPage);

    private async void Update_Click(object sender, RoutedEventArgs e) => await UpdateDialog.CheckAsync(XamlRoot);

    private void Docs_Click(object sender, RoutedEventArgs e) => ShellPage.Current.Navigate(typeof(DocsPage));
}
