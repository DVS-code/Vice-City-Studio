using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace GTA6TechStudio.Views;

/// <summary>The mod the File Editor and the Menu Editor save into: its name, save, install.</summary>
public sealed partial class ModBar : UserControl
{
    /// <summary>What is wrong with what the page saved last, though it was saved.</summary>
    public string? Note { get; set; }

    /// <summary>Saves what is open on the page; throws with what is wrong.</summary>
    private Func<Task>? Save { get; set; }

    internal void Bind(Page owner, Func<Task> save, Func<Task> reload)
    {
        Save = save;
        EditMod.Open[owner.GetType()] = () => Unsaved ? $"{EditMod.Name}: {PageName(owner)}" : null;
        EditMod.Register(owner.GetType(), async () =>
        {
            if (!Unsaved) return false;
            await save();
            return true;
        }, reload);
    }

    /// <summary>LiveryEditorPage as "Livery Editor".</summary>
    private static string PageName(Page page) => string.Concat(page.GetType().Name.Replace("Page", "").Select((c, i) => i > 0 && char.IsUpper(c) ? $" {c}" : $"{c}"));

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
        // what was said of another mod
        if (_about != EditMod.Name) ResultBar.IsOpen = false;
        UpdateButtons();
    }

    private void UpdateButtons()
    {
        SaveButton.IsEnabled = _unsaved && !_busy;
        InstallButton.IsEnabled = !_busy && (_unsaved || EditMod.HasContent || EditMod.Open.GetValueOrDefault(typeof(PartsPage))?.Invoke() != null);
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
        if (_busy || EditMod.Busy) { NameBox.Text = old; return false; }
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
            else if (await CopyAsync(name)) Show(InfoBarSeverity.Informational, $"Copied from \"{old}\"", "");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ToolException)
        {
            NameBox.Text = old;
            Show(InfoBarSeverity.Error, "Not copied", ex.Message);
            return false;
        }
        NameBox.Text = EditMod.Name;
        return true;
    }

    private async Task<bool> CopyAsync(string name)
    {
        Busy("Copying…");
        try { return await EditMod.CopyToAsync(name); }
        finally { Busy(null); }
    }

    /// <summary>Makes another saved mod the one edited, as typing its name does.</summary>
    internal async Task<bool> SwitchToAsync(string name)
    {
        if (name.Equals(EditMod.Name, StringComparison.OrdinalIgnoreCase)) return true;
        // another page may still be saving the mod that is open
        for (int i = 0; i < 1200 && (_busy || EditMod.Busy); i++) await Task.Delay(100);
        if (_busy || EditMod.Busy || !await OpenAsync(name)) return false;
        Show(InfoBarSeverity.Informational, $"Opened \"{name}\"", "");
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
    public async Task<string> TestInstall()
    {
        await InstallAsync();
        return $"{EditMod.Name}: {ResultBar.Severity}: {ResultBar.Title} {ResultBar.Message}";
    }

    public async Task<string> TestName(string name)
    {
        if (name == "+") New_Click(this, null!);
        else { NameBox.Text = name; await TakeNameAsync(); }
        await Task.Delay(3000);
        return $"{EditMod.Name}: {ResultBar.Title}; {string.Join(", ", EditMod.Files())}";
    }
#endif

    /// <summary>The mod that was open when the bar said what it says.</summary>
    private string? _about;

    /// <summary>Takes away what was said last.</summary>
    public void Quiet() => ResultBar.IsOpen = false;

    public void Show(InfoBarSeverity severity, string title, string message)
    {
        _about = EditMod.Name;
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

    public async Task<bool> SaveAsync(bool allEditors = false)
    {
        if (_busy || (IsLoaded && !await TakeNameAsync())) return false;
        ResultBar.IsOpen = false;
        Busy("Saving…");
        EditMod.Said = line => { EditMod.Leave($"Saving… {line}"); DispatcherQueue.TryEnqueue(() => { if (_busy) WorkText.Text = $"Saving… {line}"; }); };
        try
        {
            string? wrong = null;
            await EditMod.RunAsync(async () =>
            {
                if (allEditors) await EditMod.SaveEditorsAsync();
                else if (Save != null) await Save();
                if (EditMod.HasContent) wrong = await ModInstaller.PackageAsync(EditMod.Folder, EditMod.Name);
            });
            if (wrong != null)
            {
                Show(InfoBarSeverity.Error, "The game would not take this", Short(wrong));
                return false;
            }
            ModActions.Refresh(EditMod.Folder);
            EditMod.Raise();
            if (Note is { } note) Show(InfoBarSeverity.Warning, "Saved, with a mistake", note);
            else Show(InfoBarSeverity.Success, "Saved", "");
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
            EditMod.Said = null;
            Busy(null);
        }
    }

    private async void Install_Click(object sender, RoutedEventArgs e) => await InstallAsync();

    internal async Task InstallAsync()
    {
        if (_busy || IsLoaded && !await TakeNameAsync()) return;
        // a car that is only in the Part Editor yet goes into the game as well
        string? car = null;
        if (EditMod.SaveCar is { } saveCar)
        {
            ResultBar.IsOpen = false;
            Busy("Saving the car…");
            string? wrong;
            try { (car, wrong) = await saveCar(line => DispatcherQueue.TryEnqueue(() => { if (_busy) WorkText.Text = line; })); }
            catch (Exception ex)
            {
                App.Log($"save the car: {ex}");
                wrong = ex.Message;
            }
            finally { Busy(null); }
            if (wrong != null) { Show(InfoBarSeverity.Error, "The car in the Part Editor was not saved", Short(wrong)); return; }
        }
        if (!await SaveAsync(allEditors: true)) return;
        var folders = new List<string>();
        if (EditMod.HasContent) folders.Add(EditMod.Folder);
        if (car != null && !CarWheels.SameFolder(car, EditMod.Folder)) folders.Add(car);
        if (folders.Count == 0) { Show(InfoBarSeverity.Informational, "Nothing is changed yet", ""); return; }
        ResultBar.IsOpen = false;
        Busy("Installing…");
        try
        {
            string? wrong = null;
            await EditMod.RunAsync(async () =>
            {
                foreach (var folder in folders)
                    wrong ??= await ModInstaller.InstallAsync(folder, line => { EditMod.Leave(line); DispatcherQueue.TryEnqueue(() => { if (_busy) WorkText.Text = line; }); });
            });
            if (wrong == null && Note is { } note) Show(InfoBarSeverity.Warning, "Installed, with a mistake", note);
            else if (wrong == null) Show(InfoBarSeverity.Success, folders.Count > 1 ? $"Installed {string.Join(" and ", folders.Select(Path.GetFileName))}" : "Installed", "Start the game to see it.");
            else Show(InfoBarSeverity.Error, ModInstaller.Failed(wrong), Short(wrong));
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
