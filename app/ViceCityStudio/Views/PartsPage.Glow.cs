using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace GTA6TechStudio.Views;

/// <summary>Parts that light up with one of the vehicle's lamps: after the face lights of Lights-VCS, made for 0.6.4, with a part in place of numbered faces.</summary>
public sealed partial class PartsPage
{
    /// <summary>The kinds of lamps whose glass can shine all over.</summary>
    private static readonly string[] WholeLens = { "taillight", "brakelight", "indicator", "reversinglight" };

    private static Windows.UI.Color Rgb(string hex) => LampTune.Parts(hex) is var c ? Windows.UI.Color.FromArgb(255, (byte)(c[0] * 255), (byte)(c[1] * 255), (byte)(c[2] * 255)) : default;

    /// <summary>The selected part's light. Called while the panel is filled.</summary>
    private void ShowGlow(PartState p)
    {
        var lamps = _project!.Parts.Where(x => x is { Light: true, Hidden: false } && !IsPlace(x)).OrderBy(x => x.Label, StringComparer.CurrentCultureIgnoreCase).ToList();
        GlowPanel.Visibility = p.OnCar && lamps.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        var list = lamps.Select(x => new Choice(x.Label, x.Bone)).Prepend(new Choice(p.IsLampGlass ? "The lamp it is on" : "Nothing", null)).ToList();
        if (p.Glow is { } g && list.All(c => c.Value != g.Circuit)) list.Add(new Choice($"{PartNames.Friendly(g.Circuit)} (off)", g.Circuit));
        if (GlowBox.ItemsSource is not List<Choice> had || !had.SequenceEqual(list)) GlowBox.ItemsSource = list;
        GlowBox.SelectedItem = list.First(c => c.Value == p.Glow?.Circuit);
        LensCheck.Visibility = p.IsLampGlass && WholeLens.Contains(VehicleLamps.KindOf(_project.CircuitOf(p)).Id) ? Visibility.Visible : Visibility.Collapsed;
        LensCheck.IsChecked = p.FullLens;
        GlowNight.Visibility = p.IsLampGlass || p.Glow != null ? Visibility.Visible : Visibility.Collapsed;
        GlowLook.Visibility = !p.IsLampGlass && p.Glow != null ? Visibility.Visible : Visibility.Collapsed;
        if (p.IsLampGlass || p.Glow is not { } glow) return;
        var colour = Rgb(glow.Colour ?? PartGlow.ColourFor(glow.Circuit));
        GlowSwatch.Background = new SolidColorBrush(colour);
        if (GlowPicker.Color != colour) GlowPicker.Color = colour;
        if (GlowPower.Value != glow.Power) GlowPower.Value = glow.Power;
    }

    private void ChangeGlow(Func<PartState, PartState> change, string key = "")
    {
        if (!_syncing && Primary is { IsStock: false } p) Change(new[] { p.Id }, change, key.Length == 0 ? "" : $"glow {p.Id} {key}");
    }

    private void GlowBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (GlowBox.SelectedItem is not Choice c) return;
        ChangeGlow(p => p with { Glow = c.Value is not { } bone ? null : p.IsLampGlass ? new PartGlow(bone)
            // what was chosen stays, unless it is only what the other kind of lamp starts with
            : p.Glow is { } was && was.Colour != PartGlow.ColourFor(was.Circuit) ? was with { Circuit = bone } : new PartGlow(bone, PartGlow.ColourFor(bone), p.Glow?.Power ?? 1) });
    }

    private void Lens_Click(object sender, RoutedEventArgs e) => ChangeGlow(p => p with { FullLens = LensCheck.IsChecked == true });

    private void GlowPicker_Changed(ColorPicker sender, ColorChangedEventArgs e) =>
        ChangeGlow(p => p.Glow is { } g ? p with { Glow = g with { Colour = $"{e.NewColor.R:X2}{e.NewColor.G:X2}{e.NewColor.B:X2}" } } : p, "colour");

    private void GlowPower_Changed(object sender, RangeBaseValueChangedEventArgs e) =>
        ChangeGlow(p => p.Glow is { } g ? p with { Glow = g with { Power = Math.Round(Math.Clamp(e.NewValue, 0, PartGlow.Most), 1) } } : p, "power");

    /// <summary>The Lights tab at night, with the lamp of the selected part on.</summary>
    private async void GlowNight_Click(object sender, RoutedEventArgs e) => await GlowNightAsync();

    private async Task GlowNightAsync()
    {
        if (_project is not { } project || Primary is not { } p || project.CircuitOf(p) is not { } circuit || project.LampOn(circuit) is not { } lamp) return;
        ViewBar.SelectedItem = LightsItem;
        await Task.Yield();
        Select(lamp.Id);
        await SetNightAsync(true);
        var kind = VehicleLamps.KindOf(circuit).Id;
        foreach (var (button, of) in NightSwitches) if (of == kind) button.IsChecked = true;
        Sync();
    }

#if DEBUG
    // glow | circuit|<lamp's bone or ->; colour|RRGGBB; power|<times>; lens|on or off; night
    internal async Task<string> TestGlowAsync(string[] a)
    {
        switch (a[1])
        {
            case "circuit": GlowBox.SelectedItem = ((List<Choice>)GlowBox.ItemsSource).First(c => c.Value == (a[2] == "-" ? null : a[2])); break;
            case "colour": GlowPicker.Color = Rgb(a[2]); break;
            case "power": GlowPower.Value = double.Parse(a[2], System.Globalization.CultureInfo.InvariantCulture); break;
            case "lens": LensCheck.IsChecked = a[2] == "on"; Lens_Click(this, null!); break;
            case "night": await GlowNightAsync(); await Task.Delay(2500); break;
        }
        await Task.Delay(200);
        return $"{string.Join("; ", Selected.Select(p => $"{p.Label} on {p.Bone}, {p.Finish}: {p.Glow}, lens {p.FullLens}"))} | panel {GlowPanel.Visibility}, look {GlowLook.Visibility}, lens {LensCheck.Visibility} | "
            + string.Join("; ", _project!.Parts.Where(p => p.Glow != null).Select(p => $"{p.Label} {p.Glow} {string.Join(",", _project.Share(p.Glow!))}")) + $" | lamps {string.Join("; ", _tunes.Select(t => $"{t.Key} {t.Value.Colour} x{t.Value.Power:0.##}"))}";
    }
#endif
}
