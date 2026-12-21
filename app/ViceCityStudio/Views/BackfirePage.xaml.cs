using System.Globalization;
using GTA6TechStudio.Services;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.UI;

namespace GTA6TechStudio.Views;

/// <summary>The backfire: the flame's colour and size, and Forza Horizon 6's pops in place of the game's.</summary>
public sealed partial class BackfirePage : Page
{
    private static readonly (string Name, Color Colour)[] Quick =
    {
        ("Blue", Color.FromArgb(255, 26, 102, 255)), ("Green", Color.FromArgb(255, 40, 255, 80)), ("Purple", Color.FromArgb(255, 150, 40, 255)),
        ("Pink", Color.FromArgb(255, 255, 40, 200)), ("Red", Color.FromArgb(255, 255, 30, 20)), ("White", Color.FromArgb(255, 235, 240, 255))
    };

    private const string GameOwn = "The game's own";
    private static readonly string[] Kinds = { "both", "bangs", "crackles" };

    private BackfireLook _saved = BackfireLook.Stock;
    private BackfireLook _now = BackfireLook.Stock;
    /// <summary>True while the controls are set from what is kept (and while the page is made), so they change nothing.</summary>
    private bool _filling = true;
    private readonly MediaPlayer _player = new() { AudioCategory = MediaPlayerAudioCategory.Media };
    private readonly Random _random = new();

    public BackfirePage()
    {
        InitializeComponent();
        _filling = false;
        NavigationCacheMode = NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
        foreach (var (name, colour) in Quick)
        {
            var b = new Button { Width = 34, Height = 34, Padding = new Thickness(0), CornerRadius = new CornerRadius(17), Background = new SolidColorBrush(colour) };
            ToolTipService.SetToolTip(b, name);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, name);
            b.Click += (_, _) => { OwnColour.IsOn = true; Picker.Color = colour; };
            Swatches.Children.Add(b);
        }
        Unloaded += (_, _) => _player.Pause();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (!Mod.Unsaved) await ReloadAsync();
    }

    private Task ReloadAsync()
    {
        if (!App.Settings.GameFolderValid) { EmptyText.Text = "Set up the game first"; Settings.Visibility = Visibility.Collapsed; return Task.CompletedTask; }
        EmptyText.Text = "";
        _saved = _now = Backfire.Read(EditMod.Folder);
        FillPops();
        Fill();
        return Task.CompletedTask;
    }

    private void FillPops()
    {
        _filling = true;
        PopsBox.Items.Clear();
        PopsBox.Items.Add(GameOwn);
        var root = Backfire.ForzaRoot();
        if (root != null) foreach (var b in Backfire.Banks(root)) PopsBox.Items.Add($"Forza: {b}");
        PopsText.Text = root == null
            ? "Forza Horizon 6 wasn't found, so only the game's own pops are here. Pick its folder in Settings to use its backfire sounds."
            : "Forza Horizon 6's backfire sounds take the place of the game's pops. Each car has bangs or crackles, or none.";
        _filling = false;
    }

    private static Color ColourOf(double[] c) => Color.FromArgb(255, (byte)Math.Round(c[0] * 255), (byte)Math.Round(c[1] * 255), (byte)Math.Round(c[2] * 255));

    /// <summary>The controls as <see cref="_now"/> has it.</summary>
    private void Fill()
    {
        _filling = true;
        OwnColour.IsOn = _now.Colour != null;
        Picker.Visibility = OwnColour.IsOn ? Visibility.Visible : Visibility.Collapsed;
        if (_now.Colour != null) Picker.Color = ColourOf(_now.Colour);
        SizeSlider.Value = _now.Size;
        var pops = _now.Pops == null ? GameOwn : $"Forza: {_now.Pops}";
        if (!PopsBox.Items.Contains(pops)) PopsBox.Items.Add(pops);
        PopsBox.SelectedItem = pops;
        KindBox.SelectedIndex = Math.Max(0, Array.IndexOf(Kinds, _now.Kind));
        _filling = false;
        Show();
    }

    private void Show()
    {
        var c = ColourOf(_now.Colour ?? Backfire.GameOrange);
        FlameMiddle.Color = c;
        FlameEnd.Color = Color.FromArgb(0, c.R, c.G, c.B);
        GlowInner.Color = c;
        GlowOuter.Color = Color.FromArgb(0, c.R, c.G, c.B);
        FlameScale.ScaleX = FlameScale.ScaleY = _now.Size;
        Glow.RenderTransformOrigin = new Windows.Foundation.Point(0.4, 0.55);
        Glow.RenderTransform = new ScaleTransform { ScaleX = Math.Sqrt(_now.Size), ScaleY = Math.Sqrt(_now.Size) };
        SizeText.Text = Math.Abs(_now.Size - 1) < 0.001 ? "As big as the game's" : $"{_now.Size.ToString("0.0", CultureInfo.CurrentCulture)} times the game's";
        KindBox.IsEnabled = _now.Pops != null;
        PlayButton.IsEnabled = _now.Pops != null;
        ResetButton.IsEnabled = !_now.SameAs(BackfireLook.Stock);
        Mod.Unsaved = !_now.SameAs(_saved);
    }

    private void Set(BackfireLook look)
    {
        if (_filling) return;
        _now = look;
        Show();
    }

    private double[] PickedColour() => new[] { Math.Round(Picker.Color.R / 255.0, 3), Math.Round(Picker.Color.G / 255.0, 3), Math.Round(Picker.Color.B / 255.0, 3) };

    private void OwnColour_Toggled(object sender, RoutedEventArgs e)
    {
        if (Picker == null) return;
        Picker.Visibility = OwnColour.IsOn ? Visibility.Visible : Visibility.Collapsed;
        if (OwnColour.IsOn && !_filling && _now.Colour == null) Picker.Color = Quick[0].Colour;
        Set(_now with { Colour = OwnColour.IsOn ? PickedColour() : null });
    }

    private void Picker_ColorChanged(ColorPicker sender, ColorChangedEventArgs args)
    {
        if (OwnColour.IsOn) Set(_now with { Colour = PickedColour() });
    }

    private void SizeSlider_ValueChanged(object sender, Microsoft.UI.Xaml.Controls.Primitives.RangeBaseValueChangedEventArgs e) => Set(_now with { Size = Math.Round(e.NewValue, 1) });

    private void PopsBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (PopsBox.SelectedItem is not string s) return;
        Set(_now with { Pops = s == GameOwn ? null : s["Forza: ".Length..] });
    }

    private void KindBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (KindBox.SelectedIndex >= 0) Set(_now with { Kind = Kinds[KindBox.SelectedIndex] });
    }

    private async void Play_Click(object sender, RoutedEventArgs e)
    {
        if (_now.Pops is not { } bank) return;
        PlayButton.IsEnabled = false;
        try
        {
            var sounds = await Backfire.SoundsAsync(bank);
            if (sounds.Count > 0)
            {
                _player.Source = MediaSource.CreateFromUri(new Uri(sounds[_random.Next(sounds.Count)]));
                _player.Play();
            }
        }
        catch (Exception ex) when (ex is ToolException or IOException)
        {
            Mod.Show(InfoBarSeverity.Error, "Can't read Forza's backfire sounds", ex.Message);
        }
        PlayButton.IsEnabled = _now.Pops != null;
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        _now = BackfireLook.Stock with { Keys = _now.Keys };
        Fill();
    }

    private async Task SaveAsync()
    {
        await Backfire.SaveAsync(EditMod.Folder, _now);
        _saved = _now = Backfire.Read(EditMod.Folder);
        EditMod.Raise();
        Show();
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

#if DEBUG
    /// <summary>backfire | colour | r,g,b or - ; backfire | size | s ; backfire | pops | V8 or - | both/bangs/crackles ; backfire | save | mod ; backfire | state</summary>
    public async Task<string> TestAsync(string[] a)
    {
        switch (a[1])
        {
            case "colour":
                if (a[2] == "-") OwnColour.IsOn = false;
                else
                {
                    var c = a[2].Split(',').Select(v => double.Parse(v, CultureInfo.InvariantCulture)).ToArray();
                    OwnColour.IsOn = true;
                    Picker.Color = ColourOf(c);
                }
                break;
            case "size": SizeSlider.Value = double.Parse(a[2], CultureInfo.InvariantCulture); break;
            case "pops":
                PopsBox.SelectedItem = a[2] == "-" ? GameOwn : $"Forza: {a[2]}";
                if (a.Length > 3) KindBox.SelectedIndex = Array.IndexOf(Kinds, a[3]);
                break;
            case "play": Play_Click(this, null!); await Task.Delay(1500); _player.Pause(); return $"played {_player.Source != null}";
            case "reset": Reset_Click(this, null!); break;
            case "save": EditMod.Name = a[2]; await Task.Delay(300); return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
        }
        await Task.Delay(200);
        return $"colour {(_now.Colour == null ? "-" : string.Join(",", _now.Colour.Select(v => v.ToString(CultureInfo.InvariantCulture))))} size {_now.Size.ToString(CultureInfo.InvariantCulture)} pops {_now.Pops ?? "-"} {_now.Kind} unsaved {Mod.Unsaved} forza {PopsBox.Items.Count - 1}";
    }
#endif
}
