using System.Diagnostics;
using System.Globalization;
using System.Text.Json.Nodes;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <param name="Action">the action to start at; null: the one shown last</param>
/// <param name="Entry">a file of the game to put into the action's form</param>
public sealed record PluginTarget(string Id, string? Action = null, string? Entry = null);

/// <summary>One plugin: the form of what it does, and how its run goes.</summary>
public sealed partial class PluginPage : Page
{
    // what was filled in and which action was shown, kept while the app runs
    private static readonly Dictionary<string, Dictionary<string, string>> Filled = new();
    private static readonly Dictionary<string, string> Shown = new();

    private Plugin? _plugin;
    private PluginAction? _action;
    private PluginRun? _run;
    private bool _drawing;

    public PluginPage()
    {
        InitializeComponent();
    }

    /// <summary>The plugin the open page is about.</summary>
    public string? Id => _plugin?.Id;

    public static void Open(string id, string? action = null, string? entry = null) =>
        ShellPage.Current.Navigate(typeof(PluginPage), new PluginTarget(id, action, entry));

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        var target = (PluginTarget)e.Parameter;
        _plugin = Plugins.Enabled.FirstOrDefault(p => p.Id == target.Id);
        if (_plugin == null)
        {
            // gone or turned off since: the way back led here
            TitleText.Text = "This plugin is turned off";
            Body.Visibility = Visibility.Collapsed;
            return;
        }
        TitleText.Text = _plugin.Name;
        ByText.Text = _plugin.ByLine;
        if (target.Entry != null && e.NavigationMode == NavigationMode.New && _plugin.Actions.FirstOrDefault(a => a.Id == target.Action) is { } asked
            && asked.EntryInput(Path.GetExtension(target.Entry).TrimStart('.')) is { } field) Values(asked)[field.Id] = target.Entry;
        var first = (e.NavigationMode == NavigationMode.New ? target.Action : null) ?? Shown.GetValueOrDefault(_plugin.Id);
        ActionBox.ItemsSource = _plugin.Actions;
        ActionBox.SelectedItem = _plugin.Actions.FirstOrDefault(a => a.Id == first) ?? _plugin.Actions[0];
        ActionBox.Visibility = _plugin.Actions.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        ActionText.Visibility = _plugin.Actions.Count > 1 ? Visibility.Collapsed : Visibility.Visible;
        Watch(PluginRun.Of(_plugin.Id));
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        Watch(null);
    }

    private Dictionary<string, string> Values(PluginAction action)
    {
        var key = $"{_plugin!.Id}/{action.Id}";
        if (!Filled.TryGetValue(key, out var values)) Filled[key] = values = new();
        return values;
    }

    // ---------- the form ----------

    private void ActionBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ActionBox.SelectedItem is not PluginAction action) return;
        _action = action;
        Shown[_plugin!.Id] = action.Id;
        ActionText.Text = action.Name;
        DescriptionText.Text = action.Description;
        DescriptionText.Visibility = action.Description.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        RunButton.Content = action.Button;
        Mod.Visibility = action.Output == "mod" ? Visibility.Visible : Visibility.Collapsed;
        var values = Values(action);
        Form.Children.Clear();
        foreach (var input in action.Inputs)
        {
            if (!values.ContainsKey(input.Id)) values[input.Id] = input.Default is JsonValue d ? d.S() : "";
            Form.Children.Add(Field(input, values));
        }
    }

    private static string Header(PluginInput i) => i.Required || i.Type is "check" or "choice" ? i.Title : $"{i.Title} (optional)";

    private FrameworkElement Field(PluginInput input, Dictionary<string, string> values)
    {
        switch (input.Type)
        {
            case "check":
                var check = new CheckBox { Content = input.Title, IsChecked = values[input.Id] == "true" };
                check.Click += (_, _) => values[input.Id] = check.IsChecked == true ? "true" : "false";
                return check;
            case "choice":
                var combo = new ComboBox { Header = Header(input), HorizontalAlignment = HorizontalAlignment.Stretch, ItemsSource = input.Options };
                combo.SelectionChanged += (_, _) => values[input.Id] = combo.SelectedItem as string ?? values[input.Id];
                if (!input.Options.Contains(values[input.Id])) values[input.Id] = input.Options[0];
                combo.SelectedItem = values[input.Id];
                return combo;
        }
        var box = new TextBox { Header = Header(input), Text = values[input.Id], PlaceholderText = input.Placeholder, HorizontalAlignment = HorizontalAlignment.Stretch };
        box.TextChanged += (_, _) => values[input.Id] = box.Text;
        if (input.Type is "text" or "number") return box;

        var grid = new Grid { ColumnSpacing = 8 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var browse = new Button { Content = input.Type == "vehicle" ? "Choose…" : "Browse…", VerticalAlignment = VerticalAlignment.Bottom };
        AutomationProperties.SetName(browse, $"Choose: {input.Title}");
        browse.Click += async (_, _) =>
        {
            try { if (await PickAsync(input) is { } picked) box.Text = picked; }
            catch (Exception ex) { await App.ShowMessageAsync("That didn't work", ex.Message); }
        };
        Grid.SetColumn(browse, 1);
        grid.Children.Add(box);
        grid.Children.Add(browse);
        return grid;
    }

    private static async Task<string?> PickAsync(PluginInput input)
    {
        switch (input.Type)
        {
            case "file":
                var picker = new FileOpenPicker();
                WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
                foreach (var t in input.Extensions) picker.FileTypeFilter.Add("." + t);
                if (input.Extensions.Count == 0) picker.FileTypeFilter.Add("*");
                return (await picker.PickSingleFileAsync())?.Path;
            case "folder":
                return await SetupPage.PickFolderAsync();
            case "entry":
                if (!App.Settings.GameFolderValid) throw new ToolException("Set up the game first (Game Setup).");
                return await new GameFileDialog(input.Extensions).PickAsync();
            default:
                if (!App.Settings.GameFolderValid) throw new ToolException("Set up the game first (Game Setup).");
                var dialog = new PartPickerDialog(withPart: false);
                return await dialog.PickAsync() ? dialog.Vehicle?.Name : null;
        }
    }

    // ---------- the run ----------

    private void Run_Click(object sender, RoutedEventArgs e) => Run();

    internal void Run()
    {
        if (_plugin == null || _action == null) return;
        var values = Values(_action);
        try
        {
            var inputs = new JsonObject();
            foreach (var i in _action.Inputs) inputs[i.Id] = Plugins.ValueOf(i, values[i.Id]);
            Watch(PluginRun.Start(_plugin, _action, inputs));
        }
        catch (ToolException ex)
        {
            Watch(null);
            ResultBar.Severity = InfoBarSeverity.Warning;
            ResultBar.Title = ex.Message;
            ResultBar.Message = "";
            ResultBar.IsOpen = true;
        }
    }

    private void Stop_Click(object sender, RoutedEventArgs e) => _run?.Stop();

    private void Watch(PluginRun? run)
    {
        if (_run != null) _run.Changed -= Run_Changed;
        _run = run;
        if (run != null) run.Changed += Run_Changed;
        Draw();
    }

    /// <summary>Comes on any thread, and as often as the plugin writes: drawn at most ten times a second.</summary>
    private void Run_Changed()
    {
        if (_drawing) return;
        _drawing = true;
        DispatcherQueue.TryEnqueue(async () =>
        {
            await Task.Delay(100);
            _drawing = false;
            Draw();
        });
    }

    private void Draw()
    {
        var r = _run;
        bool running = r is { Running: true };
        BusyPanel.Visibility = StopButton.Visibility = running ? Visibility.Visible : Visibility.Collapsed;
        RunButton.IsEnabled = !running;
        LogText.Text = r?.Log ?? "";
        LogScroller.UpdateLayout();
        LogScroller.ChangeView(null, LogScroller.ScrollableHeight, null, true);
        if (running)
        {
            BusyText.Text = r!.Text;
            Bar.IsIndeterminate = r.Progress == null;
            Bar.Value = r.Progress ?? 0;
        }
        ResultBar.IsOpen = r is { Running: false };
        if (r is { Running: false })
        {
            ResultBar.Severity = r.Error == null ? InfoBarSeverity.Success : r.Stopped ? InfoBarSeverity.Informational : InfoBarSeverity.Error;
            ResultBar.Title = r.Error == null ? r.Text.Length > 0 ? r.Text : "Done" : r.Stopped ? "Stopped" : "It didn't work";
            ResultBar.Message = r.Error != null && !r.Stopped ? r.Error : r.Mod != null ? $"It is in the mod \"{r.Mod}\"." : "";
        }
        ViewButton.Visibility = !running && Path.GetExtension(r?.Model)?.ToLowerInvariant() is ".glb" or ".gltf" or ".zip" ? Visibility.Visible : Visibility.Collapsed;
        CarButton.Visibility = !running && Path.GetExtension(r?.Model)?.ToLowerInvariant() is ".glb" or ".gltf" or ".zip" or ".obj" ? Visibility.Visible : Visibility.Collapsed;
        FilesButton.Visibility = !running && r?.Files != null ? Visibility.Visible : Visibility.Collapsed;
        ResultButtons.Visibility = new[] { ViewButton, CarButton, FilesButton }.Any(b => b.Visibility == Visibility.Visible) ? Visibility.Visible : Visibility.Collapsed;
    }

    private void View_Click(object sender, RoutedEventArgs e)
    {
        if (_run?.Model is { } model) ViewportPage.Open(model, Path.GetFileName(model));
    }

    private void Car_Click(object sender, RoutedEventArgs e)
    {
        CarConverterPage.PendingModel = _run?.Model;
        ShellPage.Current.Navigate(typeof(CarConverterPage));
    }

    private void Files_Click(object sender, RoutedEventArgs e)
    {
        if (_run?.Files is { } folder) Process.Start(new ProcessStartInfo("explorer.exe", $"\"{folder}\"") { UseShellExecute = true });
    }

#if DEBUG
    internal void Test(string input, string value)
    {
        Values(_action!)[input] = value;
        ActionBox_SelectionChanged(this, null!);
    }

    internal async Task<string> TestRun(int stopAfter)
    {
        Run();
        if (_run == null) return $"refused: {ResultBar.Title}";
        if (stopAfter > 0) { await Task.Delay(stopAfter); _run.Stop(); }
        while (_run.Running) await Task.Delay(50);
        await Task.Delay(400);
        return $"{ResultBar.Severity}: {ResultBar.Title} / {ResultBar.Message} / model {_run.Model} / files {_run.Files}\n{_run.Log}";
    }
#endif
}
