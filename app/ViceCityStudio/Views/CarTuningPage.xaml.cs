using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.Render;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace GTA6TechStudio.Views;

/// <summary>A kept run in the list: its name and what it made.</summary>
public sealed record KeptRun(string Name, string Figures);

/// <summary>
/// A dyno for the game's cars (<see cref="Handling"/>): the car on the rollers (<see cref="DynoRoom"/>), a run the user starts (<see cref="DynoRun"/>)
/// with its sound and its sheet, sliders for the torque and the gearing, the upgrades the game offers it, and kept runs to compare with. Saving writes the changed numbers into the mod's copy of the handling, for this vehicle's own entry only.
/// </summary>
public sealed partial class CarTuningPage : Page
{
    private List<VehicleInfo> _vehicles = new();
    private VehicleInfo? _vehicle;
    private VehicleHandling? _handling;
    private List<UpgradeSlot> _upgrades = new();
    private TuneProject? _project;
    private TuneDraft _draft = new();
    /// <summary>The run on the sheet (the one being made, or the last one), its tune until it is kept, and how long it pulled.</summary>
    private List<DynoPoint> _live = new();
    private TuneDraft? _liveDraft;
    private float? _liveSeconds;
    /// <summary>The kept run it is compared with.</summary>
    private TuneSlot? _ghost;
    /// <summary>The tyres' radius on the vehicle's model, in metres; null until it has loaded.</summary>
    private float? _tyre;
    private readonly List<Slider> _ratios = new();
    private OrbitCamera? _orbit;
    private CarView? _view;
    private DynoRoom? _room;
    private DynoRun? _run;
    private EngineSource? _synth;
    /// <summary>The recordings of the car shown; null: not read yet, or it has none.</summary>
    private EngineRecordings? _recordings;
    private EnginePlayer? _player;
    private readonly System.Diagnostics.Stopwatch _clock = new();
    private double _last, _still;
    private bool _ticking;
    private bool _filling;
    private bool _slotsChanged;
    /// <summary>The engine or gearbox is shared with other vehicles, so it can't be changed here.</summary>
    private bool _engineLocked, _gearsLocked;
    /// <summary>The vehicle whose handling, upgrades and model have all been read.</summary>
    private string? _opened;
    /// <summary>Other vehicles' changes not saved yet: their handling drafts, and their runs.</summary>
    private readonly Dictionary<string, (VehicleHandling Handling, TuneDraft Draft)> _drafts = new();
    private readonly Dictionary<string, TuneProject> _projects = new();

    public CarTuningPage()
    {
        InitializeComponent();
        NavigationCacheMode = Microsoft.UI.Xaml.Navigation.NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
        VoiceBox.ItemsSource = Voices.Select(v => v.Name).ToList();
        VoiceBox.SelectedIndex = 0;
        InitBackfire();
        ModelBox.Picked += async () =>
        {
            if (_vehicle is not { } vehicle) return;
            Stash();
            if (await OwnModAsync(vehicle)) await OpenVehicleAsync(vehicle); else await ShowVehicleAsync(vehicle);
        };
        Loaded += async (_, _) => { EnsureDyno(); if (_vehicle != null) await ShowVehicleAsync(_vehicle); };
        Unloaded += (_, _) => { if (!IsLoaded) { Quiet(); ReleaseDyno(); } };
    }

    protected override async void OnNavigatedTo(Microsoft.UI.Xaml.Navigation.NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (!App.Settings.GameFolderValid) { HintText.Text = "Set up the game first"; BackfireCard.Visibility = Visibility.Collapsed; return; }
        if (!Mod.Unsaved) ReadBackfire();
        _ = Studio.PrepareAsync();
        _vehicles = (await Vehicles.AllAsync()).Where(v => v.IsCar).ToList();
        FillVehicles();
        // the vehicle open in the other vehicle tools; what is changed on this one is kept (Stash)
        if (ConvertedCars.Vehicle is { } name && name != _vehicle?.Name && _run == null && _vehicles.FirstOrDefault(v => v.Name == name) is { } vehicle)
        {
            if (VehicleList.Items.Contains(vehicle)) { VehicleList.SelectedItem = vehicle; VehicleList.ScrollIntoView(vehicle); }
            else { Stash(); await OwnModAsync(vehicle); await OpenVehicleAsync(vehicle); }
        }
    }

    /// <summary>
    /// A converted car is tuned in its own mod, as it gets its livery there; not while the open mod has changes that aren't saved.
    /// Returns whether the mod was switched, and the vehicle has to be opened (again).
    /// </summary>
    private async Task<bool> OwnModAsync(VehicleInfo vehicle)
    {
        if (Mod.Unsaved || _drafts.Count > 0 || _projects.Count > 0) return false;
        if (ConvertedCars.Shown(vehicle.Name, await ConvertedCars.OfAsync(vehicle)) is not { } car || car.Name == EditMod.Name) return false;
        _vehicle = null;   // so that the switch reads nothing twice
        await Mod.SwitchToAsync(car.Name);
        return true;
    }

    private void FillVehicles()
    {
        var words = SearchBox.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        VehicleList.ItemsSource = _vehicles.Where(v => words.All(w => v.Title.Contains(w, StringComparison.CurrentCultureIgnoreCase) || v.Name.Contains(w, StringComparison.OrdinalIgnoreCase))).ToList();
    }
    private void Search_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) => FillVehicles();

    /// <summary>Whether the sliders differ from what the mod has saved for the vehicle.</summary>
    private bool HandlingChanged => _handling != null && _draft.Fits(_handling) && !_draft.Values(_handling).Same(_handling.Values);

    private async void Vehicle_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || VehicleList.SelectedItem is not VehicleInfo vehicle || vehicle.Name == _vehicle?.Name) return;
        Stash();
        await OwnModAsync(vehicle);
        await OpenVehicleAsync(vehicle);
    }

    /// <summary>Keeps what is changed on the vehicle shown until the mod is saved.</summary>
    private void Stash()
    {
        if (_vehicle == null) return;
        if (_handling is { } h && HandlingChanged) _drafts[_vehicle.Name] = (h, _draft); else _drafts.Remove(_vehicle.Name);
        if (_slotsChanged && _project != null) _projects[_vehicle.Name] = _project;
    }

    private async Task OpenVehicleAsync(VehicleInfo vehicle)
    {
        Quiet();
        _vehicle = vehicle;
        ConvertedCars.Vehicle = vehicle.Name;
        _opened = null;
        _live = new();
        _liveDraft = null;
        _liveSeconds = null;
        _problem = null;
        _engineLocked = _gearsLocked = false;
        _ghost = null;
        _handling = null;
        _upgrades = new();
        _tyre = null;
        Hint($"Loading {vehicle.Title}…", true);
        _slotsChanged = _projects.TryGetValue(vehicle.Name, out var kept);
        _project = kept ?? await TuneProject.LoadAsync(EditMod.Folder, vehicle.Name);
        string? problem = null;
        try { _handling = await Handling.OfAsync(vehicle.Name); }
        catch (Exception ex) { problem = ex.Message; App.Log($"tuning: handling of {vehicle.Name}: {ex}"); }
        try { _upgrades = await Handling.UpgradesAsync(vehicle.Name); }
        catch (Exception ex) { App.Log($"tuning: upgrades of {vehicle.Name}: {ex}"); }
        if (_vehicle?.Name != vehicle.Name) return;
        _draft = _handling == null ? new TuneDraft()
            : _drafts.TryGetValue(vehicle.Name, out var draft) && draft.Draft.Fits(_handling) ? draft.Draft : TuneDraft.Of(_handling);
        SharedNote.Text = _handling == null ? "" : await SharedTextAsync(_handling);
        SharedNote.Visibility = SharedNote.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        FillControls();
        FillUpgrades();
        FillSlots();
        FillGears();
        UpdateSheet();
        if (_handling == null) _problem = problem ?? $"The game has no engine data for {vehicle.Title}.";
        UpdateButtons();
        await ShowVehicleAsync(vehicle);
        if (_vehicle?.Name == vehicle.Name) _opened = vehicle.Name;
    }

    /// <summary>
    /// Says which blocks other vehicles share, and locks them: one taken from a parent entry, and one of this vehicle's own entry that other
    /// vehicles' entries take from it. A change to either would change those vehicles too.
    /// </summary>
    private async Task<string> SharedTextAsync(VehicleHandling h)
    {
        var lines = new List<string>();
        if (h.NewCar != null) lines.Add($"Tunes your new car {h.NewCar} only.");
        var names = (await Vehicles.AllAsync()).Select(v => v.Name).ToList();
        async Task<bool> Say(bool engine, uint? from)
        {
            // a new car's own numbers are nobody else's; only what its donor takes from another entry is still shared
            if (from == null && h.NewCar != null) return false;
            var others = await Handling.SharingAsync(h.Vehicle, names, engine);
            if (from == null && others.Count == 0) return false;
            string list = $"{string.Join(", ", others.Take(4))}{(others.Count > 4 ? $" and {others.Count - 4} more" : "")}";
            lines.Add($"{(engine ? "Engine" : "Gearbox")} shared with {(others.Count == 0 ? "other vehicles" : list)}: locked.");
            return true;
        }
        _engineLocked = await Say(true, h.EngineFrom);
        _gearsLocked = await Say(false, h.GearsFrom);
        return string.Join("\n", lines);
    }

    /// <summary>Puts the draft into the sliders.</summary>
    private void FillControls()
    {
        _filling = true;
        var h = _handling;
        TorqueSlider.IsEnabled = h != null && !_engineLocked;
        FinalDriveSlider.IsEnabled = h != null && !_gearsLocked;
        TorqueSlider.Value = Math.Round(_draft.TorqueScale * 100);
        if (h != null)
        {
            FinalDriveSlider.Maximum = Math.Max(7, Math.Ceiling(Math.Max(_draft.FinalDrive, h.Game.FinalDrive) * 1.5));
            FinalDriveSlider.Value = _draft.FinalDrive;
        }
        if (_ratios.Count != _draft.Ratios.Length)
        {
            RatioPanel.Children.Clear();
            _ratios.Clear();
            for (int i = 0; i < _draft.Ratios.Length; i++)
            {
                var slider = new Slider { Minimum = 0.3, Maximum = Math.Max(6, Math.Ceiling(_draft.Ratios[i] * 1.6)), StepFrequency = 0.01 };
                slider.ValueChanged += Tune_ValueChanged;
                _ratios.Add(slider);
                RatioPanel.Children.Add(slider);
            }
        }
        for (int i = 0; i < _ratios.Count; i++)
        {
            _ratios[i].IsEnabled = h != null && !_gearsLocked;
            _ratios[i].Value = _draft.Ratios[i];
        }
        _filling = false;
        UpdateHeaders();
    }

    private void UpdateHeaders()
    {
        string N(double v) => v.ToString("0.00", CultureInfo.CurrentCulture);
        if (_handling is { } h)
        {
            float peak = h.Game.PeakTorque * _draft.TorqueScale;
            TorqueSlider.Header = $"Torque: {_draft.TorqueScale * 100:0} % · {peak:0} N·m";
            FinalDriveSlider.Header = $"Final drive: {N(_draft.FinalDrive)}";
            var speeds = _tyre is { } tyre ? DynoCurves.GearSpeeds(h, _draft, tyre) : null;
            for (int i = 0; i < _ratios.Count && i < h.Game.Ratios.Length; i++)
                _ratios[i].Header = $"Gear {i + 1}: {N(_draft.Ratios[i])}" + (speeds != null ? $" · {speeds[i]:0} km/h" : "");
        }
        else
        {
            TorqueSlider.Header = "Torque";
            FinalDriveSlider.Header = "Final drive";
        }
    }

    private void Tune_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_filling || _handling == null) return;
        _draft = _draft with
        {
            TorqueScale = (float)(TorqueSlider.Value / 100),
            FinalDrive = (float)FinalDriveSlider.Value,
            Ratios = _ratios.Select(s => (float)s.Value).ToArray()
        };
        UpdateHeaders();
        UpdateButtons();
    }

    private void Stock_Click(object sender, RoutedEventArgs e)
    {
        if (_handling is not { } h) return;
        _draft = _draft with { TorqueScale = 1, FinalDrive = h.Game.FinalDrive, Ratios = h.Game.Ratios.ToArray() };
        FillControls();
        UpdateButtons();
    }

    // ---- upgrades ----

    private void FillUpgrades()
    {
        UpgradePanel.Children.Clear();
        UpgradeCard.Visibility = _upgrades.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var slot in _upgrades)
        {
            var box = new ComboBox { Header = slot.Name, HorizontalAlignment = HorizontalAlignment.Stretch, Tag = slot.Kind };
            box.Items.Add("Stock");
            foreach (var level in slot.Levels) box.Items.Add(level.Modifiers.Count == 0 ? level.Name : $"{level.Name} · {level.Effect}");
            box.SelectedIndex = _draft.Upgrades.TryGetValue(slot.Kind, out int l) && l >= 0 && l < slot.Levels.Count ? l + 1 : 0;
            box.SelectionChanged += Upgrade_SelectionChanged;
            UpgradePanel.Children.Add(box);
        }
    }

    private void Upgrade_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || sender is not ComboBox { Tag: string kind } box) return;
        var upgrades = new Dictionary<string, int>(_draft.Upgrades);
        if (box.SelectedIndex <= 0) upgrades.Remove(kind); else upgrades[kind] = box.SelectedIndex - 1;
        int was = ExhaustLevel;
        _draft = _draft with { Upgrades = upgrades };
        if (was != ExhaustLevel) ReloadVoice();
        UpdateButtons();
    }

    // ---- the run ----

    private static readonly (string Name, EngineVoice? Voice)[] Voices =
    {
        ("The car's own", null), ("Three cylinders, turbo", new(3, true, false, true)), ("Four cylinders", new(4, false, false, true)), ("Four cylinders, turbo", new(4, true, false, true)),
        ("Five cylinders, turbo", new(5, true, false, true)), ("Straight six", new(6, false, false, true)), ("Straight six, turbo", new(6, true, false, true)),
        ("V6", new(6, false, false, true, true)), ("V6, turbo", new(6, true, false, true, true)), ("V8", new(8, false, false, true)), ("V8, turbo", new(8, true, false, true)),
        ("V10", new(10, false, false, true)), ("V12", new(12, false, false, true)), ("V12, turbo", new(12, true, false, true)), ("W16, turbo", new(16, true, false, true)), ("Diesel", new(6, true, true, false)),
    };

    private string? _problem;

    private void Hint(string? text, bool busy = false)
    {
        DynoHint.Visibility = text == null ? Visibility.Collapsed : Visibility.Visible;
        HintText.Text = text ?? "";
        Busy.IsActive = busy;
        RunBar.Visibility = LiveBox.Visibility = GaugeBox.Visibility = text == null && _handling != null ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>The car as it would go on the rollers now; null while its handling isn't known.</summary>
    private DynoCar? CarNow()
    {
        if (_handling is not { } h || !_draft.Fits(h) || h.Values.Curve.Length < 2 || DynoCurves.Range(h.Values.Curve).To <= 0) return null;
        float tyre = _tyre ?? 0.33f;
        var stock = new DynoCar(h.Game.Curve, h.Game.PeakTorque, h.Game.FinalDrive, h.Game.Ratios, tyre, 0);
        return new(h.Values.Curve, DynoCurves.PeakTorque(h, _draft, DynoCurves.Fitted(_draft, _upgrades).ToList()), _draft.FinalDrive, _draft.Ratios, tyre, DynoCar.LoadFor(stock));
    }

    private void FillGears()
    {
        if (GearBox.Items.Count != _draft.Ratios.Length) GearBox.ItemsSource = _draft.Ratios.Select((_, i) => $"Pull in gear {i + 1}").ToList();
        if (_draft.Ratios.Length > 0) GearBox.SelectedIndex = DynoCar.PullGear(_handling?.Game.Ratios ?? _draft.Ratios);
    }

    /// <summary>The car's own recordings, or a sound made up: of the kind that was picked, or by the car when it has no recordings.</summary>
    private EngineSource Synth(DynoCar car, float rpm)
    {
        var voice = Voices[Math.Max(VoiceBox.SelectedIndex, 0)].Voice;
        EngineSource made = voice == null && (_forza ?? _recordings) is { } own ? new RecordedEngine(own) : new EngineSynth(voice ?? EngineVoice.Of(car.Curve, _handling!.Game.PeakTorque));
        (made.Rpm, made.Redline, made.Volume) = (rpm, car.Redline, (float)VolumeSlider.Value / 100);
        if (made is RecordedEngine { Whistle: not null } turbo && _setUp != null) turbo.Whistle = _setUp.Whistle(TurboSlider.Value);
        return made;
    }

    private int _voiceLoads;

    /// <summary>The game's exhaust upgrade that is picked, 1 to 3, which has recordings of its own; 0: none.</summary>
    private int ExhaustLevel => _draft.Upgrades.TryGetValue("exhausts", out int l) ? Math.Clamp(l + 1, 0, 3) : 0;

    /// <summary>The mod's sounds were changed: the car is heard with what it has now.</summary>
    private void ReloadVoice()
    {
        if (_vehicle is { } vehicle) _ = LoadVoiceAsync(_shows, vehicle, _car);
    }

    /// <summary>Reads what the car shown is heard with in the game with the mod of a converted car, or for one of the game's cars with the open mod.</summary>
    private async Task LoadVoiceAsync(int show, VehicleInfo vehicle, SavedPartsMod? car)
    {
        int load = ++_voiceLoads;
        _recordings = _forza = null;
        VoiceNote.Text = "Reading the car's recordings…";
        EngineRecordings? found = null;
        try
        {
            // what the game would play: the recordings that are in the mod, not Forza's own
            found = await Sounds.EngineAsync(vehicle.Name, car?.Folder ?? (Directory.Exists(EditMod.Folder) ? EditMod.Folder : null), ExhaustLevel);
        }
        catch (Exception ex) { App.Log($"tuning sound of {vehicle.Name}: {ex}"); }
        if (show != _shows || load != _voiceLoads) return;
        _recordings = found;
        VoiceNote.Text = found == null ? "This car has no recordings that can be played here, so its sound is made up."
            : found.FromMod ? $"The recordings in {car?.Name ?? EditMod.Name}." : "The game's recordings.";
        if (found != null && VoiceBox.SelectedIndex <= 0) ChangeVoice();
        await PreviewTurboAsync();
    }

    /// <summary>An engine of Forza that was picked to be heard instead of the car's own, until another car is shown.</summary>
    private EngineRecordings? _forza;

    private void Tabs_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (SoundPanel == null) return; // while the page is made
        bool sound = sender.SelectedItem == SoundTab;
        PowerPanel.Visibility = sound ? Visibility.Collapsed : Visibility.Visible;
        SoundPanel.Visibility = sound ? Visibility.Visible : Visibility.Collapsed;
    }

    private void Sounds_Click(object sender, RoutedEventArgs e)
    {
        if (_vehicle is { } vehicle) ShellPage.Current.Navigate(typeof(SoundsPage), vehicle.Name);
    }

    private async void Forza_Click(object sender, RoutedEventArgs e)
    {
        if (_vehicle is not { } vehicle) return;
        int show = _shows;
        var car = _car;
        var dialog = new ForzaEngineDialog(car is { Converted: true } ? car.Folder : null) { XamlRoot = XamlRoot };
        if (await dialog.PickAsync() is not { } sound || show != _shows) return;
        await ForzaEngineAsync(show, vehicle, car, sound, dialog.OnCar, dialog.Pops);
    }

    /// <summary>Plays an engine of Forza on the rollers, and gives it to the converted car when <paramref name="keep"/>.</summary>
    private async Task ForzaEngineAsync(int show, VehicleInfo vehicle, SavedPartsMod? car, EngineSound sound, bool keep, string? pops = null)
    {
        ForzaButton.IsEnabled = false;
        var name = Path.GetFileNameWithoutExtension(sound.Engine ?? sound.Exhaust);
        VoiceNote.Text = $"Reading {name}…";
        try
        {
            var heard = await EngineSounds.HearAsync(sound);
            if (show != _shows) return;
            _forza = heard;
            VoiceBox.SelectedIndex = 0;
            VoiceNote.Text = heard == null ? $"{name} can't be played here." : $"Forza's {name}, only heard here.";
            ChangeVoice();
            if (!keep || car == null || heard == null) return;
            VoiceNote.Text = $"Putting {name} on the car…";
            var said = await EngineSounds.ChangeAsync(car.Folder, vehicle.Name, car.AddOn, sound, pops);
            if (Path.GetFullPath(EditMod.Folder).Equals(Path.GetFullPath(car.Folder), StringComparison.OrdinalIgnoreCase))
            {
                ReadBackfire();
                _ = LoadTuneAsync(vehicle);
            }
            EditMod.Raise();
            if (show != _shows) return;
            // from here on as the game will play it
            await LoadVoiceAsync(show, vehicle, car);
            VoiceNote.Text = $"{name} is on the car now, and sounds here as in the game. {said}".TrimEnd();
        }
        catch (Exception ex)
        {
            App.Log($"tuning Forza engine: {ex}");
            if (show == _shows) VoiceNote.Text = ex.Message;
        }
        finally { ForzaButton.IsEnabled = true; }
    }

    private void Run_Click(object sender, RoutedEventArgs e)
    {
        if (_run is { Running: true } going && going.Phase != DynoPhase.SpinDown) going.Stop();
        else StartRun();
    }

    private void StartRun()
    {
        if (CarNow() is not { } car || _room == null) return;
        Quiet();
        _run = new DynoRun(car, Math.Max(GearBox.SelectedIndex, 0));
        _live = _run.Points;
        _liveDraft = _draft;
        _liveSeconds = null;
        _synth = Synth(car, car.Idle);
        _player = new EnginePlayer(_synth);
        _run.Start();
        (_armed, _popsLeft) = (false, 0);
        _clock.Restart();
        _last = _still = 0;
        CompositionTarget.Rendering += Tick;
        _ticking = true;
        UpdateSheet();
        UpdateButtons();
    }

    /// <summary>Ends the run at once, with its sound.</summary>
    private void Quiet()
    {
        if (_ticking) CompositionTarget.Rendering -= Tick;
        _ticking = false;
        _player?.Dispose();
        _player = null;
        _synth = null;
        _run = null;
    }

    private void Tick(object? sender, object e)
    {
        if (_run is not { } run || _room == null) return;
        double now = _clock.Elapsed.TotalSeconds;
        float dt = (float)Math.Clamp(now - _last, 0, 0.25);
        _last = now;
        var (before, complete) = (run.Phase, run.Complete);
        run.Advance(dt);
        Backfires(run, dt);
        float pull = run.Torque / Math.Max(run.Car.Torque(run.Rpm), 1);
        if (_synth is { } synth) (synth.Rpm, synth.Throttle, synth.Load, synth.Speed) = (run.Rpm, run.Throttle, Math.Clamp(pull, 0, 1), run.Speed);
        _room.Move(run.Distance, run.Rpm, run.Throttle > 0.1f ? pull : -0.2f * Math.Min(run.Speed / 20, 1), run.Speed, dt, run.Car.Idle);
        Gauge.Show(run.Rpm, run.Gear, run.Speed * 3.6);
        if (run.Phase == DynoPhase.Pull)
        {
            Chart.Extend();
            Live(run.Horsepower, run.Torque);
        }
        if (run.Complete && !complete) { _liveSeconds = run.PullSeconds; Chart.Extend(); }
        if (run.Phase != before) { Figures(); UpdateButtons(); }
        // at rest again the engine idles a moment, then it is switched off
        if (run.Running || (_still += dt) < 1.5) return;
        Quiet();
        _room.Move(0, 0, 0, 0, 0, 1);
        Gauge.Show(0, 0, 0);
        Figures();
        UpdateButtons();
    }

    private void Live(float power, float torque) { LivePower.Text = $"{Math.Max(power, 0):0}"; LiveTorque.Text = $"{Math.Max(torque, 0):0}"; }

    /// <summary>The run's figures once its pull is over, with the difference from the kept run it is compared with.</summary>
    private void Figures()
    {
        var phase = _run?.Phase ?? DynoPhase.Idle;
        bool done = _live.Count > 1 && phase is DynoPhase.SpinDown or DynoPhase.Idle && _live.Count > 1;
        LiveTitle.Text = phase switch
        {
            DynoPhase.Launch or DynoPhase.Shift or DynoPhase.Settle => "Getting up to speed",
            DynoPhase.Pull => "Full throttle",
            _ => !done ? "Ready" : _liveSeconds is { } s ? $"Pulled in {s:0.0} s" : "Stopped early",
        };
        PowerAt.Text = TorqueAt.Text = "";
        if (!done) { if (phase != DynoPhase.Pull) Live(0, 0); return; }
        var (power, torque) = (_live.MaxBy(p => p.Horsepower)!, _live.MaxBy(p => p.Torque)!);
        Live(power.Horsepower, torque.Torque);
        static string Than(float now, float? then) => then is { } t && MathF.Round(now) - MathF.Round(t) is var d && d != 0 ? $" ({(d > 0 ? "+" : "−")}{MathF.Abs(d):0})" : "";
        static string At(float rpm) => $"at {MathF.Round(rpm / 10) * 10:0} rpm";
        PowerAt.Text = At(power.Rpm) + Than(power.Horsepower, _ghost?.Pull.Max(p => p.Horsepower));
        TorqueAt.Text = At(torque.Rpm) + Than(torque.Torque, _ghost?.Pull.Max(p => p.Torque));
    }

    /// <summary>The sheet for the car as it is tuned now, with the last run and the one it is compared with.</summary>
    private void UpdateSheet()
    {
        if (CarNow() is { } car)
        {
            var likely = DynoCurves.Sample(_handling!, _draft, DynoCurves.Fitted(_draft, _upgrades).ToList());
            Chart.Range(car.Redline, likely.Count == 0 ? 100 : likely.Max(p => Math.Max(p.Horsepower, p.Torque)));
            Gauge.Range(car.Redline);
        }
        Chart.Show(_live, _ghost?.Pull, _ghost?.Name ?? "");
        Figures();
    }

    private void Volume_ValueChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_synth != null) _synth.Volume = (float)e.NewValue / 100;
        if (_pops != null) _pops.Volume = (float)e.NewValue / 100;
        if (SoundIcon != null) SoundIcon.Glyph = e.NewValue == 0 ? "\uE74F" : "\uE767";
    }

    /// <summary>Another engine sound: the one that plays changes over.</summary>
    private void Voice_SelectionChanged(object sender, SelectionChangedEventArgs e) => ChangeVoice();

    private void ChangeVoice()
    {
        if (_run is not { } run || _handling == null || _player == null) return;
        _player.Dispose();
        _synth = Synth(run.Car, run.Rpm);
        _player = new EnginePlayer(_synth);
    }

    // ---- kept runs ----

    private void FillSlots()
    {
        var kept = _project?.Slots.Select(s => new KeptRun(s.Name, s.Pull.Count == 0 ? "" : $"{s.Pull.Max(p => p.Horsepower):0} hp · {s.Pull.Max(p => p.Torque):0} N·m")).ToList() ?? new();
        SlotList.ItemsSource = kept;
        SlotList.SelectedItem = kept.FirstOrDefault(k => k.Name == _ghost?.Name);
        NoRuns.Visibility = kept.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private TuneSlot? SlotOf(object? name) => _project?.Slots.FirstOrDefault(s => s.Name == name as string);

    /// <summary>Compares with the run clicked; clicked again, with none.</summary>
    private void Slot_ItemClick(object sender, ItemClickEventArgs e)
    {
        var slot = SlotOf((e.ClickedItem as KeptRun)?.Name);
        Compare(slot?.Name == _ghost?.Name ? null : slot);
    }

    private void Compare(TuneSlot? slot)
    {
        _ghost = slot is { Pull.Count: > 1 } ? slot : null;
        // after the click, which selects the run itself
        DispatcherQueue.TryEnqueue(() => SlotList.SelectedItem = (SlotList.ItemsSource as List<KeptRun>)?.FirstOrDefault(k => k.Name == _ghost?.Name));
        UpdateSheet();
    }

    private void UseRun_Click(object sender, RoutedEventArgs e) => Use(SlotOf((sender as Button)?.Tag));

    /// <summary>Puts a kept run's settings back into the sliders.</summary>
    private void Use(TuneSlot? slot)
    {
        if (slot == null) return;
        if (_handling == null || !slot.Draft.Fits(_handling)) { Mod.Show(InfoBarSeverity.Informational, "Its settings don't fit this car", ""); return; }
        _draft = slot.Draft;
        FillControls();
        FillUpgrades();
        Compare(slot);
        UpdateButtons();
    }

    private void DeleteRun_Click(object sender, RoutedEventArgs e)
    {
        if (SlotOf((sender as Button)?.Tag) is not { } slot) return;
        _project!.Slots.Remove(slot);
        _slotsChanged = true;
        if (_ghost?.Name == slot.Name) Compare(null);
        FillSlots();
        UpdateButtons();
    }

    private void Keep_Click(object sender, RoutedEventArgs e)
    {
        if (_project == null || _vehicle == null || _liveDraft == null || _live.Count < 2) return;
        int n = 1;
        while (_project.Slots.Any(s => s.Name == $"Run {n}")) n++;
        _project.Slots.Add(new TuneSlot($"Run {n}", _liveDraft, _live.ToList()));
        _liveDraft = null;   // kept once
        _slotsChanged = true;
        FillSlots();
        UpdateButtons();
    }

    // ---- the mod ----

    private async Task SaveAsync()
    {
        Stash();
        var saved = new List<string>();
        if (_drafts.Count > 0)
        {
            await Handling.SaveAsync(_drafts.Select(d => (d.Key, (HandlingValues?)d.Value.Draft.Values(d.Value.Handling))).ToList());
            saved.Add($"handling of {string.Join(", ", _drafts.Keys)}");
            _drafts.Clear();
            if (_vehicle != null) _handling = await Handling.OfAsync(_vehicle.Name);
        }
        foreach (var (vehicle, project) in _projects)
        {
            await new TuneProject { Vehicle = vehicle, Slots = project.Slots.ToList() }.SaveAsync(EditMod.Folder);
            saved.Add($"runs of {vehicle}");
        }
        _projects.Clear();
        _slotsChanged = false;
        if (BackfireChanged)
        {
            await Backfire.SaveAsync(EditMod.Folder, _bf);
            _bfSaved = _bf = Backfire.Read(EditMod.Folder);
            EditMod.Raise();
            saved.Add("the backfire");
        }
        if (TunesChanged)
        {
            await SaveTunesAsync();
            saved.Add("the turbo");
        }
        UpdateButtons();
        if (saved.Count > 0) Mod.Show(InfoBarSeverity.Success, "Saved", string.Join("; ", saved));
    }

    /// <summary>Another mod is open: what was unsaved is dropped (the mod bar saved it first if asked).</summary>
    private async Task ReloadAsync()
    {
        _drafts.Clear();
        _projects.Clear();
        _slotsChanged = false;
        _tunes.Clear();
        if (App.Settings.GameFolderValid) ReadBackfire();
        if (_vehicle != null) await OpenVehicleAsync(_vehicle);
    }

    private void UpdateButtons()
    {
        bool changed = HandlingChanged || _slotsChanged || BackfireChanged || TunesChanged || _drafts.Keys.Any(k => k != _vehicle?.Name) || _projects.Keys.Any(k => k != _vehicle?.Name);
        var phase = _run?.Phase ?? DynoPhase.Idle;
        bool going = phase is not (DynoPhase.Idle or DynoPhase.SpinDown);
        RunText.Text = going ? "Stop" : _live.Count > 1 ? "Run again" : "Start run";
        RunIcon.Glyph = going ? "\uE71A" : "\uE768";
        RunButton.IsEnabled = _room != null && CarNow() != null;
        GearBox.IsEnabled = !going;
        KeepButton.Visibility = !going && _live.Count > 1 && _liveDraft != null ? Visibility.Visible : Visibility.Collapsed;
        StockButton.IsEnabled = _handling is { } h && (!_engineLocked || !_gearsLocked) && _draft.Fits(h) && !_draft.Values(h).Same(h.Game);
        Mod.Unsaved = changed;
    }

    // ---- the dyno's room ----

    private void EnsureDyno()
    {
        if (_room != null) return;
        _orbit = new OrbitCamera(DynoInput);
        _orbit.FrameRequested += FrameCar;
        _orbit.Attach();
        _room = new DynoRoom(_orbit, () => DynoHost.ActualHeight);
        _ = ShowDynoAsync(_room);
    }

    private async Task ShowDynoAsync(DynoRoom room)
    {
        try
        {
            await CarRenderer.PrepareAsync();
            if (_room != room) return;
            _view = new CarView(DynoHost, _orbit!, () => room.Items);
            _view.Failed += CannotDraw;
            if (room.Pits.Count > 0 || room.Tyre != null) _view.Place = (room.Bounds, room.Pits);
        }
        catch (Exception ex) { CannotDraw(ex); }
    }

    private void CannotDraw(Exception ex)
    {
        App.Log($"dyno: {ex}");
        try { _view?.Dispose(); } catch (Exception e) { App.Log($"dyno: {e.Message}"); }
        _view = null;
        Hint("This graphics card could not draw the dyno");
    }

    private void FrameCar()
    {
        if (_room != null) _orbit?.Frame(_room.Bounds, front: true, room: 0.86f);
    }

    private void ReleaseDyno()
    {
        if (_room == null) return;
        _view?.Dispose();
        _view = null;
        _room.Clear();
        _room = null;
        _orbit?.Attach(null);
        _orbit = null;
    }

    private int _shows;

    private async void Seen_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (IsLoaded && _vehicle is { } vehicle) await ShowVehicleAsync(vehicle);
    }

    private async Task ShowVehicleAsync(VehicleInfo vehicle)
    {
        int show = ++_shows;
        Hint($"Loading {vehicle.Title}…", true);
        try
        {
            var car = await ModelBox.ShowAsync(vehicle);
            if (show != _shows) return;
            if (car != null) Hint($"Loading {car.Name}…", true);
            _ = LoadVoiceAsync(show, vehicle, car);
            (_car, _carFolder, _carPops) = (car, car?.Folder, null);
            _ = LoadPopsAsync();
            _ = LoadTuneAsync(vehicle);
            var seen = SeenBox.SelectedIndex switch { 1 => vehicle.Medium, 2 => vehicle.Low, _ => null };
            var scene = await Vehicles.SceneAsync(vehicle, null, car, await CarLook.OfAsync(vehicle, car), seen);
            if (show != _shows || _vehicle?.Name != vehicle.Name) return;
            var view = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(scene.Glb)));
            await Studio.PrepareAsync();
            if (show != _shows || _vehicle?.Name != vehicle.Name || !IsLoaded) return;
            EnsureDyno();
            Quiet();
            _room!.Show(view, car != null, scene.Lights);
            if (_view != null) _view.Place = (_room.Bounds, _room.Pits);
            _view?.Replace();
            SeenBox.Visibility = vehicle.High != null && vehicle.Medium != null && vehicle.Low != null ? Visibility.Visible : Visibility.Collapsed;
            ShowBackfire(false);
            Gauge.Show(0, 0, 0);
            _tyre = _room.Tyre;
            FrameCar();
            UpdateHeaders();
            UpdateSheet();
            Hint(_problem);
        }
        catch (Exception ex)
        {
            if (show != _shows) return;
            Hint(ex.Message);
            App.Log($"tuning preview {vehicle.Name}: {ex}");
        }
        UpdateButtons();
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        string F(float v) => v.ToString("0.###", CultureInfo.InvariantCulture);
        switch (a.Length > 1 ? a[1] : "")
        {
            case "select" when a.Length > 2:
            {
                for (int i = 0; i < 900 && _vehicles.Count == 0; i++) await Task.Delay(100);
                var vehicle = _vehicles.FirstOrDefault(v => v.Name.Equals(a[2], StringComparison.OrdinalIgnoreCase) || v.Title.Equals(a[2], StringComparison.OrdinalIgnoreCase))
                    ?? throw new ToolException($"No vehicle named {a[2]}.");
                VehicleList.SelectedItem = vehicle;
                for (int i = 0; i < 900 && _opened != vehicle.Name; i++) await Task.Delay(100);
                break;
            }
            case "open" when a.Length > 2:
            {
                // any vehicle, not only those the list shows (the cars): to see how shared handling is handled
                var vehicle = (await Vehicles.AllAsync()).FirstOrDefault(v => v.Name.Equals(a[2], StringComparison.OrdinalIgnoreCase)) ?? throw new ToolException($"No vehicle named {a[2]}.");
                Stash();
                await OpenVehicleAsync(vehicle);
                return $"{vehicle.Name}: torque {(TorqueSlider.IsEnabled ? "on" : "locked")}, gearing {(FinalDriveSlider.IsEnabled ? "on" : "locked")}; {SharedNote.Text}; {_problem}";
            }
            case "seen": SeenBox.SelectedIndex = int.Parse(a[2]); break;   // seen | 0, 1 or 2: then loaded
            case "model": return a.Length > 2 ? ModelBox.TestPick(a[2]) : $"{_vehicle?.Name}: {ModelBox.TestState()}";
            case "loaded": for (int i = 0; i < 600 && (Busy.IsActive || i < 5); i++) await Task.Delay(100); return HintText.Text;
            case "torque": TorqueSlider.Value = double.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "final": FinalDriveSlider.Value = double.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "gear": _ratios[int.Parse(a[2], CultureInfo.InvariantCulture) - 1].Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "upgrade":
            {
                var box = UpgradePanel.Children.OfType<ComboBox>().FirstOrDefault(b => (string)b.Tag == a[2]) ?? throw new ToolException($"No upgrade {a[2]} here.");
                box.SelectedIndex = int.Parse(a[3], CultureInfo.InvariantCulture);
                break;
            }
            case "upgrades":
                return string.Join("\n", _upgrades.Select(s => $"{s.Kind}: {string.Join(" | ", s.Levels.Select(l => $"{l.Name} {l.Part:X8} {l.Effect}"))}"));
            case "stock": Stock_Click(this, null!); break;
            case "run":   // run | <seconds>: starts a run and lets it go that long (none: to its end)
                StartRun();
                if (a.Length > 2) await Task.Delay((int)(double.Parse(a[2], CultureInfo.InvariantCulture) * 1000));
                else while (_run != null) await Task.Delay(100);
                return $"{_run?.Phase.ToString() ?? "over"} gear {_run?.Gear} {_run?.Rpm:0} rpm {_run?.Speed * 3.6:0} km/h; {LiveTitle.Text}: {LivePower.Text} hp {PowerAt.Text}, {LiveTorque.Text} N·m {TorqueAt.Text}; {_live.Count} points; button {RunText.Text}";
            case "stop": Run_Click(this, null!); break;
            case "over": while (_run != null) await Task.Delay(100); break;
            case "pull-gear": GearBox.SelectedIndex = int.Parse(a[2], CultureInfo.InvariantCulture) - 1; break;
            case "heard": for (int i = 0; i < 600 && VoiceNote.Text.StartsWith("Reading"); i++) await Task.Delay(100); return $"{VoiceNote.Text} {_recordings?.Parts.Count} parts; playing {_synth?.GetType().Name}";
            case "sweep":   // sweep | seconds: points along the chart as fast as a mouse does, with the page drawing it again now and then
            {
                int reads = 0;
                var until = DateTime.UtcNow.AddSeconds(double.Parse(a[2], CultureInfo.InvariantCulture));
                while (DateTime.UtcNow < until)
                {
                    for (int i = 0; i < 40; i++, reads++) Chart.Read(new(_random.NextDouble() * Chart.ActualWidth, 50));
                    if (_random.Next(20) == 0) UpdateSheet();
                    await Task.Delay(1);
                }
                return $"{reads} reads";
            }
            case "waits": return $"{StillContext.Waits} waits on the window's thread, {StillContext.Waited.Count} of them for something\n{string.Join("\n----\n", StillContext.Waited.Select(w => string.Join("\n", w.Split('\n').Skip(2).Take(9))).Distinct().Take(6))}";
            case "wait-in-frame":   // wait-in-frame | times: waits for another thread while a frame is drawn, and counts what the window's thread does meanwhile
            {
                int times = int.Parse(a[2], CultureInfo.InvariantCulture), done = 0, inside = 0, after = 0;
                bool waiting = false;
                void Frame(object? s, object e)
                {
                    if (done >= times || waiting) return;
                    done++;
                    using var gate = new ManualResetEvent(false);
                    new Thread(() =>
                    {
                        for (int i = 0; i < 5; i++) { DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.High, () => { if (waiting) inside++; else after++; }); Thread.Sleep(5); }
                        gate.Set();
                    }).Start();
                    waiting = true;
                    gate.WaitOne();
                    waiting = false;
                }
                CompositionTarget.Rendering += Frame;
                for (int i = 0; i < 200 && done < times; i++) await Task.Delay(50);
                CompositionTarget.Rendering -= Frame;
                await Task.Delay(200);
                return $"{done} waits; the window's thread did {inside} things in the middle of them and {after} after";
            }
            case "needs-me":   // waits for something that needs this very thread: a frozen window without the end of StillContext.Still
            {
                var gate = new ManualResetEvent(false);
                var clock = System.Diagnostics.Stopwatch.StartNew();
                new Thread(() => { DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.High, () => gate.Set()); }).Start();
                bool came = gate.WaitOne(20000);
                return $"{(came ? "went on" : "FROZEN")} after {clock.Elapsed.TotalSeconds:0.0} s";
            }
            case "open-lists":   // open-lists | model, gears, voice, pops, kinds, whistle or valve | times: picks from it while it is open, as with the mouse, and has the page fill its lists
            {
                var box = a[2] switch { "model" => ModelBox.TestBox, "gears" => GearBox, "voice" => VoiceBox, "pops" => PopsBox, "kinds" => PopKindBox, "whistle" => WhistleBox, _ => ValveBox };
                if (a[2] is not ("model" or "gears")) { Tabs.SelectedItem = SoundTab; await Task.Delay(300); }
                for (int i = 0, times = a.Length > 3 ? int.Parse(a[3], CultureInfo.InvariantCulture) : 3; i < times; i++)
                {
                    box.StartBringIntoView();
                    box.Focus(FocusState.Programmatic);
                    box.IsDropDownOpen = true;
                    await Task.Delay(250);
                    if (a.Length > 4) { FillGears(); ReadBackfire(); _ = LoadTuneAsync(_vehicle!); await Task.Delay(1500); }
                    box.SelectedIndex = (box.SelectedIndex + 1) % Math.Max(1, box.Items.Count);
                    await Task.Delay(30);
                    box.IsDropDownOpen = false;
                    await Task.Delay(1200);
                }
                return $"{box.Items.Count} items at {box.SelectedIndex}";
            }
            case "tab": Tabs.SelectedItem = a[2] == "sound" ? SoundTab : PowerTab; await Task.Delay(300); break;
            case "forza-open":   // the window that picks an engine of Forza, for a picture
            {
                var asks = new ForzaEngineDialog(_car is { Converted: true } ? _car.Folder : null) { XamlRoot = XamlRoot };
                _ = asks.PickAsync();
                await Task.Delay(500);
                return await asks.TestAsync(a.Length > 2 && a[2] == "vanilla");
            }
            case "forza-own":   // forza-own | vanilla or modded: puts the car's own sound in Forza on it
            {
                bool own = a.Length > 2 && a[2] == "vanilla";
                var look = await EngineSounds.LookAsync(EngineSounds.CarOf(_car!.Folder)!, own);
                var sound = look.Whole(own)!;
                await ForzaEngineAsync(_shows, _vehicle!, _car, sound, true, look.Backfire);
                return $"{VoiceNote.Text} {sound}";
            }
            case "forza":   // forza | engine | exhaust | vanilla or modded | keep: hears it, and puts it on the car
            {
                var packs = await EngineSounds.PacksAsync(a.Length > 4 && a[4] == "vanilla");
                string? Pack(string n) => packs.Packs.FirstOrDefault(p => p.Name == n)?.File;
                var engine = Pack(a[2]) ?? throw new ToolException($"no {a[2]}");
                await ForzaEngineAsync(_shows, _vehicle!, _car, new(engine, Pack(a[3]), null, EngineSounds.IntakeOf(engine, packs.Packs), null, null, a.Length > 4 && a[4] == "vanilla"), a.Length > 5 && a[5] == "keep");
                return $"{VoiceNote.Text} {_forza?.Parts.Count} parts";
            }
            case "voice": VoiceBox.SelectedIndex = int.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "keep": Keep_Click(this, null!); return string.Join(", ", (SlotList.ItemsSource as List<KeptRun>)!.Select(k => $"{k.Name}: {k.Figures}"));
            case "slot": Compare(_project!.Slots[int.Parse(a[2], CultureInfo.InvariantCulture)]); break;
            case "use": Use(_project!.Slots[int.Parse(a[2], CultureInfo.InvariantCulture)]); break;
            case "read": Chart.Read(new(Chart.ActualWidth * double.Parse(a[2], CultureInfo.InvariantCulture), 50)); break;
            case "look": _orbit!.TestLook(_room!.Bounds, float.Parse(a[2], CultureInfo.InvariantCulture), float.Parse(a[3], CultureInfo.InvariantCulture), a.Length > 4 ? float.Parse(a[4], CultureInfo.InvariantCulture) : 0.05f); await Task.Delay(400); break;
            case "render":   // the view alone, once its picture has settled
                for (int i = 0; i < 80 && _view?.Settled != true; i++) await Task.Delay(50);
                _view!.Save(a[2]);
                return _view.Told;
            case "save": await SaveAsync(); break;
            case "backfire": return await BackfireTestAsync(a);
            case "turbo": return await TurboTestAsync(a);
        }
        await Task.Delay(200);
        if (_handling is not { } h) return $"{_vehicle?.Name ?? "none"}: no handling; {_problem}";
        return $"{h.Vehicle}: {LiveTitle.Text}: {LivePower.Text} hp {PowerAt.Text}, {LiveTorque.Text} N·m {TorqueAt.Text}\n" +
            $"game: peak {F(h.Game.PeakTorque)} final {F(h.Game.FinalDrive)} gears {string.Join("/", h.Game.Ratios.Select(F))} reverse {(h.Game.Reverse is { } r ? F(r) : "-")} " +
            $"curve {string.Join(" ", h.Game.Curve.Select(p => $"{F(p.Rpm)}:{F(p.Fraction)}"))}\n" +
            $"mod: peak {F(h.Values.PeakTorque)} final {F(h.Values.FinalDrive)} gears {string.Join("/", h.Values.Ratios.Select(F))}; own engine {h.OwnEngine} own gears {h.OwnGears}\n" +
            $"draft: torque x{F(_draft.TorqueScale)} final {F(_draft.FinalDrive)} gears {string.Join("/", _draft.Ratios.Select(F))} upgrades {string.Join(",", _draft.Upgrades.Select(u => $"{u.Key}={u.Value}"))}; unsaved {Mod.Unsaved}\n" +
            $"tyre {(_tyre is { } tyre ? F(tyre) : "-")} m; sliders: {string.Join("; ", _ratios.Select(x => x.Header))}\nshared: {SharedNote.Text}\n" +
            $"{_live.Count} dyno points; runs {string.Join(", ", _project?.Slots.Select(x => x.Name) ?? Enumerable.Empty<string>())}; 3D {(_room?.Tyre == null ? "not loaded" : "loaded")}";
    }
#endif
}
