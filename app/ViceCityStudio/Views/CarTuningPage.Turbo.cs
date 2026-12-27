using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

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

    /// <summary>A whistle or a blow-off valve in the list: one of Forza's by its name, or the game's (which has no valve).</summary>
    public sealed record Valve(string? Name, string Title);

    private bool TunesChanged => _tunes.Count > 0;

    private async Task LoadTuneAsync(VehicleInfo vehicle)
    {
        int load = ++_tuneLoads;
        (_tuneSaved, _setUp) = (null, null);
        FillTune();
        try
        {
            var folder = EditMod.Folder;
            var car = EngineSounds.SoundsOf(folder, vehicle.Name);
            var edits = new SoundEdits();
            edits.Load(folder);
            var of = await Sounds.SetUpAsync(car);
            var (valves, whistles) = (await BlowOff.NamesAsync(), await BlowOff.WhistlesAsync());
            if (load != _tuneLoads) return;
            var kept = edits.Tune(car);
            // the valve is in the engine sound that came from Forza
            var engine = EngineSounds.Of(folder);
            var valve = engine == null ? null : await BlowOff.OfAsync(engine);
            if (load != _tuneLoads) return;
            List<Valve> All(string none, IReadOnlyList<string> names, string? has) => new[] { new Valve(null, none) }.Concat(names.Append(has).OfType<string>().Distinct().Select(n => new Valve(n, BlowOff.Title(n)))).ToList();
            _tuneFilling = true;
            ValveBox.ItemsSource = All("None", valves, valve);
            WhistleBox.ItemsSource = All("The game's", whistles, kept.Whistle);
            ValveBox.IsEnabled = CamsSlider.IsEnabled = engine?.Engine != null;
            _tuneFilling = false;
            (_tuneSaved, _setUp) = (kept with { Valve = valve, Cams = engine?.Cams ?? 0 }, of);
        }
        catch (Exception ex)
        {
            // a vehicle without sounds of its own: a boat, a trailer
            if (load == _tuneLoads) App.Log($"tuning turbo of {vehicle.Name}: {ex.Message}");
        }
        if (load == _tuneLoads) FillTune();
    }

    private CarTune? TuneNow => _tuneSaved is { } s ? _tunes.GetValueOrDefault(s.Car, s) : null;

    private void FillTune()
    {
        _tuneFilling = true;
        var now = TuneNow;
        TurboCard.Visibility = _setUp?.Turbo != null ? Visibility.Visible : Visibility.Collapsed;
        TurboSlider.Value = now?.Turbo ?? 0;
        TurboClearCheck.IsChecked = now?.Clear == true;
        ValveBox.SelectedItem = (ValveBox.ItemsSource as List<Valve>)?.FirstOrDefault(v => v.Name == now?.Valve);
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
        TurboReset.IsEnabled = TuneNow is { } t && (!t.Nothing || t.Valve != null);
        UpdateButtons();
    }

    private void SetTune()
    {
        if (_tuneFilling || _tuneSaved is not { } saved || _setUp == null) return;
        var tune = saved with { Turbo = TurboSlider.Value == 0 ? null : TurboSlider.Value, Clear = TurboClearCheck.IsChecked == true, Valve = (ValveBox.SelectedItem as Valve)?.Name, Whistle = (WhistleBox.SelectedItem as Valve)?.Name, Cams = CamsSlider.Value / 100 };
        if (tune == saved) _tunes.Remove(saved.Car); else _tunes[saved.Car] = tune;
        // heard at once on the dyno; another whistle, once it is saved
        if (_synth is RecordedEngine { Whistle: not null } playing) playing.Whistle = _setUp.Whistle(TurboSlider.Value);
        ShowTune();
    }

    private void TurboSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetTune();
    private void Tuning_Changed(object sender, RoutedEventArgs e) => SetTune();

    private void ValveBox_SelectionChanged(object sender, SelectionChangedEventArgs e) => SetTune();

    private void TurboReset_Click(object sender, RoutedEventArgs e)
    {
        _tuneFilling = true;
        TurboSlider.Value = 0;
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
            case "reset": TurboReset_Click(this, null!); break;
            case "show": Tabs.SelectedItem = SoundTab; await Task.Delay(100); TurboCard.StartBringIntoView(); await Task.Delay(800); break;
        }
        return $"{TuneNow}; saved {_tuneSaved}; {(_setUp?.Turbo is { } l ? string.Join(", ", l.Select(x => $"{x.Volume} + {x.Own} dB")) : "no turbo")}; {_setUp?.Spares} spares; unsaved {Mod.Unsaved}; {TurboSlider.Header}; heard at {(_synth as RecordedEngine)?.Whistle:0.#} dB";
    }
#endif
}
