using System.Globalization;
using GTA6TechStudio.Services;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace GTA6TechStudio.Views;

/// <summary>
/// The backfire in the Car Tuning Shop: the flame's colour and size, and Forza Horizon 6's pops in place of the game's (<see cref="Backfire"/>).
/// On the dyno the car backfires when the throttle shuts at high revs: the flame at its exhausts, as big as it is set, and the pops it has in
/// the game (bangs, crackles or none), as loud as the mod makes them, beside the engine's own recordings.
/// </summary>
public sealed partial class CarTuningPage
{
    private static readonly (string Name, Color? Colour)[] FlameColours =
    {
        ("The game's orange", null), ("Blue", Color.FromArgb(255, 26, 102, 255)), ("Green", Color.FromArgb(255, 40, 255, 80)), ("Purple", Color.FromArgb(255, 150, 40, 255)),
        ("Pink", Color.FromArgb(255, 255, 40, 200)), ("Red", Color.FromArgb(255, 255, 30, 20)), ("White", Color.FromArgb(255, 235, 240, 255))
    };

    private const string GameOwnPops = "The game's own";
    private static readonly string[] PopKinds = { "both", "bangs", "crackles" };

    private BackfireLook _bfSaved = BackfireLook.Stock, _bf = BackfireLook.Stock;
    /// <summary>True while the controls are set from the backfire (and while the page is made), so they change nothing.</summary>
    private bool _bfFilling = true;
    private readonly ColorPicker _picker = new() { ColorSpectrumShape = ColorSpectrumShape.Ring, IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorChannelTextInputVisible = false, IsHexInputVisible = true };
    private readonly List<Button> _swatches = new();
    /// <summary>The mod the car on the rollers comes from (a converted car's), whose sounds it is heard with.</summary>
    private string? _carFolder;
    /// <summary>The saved conversion that is shown, if it is one.</summary>
    private SavedPartsMod? _car;
    /// <summary>Which pops the car on the rollers has in the game (bangs, crackles, none); null: not known yet.</summary>
    private string? _carPops;
    /// <summary>The pops it backfires with as the backfire is set now.</summary>
    private List<PopSound> _popSet = new();
    private int _popLoads;
    private PopSource? _pops;
    private EnginePlayer? _popPlayer;
    private readonly Random _random = new();
    private readonly System.Diagnostics.Stopwatch _flameClock = new();
    private double _flameLast, _quietFor;
    private bool _flameTicking;
    /// <summary>The throttle was open since the last backfire.</summary>
    private bool _armed;
    private float _nextPop;
    private int _popsLeft, _fired;

    private void InitBackfire()
    {
        foreach (var (name, colour) in FlameColours)
        {
            var c = colour ?? Colour(Backfire.GameOrange);
            var b = new Button { Width = 30, Height = 30, Padding = new Thickness(0), CornerRadius = new CornerRadius(15), Background = new SolidColorBrush(c), BorderThickness = new Thickness(2) };
            ToolTipService.SetToolTip(b, name);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, name);
            b.Click += (_, _) => SetBackfire(_bf with { Colour = colour is { } own ? Fraction(own) : null });
            _swatches.Add(b);
            Swatches.Children.Add(b);
        }
        var more = new Button { Width = 30, Height = 30, Padding = new Thickness(0), CornerRadius = new CornerRadius(15), Content = new FontIcon { Glyph = "\uE790", FontSize = 13 } };
        ToolTipService.SetToolTip(more, "Another colour");
        more.Flyout = new Flyout { Content = _picker };
        more.Flyout.Opening += (_, _) => { _bfFilling = true; _picker.Color = Colour(_bf.Colour ?? Backfire.GameOrange); _bfFilling = false; };
        _picker.ColorChanged += (_, e) => { if (!_bfFilling) SetBackfire(_bf with { Colour = Fraction(e.NewColor) }); };
        Swatches.Children.Add(more);
        PopKindBox.SelectedIndex = 0;
        _bfFilling = false;
        Loaded += (_, _) => { if (App.Settings.GameFolderValid) _ = LoadFlamePicturesAsync(); };
        Unloaded += (_, _) => { if (!IsLoaded) QuietPops(); };
    }

    private static Color Colour(double[] c) => Color.FromArgb(255, (byte)Math.Round(c[0] * 255), (byte)Math.Round(c[1] * 255), (byte)Math.Round(c[2] * 255));
    private static double[] Fraction(Color c) => new[] { Math.Round(c.R / 255.0, 3), Math.Round(c.G / 255.0, 3), Math.Round(c.B / 255.0, 3) };

    private bool BackfireChanged => !_bf.SameAs(_bfSaved);

    /// <summary>The backfire as the mod open has it.</summary>
    private void ReadBackfire()
    {
        _bfSaved = _bf = Backfire.Read(EditMod.Folder);
        _bfFilling = true;
        PopsBox.Items.Clear();
        PopsBox.Items.Add(GameOwnPops);
        foreach (var b in Backfire.Banks()) PopsBox.Items.Add(PopsTitle(b));
        _bfFilling = false;
        FillBackfire();
    }

    /// <summary><c>vanilla-I4</c> as "Vanilla: I4".</summary>
    private static string PopsTitle(string bank) => bank.StartsWith(BlowOff.Vanilla) ? $"Vanilla: {bank[BlowOff.Vanilla.Length..]}" : $"{(Forza.HasModdedSounds ? "Modded" : "Forza")}: {bank}";

    private void FillBackfire()
    {
        _bfFilling = true;
        FlameSlider.Value = _bf.Size;
        LifeSlider.Value = _bf.Life;
        var pops = _bf.Pops == null ? GameOwnPops : PopsTitle(_bf.Pops);
        if (!PopsBox.Items.Contains(pops)) PopsBox.Items.Add(pops);
        PopsBox.SelectedItem = pops;
        PopKindBox.SelectedIndex = Math.Max(0, Array.IndexOf(PopKinds, _bf.Kind));
        LoudSlider.Value = _bf.Over;
        _bfFilling = false;
        ShowBackfire();
    }

    private void SetBackfire(BackfireLook look)
    {
        if (_bfFilling) return;
        bool sound = look.Pops != _bf.Pops || look.Kind != _bf.Kind;
        _bf = look;
        ShowBackfire(sound);
    }

    private void ShowBackfire(bool sound = true)
    {
        _room?.FlameLook(_bf.Colour, (float)_bf.Size, (float)_bf.Life);
        var accent = (Application.Current.Resources["AccentFillColorDefaultBrush"] as Brush) ?? new SolidColorBrush(Colors.White);
        for (int i = 0; i < _swatches.Count; i++)
        {
            bool on = FlameColours[i].Colour is { } c ? _bf.Colour != null && Fraction(c).SequenceEqual(_bf.Colour) : _bf.Colour == null;
            _swatches[i].BorderBrush = on ? accent : new SolidColorBrush(Colors.Transparent);
        }
        FlameSlider.Header = Math.Abs(_bf.Size - 1) < 0.001 ? "Flame size: as big as the game's" : $"Flame size: {_bf.Size.ToString("0.0", CultureInfo.CurrentCulture)} times the game's";
        LifeSlider.Header = Math.Abs(_bf.Life - 1) < 0.001 ? "Flame lasts: as long as the game's" : $"Flame lasts: {_bf.Life.ToString("0.0", CultureInfo.CurrentCulture)} times as long";
        LoudSlider.Header = _bf.Over == 0 ? "Pops volume: the game's" : $"Pops volume: {_bf.Over.ToString("+0;-0", CultureInfo.CurrentCulture)} dB";
        PopKindBox.Visibility = _bf.Pops != null ? Visibility.Visible : Visibility.Collapsed;
        BackfireReset.IsEnabled = !_bf.IsStock;
        if (sound) _ = LoadPopsAsync();
        UpdateButtons();
    }

    private void FlameSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetBackfire(_bf with { Size = Math.Round(e.NewValue, 1) });

    private void LifeSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetBackfire(_bf with { Life = Math.Round(e.NewValue * 2) / 2 });

    private void PopsBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_bfFilling || PopsBox.SelectedItem is not string s) return;
        var pops = s == GameOwnPops ? null : Backfire.Banks().FirstOrDefault(b => PopsTitle(b) == s) ?? _bf.Pops;
        // the game's volume leaves them under the engine
        SetBackfire(_bf with { Pops = pops, Loud = pops != null ? _bf.Loud ?? BackfireLook.Usual : _bf.Loud });
        _bfFilling = true;
        LoudSlider.Value = _bf.Over;
        _bfFilling = false;
    }

    private void LoudSlider_ValueChanged(object sender, RangeBaseValueChangedEventArgs e) => SetBackfire(_bf with { Loud = Math.Round(e.NewValue) });

    private void PopKindBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (PopKindBox.SelectedIndex >= 0) SetBackfire(_bf with { Kind = PopKinds[PopKindBox.SelectedIndex] });
    }

    private void BackfireReset_Click(object sender, RoutedEventArgs e)
    {
        // the volume is chosen now: an engine sound doesn't raise it again
        _bf = BackfireLook.Stock with { Keys = _bf.Keys, Loud = _bfSaved.Loud == null ? null : 0 };
        FillBackfire();
    }

    /// <summary>Reads the game's pictures of the flame once, and paints the flames with them.</summary>
    private async Task LoadFlamePicturesAsync()
    {
        if (DynoRoom.Pictures != null) return;
        try { DynoRoom.Pictures = await BackfirePreview.FlamePicturesAsync(); }
        catch (Exception ex) when (ex is ToolException or IOException or System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException) { App.Log($"tuning: the flame's pictures: {ex.Message}"); }
    }

    /// <summary>Reads which pops the car on the rollers has, and makes them as the backfire is set.</summary>
    private async Task LoadPopsAsync()
    {
        int load = ++_popLoads;
        if (_vehicle is not { } vehicle) { PopsNote.Text = ""; return; }
        FireButton.IsEnabled = false;
        PopsNote.Text = "Making the pops…";
        try
        {
            var kind = _carPops ?? await BackfirePreview.KindAsync(vehicle.Name, _carFolder);
            if (load != _popLoads) return;
            _carPops = kind;
            // the pops picked go to the cars with the kind picked; the others keep the game's
            bool picked = _bf.Pops != null && (_bf.Kind == "both" || _bf.Kind == kind);
            var set = kind == "none" ? new List<PopSound>() : await BackfirePreview.PopsAsync(picked ? _bf.Pops : null);
            if (load != _popLoads) return;
            _popSet = set.Where(p => p.Bang == (kind == "bangs")).ToList();
            string what = kind == "bangs" ? "bangs" : "crackles";
            PopsNote.Text = kind == "none" ? $"{vehicle.Title} has no pops in the game, only the flame."
                : picked || _bf.Pops == null ? $"{vehicle.Title} has {what}, and you hear them as in the game."
                : $"{vehicle.Title} has {what}, so it keeps the game's own.";
        }
        catch (Exception ex) when (ex is ToolException or IOException)
        {
            if (load != _popLoads) return;
            _popSet = new();
            PopsNote.Text = $"The pops can't be played: {ex.Message}";
            App.Log($"tuning backfire of {vehicle.Name}: {ex}");
        }
        FireButton.IsEnabled = _room != null;
    }

    private void Fire_Click(object sender, RoutedEventArgs e) => Fire();

    private void BackView_Click(object sender, RoutedEventArgs e)
    {
        if (_room != null) _orbit?.Frame(_room.Bounds, front: _room.FirstExhaust is { } at && at.Z < (_room.Bounds.Minimum.Z + _room.Bounds.Maximum.Z) / 2, room: 0.86f);
    }

    /// <summary>One backfire: a pop the car has, and the flame with it.</summary>
    private void Fire()
    {
        if (_room == null) return;
        var pop = _popSet.Count > 0 ? _popSet[_random.Next(_popSet.Count)] : null;
        if (pop != null)
        {
            if (_pops == null)
            {
                _pops = new PopSource { Volume = (float)VolumeSlider.Value / 100 };
                _popPlayer = new EnginePlayer(_pops, "pops");
            }
            _pops.Pop(pop.Samples, _bf.Over + 20 * Math.Log10((_synth as RecordedEngine)?.Room ?? 1));
        }
        // the flame when the sound is heard: it goes through a few blocks first
        _room.Fire(pop != null ? 0.08f : 0);
        _fired++;
        TickFlames();
    }

    private void TickFlames()
    {
        if (_flameTicking) return;
        _flameTicking = true;
        _flameClock.Restart();
        _flameLast = _quietFor = 0;
        CompositionTarget.Rendering += FlameTick;
    }

    private void FlameTick(object? sender, object e)
    {
        double now = _flameClock.Elapsed.TotalSeconds;
        float dt = (float)Math.Clamp(now - _flameLast, 0, 0.1);
        _flameLast = now;
        _room?.Animate(dt);
        if (_room is { Firing: true } || _pops is { Busy: true }) { _quietFor = 0; return; }
        if ((_quietFor += dt) < 2) return;
        // nothing for a while: the pops' sound is let go
        CompositionTarget.Rendering -= FlameTick;
        _flameTicking = false;
        QuietPops();
    }

    private void QuietPops()
    {
        _popPlayer?.Dispose();
        _popPlayer = null;
        _pops = null;
    }

    /// <summary>On the dyno: a backfire when the throttle shuts at high revs, and a few more while the engine runs down from them.</summary>
    private void Backfires(DynoRun run, float dt)
    {
        bool high = run.Rpm > 0.6f * run.Car.Redline;
        if (run.Throttle > 0.4f) _armed = true;
        if (_armed && run.Throttle < 0.15f && high)
        {
            _armed = false;
            Fire();
            _popsLeft = run.Phase == DynoPhase.SpinDown ? 3 : 0;
            _nextPop = 0.3f + 0.3f * (float)_random.NextDouble();
        }
        else if (_popsLeft > 0 && run.Throttle < 0.15f && run.Rpm > 0.5f * run.Car.Redline && (_nextPop -= dt) <= 0)
        {
            Fire();
            _popsLeft--;
            _nextPop = 0.25f + 0.4f * (float)_random.NextDouble();
        }
        if (run.Throttle < 0.15f) _armed = false;
    }

#if DEBUG
    /// <summary>tuning | backfire | colour | r,g,b or - ; size | s ; pops | V8 or - | both/bangs/crackles ; fire ; flame | ms | seed ; run-fire | ms ; back ; reset ; state</summary>
    private async Task<string> BackfireTestAsync(string[] a)
    {
        float Number(int i) => float.Parse(a[i], CultureInfo.InvariantCulture);
        switch (a.Length > 2 ? a[2] : "state")
        {
            case "colour": SetBackfire(_bf with { Colour = a[3] == "-" ? null : a[3].Split(',').Select(v => double.Parse(v, CultureInfo.InvariantCulture)).ToArray() }); break;
            case "size": FlameSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "life": LifeSlider.Value = double.Parse(a[3], CultureInfo.InvariantCulture); break;
            case "pops":
                PopsBox.SelectedItem = a[3] == "-" ? GameOwnPops : PopsTitle(a[3]);
                if (a.Length > 4) PopKindBox.SelectedIndex = Array.IndexOf(PopKinds, a[4]);
                break;
            case "loud": LoudSlider.Value = Number(3); break;
            case "fire": Fire(); await Task.Delay(1200); break;
            case "pace": if (_room != null) _room.Pace = Number(3); return "paced";   // pace | 0.02: the flames in slow motion
            case "run-fire":   // run-fire | ms: starts a run and returns that long after its first backfire, for a picture
            {
                int was = _fired;
                StartRun();
                for (int i = 0; i < 6000 && _fired == was && _run != null; i++) await Task.Delay(10);
                await Task.Delay(int.Parse(a.Length > 3 ? a[3] : "200", CultureInfo.InvariantCulture));
                return $"fired {_fired - was} at {_run?.Rpm:0} rpm in {_run?.Phase}";
            }
            case "flame":   // flame | ms | seed: a backfire kept as it is that long after it began, for a picture (- lets it go)
                _room?.Hold(a.Length > 3 && a[3] == "-" ? null : a.Length > 3 ? float.Parse(a[3], CultureInfo.InvariantCulture) / 1000 : 0.05f, a.Length > 4 ? int.Parse(a[4], CultureInfo.InvariantCulture) : 1);
                TickFlames();
                await Task.Delay(300);
                return $"flame out, size {_bf.Size.ToString(CultureInfo.InvariantCulture)}";
            case "see":   // see | yaw | pitch | metres: the camera close to the first exhaust, for a picture
                if (_room?.FirstExhaust is { } mouth) _orbit?.Look(Number(3), Number(4), Number(5), mouth);
                await Task.Delay(200);
                return "looking";
            case "reset": BackfireReset_Click(this, null!); break;
            case "back": BackView_Click(this, null!); await Task.Delay(600); break;
        }
        for (int i = 0; i < 600 && PopsNote.Text.StartsWith("Making"); i++) await Task.Delay(100);
        await Task.Delay(200);
        return $"colour {(_bf.Colour == null ? "-" : string.Join(",", _bf.Colour.Select(v => v.ToString(CultureInfo.InvariantCulture))))} size {_bf.Size.ToString(CultureInfo.InvariantCulture)} life {_bf.Life.ToString(CultureInfo.InvariantCulture)} " +
            $"pops {_bf.Pops ?? "-"} {_bf.Kind} {_bf.Over:+0;-0;0} dB; car {_carPops ?? "?"}, {_popSet.Count} to play; fired {_fired}; unsaved {Mod.Unsaved}; forza {PopsBox.Items.Count - 1}\n{PopsNote.Text}\nflames: {_room?.FlameNote}; wheels: {_room?.WheelNote}; at most {_room?.FlameCost:0.0} ms a frame";
    }
#endif
}
