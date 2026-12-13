using System.Net.Http;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>Looks for a new version, and downloads and installs it.</summary>
public sealed class UpdateDialog : ContentDialog
{
    private readonly TextBlock _text = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock _notes = new() { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true, FontSize = 13, Opacity = 0.85 };
    private readonly ScrollViewer _scroll;
    private readonly ProgressBar _bar = new() { IsIndeterminate = true, Maximum = 1 };
    private readonly CancellationTokenSource _stop = new();
    private Release? _new;
    private bool _page;

    public UpdateDialog(XamlRoot root)
    {
        XamlRoot = root;
        Title = "Check for updates";
        CloseButtonText = "Cancel";
        _text.Text = "Looking for a newer version…";
        _scroll = new ScrollViewer { Content = _notes, MaxHeight = 300, Visibility = Visibility.Collapsed };
        Content = new StackPanel { Spacing = 12, MinWidth = 420, Children = { _text, _bar, _scroll } };
        Opened += async (_, _) => await LookAsync();
        Closed += (_, _) => _stop.Cancel();
        PrimaryButtonClick += async (_, e) =>
        {
            if (_page) { Updates.Open(Updates.ReleasesPage); return; }
            e.Cancel = true;
            await InstallAsync();
        };
    }

    public static async Task CheckAsync(XamlRoot root)
    {
        try { await new UpdateDialog(root).ShowAsync(); }
        catch (System.Runtime.InteropServices.COMException) { }   // another dialog is open
    }

    private async Task LookAsync()
    {
        try
        {
            var r = await Updates.LatestAsync(_stop.Token);
            if (r.Version <= Updates.Current)
            {
                Tell("You have the newest version", $"Version {Updates.Current}.");
                return;
            }
            _new = r;
            Tell($"Version {r.Version} is out", $"You have {Updates.Current}. The download is {r.Size / 1048576} MB; the app closes to install it.");
            _notes.Text = Plain(r.Notes);
            _scroll.Visibility = _notes.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            PrimaryButtonText = "Download and install";
            DefaultButton = ContentDialogButton.Primary;
            CloseButtonText = "Not now";
        }
        catch (Exception ex) { Failed("Can't look for updates", ex); }
    }

    private async Task InstallAsync()
    {
        IsPrimaryButtonEnabled = false;
        CloseButtonText = "Cancel";
        _scroll.Visibility = Visibility.Collapsed;
        _bar.Visibility = Visibility.Visible;
        _bar.IsIndeterminate = false;
        _bar.Value = 0;
        _text.Text = "Downloading…";
        try
        {
            var setup = await Updates.DownloadAsync(_new!, new Progress<double>(p => { _bar.Value = p; _text.Text = $"Downloading… {p:P0}"; }), _stop.Token);
            Updates.Start(setup);
            App.MainWindow.Close();
        }
        catch (Exception ex) { Failed("Can't install the update", ex); }
    }

#if DEBUG
    public Task TestInstall() => _new == null ? Task.CompletedTask : InstallAsync();
#endif

    private void Tell(string title, string text)
    {
        Title = title;
        _text.Text = text;
        _bar.Visibility = Visibility.Collapsed;
        CloseButtonText = "Close";
    }

    private void Failed(string title, Exception ex)
    {
        if (_stop.IsCancellationRequested) return;
        App.Log($"update: {ex}");
        _scroll.Visibility = Visibility.Collapsed;
        Tell(title, ex is HttpRequestException or OperationCanceledException or TimeoutException ? "GitHub can't be reached. Check your connection and try again." : ex.Message);
        _page = true;
        IsPrimaryButtonEnabled = true;
        PrimaryButtonText = "Open the download page";
    }

    /// <summary>A release's notes without their markdown.</summary>
    private static string Plain(string notes)
    {
        var lines = notes.ReplaceLineEndings("\n").Split('\n')
            .Select(l => System.Text.RegularExpressions.Regex.Replace(l.TrimStart('#', ' '), @"\[([^\]]+)\]\([^)]+\)|\*\*|`", "$1"))
            .Select(l => l.StartsWith("- ") || l.StartsWith("* ") ? "• " + l[2..] : l);
        return System.Text.RegularExpressions.Regex.Replace(string.Join("\n", lines), "\n{3,}", "\n\n").Trim();
    }
}
