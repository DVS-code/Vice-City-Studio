using System.Runtime.InteropServices;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio;

public partial class App : Application
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBox(IntPtr hWnd, string text, string caption, int options);

    public static MainWindow MainWindow { get; private set; } = null!;
    public static IntPtr MainWindowHandle => WinRT.Interop.WindowNative.GetWindowHandle(MainWindow);
    public static AppSettings Settings { get; private set; } = new();

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) =>
        {
            Log($"UI error: {e.Exception}");
#if DEBUG
            if (Environment.GetEnvironmentVariable("VCS_TEST") is { Length: > 0 } test)
            {
                File.AppendAllText(test + ".log", $"FAILED UI: {e.Exception}\n");
                e.Handled = true;
                return;
            }
#endif
            MessageBox(IntPtr.Zero, $"{e.Message}\n\n{e.Exception?.StackTrace}", "Vice City Studio: UI error", 0x10);
            e.Handled = true;
            if (MainWindow == null) Environment.Exit(1);   // without a window nobody could close it
        };
        // where Windows' "unexpected" error comes from, should it come through our code: it says nothing by itself
        int unexpected = 0;
        AppDomain.CurrentDomain.FirstChanceException += (_, e) =>
        {
            if (e.Exception is System.Runtime.InteropServices.COMException { HResult: unchecked((int)0x8000FFFF) } && Interlocked.Increment(ref unexpected) <= 20)
                Log($"Windows' unexpected error: {e.Exception.Message}\n{Environment.StackTrace}");
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            var ex = e.ExceptionObject as Exception;
            Log($"error: {ex}");
            MessageBox(IntPtr.Zero, $"{ex?.Message}\n\n{ex?.StackTrace}", "Vice City Studio: error", 0x10);
        };
    }

    /// <summary>Path of the diagnostic log, beside settings.json.</summary>
    public static string LogPath => Path.Combine(AppSettings.DataFolder, "app.log");

    /// <summary>Appends a time-stamped line to the diagnostic log; never throws.</summary>
    public static void Log(string message)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(LogPath)!);
            File.AppendAllText(LogPath, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {message}{Environment.NewLine}");
        }
        catch { }
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        Settings = AppSettings.Load();
        Accent.Apply();
        Services.Vicerpf.BringNames();
        Services.Vicerpf.RefreshLoader();
        if (string.IsNullOrEmpty(Settings.GameFolder))
        {
            var found = GameDetection.FindInstall();
            if (found != null)
            {
                Settings.GameFolder = found;
                Settings.Save();
            }
        }
        MainWindow = new MainWindow();
        MainWindow.Closed += (_, _) =>
        {
            SaveTool.Stop();
            PluginRun.StopAll();
            Services.GameIndex.Stop();
        };
        MainWindow.Activate();
        // after the first frame: reading the game ahead never holds up the window
#if DEBUG
        // a test that times the editors without it
        if (Environment.GetEnvironmentVariable("VCS_NO_INDEX") is not { Length: > 0 })
#endif
        MainWindow.DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, Services.GameIndex.Start);
    }

    public static async Task ShowMessageAsync(string title, string message)
    {
#if DEBUG
        if (Environment.GetEnvironmentVariable("VCS_TEST") is { Length: > 0 })
        {
            Log($"dialog: {title}: {message}");   // nobody is there to close it
            return;
        }
#endif
        if (MainWindow?.Content?.XamlRoot == null) return;
        var dialog = new ContentDialog
        {
            XamlRoot = MainWindow.Content.XamlRoot,
            Title = title,
            Content = new ScrollViewer
            {
                MaxHeight = 420,
                Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true }
            },
            CloseButtonText = "OK"
        };
        try { await dialog.ShowAsync(); } catch { }
    }

    public static async Task<bool> ConfirmAsync(string title, string message, string primary, bool careful = false)
    {
#if DEBUG
        if (Environment.GetEnvironmentVariable("VCS_TEST") is { Length: > 0 })
        {
            Log($"dialog: {title}: {message}");   // nobody is there to close it
            return true;
        }
#endif
        if (MainWindow?.Content?.XamlRoot == null) return false;
        var dialog = new ContentDialog
        {
            XamlRoot = MainWindow.Content.XamlRoot,
            Title = title,
            Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = primary,
            CloseButtonText = "Cancel",
            DefaultButton = careful ? ContentDialogButton.Close : ContentDialogButton.Primary
        };
        try { return await dialog.ShowAsync() == ContentDialogResult.Primary; } catch { return false; }
    }
}
