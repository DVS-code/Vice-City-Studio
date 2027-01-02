using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Views;

/// <summary>
/// What the Car Tuning Shop sets of a car's sound besides its recordings (<see cref="CarTune"/>): how loud its turbo is, and
/// what its whistle and its blow-off valve are. Kept with the mod's sounds (<see cref="SoundEdits"/>).
/// </summary>
public sealed partial class CarTuningPage
{
    /// <summary>What was changed and not saved, by the car's hash.</summary>
    private readonly Dictionary<string, CarTune> _tunes = new();
    /// <summary>The car on the rollers as the mod has it; null: not known, or its sound can't be set.</summary>
    private CarTune? _tuneSaved;
    private SoundSetUp? _setUp;
    private bool _tuneFilling;
    private int _tuneLoads;

    /// <summary>A whistle or a blow-off valve in the list: one of Forza's by its name, the game's (no name), or a flutter of the user's own (<c>File</c>, see <see cref="CarTune.Flutter"/>).</summary>
    public sealed record Valve(string? Name, string Title, string? File = null);
    /// <summary>Whether the car can have a flutter, and how many others are heard with it.</summary>
    private (bool Can, int Others) _flutter;

    private bool TunesChanged => _tunes.Count > 0;

    private async Task LoadTuneAsync(VehicleInfo vehicle)
    {
        int load = ++_tuneLoads;
        (_tuneSaved, _setUp, _flutter) = (null, null, default);
        FillTune();
        try
        {
            var folder = EditMod.Folder;
            var car = EngineSounds.SoundsOf(folder, vehicle.Name);
            var edits = new SoundEdits();
            edits.Load(folder);
            var of = await Sounds.SetUpAsync(car);
            var (off, others) = await Sounds.LiftOffAsync(car, edits.Swaps);
            var (valves, whistles) = (await BlowOff.NamesAsync(), await BlowOff.WhistlesAsync());
            if (load != _tuneLoads) return;
            var kept = edits.Tune(car);
            // the valve is in the engine sound that came from Forza
            var engine = EngineSounds.Of(folder);
            var valve = engine == null ? null : await BlowOff.OfAsync(engine);
            if (load != _tuneLoads) return;
            List<Valve> All(string none, IReadOnlyList<string> names, string? has) => new[] { new Valve(null, none) }.Concat(names.Append(has).OfType<string>().Distinct().Select(n => new Valve(n, BlowOff.Title(n)))).ToList();
            _tuneFilling = true;
            bool forza = engine?.Engine != null;
            var list = All("None", forza ? valves : Array.Empty<string>(), valve);
            if (kept.Flutter != null) list.Add(Own(kept));
            ValveBox.ItemsSource = list;
            bool mine = kept.Whistle?.StartsWith(BlowOff.Own) == true;
            var all = All("The game's", whistles, mine ? null : kept.Whistle);
            if (mine) all.Add(new Valve(kept.Whistle, OwnTitle(kept.WhistleTitle)));
            WhistleBox.ItemsSource = all;
            CamsSlider.IsEnabled = forza;
            _tuneFilling = false;
            (_tuneSaved, _setUp) = (kept with { Valve = kept.Flutter == null ? valve : null, Cams = engine?.Cams ?? 0 }, of);
            // a turbo of its own plays the flutter; else it is in the engine's recordings, which other cars can share
            bool spare = of.Turbo != null && SoundEdits.HasSpare(car, of);
            _flutter = (spare || off.Count > 0, spare ? 0 : others);
        }
        catch (Exception ex)
        {
            // a vehicle without sounds of its own: a boat, a trailer
            if (load == _tuneLoads) App.Log($"tuning turbo of {vehicle.Name}: {ex.Message}");
        }
        if (load != _tuneLoads) return;
        FillTune();
        await PreviewTurboAsync();
    }

    private static string OwnTitle(string? file) => $"Own: {Path.GetFileNameWithoutExtension(file)}";
    private static Valve Own(CarTune t) => new(null, OwnTitle(t.FlutterTitle), t.Flutter);

    private CarTune? TuneNow => _tuneSaved is { } s ? _tunes.GetValueOrDefault(s.Car, s) : null;

    private void FillTune()
    {
        _tuneFilling = true;
        var now = TuneNow;
        bool turbo = _setUp?.Turbo != null;
        TurboCard.Visibility = turbo || _flutter.Can ? Visibility.Visible : Visibility.Collapsed;
        TurboSlider.Visibility = WhistleBox.Visibility = WhistleButton.Visibility = TurboClearCheck.Visibility = TurboNote.Visibility = turbo ? Visibility.Visible : Visibility.Collapsed;
        FlutterButton.IsEnabled = _flutter.Can;
        FlutterSlider.Value = now?.FlutterGain ?? 0;
        TurboSlider.Value = now?.Turbo ?? 0;
        TurboClearCheck.IsChecked = now?.Clear == true;
        ValveBox.SelectedItem = (ValveBox.ItemsSource as List<Valve>)?.FirstOrDefault(v => v.File == now?.Flutter && v.Name == now?.Valve);
        WhistleBox.SelectedItem = (WhistleBox.ItemsSource as List<Valve>)?.FirstOrDefault(v => v.Name == now?.Whistle);
        CamsSlider.Value = Math.Round((now?.Cams ?? 0) * 100);
        if (now == null) CamsSlider.IsEnabled = false;
        _tuneFilling = false;
        ShowTune();
    }

    private void ShowTune()
    {
        int db = (int)TurboSlider.Value;
        TurboSlider.Header = db == 0 ? "Turbo volume: the game's" : $"Turbo volume: {db.ToString("+0;-0", CultureInfo.CurrentCulture)} dB";
        CamsSlider.Header = CamsSlider.Value == 0 ? "Cams: stock" : $"Cams: {CamsSlider.Value.ToString("0", CultureInfo.CurrentCulture)}% choppy idle";
        ValveBox.IsEnabled = ValveBox.Items.Count > 1;
        int flutter = (int)FlutterSlider.Value;
        FlutterSlider.Header = flutter == 0 ? "Flutter volume: as loud as Forza's" : $"Flutter volume: {flutter.ToString("+0;-0", CultureInfo.CurrentCulture)} dB";
        bool own = TuneNow?.Flutter != null;
        FlutterSlider.Visibility = own ? Visibility.Visible : Visibility.Collapsed;
        FlutterNote.Visibility = own && _flutter.Others > 0 ? Visibility.Visible : Visibility.Collapsed;
        FlutterNote.Text = $"{_flutter.Others} other {(_flutter.Others == 1 ? "car shares" : "cars share")} this engine sound and will have the flutter too.";
        TurboReset.IsEnabled = TuneNow is { } t && (!t.Nothing || t.Valve != null);
        UpdateButtons();
    }

    private void SetTune()
    {
        if (_tuneFilling || _tuneSaved is not { } saved || _setUp == null) return;
        var valve = ValveBox.SelectedItem as Valve;
        bool own = valve?.File != null;
        var title = own ? _flutterTitles.GetValueOrDefault(valve!.File!, saved.FlutterTitle ?? "flutter") : null;
        var whistle = (WhistleBox.SelectedItem as Valve)?.Name;
        var whistleTitle = whistle?.StartsWith(BlowOff.Own) == true ? _flutterTitles.GetValueOrDefault(whistle[BlowOff.Own.Length..], saved.WhistleTitle ?? "whistle") : null;
        var tune = saved with { WhistleTitle = whistleTitle, Flutter = valve?.File, FlutterTitle = title, FlutterGain = own ? FlutterSlider.Value : 0, Turbo = TurboSlider.Value == 0 ? null : TurboSlider.Value, Clear = TurboClearCheck.IsChecked == true, Valve = valve?.Name, Whistle = whistle, Cams = CamsSlider.Value / 100 };
        if (tune == saved) _tunes.Remove(saved.Car); else _tunes[saved.Car] = tune;
        // heard at once on the dyno
        if (_synth is RecordedEngine playing)
        {
            if (playing.Whistle != null) playing.Whistle = _setUp.Whistle(TurboSlider.Value);
            playing.ValveGain = Gain(tune);
        }
        ShowTune();
        _ = PreviewTurboAsync();
    }

    private static float Gain(CarTune t) => t.Flutter == null ? 1 : (float)Math.Pow(10, t.FlutterGain / 20);

    private int _previews;
    /// <summary>What the dyno plays over the recordings: which recordings, and the whistle and flutter that aren't in the mod yet.</summary>
    private (EngineRecordings? On, string? Whistle, string? Flutter) _previewed;

    /// <summary>A whistle or a flutter that was just chosen is heard in the next pull, before it is saved.</summary>
    private async Task PreviewTurboAsync()
    {
        if (_recordings is not { } on || TuneNow is not { } now || _tuneSaved is not { } saved || _setUp is not { } of) return;
        // one that is saved can be in the recordings already
        var flutter = now.Flutter == saved.Flutter && on.Flutter == null ? null : now.Flutter;
        if (_previewed.On != on) _previewed = (on, saved.Whistle, on.Flutter);
        if (_previewed == (on, now.Whistle, flutter)) return;
        int load = ++_previews;
        try
        {
            var whistle = now.Whistle == null ? null : await BlowOff.HeardAsync(now.Whistle);
            var valves = flutter != null && Sounds.Source(flutter) is { } file ? new[] { new[] { await Sounds.TurboAsync(file, true) } } : Array.Empty<string[]>();
            if (load != _previews || _recordings != on) return;
            await Task.Run(() => on.Boost(whistle, valves, whistle == null ? null : of.Whistle(now.Turbo ?? 0), Gain(now)));
            if (load != _previews || _recordings != on) return;
            _previewed = (on, now.Whistle, flutter);
            if (VoiceBox.SelectedIndex <= 0) ChangeVoice();
        }
        catch (Exception ex) { App.Log($"turbo preview: {ex.Message}"); }
    }

    private void TurboSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetTune();
    private void Tuning_Changed(object sender, RoutedEventArgs e) => SetTune();

    private void ValveBox_SelectionChanged(object sender, SelectionChangedEventArgs e) => SetTune();

    /// <summary>What the files were called that were chosen as flutters and whistles, by their names in the work folder.</summary>
    private readonly Dictionary<string, string> _flutterTitles = new();

    private async void Flutter_Click(object sender, RoutedEventArgs e)
    {
        if (await AskSoundAsync() is { } file) await OwnAsync(file, false);
    }

    private async void Whistle_Click(object sender, RoutedEventArgs e)
    {
        if (await AskSoundAsync() is { } file) await OwnAsync(file, true);
    }

    private static async Task<string?> AskSoundAsync()
    {
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.MusicLibrary };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var x in AudioFiles.Kinds.Concat(AudioFiles.Banks)) picker.FileTypeFilter.Add(x);
        return (await picker.AskFileAsync())?.Path;
    }

    /// <summary>A sound file of the user's for the turbo's whistle, or its flutter.</summary>
    private async Task OwnAsync(string path, bool whistle)
    {
        if (_tuneSaved == null) return;
        int load = _tuneLoads;
        try
        {
            var source = await Sounds.TakeAsync(path);
            // whether it is a sound at all
            await Sounds.SourceAsync(new SoundChange("", "") { Source = source });
            if (load != _tuneLoads) return;
            _flutterTitles[source] = Path.GetFileName(path);
            var own = whistle ? new Valve(BlowOff.Own + source, OwnTitle(path)) : Own(new CarTune("", Flutter: source, FlutterTitle: Path.GetFileName(path)));
            var box = whistle ? WhistleBox : ValveBox;
            _tuneFilling = true;
            box.ItemsSource = ((List<Valve>)box.ItemsSource).Where(v => v.File == null && v.Name?.StartsWith(BlowOff.Own) != true).Append(own).ToList();
            // the game's turbos are so quiet that the engine drowns them out
            if (whistle) TurboClearCheck.IsChecked = true;
            _tuneFilling = false;
            box.SelectedItem = own;
        }
        catch (Exception ex) when (ex is ToolException or IOException or UnauthorizedAccessException)
        {
            Mod.Show(InfoBarSeverity.Error, "That file can't be used", ex.Message);
        }
    }

    private void TurboReset_Click(object sender, RoutedEventArgs e)
    {
        _tuneFilling = true;
        TurboSlider.Value = FlutterSlider.Value = 0;
        TurboClearCheck.IsChecked = false;
        ValveBox.SelectedIndex = WhistleBox.SelectedIndex = 0;
        _tuneFilling = false;
        SetTune();
    }

    private async Task SaveTunesAsync()
    {
        var edits = new SoundEdits();
        edits.Load(EditMod.Folder);
        foreach (var t in _tunes.Values) edits.Set(t with { Valve = null, Cams = 0 });
        await edits.SaveAsync(EditMod.Folder);
        if (_tuneSaved is { } s)
        {
            var now = _tunes.GetValueOrDefault(s.Car, s);
            if (now.Valve != s.Valve || now.Cams != s.Cams) await EngineSounds.SetUpAsync(EditMod.Folder, now.Valve, now.Cams);
            edits.Load(EditMod.Folder);
            _tuneSaved = edits.Tune(s.Car) with { Valve = now.Valve, Cams = now.Cams };
        }
        _tunes.Clear();
        FillTune();
        EditMod.Raise();
        ReloadVoice();
    }

#if DEBUG
    /// <summary>tuning | turbo | volume | dB ; cams | percent ; clear | on or off ; reset ; show ; state</summary>
    private async Task<string> TurboTestAsync(string[] a)
    {
        for (int i = 0; i < 300 && _setUp == null; i++) await Task.Delay(100);
        switch (a.Length > 2 ? a[2] : "state")
        {
            case "volume": TurboSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "cams": CamsSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "clear": TurboClearCheck.IsChecked = a[3] == "on"; break;
            case "valve": ValveBox.SelectedItem = ((List<Valve>)ValveBox.ItemsSource).First(v => v.Name == (a[3] == "-" ? null : a[3])); break;
            case "whistle": WhistleBox.SelectedItem = ((List<Valve>)WhistleBox.ItemsSource).First(v => v.Name == (a[3] == "-" ? null : a[3])); break;
            case "flutter": await OwnAsync(a[3], false); break;
            case "own-whistle": await OwnAsync(a[3], true); break;
            case "flutter-volume": FlutterSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "reset": TurboReset_Click(this, null!); break;
            case "show": Tabs.SelectedItem = SoundTab; await Task.Delay(100); TurboCard.StartBringIntoView(); await Task.Delay(800); break;
        }
        return $"{TuneNow}; saved {_tuneSaved}; {(_setUp?.Turbo is { } l ? string.Join(", ", l.Select(x => $"{x.Volume} + {x.Own} dB")) : "no turbo")}; {_setUp?.Spares} spares; unsaved {Mod.Unsaved}; {TurboSlider.Header}; heard at {(_synth as RecordedEngine)?.Whistle:0.#} dB";
    }
#endif
}
