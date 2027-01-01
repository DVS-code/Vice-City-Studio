using System.ComponentModel;
using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Foundation;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>A line in one of the page's lists.</summary>
public sealed class SoundRow(object item, string title, string detail = "") : INotifyPropertyChanged
{
    internal const string Play = "", Stop = "";

    public object Item { get; } = item;
    public string Title { get; } = title;

    private string _detail = detail;
    public string Detail { get => _detail; set { if (_detail != value) { _detail = value; Tell(nameof(Detail)); } } }

    private double _mark;
    public double Mark { get => _mark; set { if (_mark != value) { _mark = value; Tell(nameof(Mark)); } } }

    private string _glyph = Play;
    public string Glyph { get => _glyph; set { if (_glyph != value) { _glyph = value; Tell(nameof(Glyph)); } } }

    private void Tell(string name) => PropertyChanged?.Invoke(this, new(name));
    public event PropertyChangedEventHandler? PropertyChanged;
}

/// <summary>What the game's vehicles sound like: another one's sounds, or sound files in place of the game's recordings.</summary>
public sealed partial class SoundsPage : Page
{
    private readonly SoundEdits _edits = new();
    private readonly MediaPlayer _player = new() { AudioCategory = MediaPlayerAudioCategory.Media };
    private SoundIndex _index = new();
    private Dictionary<string, string> _names = new();
    /// <summary>What a swap's From starts with when it names an engine that no car has (gta6ts-core sounds::SPARE).</summary>
    private const string Spare = "engine:";
    private string NameOf(string from) => from.StartsWith(Spare, StringComparison.Ordinal) ? "a spare engine" : _names.GetValueOrDefault(from, from);
    private List<SoundRow> _cars = new(), _slots = new(), _sounds = new();
    /// <summary>Object → the vehicles that have it, in any slot.</summary>
    private Dictionary<string, List<string>> _users = new();
    private Dictionary<string, List<string>> _heardIn = new();

    private bool _opened, _filling;
    /// <summary>What is played: a row's recording, or the game's or the new one on the right.</summary>
    private (string Key, bool Was)? _playing;
    private int _wanted;
    private SoundLook? _now;
    private double _length;

    public SoundsPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        _player.MediaEnded += (_, _) => DispatcherQueue.TryEnqueue(Stop);
        _player.MediaFailed += (_, e) => DispatcherQueue.TryEnqueue(() => { Stop(); Wrong($"It can't be played: {e.ErrorMessage}"); });
        Unloaded += (_, _) => { if (!IsLoaded) Stop(); };
        _edits.Altered += Altered;
        Mod.Bind(this, SaveAsync, () => { _edits.Load(EditMod.Folder); if (_index != null) { NewCar(); Find(); Marks(); } return Task.CompletedTask; });
        _edits.Load(EditMod.Folder);
    }

    private string? _asked;

    private void ShowAsked()
    {
        if (_asked is not { } name || _cars.FirstOrDefault(r => r.Detail == name) is not { } row) return;
        _asked = null;
        CarBox.Text = "";
        Find();
        CarList.SelectedItem = row;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        // from the Car Tuning Shop, with its car
        if (e.Parameter is string asked && e.NavigationMode == NavigationMode.New) _asked = asked;
        // the other pages change a mod's sounds too
        _edits.Refresh(EditMod.Folder);
        if (_opened) ShowAsked();
        if (_opened || !App.Settings.GameFolderValid) return;
        _opened = true;
        Busy("Reading the game's sounds…");
        try
        {
            var vehicles = Vehicles.AllAsync();
            _index = await Sounds.IndexAsync(Busy);
            _names = new();
            foreach (var v in await vehicles) _names[$"{Vehicles.Joaat(v.Name):x8}"] = v.Title;
            _users = new();
            foreach (var car in _index.Cars.Where(c => _names.ContainsKey(c.Hash)))
                foreach (var o in car.Slots.Values.Distinct()) (_users.TryGetValue(o, out var l) ? l : _users[o] = new()).Add(car.Hash);
            _heardIn = new();
            foreach (var (o, list) in _index.Objects)
                foreach (int i in list) (_heardIn.TryGetValue(_index.Recordings[i].Key, out var l) ? l : _heardIn[_index.Recordings[i].Key] = new()).Add(o);
            var cars = _index.Cars.Where(c => c.Slots.Count > 0).ToDictionary(c => c.Hash);
            _cars = (await vehicles).Where(v => cars.ContainsKey($"{Vehicles.Joaat(v.Name):x8}")).Select(v => new SoundRow(cars[$"{Vehicles.Joaat(v.Name):x8}"], v.Title, v.Name)).ToList();
            NewCar();
            CarBox.IsEnabled = true;
            Find();
            Marks();
            CarList.SelectedItem = _cars.FirstOrDefault(r => r.Mark > 0) ?? _cars.FirstOrDefault();
            ShowAsked();
        }
        catch (Exception ex)
        {
            _opened = false;
            App.Log($"sounds: {ex}");
            ViewError.Title = "The sounds can't be read";
            ViewError.Message = ex.Message;
            ViewError.IsOpen = true;
        }
        finally
        {
            Busy(null);
        }
    }

    /// <summary>The new car of the open mod, when it has a sound of its own, first in the list of cars.</summary>
    private void NewCar()
    {
        _cars.RemoveAll(r => r.Item is SoundCar c && c.Hash == _newCar);
        if (_newCar != null) _names.Remove(_newCar);
        _newCar = EngineSounds.VoiceOf(EditMod.Folder);
        if (_newCar == null || _index!.Cars.FirstOrDefault(c => c.Hash == _newCar) is not { } sound || PartProject.CarOf(EditMod.Folder).AddOn is not { } name) { _newCar = null; return; }
        _names[_newCar] = name;
        _cars.Insert(0, new SoundRow(sound, name, "Your new car"));
    }

    private string? _newCar;

    private void Busy(string? text)
    {
        if (!DispatcherQueue.HasThreadAccess) { DispatcherQueue.TryEnqueue(() => { if (BusyPanel.Visibility == Visibility.Visible) Busy(text); }); return; }
        BusyPanel.Visibility = text == null ? Visibility.Collapsed : Visibility.Visible;
        BusyText.Text = text ?? "";
    }

    // ---------- names ----------

    private static readonly Dictionary<string, string> SlotNames = new()
    {
        ["engine"] = "Engine", ["electricengine"] = "Electric motor", ["horn"] = "Horn", ["siren"] = "Siren", ["turbo"] = "Turbo", ["supercharger"] = "Supercharger", ["transmission"] = "Gearbox",
        ["brakes"] = "Brakes", ["wheels"] = "Tyres", ["suspension"] = "Suspension", ["doors"] = "Doors", ["windows"] = "Windows", ["convertibleroof"] = "Roof", ["wipers"] = "Wipers",
        ["reversewarning"] = "Reverse warning", ["alarm"] = "Alarm", ["interior"] = "Inside", ["radio"] = "Radio", ["wind"] = "Wind", ["rain"] = "Rain", ["water"] = "Water", ["passby"] = "Driving past",
        ["clatter"] = "Rattling", ["enginecooling"] = "Engine cooling down", ["enginedamage"] = "Engine damage", ["damage"] = "Damage", ["collision"] = "Crashes", ["lights"] = "Lights breaking", ["fire"] = "Fire",
        ["explosion"] = "Explosion", ["bicycledrivetrain"] = "Chain and gears", ["occlusion"] = "Muffling", ["reflections"] = "Echo"
    };

    private static string SlotName(string slot) => SlotNames.GetValueOrDefault(slot, slot);
    private static int Order(string slot) => SlotNames.Keys.ToList().IndexOf(slot) is >= 0 and var i ? i : 99;

    private static readonly (string Start, string Title)[] Parts =
    {
        ("engine_accel", "Engine, speeding up"), ("exhaust_accel", "Exhaust, speeding up"), ("engine_decel", "Engine, slowing down"), ("exhaust_decel", "Exhaust, slowing down"),
        ("engine_idle", "Engine, idling"), ("exhaust_idle", "Exhaust, idling"), ("start_up", "Starting"), ("startup", "Starting"), ("shut_down", "Switching off"), ("shutdown", "Switching off")
    };

    /// <summary>The banks shared by all vehicles, by how their names start.</summary>
    private static readonly (string Start, string Title)[] Banks =
    {
        ("vehicles.hotwiring", "Hotwiring"), ("vehicles.ignition", "Ignition"), ("vehicles.horns", "Horn"), ("horn_electric", "Electric horn"), ("vehicles.alarms", "Alarm"), ("vehicles.sirens", "Siren"),
        ("vehicles.brakes", "Brakes"), ("vehicles.doors", "Door"), ("vehicles.tires", "Tyre"), ("vehicles.surfaces", "Road"), ("vehicles.rain", "Rain"), ("vehicles.theft", "Breaking in"), ("vehicles.extras", "Extra"),
        ("vehicles.transmission", "Gearbox"), ("transmission", "Gearbox"), ("vehicle.speed.wind", "Wind"), ("vehicle.pass", "Driving past"), ("vehicles.pass", "Driving past"), ("vehicles.tail", "Light breaking"),
        ("vehicles.collision", "Crash"), ("vehicles.cars.collision", "Crash"), ("vehicles.motorbikes.collision", "Crash"), ("vehicles.boats.collision", "Crash"), ("vehicles_collision", "Crash"),
        ("damage_core", "Damage"), ("veh_bicycle", "Bicycle"), ("vehicles.bicycle", "Bicycle bell"), ("veh_glass", "Glass"), ("ev_motor", "Electric motor")
    };

    private static string Kind(Recording r)
    {
        if (r.Name != null && Parts.FirstOrDefault(p => r.Name.StartsWith(p.Start, StringComparison.Ordinal)).Title is { } part) return part;
        if (r.Ramp) return r.RpmTo > r.RpmFrom * 1.3 ? "Engine, speeding up" : r.RpmTo * 1.3 < r.RpmFrom ? "Engine, slowing down" : "Engine, idling";
        var bank = r.Bank[(r.Bank.IndexOf('/') + 1)..];
        if (Banks.FirstOrDefault(b => bank.StartsWith(b.Start, StringComparison.Ordinal)).Title is { } shared) return shared;
        return bank.Contains("clatter") ? "Rattling" : r.Bank.StartsWith("core.vehicles.engines/", StringComparison.Ordinal) ? "Engine sound" : "Sound";
    }

    private static string Detail(Recording r)
    {
        var text = $"{Number(r.Seconds, r.Seconds < 10 ? "0.0#" : "0.0")} s";
        if (r.Ramp) text += $", {r.RpmFrom:N0} to {r.RpmTo:N0} rpm";
        return r.Looped ? text + ", goes round and round" : text;
    }

    private static string Number(double v, string format) => v.ToString(format, CultureInfo.CurrentCulture);

    // ---------- vehicles ----------

    private void CarBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => Find();

    private static bool Fits(SoundRow r, string text) => text.Split(' ', StringSplitOptions.RemoveEmptyEntries).All(w =>
        r.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || r.Detail.Contains(w, StringComparison.OrdinalIgnoreCase));

    private void Find()
    {
        var was = CarList.SelectedItem;
        var found = _cars.Where(r => Fits(r, CarBox.Text)).ToList();
        _filling = true;
        CarList.ItemsSource = found;
        CarList.SelectedItem = was is SoundRow row && found.Contains(row) ? row : null;
        _filling = false;
    }

    private SoundCar? _car;
    private string? Slot => (SlotList.SelectedItem as SoundRow)?.Item as string;
    private Recording? Sound => (SoundList.SelectedItem as SoundRow)?.Item as Recording;

    private void CarList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        // the one that is open stays open while others are searched for
        if (_filling || (CarList.SelectedItem as SoundRow)?.Item is not SoundCar car || car == _car) return;
        _car = car;
        CarList.ScrollIntoView(CarList.SelectedItem);
        AllButton.IsEnabled = true;
        var slot = Slot;
        _slots = car.Slots.Keys.OrderBy(Order).Select(s => new SoundRow(s, SlotName(s))).ToList();
        Marks();
        _filling = true;
        SlotList.ItemsSource = _slots;
        _filling = false;
        SlotList.SelectedItem = _slots.FirstOrDefault(r => (string)r.Item == slot) ?? _slots.FirstOrDefault(r => r.Mark > 0) ?? _slots.FirstOrDefault();
    }

    /// <summary>What is heard in a slot now.</summary>
    private string? ObjectIn(SoundCar car, string slot)
    {
        var from = _edits.From(car.Hash, slot);
        // an engine no car has (a converted car's, gta6ts-core sounds::SPARE)
        if (from != null && from.StartsWith(Spare, StringComparison.Ordinal)) return from[Spare.Length..];
        return (from == null ? null : _index.Cars.FirstOrDefault(c => c.Hash == from)?.Slots.GetValueOrDefault(slot)) ?? car.Slots.GetValueOrDefault(slot);
    }

    private IEnumerable<Recording> HeardIn(SoundCar car, string slot) =>
        ObjectIn(car, slot) is { } o && _index.Objects.TryGetValue(o, out var l) ? l.Select(i => _index.Recordings[i]) : Array.Empty<Recording>();

    private void Marks()
    {
        var changed = _edits.Changes.Select(c => c.Key).ToHashSet();
        var objects = changed.SelectMany(k => _heardIn.GetValueOrDefault(k) ?? new()).ToHashSet();
        var swapped = _edits.Swaps.Select(s => s.Car).ToHashSet();
        foreach (var r in _cars)
        {
            var car = (SoundCar)r.Item;
            r.Mark = swapped.Contains(car.Hash) || objects.Count > 0 && car.Slots.Values.Any(objects.Contains) ? 1 : 0;
        }
        if (_car == null) return;
        foreach (var r in _slots)
        {
            var slot = (string)r.Item;
            var from = _edits.From(_car.Hash, slot);
            int n = HeardIn(_car, slot).Count();
            r.Detail = from != null ? $"From {NameOf(from)}" : n == 1 ? "1 recording" : $"{n} recordings";
            r.Mark = from != null || HeardIn(_car, slot).Any(x => changed.Contains(x.Key)) ? 1 : 0;
        }
        foreach (var r in _sounds)
        {
            var sound = (Recording)r.Item;
            var change = _edits.Of(sound.Key);
            r.Mark = change == null ? 0 : 1;
            r.Detail = change?.Title ?? Detail(sound);
        }
    }

    private void Altered()
    {
        Mod.Unsaved = _edits.Unsaved;
        UndoButton.IsEnabled = _edits.CanUndo;
        RedoButton.IsEnabled = _edits.CanRedo;
        FillSlot(keep: true);
        Marks();
        FillSound();
    }

    private void Undo_Click(object sender, RoutedEventArgs e) => _edits.Undo();
    private void Redo_Click(object sender, RoutedEventArgs e) => _edits.Redo();

    // ---------- a slot ----------

    private string? _shownObject;

    private void SlotList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling) return;
        FillSlot(keep: false);
        Marks();
        FillSound();
    }

    private void FillSlot(bool keep)
    {
        SlotHeader.Visibility = _car != null && Slot != null ? Visibility.Visible : Visibility.Collapsed;
        if (_car == null || Slot is not { } slot)
        {
            (_sounds, _shownObject) = (new(), null);
            SoundList.ItemsSource = null;
            return;
        }
        var from = _edits.From(_car.Hash, slot);
        SlotTitle.Text = from == null ? SlotName(slot) : $"{SlotName(slot)} from {NameOf(from)}";
        OwnButton.Visibility = from == null ? Visibility.Collapsed : Visibility.Visible;
        var o = ObjectIn(_car, slot);
        if (keep && o == _shownObject) return;
        _shownObject = o;
        // a vehicle's own ones first, in the order of what an engine does
        var rows = new List<SoundRow>();
        var list = HeardIn(_car, slot).Select(r => (Sound: r, Kind: Kind(r))).OrderBy(r => r.Sound.Bank.StartsWith("core.vehicles.engines/", StringComparison.Ordinal) ? 0 : 1)
            .ThenBy(r => Array.FindIndex(Parts, p => p.Title == r.Kind) is >= 0 and var i ? i : 99).ThenBy(r => r.Kind, StringComparer.Ordinal).ThenBy(r => r.Sound.Name, StringComparer.Ordinal).ToList();
        foreach (var group in list.GroupBy(r => r.Kind))
        {
            int n = 0;
            foreach (var r in group) rows.Add(new(r.Sound, group.Count() > 1 ? $"{group.Key} {++n}" : group.Key));
        }
        _sounds = rows;
        _filling = true;
        SoundList.ItemsSource = rows;
        _filling = false;
        var changed = rows.FirstOrDefault(r => _edits.Of(((Recording)r.Item).Key) != null);
        SoundList.SelectedItem = changed ?? rows.FirstOrDefault();
    }

    private void Like_Click(object sender, RoutedEventArgs e)
    {
        if (_car is { } car && Slot is { } slot) Choose(LikeButton, $"{SlotName(slot)} from", c => c.Slots.TryGetValue(slot, out var o) && o != car.Slots[slot], c => _edits.Set(car.Hash, new[] { slot }, c.Hash));
    }

    private void All_Click(object sender, RoutedEventArgs e)
    {
        if (_car is not { } car) return;
        Choose(AllButton, "Sounds like", c => c != car && c.Slots.Keys.Any(car.Slots.ContainsKey), c =>
        {
            _edits.Set(car.Hash, car.Slots.Keys.Where(c.Slots.ContainsKey), c.Hash);
            var missing = car.Slots.Keys.Where(s => !c.Slots.ContainsKey(s)).Select(s => SlotName(s).ToLowerInvariant()).ToList();
            if (missing.Count > 0) Mod.Show(InfoBarSeverity.Informational, $"Sounds like {_names[c.Hash]}", $"It has no sounds of its own for: {string.Join(", ", missing)}.");
        }, own: () => _edits.Set(car.Hash, car.Slots.Keys, null), hasOwn: _edits.Swaps.Any(s => s.Car == car.Hash));
    }

    private void Own_Click(object sender, RoutedEventArgs e)
    {
        if (_car != null && Slot is { } slot) _edits.Set(_car.Hash, new[] { slot }, null);
    }

#if DEBUG
    private ListView? _testList;
#endif

    /// <summary>A list of vehicles to choose one from.</summary>
    private void Choose(FrameworkElement at, string title, Func<SoundCar, bool> fits, Action<SoundCar> chosen, Action? own = null, bool hasOwn = false)
    {
        var all = _cars.Where(r => fits((SoundCar)r.Item)).Select(r => new SoundRow(r.Item, r.Title, r.Detail)).ToList();
        var flyout = new Flyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedLeft };
        var list = new ListView { ItemTemplate = (DataTemplate)Resources["SoundRowTemplate"], ItemsSource = all, Height = 420, Margin = new(-8, 0, -8, 0) };
        var box = new AutoSuggestBox { PlaceholderText = "Search vehicles", QueryIcon = new SymbolIcon(Symbol.Find) };
        box.TextChanged += (_, _) => list.ItemsSource = all.Where(r => Fits(r, box.Text)).ToList();
        list.SelectionChanged += (_, _) =>
        {
            if (list.SelectedItem is not SoundRow r) return;
            flyout.Hide();
            chosen((SoundCar)r.Item);
        };
        var panel = new StackPanel { Width = 300, Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = title, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        panel.Children.Add(box);
        if (hasOwn)
        {
            var back = new Button { Content = "Its own sounds again", HorizontalAlignment = HorizontalAlignment.Stretch };
            back.Click += (_, _) => { flyout.Hide(); own!(); };
            panel.Children.Add(back);
        }
        panel.Children.Add(list);
        flyout.Content = panel;
        flyout.ShowAt(at);
#if DEBUG
        _testList = list;
#endif
    }

    // ---------- a recording ----------

    private void SoundList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!_filling) FillSound();
    }

    private async void FillSound()
    {
        var sound = Sound;
        ExportButton.IsEnabled = sound != null;
        SoundCard.Visibility = sound == null ? Visibility.Collapsed : Visibility.Visible;
        int turn = ++_wanted;
        if (sound == null) return;
        var change = _edits.Of(sound.Key);
        SoundTitle.Text = ((SoundRow)SoundList.SelectedItem).Title;
        SoundUsers.Text = UsersOf(sound);
        WasText.Text = $"In the game: {Detail(sound)}";
        ReplaceButton.IsEnabled = GainSlider.IsEnabled = sound.CanReplace;
        ReplaceButton.Content = change?.Source == null ? "Replace with a file…" : "Another file…";
        ResetButton.IsEnabled = change != null;
        NowText.Visibility = NowPlay.Visibility = NowBox.Visibility = change == null ? Visibility.Collapsed : Visibility.Visible;
        FilePanel.Visibility = change?.Source == null ? Visibility.Collapsed : Visibility.Visible;
        SpeedPanel.Visibility = sound.Ramp ? Visibility.Visible : Visibility.Collapsed;
        SoundError.IsOpen = false;
        _now = null;
        bool rises = sound.RpmTo >= sound.RpmFrom;
        RisingItem.Content = sound.Ramp && Math.Abs(sound.RpmTo!.Value / sound.RpmFrom!.Value - 1) < 0.15 ? "goes through these speeds" : rises ? "speeds up" : "slows down";
        _filling = true;
        GainSlider.Value = change?.Gain ?? 0;
        GainSlider.Header = change is { Gain: not 0 } ? $"Loudness: {change.Gain:+0;-0} dB" : change?.Source == null ? "Loudness: the game's" : "Loudness: as in the file";
        FromBox.Value = change?.From ?? 0;
        ToBox.Value = change?.To ?? double.NaN;
        SpeedBox.SelectedIndex = change?.Steady != null ? 1 : 0;
        ShowSpeeds(change, sound);
        _filling = false;
        if (_playing is { } p && p.Key != sound.Key) Stop();

        try
        {
            var was = await Sounds.OwnAsync(sound);
            if (turn != _wanted) return;
            Draw(WasShape, was);
            if (change == null) return;
            NowText.Text = change.Title ?? "Yours";
            if (change.Source != null && !Sounds.HasSource(change)) { Draw(NowShape, null); Wrong($"{change.Title} isn't on this PC. What was made from it stays in the mod."); return; }
            if (change.Source != null)
            {
                _length = (await Sounds.SourceAsync(change)).Seconds;
                if (turn != _wanted) return;
                _filling = true;
                FromBox.Maximum = ToBox.Maximum = Math.Round(_length, 2);
                if (change.To == null) ToBox.Value = Math.Round(_length, 2);
                _filling = false;
            }
            NowBusy.Visibility = Visibility.Visible;
            // not for every step of a slider that is dragged
            await Task.Delay(250);
            if (turn != _wanted) return;
            var now = await Sounds.TryAsync(change);
            if (turn != _wanted) return;
            _now = now;
            Draw(NowShape, now);
            NowText.Text = $"{change.Title ?? "Yours"}: {Number(now.Seconds, "0.0#")} s{(now.RpmFrom == null ? "" : $", {now.RpmFrom:N0} to {now.RpmTo:N0} rpm")}{(now.Limited ? ", as loud as it can be" : "")}";
        }
        catch (Exception ex)
        {
            if (turn != _wanted) return;
            App.Log($"sounds: {sound.Key}: {ex}");
            Draw(NowShape, null);
            Wrong(ex.Message);
        }
        finally
        {
            if (turn == _wanted) NowBusy.Visibility = Visibility.Collapsed;
        }
    }

    private void Wrong(string text)
    {
        SoundError.Message = text;
        SoundError.IsOpen = true;
    }

    private void ShowSpeeds(SoundChange? change, Recording sound)
    {
        bool steady = SpeedBox.SelectedIndex == 1;
        RpmFromBox.Header = steady ? "Speed, rpm" : "From, rpm";
        RpmFromBox.Value = steady ? change?.Steady ?? 3000 : change?.RpmFrom ?? sound.RpmFrom ?? 0;
        RpmToBox.Value = change?.RpmTo ?? sound.RpmTo ?? 0;
        RpmToBox.Visibility = steady ? Visibility.Collapsed : Visibility.Visible;
        SecondColumn.Width = steady ? new(0) : new(1, GridUnitType.Star);
        SpeedNote.Text = steady ? "The other speeds are made from this one." : "About the speeds at the start and at the end of the file. What is between them is found by listening.";
    }

    private string UsersOf(Recording sound)
    {
        var cars = (_heardIn.GetValueOrDefault(sound.Key) ?? new()).SelectMany(o => _users.GetValueOrDefault(o) ?? new()).Distinct().Select(c => _names[c]).OrderBy(n => n, StringComparer.CurrentCultureIgnoreCase).ToList();
        if (cars.Count <= 1) return cars.Count == 0 ? "" : $"Only {cars[0]} has it.";
        if (cars.Count == _cars.Count) return "Every vehicle has it, so it changes for all.";
        return cars.Count <= 5 ? $"It changes for all that have it: {string.Join(", ", cars)}." : $"It changes for all {cars.Count} vehicles that have it: {string.Join(", ", cars.Take(3))} and others.";
    }

    private static void Draw(Microsoft.UI.Xaml.Shapes.Path shape, SoundLook? look)
    {
        shape.Data = null;
        if (look == null || look.Outline.Length < 2) return;
        var figure = new PathFigure { StartPoint = new(0, 1 - Math.Max(look.Outline[0], 0.01)), IsClosed = true };
        var line = new PolyLineSegment();
        for (int i = 1; i < look.Outline.Length; i++) line.Points.Add(new(i, 1 - Math.Max(look.Outline[i], 0.01)));
        for (int i = look.Outline.Length - 1; i >= 0; i--) line.Points.Add(new(i, 1 + Math.Max(look.Outline[i], 0.01)));
        figure.Segments.Add(line);
        // two corners that aren't seen keep the height: a quiet sound looks quiet
        var group = new GeometryGroup();
        var geometry = new PathGeometry();
        geometry.Figures.Add(figure);
        group.Children.Add(geometry);
        group.Children.Add(new RectangleGeometry { Rect = new Rect(0, 0, 0.01, 0.001) });
        group.Children.Add(new RectangleGeometry { Rect = new Rect(0, 1.999, 0.01, 0.001) });
        shape.Data = group;
    }

    private void Change(Func<SoundChange, SoundChange> how, bool step = true)
    {
        if (_filling || Sound is not { } sound) return;
        var was = _edits.Of(sound.Key) ?? new SoundChange(sound.Bank, sound.Id);
        var now = how(was);
        if (now != was) _edits.Set(now, step);
    }

    private (string Key, DateTime At) _dragged;

    private void GainSlider_ValueChanged(object sender, Microsoft.UI.Xaml.Controls.Primitives.RangeBaseValueChangedEventArgs e)
    {
        if (_filling || Sound is not { } sound) return;
        // one step to undo for one movement
        bool step = _dragged.Key != sound.Key || DateTime.UtcNow - _dragged.At > TimeSpan.FromSeconds(1);
        _dragged = (sound.Key, DateTime.UtcNow);
        Change(c => c with { Gain = e.NewValue }, step);
    }

    private void Box_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (_filling || double.IsNaN(args.NewValue)) { if (!_filling) FillSound(); return; }
        double v = args.NewValue;
        if (sender == FromBox) Change(c => c with { From = Math.Min(v, Math.Max(0, (c.To ?? _length) - 0.05)) });
        else if (sender == ToBox) Change(c => c with { To = v >= _length - 0.011 ? null : Math.Max(v, c.From + 0.05) });
        else if (sender == RpmToBox) Change(c => c with { RpmTo = v });
        else Change(c => SpeedBox.SelectedIndex == 1 ? c with { Steady = v } : c with { RpmFrom = v });
    }

    private void SpeedBox_SelectionChanged(object sender, SelectionChangedEventArgs e) =>
        Change(c => c with { Steady = SpeedBox.SelectedIndex == 1 ? c.Steady ?? 3000 : null });

    private async void Replace_Click(object sender, RoutedEventArgs e)
    {
        if (Sound is not { } sound) return;
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var x in new[] { ".wav", ".mp3", ".ogg", ".flac", ".m4a", ".aac", ".aiff", ".aif" }) picker.FileTypeFilter.Add(x);
        if (await picker.AskFileAsync() is { } file) await ReplaceAsync(sound, file.Path);
    }

    private async Task ReplaceAsync(Recording sound, string path)
    {
        try
        {
            var source = await Sounds.TakeAsync(path);
            var change = new SoundChange(sound.Bank, sound.Id) { Source = source, Title = Path.GetFileName(path), Gain = _edits.Of(sound.Key)?.Gain ?? 0 };
            await Sounds.SourceAsync(change);
            _edits.Set(change);
        }
        catch (Exception ex)
        {
            App.Log($"sounds: {path}: {ex}");
            if (Sound == sound) Wrong($"{Path.GetFileName(path)}: {ex.Message}");
        }
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (Sound is { } sound) _edits.Reset(sound.Key);
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (Sound is not { } sound || _car == null) return;
        var title = $"{_names[_car.Hash]} {SoundTitle.Text}".Replace(",", "");
        var picker = new FileSavePicker { SuggestedFileName = string.Concat(title.Split(Path.GetInvalidFileNameChars())) };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("Sound", new List<string> { ".wav" });
        if (await picker.AskFileAsync() is not { } file) return;
        try
        {
            File.Copy((_now ?? await Sounds.OwnAsync(sound)).File, file.Path, true);
            Mod.Show(InfoBarSeverity.Success, "Exported", file.Path);
        }
        catch (Exception ex)
        {
            Mod.Show(InfoBarSeverity.Error, "Not exported", ex.Message);
        }
    }

    // ---------- listening ----------

    private void RowPlay_Click(object sender, RoutedEventArgs e)
    {
        var row = (SoundRow)((FrameworkElement)sender).Tag;
        var sound = (Recording)row.Item;
        bool playing = row.Glyph == SoundRow.Stop;
        SoundList.SelectedItem = row;
        if (playing) Stop();
        else PlayAsync(sound, was: _edits.Of(sound.Key) == null);
    }

    private void WasPlay_Click(object sender, RoutedEventArgs e) => Toggle(true);
    private void NowPlay_Click(object sender, RoutedEventArgs e) => Toggle(false);

    private void Toggle(bool was)
    {
        if (Sound is not { } sound) return;
        if (_playing == (sound.Key, was)) Stop();
        else PlayAsync(sound, was);
    }

    private async void PlayAsync(Recording sound, bool was)
    {
        Stop();
        var now = (sound.Key, was);
        _playing = now;
        Glyphs();
        try
        {
            var look = was ? await Sounds.OwnAsync(sound) : await Sounds.TryAsync(_edits.Of(sound.Key)!);
            if (_playing != now) return;
            _player.IsLoopingEnabled = sound.Looped;
            _player.Source = MediaSource.CreateFromUri(new Uri(look.File));
            _player.Play();
        }
        catch (Exception ex)
        {
            App.Log($"sounds: {sound.Key}: {ex}");
            if (_playing == now) Stop();
            Wrong(ex.Message);
        }
    }

    private void Stop()
    {
        if (_playing == null) return;
        _playing = null;
        _player.Pause();
        _player.Source = null;
        Glyphs();
    }

    private void Glyphs()
    {
        foreach (var r in _sounds) r.Glyph = _playing?.Key == ((Recording)r.Item).Key ? SoundRow.Stop : SoundRow.Play;
        bool here = _playing != null && _playing.Value.Key == Sound?.Key;
        WasGlyph.Glyph = here && _playing!.Value.Was ? SoundRow.Stop : SoundRow.Play;
        NowGlyph.Glyph = here && !_playing!.Value.Was ? SoundRow.Stop : SoundRow.Play;
    }

    private async Task SaveAsync()
    {
        if (!_edits.Unsaved) return;
        await _edits.SaveAsync(EditMod.Folder);
        Mod.Unsaved = _edits.Unsaved;
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        _player.IsMuted = true;
        for (int i = 0; i < 600 && BusyPanel.Visibility == Visibility.Visible; i++) await Task.Delay(100);
        switch (a[1])
        {
            case "car": CarList.SelectedItem = _cars.First(r => r.Detail == a[2]); break;
            case "find": CarBox.Text = a[2]; break;
            case "slot": SlotList.SelectedItem = _slots.First(r => (string)r.Item == a[2]); break;
            case "sound": SoundList.SelectedItem = _sounds.First(r => r.Title == a[2]); SoundList.ScrollIntoView(SoundList.SelectedItem); break;
            case "file": await ReplaceAsync(Sound!, a[2]); break;
            case "gain": GainSlider.Value = double.Parse(a[2]); break;
            case "from": FromBox.Value = double.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "to": ToBox.Value = double.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "steady": SpeedBox.SelectedIndex = 1; RpmFromBox.Value = double.Parse(a[2]); break;
            case "rpm": RpmFromBox.Value = double.Parse(a[2]); RpmToBox.Value = double.Parse(a[3]); break;
            case "play": Toggle(a[2] == "was"); await Task.Delay(700); return $"{_player.PlaybackSession.PlaybackState} {_player.PlaybackSession.Position.TotalSeconds:0.00} of {_player.PlaybackSession.NaturalDuration.TotalSeconds:0.00}, {_player.IsMuted}";
            case "like": Like_Click(this, null!); await Task.Delay(800); break;
            case "all": All_Click(this, null!); await Task.Delay(800); break;
            case "choose": _testList!.SelectedItem = ((List<SoundRow>)_testList.ItemsSource).First(r => r.Detail == a[2]); break;
            case "own": Own_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "undo": _edits.Undo(); break;
            case "redo": _edits.Redo(); break;
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "reload": _edits.Load(EditMod.Folder); break;
        }
        await Task.Delay(400);
        for (int i = 0; i < 300 && NowBusy.Visibility == Visibility.Visible; i++) await Task.Delay(100);
        await Task.Delay(200);
        return $"{(SoundError.IsOpen ? $"ERROR {SoundError.Message} " : "")}{(ViewError.IsOpen ? $"ERROR {ViewError.Message} " : "")}{_cars.Count} cars, {_cars.Count(r => r.Mark > 0)} changed; {(_car == null ? "" : _names[_car.Hash])}: {string.Join(", ", _slots.Select(r => $"{r.Title}{(r.Mark > 0 ? "*" : "")} ({r.Detail})"))}; {SlotTitle.Text}: {_sounds.Count}; {SoundTitle.Text} [{SoundUsers.Text}] {WasText.Text}; {(NowText.Visibility == Visibility.Visible ? NowText.Text : "-")}";
    }
#endif
}
