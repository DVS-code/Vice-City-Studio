using System.Numerics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Navigation;

namespace GTA6TechStudio.Views;

public sealed partial class ShellPage : Page
{
    public static ShellPage Current { get; private set; } = null!;

    internal static readonly Dictionary<string, Type> Pages = new()
    {
        ["Home"] = typeof(HomePage),
        ["Library"] = typeof(LibraryPage),
        ["Viewer"] = typeof(ViewportPage),
        ["Archives"] = typeof(ArchiveBrowserPage),
        ["Vehicles"] = typeof(VehiclesPage),
        ["Parts"] = typeof(PartsPage),
        ["Characters"] = typeof(CharactersPage),
        ["CharacterEditor"] = typeof(CharacterEditorPage),
        ["Converter"] = typeof(ConverterPage),
        ["ModelSwap"] = typeof(ModelSwapPage),
        ["Cars"] = typeof(CarConverterPage),
        ["Liveries"] = typeof(LiveryEditorPage),
        ["Tuning"] = typeof(CarTuningPage),
        ["Sounds"] = typeof(SoundsPage),
        ["Files"] = typeof(FileEditorPage),
        ["Textures"] = typeof(TextureEditorPage),
        ["Menus"] = typeof(MenuEditorPage),
        ["Scripts"] = typeof(ScriptsPage),
        ["Outfits"] = typeof(OutfitsPage),
        ["Animations"] = typeof(AnimationEditorPage),
        ["Map"] = typeof(MapPage),
        ["Lighting"] = typeof(LightingPage),
        // the Wheel Editor is the Part Editor's Wheels tab now
        ["Wheels"] = typeof(PartsPage),
        ["Uvs"] = typeof(UvEditorPage),
        ["Mods"] = typeof(ModManagerPage),
        ["Saves"] = typeof(SaveEditorPage),
        ["Plugins"] = typeof(PluginsPage),
        ["Docs"] = typeof(DocsPage),
        ["Settings"] = typeof(SetupPage)
    };

    /// <summary>A plugin's menu item has this and its id as its tag.</summary>
    internal const string PluginTag = "plugin:";

    private bool _syncing;

    public ShellPage()
    {
        InitializeComponent();
        Current = this;
        NavigationCacheMode = NavigationCacheMode.Required;
        ContentFrame.Navigated += ContentFrame_Navigated;
        Loaded += ShellPage_Loaded;
        Services.GameIndex.Changed += () => DispatcherQueue.TryEnqueue(ShowIndex);
    }

    /// <summary>The bar of the game being read ahead: how far, or why it failed.</summary>
    private void ShowIndex()
    {
        var running = Services.GameIndex.Running;
        if (running)
        {
            if (!_indexShown) IndexInfoBar.IsOpen = _indexShown = true;
            IndexInfoBar.Severity = InfoBarSeverity.Informational;
            IndexInfoBar.Title = "Reading the game ahead";
            IndexInfoBar.Message = Services.GameIndex.Stopping ? "Stopping…" : Services.GameIndex.Text + (Services.GameIndex.Share is { } s ? $"… {s}%" : "…");
            IndexProgress.Visibility = Visibility.Visible;
            IndexProgress.IsIndeterminate = Services.GameIndex.Share == null;
            if (Services.GameIndex.Share is { } share) IndexProgress.Value = share;
            IndexStopButton.Visibility = Visibility.Visible;
            IndexStopButton.IsEnabled = !Services.GameIndex.Stopping;
            return;
        }
        _indexShown = false;
        if (Services.GameIndex.Problem is { } problem)
        {
            IndexInfoBar.Severity = InfoBarSeverity.Warning;
            IndexInfoBar.Title = "The game couldn't be read ahead";
            IndexInfoBar.Message = problem + " The editors read what they need when they open, as before.";
            IndexProgress.Visibility = IndexStopButton.Visibility = Visibility.Collapsed;
            IndexInfoBar.IsOpen = true;
        }
        else IndexInfoBar.IsOpen = false;
    }

    private bool _indexShown;

    private void IndexStop_Click(object sender, RoutedEventArgs e) => Services.GameIndex.Stop();

    private void ShellPage_Loaded(object sender, RoutedEventArgs e)
    {
        if (NavView.SettingsItem is NavigationViewItem settings)
        {
            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(new TextBlock { Text = "Game Setup", VerticalAlignment = VerticalAlignment.Center });
            var version = new TextBlock
            {
                Text = $"v{typeof(App).Assembly.GetName().Version?.ToString(3)}",
                Opacity = 0.7,
                FontSize = 10,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(version, 1);
            grid.Children.Add(version);
            settings.Content = grid;
            settings.HorizontalContentAlignment = HorizontalAlignment.Stretch;
        }

        ShowPlugins();
        Services.Plugins.Changed += ShowPlugins;
        AttachIconAnimations(NavView.MenuItems);
        AttachIconAnimations(NavView.FooterMenuItems);
        if (ContentFrame.Content == null)
        {
            // Model files given on the command line ("Open with") go straight to the viewer.
            var files = Environment.GetCommandLineArgs().Skip(1)
                .Where(a => Path.GetExtension(a).ToLowerInvariant() is ".glb" or ".gltf" or ".zip" && File.Exists(a))
                .ToList();
            App.Log($"start: args=[{string.Join(" | ", Environment.GetCommandLineArgs())}] models={files.Count}");
            if (files.Count > 0)
            {
                foreach (var f in files) ViewportPage.Queue(f, Path.GetFileNameWithoutExtension(f));
                Navigate(typeof(ViewportPage));
            }
            else
            {
                NavView.SelectedItem = NavView.MenuItems[0];
                ContentFrame.Navigate(typeof(HomePage));
            }
        }
        RefreshSetupBanner();
#if DEBUG
        if (Environment.GetEnvironmentVariable("VCS_TEST") is { Length: > 0 } test) _ = PartsPage.RunTestAsync(test);
#endif
    }

#if DEBUG
    public object TestPage => ContentFrame.Content;

    public async Task<string> TestNavigateAsync(string tag)
    {
        var item = tag == "Settings" ? NavView.SettingsItem :
            FindItem(NavView.MenuItems, tag) ?? FindItem(NavView.FooterMenuItems, tag);
        NavView.SelectedItem = item ?? throw new ArgumentException($"No menu item for {tag}");
        await Task.Delay(1100);
        if (TestPage.GetType() != Pages[tag]) throw new InvalidOperationException($"Expected {tag}, got {TestPage.GetType().Name}");
        return TestPage.GetType().Name;
    }

    public void TestBack() => ContentFrame.GoBack();
#endif

    private void ShowPlugins()
    {
        _syncing = true;
        // open before it had items, it would not show them
        PluginsItem.IsExpanded = false;
        PluginsItem.MenuItems.Clear();
        foreach (var p in Services.Plugins.Enabled) PluginsItem.MenuItems.Add(new NavigationViewItem { Content = p.Name, Tag = PluginTag + p.Id });
        PluginsItem.UpdateLayout();
        PluginsItem.IsExpanded = true;
        _syncing = false;
    }

    public void RefreshSetupBanner() => SetupInfoBar.IsOpen = !App.Settings.GameFolderValid;

    /// <summary>Navigates to <paramref name="page"/> (with an optional parameter) and selects its menu item.</summary>
    public void Navigate(Type page, object? parameter = null)
    {
        if (page == typeof(WheelEditorPage)) OpenWheels();
        else ContentFrame.Navigate(page, parameter);
    }

    /// <summary>The Wheel Editor: the Part Editor's Wheels tab.</summary>
    public void OpenWheels()
    {
        if (ContentFrame.Content is PartsPage parts) _ = parts.ShowWheelsTabAsync();
        else ContentFrame.Navigate(typeof(PartsPage), new PartsPage.Wheels());
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (_syncing) return;
        if (ReferenceEquals(args.SelectedItem, NeonItem))
        {
            // the chat is no tab: the open one is selected again
            ShowNeon(NeonPlace.Visibility == Visibility.Collapsed);
            DispatcherQueue.TryEnqueue(() =>
            {
                _syncing = true;
                NavView.SelectedItem = _tab;
                _syncing = false;
            });
            return;
        }
        _tab = args.SelectedItem;
        string? tag = args.IsSettingsSelected ? "Settings" : (args.SelectedItem as NavigationViewItem)?.Tag as string;
        if (tag == "Wheels")
            OpenWheels();
        else if (tag != null && Pages.TryGetValue(tag, out var page) && ContentFrame.CurrentSourcePageType != page)
            ContentFrame.Navigate(page);
        else if (tag?.StartsWith(PluginTag) == true && (ContentFrame.Content as PluginPage)?.Id != tag[PluginTag.Length..])
            PluginPage.Open(tag[PluginTag.Length..]);
    }

    private bool _paneWasOpen;

    /// <summary>The menu item of the open tab.</summary>
    private object? _tab;

    /// <summary>Opens or closes the side chat.</summary>
    public void ShowNeon(bool open)
    {
        if (open) NeonPlace.Content ??= new NeonPanel();
        if (open == (NeonPlace.Visibility == Visibility.Visible)) return;
        NeonPlace.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        // the tabs keep their room
        if (open) (_paneWasOpen, NavView.IsPaneOpen) = (NavView.IsPaneOpen, false);
        else if (_paneWasOpen) NavView.IsPaneOpen = true;
    }

    // ---------- for Neon ----------

    internal object TabContent => ContentFrame.Content;
    internal FrameworkElement TabFrame => ContentFrame;
    internal void Point(FrameworkElement e) => NeonPanel.Point(e);

    /// <summary>What the menu calls the open tab.</summary>
    internal string TabName => ReferenceEquals(NavView.SelectedItem, NavView.SettingsItem) ? "Game Setup"
        : (NavView.SelectedItem as NavigationViewItem)?.Content as string ?? ContentFrame.Content?.GetType().Name ?? "";

    /// <summary>Opens a tab by its tag, as its menu item does.</summary>
    internal string OpenTab(string tag)
    {
        if (tag == "Wheels") { OpenWheels(); return "the Wheel Editor"; }
        NavView.SelectedItem = (tag == "Settings" ? NavView.SettingsItem : FindItem(NavView.MenuItems, tag) ?? FindItem(NavView.FooterMenuItems, tag))
            ?? throw new Services.Neon.NeonToolException("There is no such tab.");
        return TabName;
    }

    private void ContentFrame_Navigated(object sender, NavigationEventArgs e)
    {
        NavView.IsBackEnabled = ContentFrame.CanGoBack;
        var tag = e.Parameter is PluginTarget plugin ? PluginTag + plugin.Id : Pages.FirstOrDefault(p => p.Value == e.SourcePageType).Key;
        _syncing = true;
        try
        {
            if (tag == "Settings") NavView.SelectedItem = NavView.SettingsItem;
            else if (tag != null) NavView.SelectedItem = FindItem(NavView.MenuItems, tag) ?? FindItem(NavView.FooterMenuItems, tag);
        }
        finally
        {
            _syncing = false;
        }
        _tab = NavView.SelectedItem;
        RefreshSetupBanner();
    }

    private void NavView_BackRequested(NavigationView sender, NavigationViewBackRequestedEventArgs args)
    {
        if (ContentFrame.CanGoBack) ContentFrame.GoBack();
    }

    private void OpenSetup_Click(object sender, RoutedEventArgs e) => Navigate(typeof(SetupPage));

    private static NavigationViewItem? FindItem(IList<object> items, string tag)
    {
        foreach (var item in items.OfType<NavigationViewItem>())
        {
            if (item.Tag as string == tag) return item;
            if (FindItem(item.MenuItems, tag) is { } child) return child;
        }
        return null;
    }

    // The icon grows a little on hover, as in ForzaTech Studio.
    private void AttachIconAnimations(IList<object> items)
    {
        foreach (var item in items.OfType<NavigationViewItem>())
        {
            item.PointerEntered += (_, _) => AnimateIcon(item.Icon, 1.2f);
            item.PointerExited += (_, _) => AnimateIcon(item.Icon, 1.0f);
            AttachIconAnimations(item.MenuItems);
        }
    }

    private static void AnimateIcon(IconElement? icon, float scale)
    {
        if (icon == null) return;
        var visual = ElementCompositionPreview.GetElementVisual(icon);
        var compositor = visual.Compositor;
        visual.CenterPoint = new Vector3((float)icon.ActualWidth / 2, (float)icon.ActualHeight / 2, 0);
        var animation = compositor.CreateVector3KeyFrameAnimation();
        animation.InsertKeyFrame(1f, new Vector3(scale, scale, 1));
        animation.Duration = TimeSpan.FromMilliseconds(150);
        visual.StartAnimation("Scale", animation);
    }
}
