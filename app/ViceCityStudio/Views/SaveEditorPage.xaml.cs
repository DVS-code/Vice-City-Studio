using System.Text.Json.Nodes;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using static GTA6TechStudio.Views.SaveUi;

namespace GTA6TechStudio.Views;

/// <summary>
/// Edits GTA VI saves: the PC port's (Darner), a PlayStation 5's and an Xbox's. This part holds the frame: the steps,
/// the open save, jobs and messages. The steps are in SaveEditorPage.Steps.cs, the edit tabs in SaveEditorPage.Edit.cs
/// and the All data tab in SaveEditorPage.Data.cs. All reading and writing of saves is done by <see cref="SaveTool"/>.
/// </summary>
public sealed partial class SaveEditorPage : Page
{
    private JsonNode? _app;      // /api/app: accounts, libraries, the open save's origin
    private JsonNode? _info;     // /api/state: the open save, null when none
    private readonly Dictionary<string, string> _names = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<string, (string Text, TextBlock? Box)> _logs = new();

    private string _step = "connect", _tab = "summary";
    private int _tabRequest;
    private bool _syncing, _starting;
    // A folder opened through "Open any save" is not the PC port's fixed Darner folder.
    // Keep it with the open save so step 4 cannot silently write to another installation.
    private string? _pickedPcFolder;

    private readonly DispatcherTimer _toastTimer = new();

    public SaveEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _toastTimer.Tick += (_, _) => { _toastTimer.Stop(); Toast.IsOpen = false; };
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (!SaveTool.Running) await StartAsync();
        else if (_job == null && _app != null) await Try(RefreshAsync);   // the game may have saved meanwhile
    }

    private async Task StartAsync()
    {
        if (_starting) return;
        _starting = true;
        _pickedPcFolder = null;
        _app = _info = null;
        _job = null;
        JobBar.Visibility = Visibility.Collapsed;
        StepBody.Children.Clear();
        StepBody.Children.Add(Row(false, new ProgressRing { Width = 24, Height = 24 }, Text("Starting the save engine…")));
        EditView.Visibility = Visibility.Collapsed;
        StepScroll.Visibility = Visibility.Visible;
        try
        {
            await SaveTool.StartAsync();
            _app = await SaveTool.GetAsync("/api/app");
            var wanted = App.Settings.SavePlatform;
            if (wanted.Length == 0) wanted = _app.At("pc").At("saves").Count() > 0 ? "pc" : _app.At("platform").S();
            if (wanted != _app.At("platform").S()) _app = await SaveTool.PostAsync("/api/platform", new { platform = wanted });
            ShowPlatform();
            await LoadSaveAsync();
            Go(_info != null ? "edit" : Connected ? "get" : "connect");
        }
        catch (Exception ex)
        {
            App.Log($"save editor: {ex}");
            StepBody.Children.Clear();
            StepBody.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Error, Title = "The save editor did not start", Message = ex.Message });
        }
        finally
        {
            _starting = false;
        }
    }

    // ---------- state ----------

    private string Platform => _app.At("platform").S();
    private bool IsPc => Platform == "pc";
    private bool IsXbox => Platform == "xbox";

    private bool Connected => IsPc ? SelectedRoot != null || UseDarnerList && _app.At("pc").At("saves").Count() > 0
        : IsXbox ? _app.At("xbox").At("signedIn").B()
        : _app.At("signedIn").B() && _app.At("paired").B();

    /// <summary>Reads accounts and libraries again and redraws the step shown.</summary>
    private async Task RefreshAsync()
    {
        _app = await SaveTool.GetAsync("/api/app");
        ShowPlatform();
        if (_step != "edit") DrawStep();
    }

    private void ShowPlatform()
    {
        _syncing = true;
        PlatformBox.SelectedItem = PlatformBox.Items.OfType<ComboBoxItem>().FirstOrDefault(i => i.Tag as string == Platform);
        _syncing = false;
        SendStep.Text = IsPc ? "4 · Save to the PC port" : IsXbox ? "4 · Send back to Xbox" : "4 · Send back to PS5";
        if (IsPc)
        {
            if (!UseDarnerList) { AccountText.Text = SelectedRoot ?? $"Choose a saves folder for {App.Settings.Host}"; return; }
            var saves = _app.At("pc").At("saves");
            var auto = saves.Each().FirstOrDefault(s => s.At("autosave").B());
            AccountText.Text = saves.Count() == 0 ? "No PC port saves found"
                : $"{saves.Count()} PC port save{(saves.Count() == 1 ? "" : "s")}" + (auto != null ? $" · autosave version {auto.At("version").S()}" : "");
        }
        else if (IsXbox)
        {
            var x = _app.At("xbox");
            AccountText.Text = x.At("signedIn").B() ? $"Signed in as {Or(x.At("gamertag").S(), "your Xbox profile")}" : "Not signed in to Xbox";
        }
        else
        {
            var c = _app.At("console");
            AccountText.Text = (_app.At("signedIn").B() ? $"GarlicSaves: {Or(_app.At("user").S(), "signed in")}" : "Not signed in to GarlicSaves") + " · " +
                (c == null ? "no PS5 selected" : c.At("name").S() + (_app.At("paired").B() ? "" : " (not paired)"));
        }
    }

    private static string Or(string s, string other) => s.Length > 0 ? s : other;

    /// <summary>Reads the open save's header, or shows that none is open.</summary>
    private async Task LoadSaveAsync()
    {
        var state = await SaveTool.GetAsync("/api/state");
        _info = state.At("loaded").B() ? state.At("info") : null;
        _items = _stats = null;
        _section = null;
        _logs.Clear();
        _typed.Clear();   // typed for the save that was open
        _allowOver = null;
        SlotBar.Children.Clear();
        SaveBadge.Content = null;
        if (_info == null)
        {
            SaveTitle.Text = "No save open";
            SaveSub.Text = "Open a save in step 2 first.";
            ChangesButton.Content = "Changes (0)";
            ChangesButton.IsEnabled = false;
            return;
        }
        if (_names.Count == 0)
            foreach (var (k, v) in (await SaveTool.GetAsync("/api/names")).Pairs()) _names[k] = v.S();

        var header = _info.At("header");
        SaveTitle.Text = header == null ? "Save" : header.At("title").S();
        SaveSub.Text = string.Join(" · ", new[]
        {
            PlatformName(_info.At("platform").S()),
            SlotName(_info.At("slot").S()),
            _info.At("pcVersion") is { } version ? $"version {version.S()}" : "",
            header != null ? $"saved {header.At("saved").S()}" : "",
            _info.At("build") is { } build ? $"game build {build.S()}" : ""
        }.Where(s => s.Length > 0));
        bool ok = _info.At("integrity").Pairs().Where(p => p.Key is "header_checksum" or "trailer").All(p => p.Value.B());
        SaveBadge.Content = Pill(ok ? "Save verified" : "Integrity warning", ok ? "Ok" : "Warn");

        // Every slot beside the open one, where they came together.
        var slots = _info.At("slots").Each().ToList();
        if (_info.At("platform").S() is "pc" or "xbox" && slots.Count > 1)
            foreach (var s in slots)
            {
                bool open = s.At("slot").S() == _info.At("slot").S();
                SlotBar.Children.Add(Btn($"{SlotName(s.At("slot").S(), s.At("autosave").B())} · {PlainTitle(s)}", () => SwitchSlotAsync(s), open, $"Saved {s.At("saved").S()}"));
            }
        await UpdateChangesAsync();
    }

    private static string PlatformName(string p) => p switch { "pc" => "PC port", "xbox" => "Xbox", _ => "PS5" };
    private static string SlotName(string slot, bool autosave = false) => autosave || slot == "SARC0015" ? "Autosave" : slot;
    private static string PlainTitle(JsonNode? s) => s.At("title").S().Replace("(Autosave) ", "");

    private async Task SwitchSlotAsync(JsonNode? slot)
    {
        if (slot.At("slot").S() == _info.At("slot").S()) return;
        await Try(async () =>
        {
            if (!await MayDropEditsAsync("Switch slot?")) return;
            var id = slot.At("slot").S();
            if (_info.At("platform").S() == "pc") await SaveTool.PostAsync("/api/pc/open", new { path = _info.At("path").S(), slot = id });
            else if (_app.At("src").At("folder").S() is { Length: > 0 } folder) await SaveTool.PostAsync("/api/xbox/open", new { folder, slot = id });
            else await SaveTool.PostAsync("/api/xbox/open", new { path = _info.At("path").S(), slot = id });
            await LoadSaveAsync();
            await RefreshAsync();
            await ShowTabAsync(_tab);
        });
    }

    /// <summary>Asks before the open save's pending edits are dropped; true when there are none.</summary>
    private async Task<bool> MayDropEditsAsync(string title)
    {
        if (_info == null) return true;
        int n = (await SaveTool.GetAsync("/api/changes")).Count();
        return n == 0 || await App.ConfirmAsync(title, $"{n} edit{(n == 1 ? " is" : "s are")} not saved yet and will be lost.", "Continue");
    }

    private async Task<int> UpdateChangesAsync()
    {
        if (_info == null) return 0;
        var changes = await SaveTool.GetAsync("/api/changes");
        _changedSections = changes.Each().Select(c => c.At("i").I()).ToHashSet();
        ChangesButton.Content = $"Changes ({changes.Count()})";
        ChangesButton.IsEnabled = changes.Count() > 0;
        return changes.Count();
    }

    private async void Changes_Click(object sender, RoutedEventArgs e) => await Try(async () =>
    {
        int n = await UpdateChangesAsync();
        if (n == 0) return;
        if (!await App.ConfirmAsync("Revert everything?",
            $"{n} change{(n == 1 ? " is" : "s are")} not saved yet. Reverting puts the open save back as it was when you opened it.", "Revert everything")) return;
        await SaveTool.PostAsync("/api/revert");
        await LoadSaveAsync();
        await ShowTabAsync(_tab);
        Say("Everything reverted.");
    });

    /// <summary>After a save was opened or replaced: read it and show it.</summary>
    private async Task OpenedAsync(string tab = "summary")
    {
        _pickedPcFolder = null;
        await LoadSaveAsync();
        await RefreshAsync();
        _tab = tab;
        TabHost.Content = null;   // the last save's tab
        Go("edit");
    }

    // ---------- steps and tabs ----------

    private void Go(string step)
    {
        _step = step;
        _syncing = true;
        StepBar.SelectedItem = step switch { "connect" => ConnectStep, "get" => GetStep, "edit" => EditStep, "send" => SendStep, _ => null };
        _syncing = false;
        EditView.Visibility = step == "edit" ? Visibility.Visible : Visibility.Collapsed;
        StepScroll.Visibility = step == "edit" ? Visibility.Collapsed : Visibility.Visible;
        if (step == "edit") _ = ShowTabAsync(_tab);
        else
        {
            DrawStep();
            StepScroll.ChangeView(null, 0, null, true);
        }
    }

    private void Step_Changed(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (!_syncing && _app != null && sender.SelectedItem?.Tag is string step) Go(step);
    }

    private async void Platform_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (_syncing || _app == null || (PlatformBox.SelectedItem as ComboBoxItem)?.Tag is not string platform) return;
        await Try(async () =>
        {
            _app = await SaveTool.PostAsync("/api/platform", new { platform });
            App.Settings.SavePlatform = platform;
            App.Settings.Save();
            ShowPlatform();
            if (_step != "edit") Go(_step == "help" ? "connect" : _step);
        });
    }

    private void Help_Click(object sender, RoutedEventArgs e)
    {
        if (_app != null) Go("help");
    }

    private async void Restart_Click(object sender, RoutedEventArgs e)
    {
        bool go;
        try { go = await MayDropEditsAsync("Restart the save engine?"); }
        catch (ToolException) { go = true; }   // it has stopped: nothing left to ask about
        if (!go) return;
        SaveTool.Stop();
        await StartAsync();
    }

    private void Tab_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_syncing && (TabList.SelectedItem as ListViewItem)?.Tag is string tab) _ = ShowTabAsync(tab);
    }

    /// <summary>Reads and draws an edit tab; showing the same tab again keeps its scroll position.</summary>
    private async Task ShowTabAsync(string tab)
    {
        double offset = tab == _tab && TabHost.Content is ScrollViewer before ? before.VerticalOffset : 0;
        bool same = tab == _tab && TabHost.Content is ScrollViewer or Grid;
        _tab = tab;
        _syncing = true;
        TabList.SelectedItem = TabList.Items.OfType<ListViewItem>().First(i => i.Tag as string == tab);
        _syncing = false;
        int request = ++_tabRequest;
        if (_info == null)
        {
            TabHost.Content = Stack(10, Text("Open a save in step 2 first."), Btn("Get your save", () => Go("get"), true));
            return;
        }
        if (!same) TabHost.Content = new ProgressRing { Width = 32, Height = 32 };
        FrameworkElement content;
        try
        {
            content = await BuildTabAsync(tab);
        }
        catch (Exception ex) when (ex is ToolException or InvalidOperationException or FormatException or TaskCanceledException)
        {
            App.Log($"save editor, {tab}: {ex}");
            content = new InfoBar
            {
                IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning,
                Title = "This part could not be read", Message = ex.Message, VerticalAlignment = VerticalAlignment.Top
            };
        }
        if (request != _tabRequest) return;   // another tab was picked meanwhile
        if (content is InfoBar or Grid { Tag: "fill" })
        {
            TabHost.Content = content;
            return;
        }
        content.Margin = new Thickness(0, 0, 16, 8);
        var scroll = new ScrollViewer { Content = content };
        if (offset > 0) scroll.Loaded += (_, _) => scroll.ChangeView(null, offset, null, true);
        TabHost.Content = scroll;
    }

    private Task<FrameworkElement> BuildTabAsync(string tab) => tab switch
    {
        "money" => MoneyTab(),
        "player" => PlayerTab(),
        "items" => ItemsTab(),
        "unlocks" => UnlocksTab(),
        "progress" => ProgressTab(),
        "vehicles" => VehiclesTab(),
        "transfer" => TransferTab(),
        "convert" => ConvertTab(),
        "stats" => StatsTab(),
        "data" => DataTab(),
        _ => SummaryTab()
    };

    // ---------- edits and messages ----------

    /// <summary>The text an action left behind, kept over the tab's redraws.</summary>
    private TextBlock Log(string id)
    {
        var box = LogBox();
        var text = _logs.TryGetValue(id, out var old) ? old.Text : "";
        _logs[id] = (text, box);
        box.Say(text);
        return box;
    }

    private void SetLog(string id, string text)
    {
        var box = _logs.TryGetValue(id, out var old) ? old.Box : null;
        _logs[id] = (text, box);
        box?.Say(text);
    }

    /// <summary>Values typed on a tab and not applied yet, by box: they are there again when the tab is.</summary>
    private readonly Dictionary<string, Dictionary<string, double>> _typed = new();

    private void KeepTyped(string tab, string key, NumberBox box)
    {
        double was = box.Value;
        if (_typed.GetValueOrDefault(tab)?.TryGetValue(key, out var typed) == true) box.Value = Math.Min(typed, box.Maximum);
        box.ValueChanged += (_, _) =>
        {
            if (!_typed.TryGetValue(tab, out var all)) _typed[tab] = all = new();
            if (double.IsNaN(box.Value) || box.Value == was) all.Remove(key);
            else all[key] = box.Value;
        };
    }

    /// <summary>Sends an edit, shows what it did and reads the tab again.</summary>
    private Task EditAsync(string path, object body, string log, string done) => Try(async () =>
    {
        var reply = await SaveTool.PostAsync(path, body);
        SetLog(log, reply.Log());
        _typed.Remove(log);
        _items = _stats = null;
        _section = null;
        await UpdateChangesAsync();
        await ShowTabAsync(_tab);
        Say(reply.At("log").Count() > 0 ? $"{done} Save it in step 4." : "Nothing to change.");
    });

    private async Task Try(Func<Task> action)
    {
        try { await action(); }
        catch (Exception ex)
        {
            if (ex is not ToolException) App.Log($"save editor: {ex}");
            Say(Friendly(ex.Message), true);
        }
    }

    private void Say(string message, bool error = false)
    {
        Toast.Severity = error ? InfoBarSeverity.Error : InfoBarSeverity.Success;
        Toast.Message = message;
        Toast.IsOpen = true;
        _toastTimer.Stop();
        _toastTimer.Interval = TimeSpan.FromSeconds(error ? 9 : 4);
        _toastTimer.Start();
    }

    private static string Friendly(string m)
    {
        if (m.Contains("0x11")) return "The PS5 rejected the request (0x11): this pairing belongs to another PSN user. Pair again.";
        if (m.Contains("refused the sign-in", StringComparison.OrdinalIgnoreCase) || m.Contains("not signed in", StringComparison.OrdinalIgnoreCase))
            return "Your sign-in has expired. Sign in again in step 1.";
        return m;
    }

    // ---------- jobs: work the engine does in the background ----------

    private sealed class Job
    {
        public Func<bool, Task>? After;
        public Action<JsonNode?>? OnEvent;
        public long Next;
    }

    private Job? _job;

    private async Task RunJobAsync(string path, object body, string label, Func<bool, Task>? after = null, Action<JsonNode?>? onEvent = null)
    {
        if (_job != null)
        {
            Say("Wait for the running job to finish, or cancel it.", true);
            return;
        }
        var job = _job = new Job { After = after, OnEvent = onEvent };
        JobLog.Text = "";
        try { await SaveTool.PostAsync(path, body); }
        catch (Exception ex)
        {
            _job = null;
            Say(Friendly(ex.Message), true);
            return;
        }
        ShowJob(label, true);
        _ = PollAsync(job);
    }

    private void ShowJob(string text, bool busy)
    {
        JobBar.Visibility = Visibility.Visible;
        JobText.Text = text;
        JobRing.IsActive = busy;
        JobRing.Visibility = JobCancel.Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
    }

    private async Task PollAsync(Job job)
    {
        int failures = 0;
        while (_job == job)
        {
            JsonNode? reply;
            try
            {
                reply = await SaveTool.GetAsync($"/api/events?since={job.Next}");
                failures = 0;
            }
            catch (Exception ex)
            {
                if (++failures < 4 && SaveTool.Running)
                {
                    await Task.Delay(1500);
                    continue;
                }
                _job = null;
                ShowJob($"The job was lost: {ex.Message}", false);
                return;
            }
            if (_job != job) return;
            bool? finished = null;
            foreach (var ev in reply.At("events").Each())
            {
                job.Next = ev.At("seq").I() + 1;
                var message = ev.At("message").S();
                var type = ev.At("type").S();
                if (message.Length > 0)
                {
                    JobLog.Text += message + "\n";
                    JobLogScroll.ChangeView(null, JobLogScroll.ScrollableHeight + 100, null);
                }
                if (type == "status" && message.Length > 0) JobText.Text = message;
                if (type == "error") Say(Friendly(message), true);
                job.OnEvent?.Invoke(ev);
                if (type == "finished") finished = ev.At("ok").B();
            }
            if (finished is { } ok)
            {
                _job = null;
                ShowJob(ok ? "Done." : "Stopped. Details says more.", false);
                await Try(async () =>
                {
                    await RefreshAsync();
                    if (job.After != null) await job.After(ok);
                });
                if (ok)
                {
                    await Task.Delay(3000);
                    if (_job == null && JobDetails.IsChecked != true) JobBar.Visibility = Visibility.Collapsed;
                }
                return;
            }
            await Task.Delay(700);
        }
    }

    private void JobDetails_Click(object sender, RoutedEventArgs e) =>
        JobLogScroll.Visibility = JobDetails.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;

    private async void JobCancel_Click(object sender, RoutedEventArgs e) => await Try(() => SaveTool.PostAsync("/api/ps5/cancel"));

    // ---------- pickers ----------

    private static async Task<string?> PickZipAsync()
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add(".zip");
        return (await picker.PickSingleFileAsync())?.Path;
    }

    private static async Task<string?> PickFolderAsync()
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeFilter.Add("*");
        return (await picker.PickSingleFolderAsync())?.Path;
    }
}
