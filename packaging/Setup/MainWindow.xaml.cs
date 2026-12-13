using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Interop;

namespace ViceCityStudio.Setup;

public partial class MainWindow : Window
{
    private enum Stage { Ask, Work, Done }
    private Stage _stage;
    private readonly bool _install = Installer.HasPayload;
    private string _folder;

    private readonly bool _update;

    public MainWindow(string folder, bool update)
    {
        (_folder, _update) = (folder, update);
        InitializeComponent();
        FolderBox.Text = folder;
        if (update) Loaded += (_, _) => Go_Click(this, new RoutedEventArgs());
        if (_install) return;
        Title = "Remove Vice City Studio";
        AskPane.Visibility = Visibility.Collapsed;
        RemoveText.Visibility = Visibility.Visible;
        GoButton.Content = "Remove";
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        int dark = 1;
        DwmSetWindowAttribute(new WindowInteropHelper(this).Handle, 20, ref dark, 4);
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

    private void FolderBox_TextChanged(object sender, System.Windows.Controls.TextChangedEventArgs e) => ProblemText.Text = "";

    private void Browse_Click(object sender, RoutedEventArgs e)
    {
        // the file dialog doubles as a folder dialog: .NET Framework has no modern one of its own
        var dialog = new Microsoft.Win32.SaveFileDialog { Title = "Choose where to install", FileName = Installer.AppName, Filter = "Folder|*.", CheckPathExists = true, OverwritePrompt = false };
        if (dialog.ShowDialog(this) == true) FolderBox.Text = dialog.FileName.TrimEnd('.');
    }

    private async void Go_Click(object sender, RoutedEventArgs e)
    {
        if (_stage == Stage.Done)
        {
            if (_install) Installer.Start(_folder);
            Close();
            return;
        }
        if (_install)
        {
            _folder = FolderBox.Text.Trim();
            if (!_update && Installer.Problem(_folder) is { } problem) { ProblemText.Text = problem; return; }
        }
        _stage = Stage.Work;
        ProblemText.Text = "";
        AskPane.Visibility = RemoveText.Visibility = Visibility.Collapsed;
        WorkPane.Visibility = Visibility.Visible;
        WorkText.Text = _update ? "Updating…" : _install ? "Installing…" : "Removing…";
        GoButton.IsEnabled = CancelButton.IsEnabled = false;
        bool desktop = !_update && DesktopBox.IsChecked == true;
        void Say(double part, string what) => Dispatcher.BeginInvoke(new Action(() => { Bar.Value = part; FileText.Text = what; }));
        try
        {
            await Task.Run(() =>
            {
                if (_update) Installer.WaitForExit(_folder);
                if (_install) Installer.Install(_folder, desktop, Say);
                else Installer.Uninstall(_folder, Say);
            });
            _stage = Stage.Done;
            if (_update)
            {
                Installer.Start(_folder);
                Close();
                return;
            }
            WorkText.Text = _install ? "Installed" : "Removed";
            Bar.Visibility = FileText.Visibility = Visibility.Collapsed;
            GoButton.Content = _install ? "Open Vice City Studio" : "Close";
            CancelButton.Content = "Close";
            if (!_install) CancelButton.Visibility = Visibility.Collapsed;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException or InvalidDataException)
        {
            _stage = Stage.Ask;
            WorkPane.Visibility = Visibility.Collapsed;
            (_install ? (UIElement)AskPane : RemoveText).Visibility = Visibility.Visible;
            ProblemText.Text = ex.Message;
        }
        GoButton.IsEnabled = CancelButton.IsEnabled = true;
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();

    protected override void OnClosing(CancelEventArgs e)
    {
        if (_stage == Stage.Work) e.Cancel = true;
        base.OnClosing(e);
    }
}
