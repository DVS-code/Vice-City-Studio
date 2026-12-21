using GTA6TechStudio.Views;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;

namespace GTA6TechStudio;

public sealed partial class MainWindow : Window
{
    public MainWindow()
    {
        InitializeComponent();
        Title = "Vice City Studio";
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);

        var icon = Path.Combine(AppContext.BaseDirectory, "Assets", "app.ico");
        if (File.Exists(icon)) AppWindow.SetIcon(icon);
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1600, 980));
        if (AppWindow.Presenter is OverlappedPresenter presenter) presenter.Maximize();

        RootFrame.Navigate(typeof(ShellPage));
    }
}
