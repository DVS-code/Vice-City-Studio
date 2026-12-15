using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace GTA6TechStudio.Views;

/// <summary>The mod the File Editor and the Menu Editor save into: its name, save, install.</summary>
public sealed partial class ModBar : UserControl
{
    /// <summary>Saves what is open on the page; throws with what is wrong.</summary>
    public Func<Task>? Save { get; set; }

    private bool _busy;
    private bool _unsaved;

    public ModBar()
    {
        InitializeComponent();
        Loaded += (_, _) => { EditMod.Changed += Refresh; Refresh(); };
        Unloaded += (_, _) => EditMod.Changed -= Refresh;
    }

    /// <summary>Whether something on the page isn't saved yet.</summary>
    public bool Unsaved
    {
        get => _unsaved;
        set { _unsaved = value; UpdateButtons(); }
    }

    private void Refresh()
    {
        NameBox.Text = EditMod.Name;
        UpdateButtons();
    }

    private void UpdateButtons()
    {
        SaveButton.IsEnabled = _unsaved && !_busy;
        InstallButton.IsEnabled = !_busy && (_unsaved || EditMod.HasContent);
    }

    private async void NameBox_LostFocus(object sender, RoutedEventArgs e) => await TakeNameAsync();

    private async void NameBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Enter) await TakeNameAsync();
    }

    private async void New_Click(object sender, RoutedEventArgs e)
    {
        if (!_busy && await OpenAsync(EditMod.FreeName())) Show(InfoBarSeverity.Success, "New, empty mod", "");
    }

    /// <summary>A new name takes along what the mod holds; the name of another mod opens that one.</summary>
    private async Task<bool> TakeNameAsync()
    {
        var name = ModInstaller.NameOf(NameBox.Text.Trim());
        var old = EditMod.Name;
        if (_busy) return false;
        if (name == old || !ModInstaller.IsValidName(name)) { NameBox.Text = old; return true; }
        // the same folder, for Windows
        if (EditMod.Exists(name) && !name.Equals(old, StringComparison.OrdinalIgnoreCase))
        {
            if (!await OpenAsync(name)) return false;
            Show(InfoBarSeverity.Informational, $"Opened \"{name}\"", "");
            return true;
        }
        try
        {
            if (name.Equals(old, StringComparison.OrdinalIgnoreCase)) EditMod.Name = name;
            else if (EditMod.CopyTo(name)) Show(InfoBarSeverity.Informational, $"Copied from \"{old}\"", "");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            NameBox.Text = old;
            Show(InfoBarSeverity.Error, "Not copied", ex.Message);
            return false;
        }
        NameBox.Text = EditMod.Name;
        return true;
    }

    private async Task<bool> OpenAsync(string name)
    {
        Busy("Opening…");
        try
        {
            await EditMod.OpenAsync(name);
            return true;
        }
        catch (Exception ex)
        {
            App.Log($"open mod {name}: {ex}");
            Show(InfoBarSeverity.Error, "Not opened", ex.Message);
            return false;
        }
        finally
        {
            NameBox.Text = EditMod.Name;
            Busy(null);
        }
    }

#if DEBUG
    public async Task<string> TestName(string name)
    {
        if (name == "+") New_Click(this, null!);
        else { NameBox.Text = name; await TakeNameAsync(); }
        await Task.Delay(3000);
        return $"{EditMod.Name}: {ResultBar.Title}; {string.Join(", ", EditMod.Files())}";
    }
#endif

    public void Show(InfoBarSeverity severity, string title, string message)
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private void Busy(string? text)
    {
        _busy = text != null;
        WorkBar.Visibility = WorkText.Visibility = _busy ? Visibility.Visible : Visibility.Collapsed;
        WorkText.Text = text ?? "";
        UpdateButtons();
    }

    private async void Save_Click(object sender, RoutedEventArgs e) => await SaveAsync();

    public async Task<bool> SaveAsync()
    {
        if (_busy || !await TakeNameAsync()) return false;
        ResultBar.IsOpen = false;
        Busy("Saving…");
        try
        {
            if (Save != null) await Save();
            if (EditMod.HasContent && await ModInstaller.PackageAsync(EditMod.Folder, EditMod.Name) is { } wrong)
            {
                Show(InfoBarSeverity.Error, "The game would not take this", Short(wrong));
                return false;
            }
            ModActions.Refresh(EditMod.Folder);
            EditMod.Raise();
            Show(InfoBarSeverity.Success, "Saved", "");
            return true;
        }
        catch (Exception ex)
        {
            App.Log($"save {EditMod.Name}: {ex}");
            Show(InfoBarSeverity.Error, "Not saved", ex.Message);
            return false;
        }
        finally
        {
            Busy(null);
        }
    }

    private async void Install_Click(object sender, RoutedEventArgs e)
    {
        if (!await SaveAsync()) return;
        if (!EditMod.HasContent) { Show(InfoBarSeverity.Informational, "Nothing is changed yet", ""); return; }
        ResultBar.IsOpen = false;
        Busy("Installing…");
        try
        {
            var wrong = await ModInstaller.InstallAsync(EditMod.Folder, line => DispatcherQueue.TryEnqueue(() => { if (_busy) WorkText.Text = line; }));
            if (wrong == null) Show(InfoBarSeverity.Success, "Installed", "Start the game to see it.");
            else Show(InfoBarSeverity.Error, "Not installed", Short(wrong));
        }
        catch (Exception ex)
        {
            Show(InfoBarSeverity.Error, "Not installed", ex.Message);
        }
        finally
        {
            Busy(null);
        }
    }

    /// <summary>The lines of a tool's output that say what is wrong.</summary>
    private static string Short(string said)
    {
        App.Log(said);
        var lines = said.Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0).ToList();
        var bad = lines.Where(l => l.Contains("error", StringComparison.OrdinalIgnoreCase) || l.Contains("problem", StringComparison.OrdinalIgnoreCase)).ToList();
        return string.Join("\n", (bad.Count > 0 ? bad : lines).Take(4));
    }
}
