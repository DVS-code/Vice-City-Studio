using System.Globalization;
using GTA6TechStudio.Models;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace GTA6TechStudio.Views;

/// <summary>
/// What the Car Tuning Shop sets of a car's sound besides its recordings (<see cref="CarTune"/>): how loud its turbo is, with or without the
/// game's filter on it. Kept with the mod's sounds (<see cref="SoundEdits"/>).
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

    private bool TunesChanged => _tunes.Count > 0;

    private async Task LoadTuneAsync(VehicleInfo vehicle)
    {
        int load = ++_tuneLoads;
        (_tuneSaved, _setUp) = (null, null);
        FillTune();
        try
        {
            var folder = EditMod.Folder;
            var car = EngineSounds.VoiceOf(folder) ?? $"{Vehicles.Joaat(vehicle.Name):x8}";
            var edits = new SoundEdits();
            edits.Load(folder);
            var of = await Sounds.SetUpAsync(car);
            if (load != _tuneLoads) return;
            (_tuneSaved, _setUp) = (edits.Tune(car), of);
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
        _tuneFilling = false;
        ShowTune();
    }

    private void ShowTune()
    {
        int db = (int)TurboSlider.Value;
        TurboSlider.Header = db == 0 ? "Volume: the game's" : $"Volume: {db.ToString("+0;-0", CultureInfo.CurrentCulture)} dB";
        TurboReset.IsEnabled = TuneNow is { } t && (t.Turbo != null || t.Clear);
        UpdateButtons();
    }

    private void SetTune()
    {
        if (_tuneFilling || _tuneSaved is not { } saved || _setUp == null) return;
        var tune = saved with { Turbo = TurboSlider.Value == 0 ? null : TurboSlider.Value, Clear = TurboClearCheck.IsChecked == true };
        if (tune == saved) _tunes.Remove(saved.Car); else _tunes[saved.Car] = tune;
        ShowTune();
    }

    private void TurboSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetTune();
    private void Tuning_Changed(object sender, RoutedEventArgs e) => SetTune();

    private void TurboReset_Click(object sender, RoutedEventArgs e)
    {
        _tuneFilling = true;
        TurboSlider.Value = 0;
        TurboClearCheck.IsChecked = false;
        _tuneFilling = false;
        SetTune();
    }

    private async Task SaveTunesAsync()
    {
        var edits = new SoundEdits();
        edits.Load(EditMod.Folder);
        foreach (var t in _tunes.Values) edits.Set(t);
        await edits.SaveAsync(EditMod.Folder);
        _tunes.Clear();
        if (_tuneSaved is { } s) _tuneSaved = edits.Tune(s.Car);
        FillTune();
        EditMod.Raise();
    }

#if DEBUG
    /// <summary>tuning | turbo | volume | dB ; clear | on or off ; reset ; show ; state</summary>
    private async Task<string> TurboTestAsync(string[] a)
    {
        for (int i = 0; i < 300 && _setUp == null; i++) await Task.Delay(100);
        switch (a.Length > 2 ? a[2] : "state")
        {
            case "volume": TurboSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "clear": TurboClearCheck.IsChecked = a[3] == "on"; break;
            case "reset": TurboReset_Click(this, null!); break;
            case "show": TurboCard.StartBringIntoView(); await Task.Delay(800); break;
        }
        return $"{TuneNow}; saved {_tuneSaved}; {(_setUp?.Turbo is { } l ? string.Join(", ", l.Select(x => $"{x.Volume} dB {x.Filter} Hz")) : "no turbo")}; {_setUp?.Spares} spares; unsaved {Mod.Unsaved}; {TurboSlider.Header}";
    }
#endif
}
