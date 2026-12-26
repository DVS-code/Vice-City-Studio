using System.Diagnostics;
using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Storage.Pickers;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>The game's clips on a character: played, trimmed, sped up, looped, kept in place or replaced from a file.</summary>
public sealed partial class AnimationEditorPage : Page
{
    private const string Lucia = "player_story000_00", Jason = "player_story000_01";

    private static List<ClipGroup>? _all;
    private readonly AnimationEdits _edits = new();
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private PersonView? _view;
    private ClipPlayer? _player;
    private ViewScene? _scene;
    private SDX.BoundingBox _bounds;
    private string? _dictionary, _wanted;
    private GameClip? _clip;
    private AnimationFile? _file;
    private bool _filling, _playing = true, _posing, _hooked;
    private float _time;
    private TimeSpan _last;
    private int _version, _frames;
    /// <summary>The game's clips of the dictionary that is open.</summary>
    private List<GameClip> _own = new();
    /// <summary>What the player was made of.</summary>
    private (ClipChange, string, bool)? _shown;

    public AnimationEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _orbit = new OrbitCamera(InputSurface) { Lens = OrbitCamera.Portrait };
        _orbit.FrameRequested += () => { if (_player != null) { _orbit.Frame(_bounds, true); _followed = null; } };
        foreach (var box in new[] { StartBox, EndBox, SpeedBox, LoopBox })
            box.NumberFormatter = new Windows.Globalization.NumberFormatting.DecimalFormatter { FractionDigits = 0, NumberRounder = new Windows.Globalization.NumberFormatting.IncrementNumberRounder { Increment = 0.001 } };
        CharacterBox.ItemsSource = _people;
        _filling = true;
        CharacterBox.SelectedIndex = 0;
        _filling = false;
        Loaded += (_, _) => { EnsureViewport(); Hook(true); };
        Unloaded += (_, _) => { if (!IsLoaded) { Hook(false); ReleaseViewport(); } };
        foreach (var known in KnownClip.All)
        {
            // his, hers, and everyone's
            if (known.Title is "Lucia stands" or "Hands up") OftenMenu.Items.Add(new MenuFlyoutSeparator());
            var item = new MenuFlyoutItem { Text = known.Title };
            item.Click += async (_, _) => await OftenAsync(known);
            OftenMenu.Items.Add(item);
        }
        StartPosing();
        Mod.Bind(this, SaveAsync, ReloadAsync);
        _edits.Load(EditMod.Folder);
        Refresh();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (DictionaryList.ItemsSource != null || LoadingPanel.Visibility == Visibility.Visible) return;
        if (!App.Settings.GameFolderValid) { EmptyText.Text = "Set up the game first"; return; }
        LoadingPanel.Visibility = Visibility.Visible;
        _ = Studio.PrepareAsync();
        try
        {
            _all ??= await Animations.DictionariesAsync(new Progress<ScanProgress>(p => LoadingText.Text = p.Total > 0 ? $"Reading the animations… {p.Done * 100 / p.Total}%" : "Reading the animations…"));
            OftenButton.IsEnabled = true;
            Filter();
        }
        catch (Exception ex) { await App.ShowMessageAsync("Could not list the animations", ex.Message); }
        finally { LoadingPanel.Visibility = Visibility.Collapsed; }
    }

    // ---- the lists ----

    private void SearchBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Filter();

    private void Filter()
    {
        if (_all == null) return;
        var words = Words;
        // those with the words in their own name first
        static bool In(string text, string word) => text.Contains(word, StringComparison.OrdinalIgnoreCase);
        var list = _all.Where(g => words.All(w => In(g.Name, w) || In(g.Clips, w))).OrderByDescending(g => words.Count(w => In(g.Name, w))).ToList();
        _filling = true;
        DictionaryList.ItemsSource = list;
        DictionaryList.SelectedItem = list.Find(g => g.Name == _dictionary);
        _filling = false;
        CountText.Text = $"{list.Count:N0} groups of clips";
    }

    private string[] Words => SearchBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);

    private async void DictionaryList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling && DictionaryList.SelectedItem is ClipGroup group && group.Name != _dictionary) await OpenAsync(group.Name, null);
    }

    private async Task OftenAsync(KnownClip known)
    {
        _filling = true;
        CharacterBox.SelectedIndex = known.Lucia ? 1 : 0;
        _filling = false;
        SearchBox.Text = "";
        Filter();
        await GoToAsync(known.Dictionary, known.Clip);
    }

    /// <summary>Chooses a clip, in the lists too.</summary>
    private async Task GoToAsync(string dictionary, string clip)
    {
        if (dictionary == _dictionary && ClipList.ItemsSource is List<GameClip> clips)
        {
            var wanted = clips.Find(x => x.Name == clip);
            if (wanted == _clip) _ = ShowAsync();
            else ClipList.SelectedItem = wanted;
            return;
        }
        _filling = true;
        DictionaryList.SelectedItem = (DictionaryList.ItemsSource as List<ClipGroup>)?.Find(g => g.Name == dictionary);
        // the list lays itself out first when the search changed
        if (DictionaryList.SelectedItem is { } chosen) DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => DictionaryList.ScrollIntoView(chosen, ScrollIntoViewAlignment.Leading));
        _filling = false;
        await OpenAsync(dictionary, clip);
    }

    /// <summary>Shows a dictionary's clips, with <paramref name="clip"/> or its first one chosen.</summary>
    private async Task OpenAsync(string dictionary, string? clip)
    {
        _dictionary = dictionary;
        _wanted = clip;
        ClipList.ItemsSource = null;
        ClipsHint.Text = "Reading…";
        Choose(null);
        try
        {
            var clips = await Animations.ClipsAsync(dictionary);
            if (_dictionary != dictionary) return;
            _own = clips;
            ShowClips();
            clips = Clips;
            ClipsHint.Text = clips.Count > 0 ? "" : "No clips";
            // the one that was searched for
            var sought = Words.Where(w => !dictionary.Contains(w, StringComparison.OrdinalIgnoreCase)).ToList();
            ClipList.SelectedItem = clips.Find(c => c.Name == _wanted) ?? clips.Find(c => sought.Count > 0 && sought.All(w => c.Label.Contains(w, StringComparison.OrdinalIgnoreCase))) ?? clips.FirstOrDefault();
            if (ClipList.SelectedItem is { } chosen) DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => { if (Clips.Contains(chosen)) ClipList.ScrollIntoView(chosen); });
        }
        catch (Exception ex) { if (_dictionary == dictionary) ClipsHint.Text = ex.Message; }
    }

    private List<GameClip> Clips => ClipList.ItemsSource as List<GameClip> ?? new();

    /// <summary>The clips of the dictionary: the ones the mod adds, then the game's.</summary>
    private void ShowClips()
    {
        var added = _edits.Changes.Where(c => c.Dictionary == _dictionary && c.From != null).Select(c =>
        {
            var from = _own.Find(o => o.Name == c.From);
            return new GameClip { Name = c.Clip, Label = c.Clip, From = c.From, Group = from?.Group ?? "", Seconds = from?.Seconds, RootMotion = from?.RootMotion == true, CannotChange = from == null ? "the clip it is made from isn't there" : from.CannotChange };
        });
        var all = added.Concat(_own).ToList();
        if (ClipList.ItemsSource != null && Clips.Select(c => (c.Name, c.From)).SequenceEqual(all.Select(c => (c.Name, c.From)))) return;
        bool filling = _filling;
        _filling = true;
        ClipList.ItemsSource = all;
        ClipList.SelectedItem = all.Find(c => c.Name == _clip?.Name);
        if (ClipList.SelectedItem is GameClip same) _clip = same;
        _filling = filling;
    }

    private void ClipList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling) return;
        if (ClipList.SelectedItem is GameClip clip && clip != _clip) Choose(clip);
    }

    private void Choose(GameClip? clip)
    {
        _clip = clip;
        _file = null;
        _time = 0;
        Refresh();
        _ = ShowAsync();
    }

    private async void Changed_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is not ClipChange c) return;
        await GoToAsync(c.Dictionary, c.Clip);
    }

    // ---- the changes ----

    private ClipChange? Now => _clip == null || _dictionary == null ? null : _edits.Of(_dictionary, _clip.Name);

    /// <summary>Seconds of the movement the clip is made of: the game's, or the imported one's.</summary>
    private double Whole => Now?.Import?.Seconds ?? _clip?.Seconds ?? 0;

    private void Change(Func<ClipChange, ClipChange> how)
    {
        if (_filling || Now is not { } now || _clip!.CannotChange != null) return;
        var next = how(now);
        if (next == now) return;
        _edits.Set(next with { Female = IsWoman(CharacterName) });
        Refresh();
        _ = ShowAsync();
    }

    /// <summary>Shows the chosen clip's numbers and what can be done.</summary>
    private void Refresh()
    {
        _filling = true;
        var now = Now;
        ClipTitle.Text = _clip?.Label ?? "No clip chosen";
        ClipText.Text = _clip?.CannotChange is { } why ? $"Can't be changed: {why}." : "";
        ClipText.Visibility = ClipText.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        EditPanel.Visibility = _clip != null && _clip.CannotChange == null ? Visibility.Visible : Visibility.Collapsed;
        ExportButton.IsEnabled = LineButton.IsEnabled = _clip != null;
        NewButton.IsEnabled = _clip != null && _clip.CannotChange == null;
        if (now != null)
        {
            StartBox.Maximum = EndBox.Maximum = Whole;
            StartBox.Value = now.Start ?? 0;
            EndBox.Value = Math.Round(now.End ?? Whole, 3);
            SpeedBox.Value = Math.Round(now.Speed * 100, 3);
            LoopBox.Value = now.LoopBlend;
            PlaceSwitch.IsOn = now.InPlace;
            PlaceSwitch.IsEnabled = _clip!.RootMotion;
            MirrorButton.IsChecked = now.Mirror;
            ReverseButton.IsChecked = now.Reverse;
            ResetButton.IsEnabled = !now.Empty;
            ResetButton.Content = now.From != null ? "Delete this clip" : "Back to the game's";
            AllButton.IsEnabled = !now.Empty && now.From == null && _own.Count(c => c.CannotChange == null) > 1;
            ImportPanel.Visibility = now.Import != null ? Visibility.Visible : Visibility.Collapsed;
            ImportText.Text = now.Import?.Title ?? "";
            var names = _file != null && _file.File == now.Import?.File ? _file.Animations.Select(a => a.Name).ToList() : now.Import is { } i ? new() { i.Animation } : new();
            ImportBox.ItemsSource = names;
            ImportBox.SelectedItem = now.Import?.Animation;
            ImportBox.Visibility = names.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        }
        RefreshPose();
        ChangedList.ItemsSource = _edits.Changes.ToList();
        ChangedPanel.Visibility = _edits.Changes.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        UndoButton.IsEnabled = _edits.CanUndo;
        RedoButton.IsEnabled = _edits.CanRedo;
        Mod.Unsaved = _edits.Unsaved;
        _filling = false;
    }

    private void Number_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling) return;
        // an emptied box is as it was
        if (double.IsNaN(args.NewValue)) { Refresh(); return; }
        double v = args.NewValue, whole = Whole;
        Change(c => sender == StartBox ? c with { Start = v <= 0 ? null : Math.Min(v, (c.End ?? whole) - 0.05) }
            : sender == EndBox ? c with { End = v >= whole - 0.0006 ? null : Math.Max(v, (c.Start ?? 0) + 0.05) }
            : sender == SpeedBox ? c with { Speed = v / 100 }
            : c with { LoopBlend = v });
        Refresh();
    }

    private void Place_Toggled(object sender, RoutedEventArgs e) => Change(c => c with { InPlace = PlaceSwitch.IsOn });
    private void Mirror_Click(object sender, RoutedEventArgs e) => Change(c => c with { Mirror = MirrorButton.IsChecked == true });
    private void Reverse_Click(object sender, RoutedEventArgs e) => Change(c => c with { Reverse = ReverseButton.IsChecked == true });

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (Now is not { } now) return;
        if (now.From == null) { Change(c => new(c.Dictionary, c.Clip)); return; }
        _edits.Set(new ClipChange(now.Dictionary, now.Clip));
        ShowClips();
        ClipList.SelectedItem = Clips.Find(c => c.Name == now.From);
    }

    /// <summary>The same changes to the other clips of the dictionary; times go by how long each is.</summary>
    private void All_Click(object sender, RoutedEventArgs e)
    {
        if (Now is not { Empty: false } now || _clip?.Seconds is not > 0) return;
        var all = new List<ClipChange>();
        foreach (var clip in _own.Where(c => c.CannotChange == null && c.Seconds > 0))
        {
            double k = now.Import != null ? 1 : clip.Seconds!.Value / _clip.Seconds!.Value;
            all.Add(clip.Name == now.Clip ? now : now with
            {
                Clip = clip.Name, Start = now.Start * k, End = now.End * k, LoopBlend = now.LoopBlend * k,
                InPlace = now.InPlace && clip.RootMotion, Pose = now.Pose.Count == 0 ? now.Pose : now.Pose.Select(p => p with { At = Math.Round(p.At * k, 4) }).ToList()
            });
        }
        _edits.Set(all);
        Refresh();
        Mod.Show(InfoBarSeverity.Success, $"{all.Count} clips changed", "");
    }

    private async void New_Click(object sender, RoutedEventArgs e)
    {
        if (_clip == null) return;
        var box = new TextBox { Header = "Name", Text = "my_" + _clip.Label.Split(' ')[0], MaxLength = 60 };
        var dialog = new ContentDialog { XamlRoot = XamlRoot, Title = "New clip", Content = box, PrimaryButtonText = "Add", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary };
        void Check() => dialog.IsPrimaryButtonEnabled = NameFits(box.Text);
        box.TextChanged += (_, _) => Check();
        Check();
        if (await dialog.ShowAsync() == ContentDialogResult.Primary) AddClip(box.Text);
    }

    private bool NameFits(string name) => name.Length > 0 && name.All(c => char.IsAsciiLetterOrDigit(c) || c == '_')
        && !Clips.Any(c => c.Name.Split('/')[^1].Equals(name, StringComparison.OrdinalIgnoreCase));

    /// <summary>A new clip beside the game's own, with what is changed on the one shown, which goes back to the game's.</summary>
    private void AddClip(string name)
    {
        if (Now is not { } now || _clip!.CannotChange != null) return;
        var made = now with { Clip = name.ToLowerInvariant(), From = now.From ?? now.Clip, Female = IsWoman(CharacterName) };
        _edits.Set(now.From == null ? new[] { made, new ClipChange(now.Dictionary, now.Clip) } : new[] { made });
        ShowClips();
        ClipList.SelectedItem = Clips.Find(c => c.Name == made.Clip);
    }

    /// <summary>What a script says to play the clip (docs/09-scripts.md).</summary>
    private string ScriptLine() => $"player.animation(\"{_clip!.Group}\", \"{_clip.Name.Split('/')[^1]}\")";

    private void Line_Click(object sender, RoutedEventArgs e)
    {
        if (_clip == null) return;
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(ScriptLine());
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
        Mod.Show(InfoBarSeverity.Success, "Copied", "");
    }

    private void RemoveImport_Click(object sender, RoutedEventArgs e) => Change(c => c with { Import = null, Start = null, End = null });

    private void Undo_Click(object sender, RoutedEventArgs e) { _edits.Undo(); Stepped(); }
    private void Redo_Click(object sender, RoutedEventArgs e) { _edits.Redo(); Stepped(); }

    /// <summary>Shows the changes as they are after a step back or a reload: the clip shown may have been a new one that is gone.</summary>
    private void Stepped()
    {
        if (_dictionary != null && ClipList.ItemsSource != null) ShowClips();
        if (_clip != null && ClipList.SelectedItem == null && Clips.Count > 0)
        {
            ClipList.SelectedItem = Clips.Find(c => c.Name == _clip.From) ?? Clips[0];
            return;
        }
        Refresh();
        _ = ShowAsync();
    }

    private async void Import_Click(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.MainWindow));
        foreach (var type in new[] { ".glb", ".gltf", ".fbx" }) picker.FileTypeFilter.Add(type);
        if (await picker.PickSingleFileAsync() is not { } file) return;
        try { await ImportAsync(file.Path); }
        catch (Exception ex) { await App.ShowMessageAsync("Not imported", ex.Message); }
    }

    private async Task ImportAsync(string path)
    {
        if (Now is not { } target) return;
        var file = await Animations.OpenAsync(path);
        if (Now is not { } now || !now.Is(target.Dictionary, target.Clip)) return;
        _file = file;
        Use(file.Animations[0]);
    }

    private void Use((string Name, double Seconds) animation) =>
        Change(c => c with { Start = null, End = null, Import = new(_file!.File, animation.Name, animation.Seconds, _file.Bones, IsWoman(CharacterName)) });

    private void ImportBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || _file == null || ImportBox.SelectedIndex < 0) return;
        Use(_file.Animations[ImportBox.SelectedIndex]);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (_clip == null) return;
        var picker = new FileSavePicker { SuggestedFileName = _clip.Name };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.MainWindow));
        picker.FileTypeChoices.Add("glTF binary", new List<string> { ".glb" });
        if (await picker.PickSaveFileAsync() is not { } file) return;
        try
        {
            await ExportAsync(file.Path);
            Mod.Show(InfoBarSeverity.Success, "Exported", "");
        }
        catch (Exception ex) { await App.ShowMessageAsync("Not exported", ex.Message); }
    }

    private Task ExportAsync(string path) => Animations.GlbAsync(_dictionary!, _clip!.Name, Now, CharacterName, true, path);

    private async Task SaveAsync()
    {
        await _edits.SaveAsync(EditMod.Folder);
        _file = null;   // it is the mod's own copy now
        Refresh();
    }

    private Task ReloadAsync()
    {
        _edits.Load(EditMod.Folder);
        _file = null;
        Stepped();
        return Task.CompletedTask;
    }

    // ---- the view ----

    private string CharacterName => (CharacterBox.SelectedItem as CharacterInfo)?.Name ?? Jason;

    /// <summary>Who a clip can be seen on: the two, those chosen before, and the way to choose another.</summary>
    private readonly System.Collections.ObjectModel.ObservableCollection<CharacterInfo> _people = new()
    {
        new() { Name = Jason, Display = "Jason" }, new() { Name = Lucia, Display = "Lucia" }, new() { Display = "Someone else…" },
    };
    private static List<CharacterInfo>? _everyone;
    private CharacterInfo? _shownOn;

    /// <summary>The names of the game's people say it, but for the story's own.</summary>
    private static bool IsWoman(string name) => name == Lucia || name.Contains("_f_", StringComparison.Ordinal);

    private async void CharacterBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (CharacterBox.SelectedItem is not CharacterInfo now) return;
        if (now.Name.Length > 0)
        {
            _shownOn = now;
            if (!_filling) _ = ShowAsync();
            return;
        }
        var before = _filling;
        _filling = true;
        CharacterBox.SelectedItem = _shownOn ?? _people[0];
        _filling = before;
        try { if (await SomeoneAsync() is { } chosen) Someone(chosen); }
        catch (Exception ex) { Mod.Show(InfoBarSeverity.Error, "The characters can't be listed", ex.Message); }
    }

    private void Someone(CharacterInfo chosen)
    {
        var known = _people.FirstOrDefault(p => p.Name == chosen.Name);
        if (known == null) _people.Insert(_people.Count - 1, known = new CharacterInfo { Name = chosen.Name, Display = chosen.Display is { Length: > 0 } d ? d : chosen.Name });
        CharacterBox.SelectedItem = known;
    }

    /// <summary>Asks for one of the game's people or animals.</summary>
    private async Task<CharacterInfo?> SomeoneAsync()
    {
        _everyone ??= await Backend.CharactersAsync();
        var search = new TextBox { PlaceholderText = "Name" };
        var list = new ListView { Height = 380, DisplayMemberPath = nameof(CharacterInfo.Title), SelectionMode = ListViewSelectionMode.Single };
        void Filter() => list.ItemsSource = _everyone.Where(c => search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries).All(w => c.Title.Contains(w, StringComparison.OrdinalIgnoreCase))).Take(500).ToList();
        search.TextChanged += (_, _) => Filter();
        Filter();
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot, Title = "Show the clip on", PrimaryButtonText = "Show", CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Primary,
            IsPrimaryButtonEnabled = false, Content = new StackPanel { Spacing = 8, Width = 420, Children = { search, list } }, RequestedTheme = ActualTheme,
        };
        list.SelectionChanged += (_, _) => dialog.IsPrimaryButtonEnabled = list.SelectedItem != null;
        return await dialog.ShowAsync() == ContentDialogResult.Primary ? list.SelectedItem as CharacterInfo : null;
    }

    private void Ground_Click(object sender, RoutedEventArgs e) => _ = ShowAsync();

    private async Task ShowAsync()
    {
        int version = ++_version;
        PreviewText.Text = "";
        EmptyText.Visibility = _clip == null ? Visibility.Visible : Visibility.Collapsed;
        if (_clip == null || _dictionary == null)
        {
            PreviewBusy.IsActive = false;
            _player = null;
            _scene = null;
            _shown = null;
            ShowJoints();
            _view?.Clear();
            ShowTime();
            return;
        }
        // the view adds the pose itself, to follow the pointer. Over the ground the body turns with the way it goes: there the backend adds it
        bool ground = GroundButton.IsChecked == true;
        var now = Now!;
        var what = (ground ? now : now with { Pose = Array.Empty<PoseKey>() }, CharacterName, ground);
        PoseLayer? Layer() => ground || Now is not { } c ? null : new PoseLayer(c, Whole);
        if (_player is { } same && _shown == what)
        {
            same.Layer = Layer();
            PreviewBusy.IsActive = false;
            await PoseAgainAsync();
            return;
        }
        PreviewBusy.IsActive = true;
        var file = Path.Combine(App.Settings.WorkFolder, "animations", $"show-{Guid.NewGuid():N}.glb");
        try
        {
            await Task.Delay(150);   // a number being turned up
            if (version != _version) return;
            await Animations.GlbAsync(_dictionary, _clip.Name, what.Item1, CharacterName, ground, file);
            if (version != _version) return;
            var layer = Layer();
            var (scene, player) = await Task.Run(() =>
            {
                var doc = GltfDocument.Load(file);
                var s = SceneBuilder.Build(doc);
                var p = new ClipPlayer(doc, s) { Layer = layer };
                p.Pose(0);
                return (s, p);
            });
            if (version != _version) return;
            bool first = _scene == null;
            (_scene, _player, _bounds, _shown) = (scene, player, scene.Bounds, what);
            _time = Math.Min(_time, player.Seconds);
            _view?.Show(scene);
            if (first) _orbit.Frame(_bounds, true);
            _followed = null;
            ShowTime();
            RefreshPose();
            await PoseAgainAsync();
        }
        catch (Exception ex) { if (version == _version) PreviewText.Text = ex.Message; }
        finally
        {
            try { File.Delete(file); } catch (IOException ex) { App.Log($"animation preview: {ex.Message}"); }
            if (version == _version) PreviewBusy.IsActive = false;
        }
    }

    private void Hook(bool on)
    {
        if (on == _hooked) return;
        _hooked = on;
        if (on) CompositionTarget.Rendering += Tick;
        else CompositionTarget.Rendering -= Tick;
    }

    private async void Tick(object? sender, object e)
    {
        var now = (e as RenderingEventArgs)?.RenderingTime ?? TimeSpan.Zero;
        var passed = (float)Math.Clamp((now - _last).TotalSeconds, 0, 0.1);
        _last = now;
        if (!_playing || _player is not { Seconds: > 0 } player || _posing) return;
        _time += passed;
        if (_time > player.Seconds) _time %= player.Seconds;
        ShowTime();
        await PoseAsync();
    }

    /// <summary>Shows the model at the time now.</summary>
    private async Task PoseAsync()
    {
        if (_player is not { } player || _posing) return;
        _posing = true;
        try
        {
            var t = _time;
            await Task.Run(() => player.Pose(t));
            if (player == _player && _view is { Shown: true } view) 
            {
                player.Apply(view);
                _frames++;
                Follow(player);
                ShowJoints();
            }
        }
        catch (Exception ex)
        {
            App.Log($"animation: {ex}");
            PreviewText.Text = ex.Message;
            _player = null;
        }
        finally { _posing = false; }
    }

    private System.Numerics.Vector3? _followed;

    /// <summary>Keeps someone who walks over the ground in the view.</summary>
    private void Follow(ClipPlayer player)
    {
        if (GroundButton.IsChecked != true || player.Bone(Posing.Body)?.At is not { } at) { _followed = null; return; }
        if (_followed is { } from) _orbit.Follow(new(at.X - from.X, 0, at.Z - from.Z));
        _followed = at;
    }

    private void ShowTime()
    {
        _filling = true;
        var length = _player?.Seconds ?? 0;
        PlayButton.IsEnabled = TimeSlider.IsEnabled = length > 0;
        TimeSlider.Maximum = Math.Max(length, 0.001);
        TimeSlider.Value = _time;
        ShowKeys();
        TimeText.Text = length > 0 ? $"{_time:0.00} / {length:0.00} s" : "";
        PlayIcon.Glyph = _playing ? "\uE769" : "\uE768";
        _filling = false;
    }

    private void Play_Click(object sender, RoutedEventArgs e)
    {
        _playing = !_playing;
        ShowTime();
        ShowJoints();
    }

    private async void TimeSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_filling) return;
        _playing = false;
        _time = (float)e.NewValue;
        ShowTime();
        // the last place it is drawn to counts
        do await PoseAsync(); while (!_posing && _time != (float)TimeSlider.Value);
    }

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(App.Settings.ShowGrid, out var grid);
        ViewportHost.Children.Insert(0, _viewport);
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
        _view = new PersonView(_viewport, grid);
        _gizmo = new TransformGizmo { Mode = GizmoMode.Turn };
        _viewport.Items.Add(_gizmo.Root);
        // the view went with the page that was left
        if (_scene != null) { _view.Show(_scene); _ = PoseAsync(); }
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _view = null;
        _gizmo = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

#if DEBUG
    private async Task<string> Settled()
    {
        for (int i = 0; i < 1200 && (PreviewBusy.IsActive || ClipsHint.Text == "Reading…" || LoadingPanel.Visibility == Visibility.Visible); i++) await Task.Delay(100);
        return $"{ClipList.Items.Count} clips; {_clip?.Name ?? "none"} {_clip?.Length}; shows {_player?.Seconds ?? 0:0.000} s; start {StartBox.Value} end {EndBox.Value} speed {SpeedBox.Value} loop {LoopBox.Value} in place {PlaceSwitch.IsOn}; " +
               $"import {ImportText.Text} {ImportBox.SelectedItem}; changed {_edits.Changes.Count}, unsaved {_edits.Unsaved}, undo {UndoButton.IsEnabled} redo {RedoButton.IsEnabled}; {ClipText.Text} {PreviewText.Text}";
    }

    /// <summary>
    /// `find|WORDS`; `open|DICTIONARY[|CLIP]`; `clip|NAME`; `start`, `end`, `speed`, `loop`, `place` with a value; `import|FILE`; `animation|N`; `unimport`; `reset`; `undo`; `redo`;
    /// `who|0 or 1`; `ground`; `at|SECONDS` stops there; `play|SECONDS` plays and counts pictures; `side|DEGREES` looks from there; `export|FILE`; `save`; `reload`; `state`.
    /// </summary>
    internal async Task<string> TestAsync(string[] a)
    {
        static double D(string s) => double.Parse(s, CultureInfo.InvariantCulture);
        for (int i = 0; i < 6000 && _all == null; i++) await Task.Delay(100);
        switch (a[0])
        {
            case "find":
                SearchBox.Text = a[1];
                Filter();
                return $"{CountText.Text}; {(DictionaryList.Items.FirstOrDefault() as ClipGroup)?.Name}";
            case "open": await OpenAsync(a[1], a.Length > 2 ? a[2] : null); break;
            case "clip": ClipList.SelectedItem = ((List<GameClip>)ClipList.ItemsSource).Find(c => c.Name == a[1]); break;
            case "start": StartBox.Value = D(a[1]); break;
            case "end": EndBox.Value = D(a[1]); break;
            case "speed": SpeedBox.Value = D(a[1]); break;
            case "loop": LoopBox.Value = D(a[1]); break;
            case "place": PlaceSwitch.IsOn = a[1] == "on"; break;
            case "import":
                await ImportAsync(a[1]);
                return $"{_file?.Animations.Count} animations, {_file?.Bones.Count} bones known; {await Settled()}";
            case "animation": ImportBox.SelectedIndex = (int)D(a[1]); break;
            case "unimport": RemoveImport_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "who": CharacterBox.SelectedIndex = (int)D(a[1]); break;
            case "someone": _everyone ??= await Backend.CharactersAsync(); Someone(_everyone.First(c => c.Name == a[1])); break;
            case "mirror": MirrorButton.IsChecked = a[1] == "on"; Mirror_Click(this, null!); break;
            case "reverse": ReverseButton.IsChecked = a[1] == "on"; Reverse_Click(this, null!); break;
            case "often": await OftenAsync(KnownClip.All.First(k => k.Title == a[1])); break;
            case "all": All_Click(this, null!); break;
            case "new":
                if (!NameFits(a[1])) return "the name doesn't fit";
                AddClip(a[1]);
                break;
            case "line": return ScriptLine();
            case "clips": return string.Join("; ", Clips.Select(c => $"{c.Label} {c.Length}"));
            case "pose": return await TestPoseAsync(a);
            case "ground": GroundButton.IsChecked = GroundButton.IsChecked != true; Ground_Click(this, null!); break;
            case "at":
                await Settled();
                TimeSlider.Value = D(a[1]);
                await Task.Delay(300);
                break;
            case "play":
                await Settled();
                _playing = true;
                var (from, clock) = (_frames, Stopwatch.StartNew());
                await Task.Delay((int)(D(a[1]) * 1000));
                return $"{(_frames - from) / clock.Elapsed.TotalSeconds:0.0} pictures a second, at {TimeText.Text}";
            case "side":
                _orbit.TestLook(_bounds, (float)(D(a[1]) * Math.PI / 180), 1.1f);
                await Task.Delay(300);
                break;
            case "export":
                await ExportAsync(a[1]);
                return $"{new FileInfo(a[1]).Length} bytes";
            case "save":
                await SaveAsync();
                return string.Join("; ", Directory.EnumerateFiles(EditMod.Folder, "*", SearchOption.AllDirectories).Select(f => $"{Path.GetRelativePath(EditMod.Folder, f)} {new FileInfo(f).Length}"));
            case "reload": await ReloadAsync(); break;
            case "state": break;
            default: throw new ToolException($"No animation step {a[0]}");
        }
        return await Settled();
    }
#endif
}
