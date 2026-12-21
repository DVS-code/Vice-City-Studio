using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>The page's other side: the lamps of the vehicles.</summary>
public sealed partial class LightingPage
{
    private CarLights? _cars;
    private string _lamp = "headlight";
    private readonly Dictionary<string, (ListViewItem Item, Border Dot)> _lamps = new();
    private readonly List<(LampSetting Setting, TextBlock Name, Slider Slider, NumberBox Number, Button Reset)> _lampRows = new();
    private TextBlock _lampName = null!, _lampTip = null!, _lampColorName = null!;
    private Button _lampColorReset = null!;
    private ColorPicker _lampColor = null!;

    private bool OnCars => Tabs.Items.IndexOf(Tabs.SelectedItem) == 1;
    private bool Unsaved => _mod?.Changed == true || _cars?.Changed == true;

    private async void Tabs_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_mod == null) return;
        ShowTab();
        if (OnCars && _cars == null) await OpenCarsAsync();
    }

    private void ShowTab()
    {
        static Visibility If(bool on) => on ? Visibility.Visible : Visibility.Collapsed;
        bool cars = OnCars;
        WeatherList.Visibility = Middle.Visibility = SettingPane.Visibility = If(!cars);
        LampList.Visibility = CarMiddle.Visibility = LampPane.Visibility = If(cars && _cars != null);
        RefreshTab();
    }

    private void RefreshTab()
    {
        if (OnCars) RefreshCars(); else Refresh();
    }

    private async Task OpenCarsAsync()
    {
        Busy.IsActive = _cars == null && OnCars;
        try
        {
            _cars = await CarLights.OpenAsync();
            if (_lampRows.Count == 0) BuildCars();
            ShowTab();
        }
        catch (Exception ex)
        {
            App.Log($"car lights: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Can't read the car lights", ex.Message);
        }
        Busy.IsActive = false;
    }

    // ---- the controls ----

    private Button ResetButtonOf(string name, Action reset)
    {
        var b = new Button { Content = Icon("\uE777", 12), Width = 30, Height = 30, Padding = new Thickness(0), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
        ToolTipService.SetToolTip(b, "As the game has it");
        NameIt(b, $"Reset {name}");
        b.Click += (_, _) => { reset(); RefreshCars(); };
        Grid.SetColumn(b, 2);
        return b;
    }

    internal static Grid RowGrid() => new()
    {
        ColumnSpacing = 6, MinHeight = 30, ColumnDefinitions = { new() { Width = new GridLength(1, GridUnitType.Star) }, new() { Width = GridLength.Auto }, new() { Width = new GridLength(30) } },
        RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto } }
    };

    private void BuildCars()
    {
        _filling = true;
        foreach (var k in CarLights.Kinds)
        {
            var row = ListRow(k.Id, k.Name, k.Glyph);
            LampList.Items.Add(row.Item);
            _lamps[k.Id] = row;
        }
        LampList.SelectedItem = _lamps[_lamp].Item;

        _lampName = new TextBlock { FontSize = 16, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        _lampTip = new TextBlock { FontSize = 12, Opacity = 0.7, TextWrapping = TextWrapping.Wrap };
        LampRows.Children.Add(new StackPanel { Spacing = 2, Children = { _lampName, _lampTip } });

        var head = RowGrid();
        _lampColorName = new TextBlock { VerticalAlignment = VerticalAlignment.Center };
        _lampColorReset = ResetButtonOf("colour", () => _cars!.Set(_lamp, _cars.LookOf(_lamp) with { Color = null }));
        head.Children.Add(_lampColorName);
        head.Children.Add(_lampColorReset);
        _lampColor = new ColorPicker
        {
            IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorSliderVisible = false, IsColorChannelTextInputVisible = false, IsColorPreviewVisible = false,
            ColorSpectrumShape = ColorSpectrumShape.Ring, HorizontalAlignment = HorizontalAlignment.Center, MaxWidth = 260
        };
        _lampColor.ColorChanged += (_, a) =>
        {
            if (!_filling) ChangeLamp(l => l with { Color = LightingMod.Bright(a.NewColor.R / 255f, a.NewColor.G / 255f, a.NewColor.B / 255f) }, "color");
        };
        var chips = new Grid { ColumnSpacing = 6 };
        foreach (var (name, hex) in Chips)
        {
            var (r, g, b) = Rgb(hex);
            var chip = new Button { Width = 26, Height = 26, Padding = new Thickness(0), CornerRadius = new CornerRadius(13), Background = new SolidColorBrush(Color.FromArgb(255, r, g, b)) };
            // the button keeps its colour under the pointer
            chip.Resources["ButtonBackgroundPointerOver"] = chip.Resources["ButtonBackgroundPressed"] = chip.Background;
            ToolTipService.SetToolTip(chip, name);
            NameIt(chip, name);
            chip.Click += (_, _) => { ChangeLamp(l => l with { Color = new[] { r / 255f, g / 255f, b / 255f } }, null); RefreshCars(); };
            chips.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(chip, chips.Children.Count);
            chips.Children.Add(chip);
        }
        LampRows.Children.Add(head);
        LampRows.Children.Add(chips);
        LampRows.Children.Add(_lampColor);

        foreach (var s in CarLights.Settings)
        {
            var grid = RowGrid();
            var name = new TextBlock { Text = s.Name, VerticalAlignment = VerticalAlignment.Center };
            if (s.Tip.Length > 0) ToolTipService.SetToolTip(name, s.Tip);
            var number = new NumberBox { Width = 76, Minimum = s.Min, Maximum = s.Max, SmallChange = 0.1, LargeChange = 0.5, FontSize = 12, MinHeight = 0, Height = 30, PlaceholderText = "×1" };
            NameIt(number, s.Name);
            number.ValueChanged += (_, a) =>
            {
                if (_filling) return;
                ChangeLamp(l => l.With(s.Key, double.IsNaN(a.NewValue) ? null : Math.Round(a.NewValue, 2)), null);
            };
            Grid.SetColumn(number, 1);
            // the middle of the slider is the game's own
            var slider = new Slider { Minimum = -1000, Maximum = 1000, IsThumbToolTipEnabled = false, Margin = new Thickness(0, -4, 0, -6) };
            NameIt(slider, s.Name);
            slider.ValueChanged += (_, a) =>
            {
                if (!_filling) ChangeLamp(l => l.With(s.Key, Math.Round(Factor(s.Min, s.Max, a.NewValue / 1000), 2)), s.Key);
            };
            Grid.SetRow(slider, 1);
            Grid.SetColumnSpan(slider, 3);
            var reset = ResetButtonOf(s.Name, () => _cars!.Set(_lamp, _cars.LookOf(_lamp).With(s.Key, null)));
            foreach (var c in new UIElement[] { name, number, reset, slider }) grid.Children.Add(c);
            LampRows.Children.Add(grid);
            _lampRows.Add((s, name, slider, number, reset));
        }

        foreach (var look in CarLooks)
        {
            var image = new Image { Stretch = Stretch.UniformToFill };
            var tile = new StackPanel { Width = 106, Spacing = 4, Tag = look };
            tile.Children.Add(new Border { CornerRadius = new CornerRadius(5), Height = 60, Child = image });
            tile.Children.Add(new TextBlock { Text = look.Name, FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 0, 0, 4) });
            NameIt(tile, look.Name);
            CarLookList.Items.Add(tile);
            PaintCarLook(look, image);
        }
        _filling = false;
    }

    /// <summary>The factor at a place from -1 to 1 on a slider whose middle is 1, and back.</summary>
    internal static double Factor(double min, double max, double at) => at >= 0 ? 1 + (max - 1) * at * at : 1 + (1 - min) * at;
    internal static double Place(double min, double max, double factor) => factor >= 1 ? Math.Sqrt((factor - 1) / (max - 1)) : (factor - 1) / (1 - min);

    private void ChangeLamp(Func<LampLook, LampLook> change, string? merge)
    {
        _cars!.Set(_lamp, change(_cars.LookOf(_lamp)), merge == null ? null : $"{_lamp} {merge}");
        RefreshCars(merge);
    }

    /// <param name="but">the setting whose own controls are in use</param>
    private void RefreshCars(string? but = null)
    {
        if (_cars == null) return;
        _filling = true;
        var kind = CarLights.Kind(_lamp);
        var look = _cars.LookOf(_lamp);
        _lampName.Text = kind.Name;
        _lampTip.Text = kind.Tip;
        _lampTip.Visibility = kind.Tip.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        var c = look.Color ?? kind.Color;
        var color = Color.FromArgb(255, (byte)(c[0] * 255 + 0.5f), (byte)(c[1] * 255 + 0.5f), (byte)(c[2] * 255 + 0.5f));
        static Windows.UI.Text.FontWeight Weight(bool changed) => changed ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
        _lampColorName.Text = look.Color == null ? "Colour: each car's own" : $"Colour: #{color.R:X2}{color.G:X2}{color.B:X2}";
        _lampColorName.FontWeight = Weight(look.Color != null);
        _lampColorReset.Visibility = look.Color != null ? Visibility.Visible : Visibility.Collapsed;
        if (but != "color") _lampColor.Color = color;
        foreach (var (s, name, slider, number, reset) in _lampRows)
        {
            var f = look.Of(s.Key);
            name.FontWeight = Weight(f != 1);
            reset.Visibility = f != 1 ? Visibility.Visible : Visibility.Collapsed;
            number.Value = f == 1 ? double.NaN : f;
            if (s.Key != but) slider.Value = Place(s.Min, s.Max, f) * 1000;
        }
        foreach (var (id, l) in _lamps) l.Dot.Visibility = _cars.IsChanged(id) ? Visibility.Visible : Visibility.Collapsed;
        UndoButton.IsEnabled = _cars.CanUndo;
        RedoButton.IsEnabled = _cars.CanRedo;
        ResetButton.IsEnabled = CopyButton.IsEnabled = !look.IsStock;
        Mod.Unsaved = Unsaved;
        _filling = false;
        PaintCars();
    }

    private int _carRound;
    private bool _carPainting;

    private async void PaintCars()
    {
        _carRound++;
        if (_carPainting) return;
        _carPainting = true;
        for (int done = -1; done != _carRound;)
        {
            done = _carRound;
            var (looks, lamp) = (_cars!.Looks, _lamp);
            Show(CarPictureImage, await Task.Run(() => CarPicture.Paint(960, 540, lamp, k => looks.GetValueOrDefault(k) ?? LampLook.Stock)), 960, 540);
        }
        _carPainting = false;
    }

    private static async void PaintCarLook(CarLook look, Image image) =>
        Show(image, await Task.Run(() => CarPicture.Paint(240, 136, "", k => look.Lamps.GetValueOrDefault(k) ?? LampLook.Stock)), 240, 136);

    private void LampList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || (LampList.SelectedItem as ListViewItem)?.Tag is not string kind) return;
        _lamp = kind;
        RefreshCars();
    }

    // ---- ready looks ----

    private static (byte R, byte G, byte B) Rgb(string hex) => (Convert.ToByte(hex[..2], 16), Convert.ToByte(hex[2..4], 16), Convert.ToByte(hex[4..], 16));

    internal static readonly (string Name, string Hex)[] Chips =
    {
        ("White", "FFFFFF"), ("Warm white", "FFC27A"), ("Yellow", "FFD000"), ("Orange", "FF6A00"), ("Red", "FF0000"), ("Pink", "FF1E9B"), ("Purple", "7A1EFF"), ("Blue", "1440FF"), ("Ice blue", "8CC8FF")
    };

    private sealed record CarLook(string Name, IReadOnlyDictionary<string, LampLook> Lamps);

    private static CarLook Cars(string name, params (string Kinds, string? Hex, double Power, double Reach)[] lamps)
    {
        var all = new Dictionary<string, LampLook>();
        foreach (var (kinds, hex, power, reach) in lamps)
            foreach (var k in kinds.Split(' '))
                all[k] = LampLook.Stock.With("power", power).With("reach", reach) with { Color = hex == null ? null : Rgb(hex) is var (r, g, b) ? new[] { r / 255f, g / 255f, b / 255f } : null };
        return new(name, all);
    }

    private static readonly CarLook[] CarLooks =
    {
        Cars("Strong", ("headlight", null, 2.5, 1.6)),
        Cars("Pure white", ("headlight drl fog", "FFFFFF", 1.3, 1)),
        Cars("Ice blue", ("headlight drl", "8CC8FF", 1.5, 1.2)),
        Cars("Yellow lamps", ("headlight drl fog", "FFC800", 1.2, 1)),
        Cars("Purple", ("headlight drl neon", "7A1EFF", 2, 1.2), ("tail", "C81EFF", 1.5, 1)),
        Cars("Red eyes", ("headlight drl", "FF0A00", 1.5, 1)),
        Cars("Vice", ("headlight drl", "28E6FF", 1.5, 1), ("tail brake neon", "FF1E9B", 2, 1.2)),
        Cars("Dim", ("headlight drl", "FFA550", 0.35, 0.7), ("tail", null, 0.5, 1)),
        Cars("No lights", ("headlight drl tail brake indicator plate marker", null, 0, 1)),
    };

    private void CarLookList_ItemClick(object sender, ItemClickEventArgs e) => TakeCars((CarLook)((FrameworkElement)e.ClickedItem).Tag);

    /// <summary>A ready look replaces what all lamps have.</summary>
    private void TakeCars(CarLook look)
    {
        _cars!.Set(CarLights.Kinds.Select(k => (k.Id, look.Lamps.GetValueOrDefault(k.Id) ?? LampLook.Stock)));
        RefreshCars();
    }

#if DEBUG
    private async Task<string> TestCarsAsync(string[] a)
    {
        switch (a[2])
        {
            case "open": Tabs.SelectedItem = Tabs.Items[1]; while (_cars == null || Busy.IsActive) await Task.Delay(200); break;
            case "weather": Tabs.SelectedItem = Tabs.Items[0]; break;
            case "lamp": LampList.SelectedItem = _lamps[a[3]].Item; break;
            case "look": TakeCars(CarLooks.First(l => l.Name == a[3])); break;
            case "color": { var (r, g, b) = Rgb(a[3]); _lampColor.Color = Color.FromArgb(255, r, g, b); break; }
            case "set": _lampRows.First(r => r.Setting.Key == a[3]).Number.Value = double.Parse(a[4], System.Globalization.CultureInfo.InvariantCulture); break;
            case "slide": _lampRows.First(r => r.Setting.Key == a[3]).Slider.Value = double.Parse(a[4]); break;
            case "copy": _cars!.Set(a[3], _cars.LookOf(_lamp)); RefreshCars(); break;
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
        }
        await Task.Delay(600);
        return string.Join("; ", _cars!.Looks.Select(l => $"{l.Key}: {(l.Value.Color == null ? "-" : string.Join('/', l.Value.Color.Select(v => v.ToString("0.###"))))} {string.Join(", ", l.Value.Factors.Select(f => $"{f.Key}={f.Value}"))}")) + $" | changed {_cars.Changed} undo {_cars.CanUndo}";
    }
#endif
}
