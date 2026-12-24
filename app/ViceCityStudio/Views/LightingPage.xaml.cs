using System.Runtime.InteropServices.WindowsRuntime;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Navigation;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>Changes the light of the game's weathers: sun, sky, fog, the city at night and the look of the picture, by the time of day.</summary>
public sealed partial class LightingPage : Page
{
    private LightingMod? _mod;
    private string _kind = LightingMod.Every;
    /// <summary>The part of the day that is edited; null is the whole day.</summary>
    private DayPart? _part;
    private bool _filling;
    private readonly List<Row> _rows = new();
    private readonly List<(WeatherPiece Piece, ComboBox Box)> _pieces = new();
    private readonly (ToggleButton Button, Image? Image)[] _tiles = new (ToggleButton, Image?)[5];
    private readonly Dictionary<string, (ListViewItem Item, Border Dot)> _weathers = new();

    /// <summary>The controls of one setting.</summary>
    private sealed class Row
    {
        public LightSetting Setting = null!;
        public TextBlock Name = null!;
        public Button Reset = null!;
        public Slider? Slider;
        public NumberBox? Number;
        public Border? Swatch;
        public TextBlock? ColorText;
        public ColorPicker? Picker;
    }

    public LightingPage()
    {
        InitializeComponent();
        NavigationCacheMode = NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        // the File Editor may have changed the files
        if (_mod == null || !_mod.Changed) await OpenAsync();
        if (_cars?.Changed == false) await OpenCarsAsync();
    }

    private async Task OpenAsync()
    {
        if (!App.Settings.GameFolderValid) { Busy.IsActive = false; EmptyText.Text = "Set up the game first"; return; }
        try
        {
            _mod = await LightingMod.OpenAsync();
            if (_rows.Count == 0) Build();
            EmptyText.Text = "";
            ShowTab();
        }
        catch (Exception ex)
        {
            App.Log($"lighting: {ex}");
            if (_mod == null) EmptyText.Text = ex.Message;
            else Mod.Show(InfoBarSeverity.Error, "Can't read the mod's lighting", ex.Message);
        }
        Busy.IsActive = false;
    }

    private async Task ReloadAsync()
    {
        if (_mod != null) await OpenAsync();
        if (_cars != null) await OpenCarsAsync();
    }

    private async Task SaveAsync()
    {
        if (_mod?.Changed == true) await _mod.SaveAsync();
        if (_cars?.Changed == true) await _cars.SaveAsync();
        RefreshTab();
    }

    // ---- the controls ----

    private static FontIcon Icon(string glyph, double size = 14) => new() { Glyph = glyph, FontSize = size };
    private static void NameIt(DependencyObject o, string name) => Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(o, name);

    private void Build()
    {
        _filling = true;
        foreach (var k in LightingMod.Kinds)
        {
            var (item, dot) = ListRow(k.Id, k.Name, k.Glyph, k.Id == LightingMod.Every);
            WeatherList.Items.Add(item);
            _weathers[k.Id] = (item, dot);
        }
        WeatherList.SelectedIndex = 0;

        for (int i = 0; i < 5; i++)
        {
            DayPart? part = i == 0 ? null : (DayPart)(i - 1);
            var image = part == null ? null : new Image { Stretch = Stretch.UniformToFill, Height = 62 };
            var text = new TextBlock { Text = part == null ? "Whole day" : part.ToString(), HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 0, 0, 6) };
            var stack = new StackPanel { Spacing = 5 };
            stack.Children.Add((UIElement?)image ?? new Grid { Height = 62, Children = { Icon("", 24) } });
            stack.Children.Add(text);
            var b = new ToggleButton { Content = stack, Padding = new Thickness(0), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
            NameIt(b, part?.ToString() ?? "Whole day");
            b.Click += (_, _) => { _part = part; Refresh(); };
            Grid.SetColumn(b, i);
            PartTiles.Children.Add(b);
            _tiles[i] = (b, image);
        }

        foreach (var look in Looks)
        {
            var image = new Image { Stretch = Stretch.UniformToFill };
            var tile = new StackPanel { Width = 106, Spacing = 4, Tag = look };
            tile.Children.Add(new Border { CornerRadius = new CornerRadius(5), Height = 60, Child = image });
            tile.Children.Add(new TextBlock { Text = look.Name, FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 0, 0, 4) });
            NameIt(tile, look.Name);
            LookList.Items.Add(tile);
            PaintLook(look, image);
        }

        for (int i = 0; i < LightingMod.Pieces.Length; i++)
        {
            var piece = LightingMod.Pieces[i];
            var box = new ComboBox { Header = piece.Name, HorizontalAlignment = HorizontalAlignment.Stretch };
            box.SelectionChanged += (_, _) =>
            {
                if (_filling || (box.SelectedItem as ComboBoxItem)?.Tag is not string v) return;
                _mod!.Swap(_kind, piece.Tag, v);
                Refresh();
            };
            Grid.SetColumn(box, i);
            PieceGrid.Children.Add(box);
            _pieces.Add((piece, box));
        }

        foreach (var group in LightingMod.Settings.GroupBy(s => s.Group))
        {
            var pane = new StackPanel { Spacing = 10 };
            foreach (var s in group) pane.Children.Add(BuildRow(s));
            SettingPane.Children.Add(new Expander
            {
                Header = new TextBlock { Text = group.Key, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold }, Content = pane, IsExpanded = group.Key is "Sun and moon" or "Picture",
                HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
            });
        }
        _filling = false;
    }

    /// <summary>A row of one of the lists, with a dot that says something is changed there.</summary>
    private static (ListViewItem Item, Border Dot) ListRow(string id, string name, string glyph, bool strong = false)
    {
        var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"], HorizontalAlignment = HorizontalAlignment.Right };
        var row = new Grid { ColumnSpacing = 10, ColumnDefinitions = { new() { Width = GridLength.Auto }, new() { Width = new GridLength(1, GridUnitType.Star) }, new() { Width = GridLength.Auto } } };
        var text = new TextBlock { Text = name, FontWeight = strong ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal };
        Grid.SetColumn(text, 1);
        Grid.SetColumn(dot, 2);
        row.Children.Add(Icon(glyph));
        row.Children.Add(text);
        row.Children.Add(dot);
        var item = new ListViewItem { Content = row, Tag = id, HorizontalContentAlignment = HorizontalAlignment.Stretch, MinHeight = 36 };
        NameIt(item, name);
        return (item, dot);
    }

    private UIElement BuildRow(LightSetting s)
    {
        var row = new Row { Setting = s };
        _rows.Add(row);
        var grid = new Grid
        {
            ColumnSpacing = 6, ColumnDefinitions = { new() { Width = new GridLength(1, GridUnitType.Star) }, new() { Width = GridLength.Auto }, new() { Width = new GridLength(30) } },
            RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto } }
        };
        row.Name = new TextBlock { Text = s.Name, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        if (s.Tip.Length > 0) ToolTipService.SetToolTip(row.Name, s.Tip);
        grid.Children.Add(row.Name);
        row.Reset = new Button { Content = Icon("", 12), Width = 30, Height = 30, Padding = new Thickness(0), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
        ToolTipService.SetToolTip(row.Reset, "As the game has it");
        NameIt(row.Reset, $"Reset {s.Name}");
        row.Reset.Click += (_, _) => { _mod!.Set(_kind, s.Key, Parts, null); Refresh(); };
        Grid.SetColumn(row.Reset, 2);
        grid.Children.Add(row.Reset);

        if (s.IsColor)
        {
            row.Swatch = new Border { Width = 22, Height = 16, CornerRadius = new CornerRadius(3), BorderThickness = new Thickness(1), BorderBrush = new SolidColorBrush(Color.FromArgb(96, 255, 255, 255)) };
            row.ColorText = new TextBlock { FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
            row.Picker = new ColorPicker { IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorSliderVisible = false, IsColorChannelTextInputVisible = false, ColorSpectrumShape = ColorSpectrumShape.Ring };
            row.Picker.ColorChanged += (_, a) =>
            {
                if (!_filling) Change(s, LightingMod.Bright(a.NewColor.R / 255f, a.NewColor.G / 255f, a.NewColor.B / 255f));
            };
            var button = new DropDownButton
            {
                Padding = new Thickness(8, 4, 8, 4), Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { row.Swatch, row.ColorText } },
                Flyout = new Flyout { Content = row.Picker, Placement = FlyoutPlacementMode.Left }
            };
            NameIt(button, s.Name);
            Grid.SetColumn(button, 1);
            grid.Children.Add(button);
            return grid;
        }

        double step = s.Max - s.Min <= 10 ? 0.01 : s.Max <= 100 ? 0.1 : 1;
        row.Number = new NumberBox { Width = 76, Minimum = s.Min, Maximum = s.Max, SmallChange = step * 5, LargeChange = step * 50, FontSize = 12, MinHeight = 0, Height = 30, PlaceholderText = "Game" };
        NameIt(row.Number, s.Name);
        row.Number.ValueChanged += (_, a) =>
        {
            if (_filling) return;
            if (double.IsNaN(a.NewValue)) { _mod!.Set(_kind, s.Key, Parts, null); Refresh(); }
            else Change(s, new[] { (float)a.NewValue });
        };
        Grid.SetColumn(row.Number, 1);
        grid.Children.Add(row.Number);
        row.Slider = new Slider { Minimum = 0, Maximum = 1000, IsThumbToolTipEnabled = false, Margin = new Thickness(0, -4, 0, -6) };
        NameIt(row.Slider, s.Name);
        row.Slider.ValueChanged += (_, a) =>
        {
            if (!_filling) Change(s, new[] { (float)(Math.Round(Of(s, a.NewValue / 1000) / step) * step) });
        };
        Grid.SetRow(row.Slider, 1);
        Grid.SetColumnSpan(row.Slider, 3);
        grid.Children.Add(row.Slider);
        return grid;
    }

    // a setting that grows a lot gives its small values more room
    private static double Of(LightSetting s, double at) => s.Min + (s.Max - s.Min) * (s.Curve ? at * at * at : at);
    private static double At(LightSetting s, double value) => (value - s.Min) / (s.Max - s.Min) is var t && s.Curve ? Math.Cbrt(t) : t;

    private IEnumerable<DayPart> Parts => _part is { } p ? new[] { p } : Enum.GetValues<DayPart>();

    private void Change(LightSetting s, float[] value)
    {
        _mod!.Set(_kind, s.Key, Parts, value, $"{_kind} {s.Key} {_part}");
        Refresh(s.Key);
    }

    // ---- showing ----

    /// <param name="but">the setting whose own controls are in use</param>
    private void Refresh(string? but = null)
    {
        if (_mod == null) return;
        _filling = true;
        var look = _mod.LookOf(_kind);
        var own = _mod.Looks.GetValueOrDefault(_kind);
        foreach (var r in _rows)
        {
            var s = r.Setting;
            var values = Parts.Select(p => look.At(s.Key, p)).ToList();
            var v = _part != null ? values[0] : look.At(s.Key, DayPart.Day) ?? values.FirstOrDefault(x => x != null);
            bool changed = values.Any(x => x != null), mixed = values.Any(x => (x == null) != (v == null) || x != null && !x.SequenceEqual(v!));
            r.Name.FontWeight = changed ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
            r.Name.Text = mixed ? s.Name + " (varies)" : s.Name;
            r.Reset.Visibility = Parts.Any(p => own?.At(s.Key, p) != null) ? Visibility.Visible : Visibility.Collapsed;
            if (s.IsColor)
            {
                var c = v ?? s.StockColor;
                var color = Color.FromArgb(255, (byte)(c[0] * 255 + 0.5f), (byte)(c[1] * 255 + 0.5f), (byte)(c[2] * 255 + 0.5f));
                r.Swatch!.Background = new SolidColorBrush(color);
                r.ColorText!.Text = changed ? $"#{color.R:X2}{color.G:X2}{color.B:X2}" : "Game";
                if (s.Key != but) r.Picker!.Color = color;
                continue;
            }
            double at = v?[0] ?? s.Stock;
            r.Slider!.Opacity = changed ? 1 : 0.65;
            r.Slider.Value = At(s, at) * 1000;
            r.Number!.Value = v == null ? double.NaN : Math.Round(at, 2);
        }

        bool every = _kind == LightingMod.Every;
        PiecePane.Visibility = every ? Visibility.Collapsed : Visibility.Visible;
        if (!every)
            foreach (var (piece, box) in _pieces)
            {
                var stock = _mod.StockPiece(_kind, piece.Tag);
                var now = _mod.Piece(_kind, piece.Tag);
                (string Value, string Name)[] choices = piece.Choices.Any(c => c.Value == stock) ? piece.Choices : piece.Choices.Prepend((stock, "As the game")).ToArray();
                if (choices.All(c => c.Value != now)) choices = choices.Append((now, now)).ToArray(); // set in the File Editor
                var at = Array.FindIndex(choices, c => c.Value == now);
                var filled = string.Join("\n", choices.Select(c => c.Value + "\t" + c.Name)) + "\n" + stock;
                if (box.Tag as string == filled) { box.SelectedIndex = at; continue; }
                box.Tag = filled;
                box.Items.Clear();
                foreach (var (value, name) in choices) box.Items.Add(new ComboBoxItem { Content = value == stock && name != "As the game" ? $"{name} (game)" : name, Tag = value });
                box.SelectedIndex = at;
            }

        for (int i = 0; i < 5; i++) _tiles[i].Button.IsChecked = i == (_part is { } p ? (int)p + 1 : 0);
        foreach (var (id, w) in _weathers) w.Dot.Visibility = _mod.IsChanged(id) ? Visibility.Visible : Visibility.Collapsed;
        UndoButton.IsEnabled = _mod.CanUndo;
        RedoButton.IsEnabled = _mod.CanRedo;
        ResetButton.IsEnabled = _mod.IsChanged(_kind);
        CopyButton.IsEnabled = look.Count > 0;
        Mod.Unsaved = Unsaved;
        _filling = false;
        Paint();
    }

    private int _round;
    private bool _painting;

    /// <summary>Paints the picture and its small ones; while one is painted, only the newest wish is kept.</summary>
    private async void Paint()
    {
        _round++;
        if (_painting) return;
        _painting = true;
        for (int done = -1; done != _round;)
        {
            done = _round;
            var look = _mod!.LookOf(_kind);
            var pieces = LightingMod.Pieces.ToDictionary(p => p.Tag, p => _mod.Piece(_kind == LightingMod.Every ? "Sunny" : _kind, p.Tag));
            var part = _part ?? DayPart.Day;
            Show(Picture, await Task.Run(() => LightPicture.Paint(960, 540, part, look, t => pieces[t])), 960, 540);
            for (int i = 0; i < 4 && done == _round; i++)
            {
                var small = (DayPart)i;
                Show(_tiles[i + 1].Image!, await Task.Run(() => LightPicture.Paint(240, 136, small, look, t => pieces[t])), 240, 136);
            }
        }
        _painting = false;
    }

    private static void Show(Image image, byte[] px, int w, int h)
    {
        if (image.Source is not WriteableBitmap b || b.PixelWidth != w) image.Source = b = new WriteableBitmap(w, h);
        px.CopyTo(0, b.PixelBuffer, 0, px.Length);
        b.Invalidate();
    }

    private static async void PaintLook(ReadyLook ready, Image image) =>
        Show(image, await Task.Run(() => LightPicture.Paint(240, 136, ready.Shown, ready.Look, t => t == "DataName" ? "CLOUDSCAPE_CLEAR" : "")), 240, 136);

    // ---- what the user does ----

    private void WeatherList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || (WeatherList.SelectedItem as ListViewItem)?.Tag is not string kind) return;
        _kind = kind;
        Refresh();
    }

    private void Undo_Click(object sender, RoutedEventArgs e) { if (OnCars) _cars?.Undo(); else _mod?.Undo(); RefreshTab(); }
    private void Redo_Click(object sender, RoutedEventArgs e) { if (OnCars) _cars?.Redo(); else _mod?.Redo(); RefreshTab(); }
    private void Reset_Click(object sender, RoutedEventArgs e) { if (OnCars) _cars?.Set(_lamp, LampLook.Stock); else _mod?.Reset(_kind); RefreshTab(); }

    private void CopyMenu_Opening(object? sender, object e)
    {
        CopyMenu.Items.Clear();
        if (OnCars)
        {
            foreach (var k in CarLights.Kinds.Where(k => k.Id != _lamp))
            {
                var item = new MenuFlyoutItem { Text = k.Name, Icon = Icon(k.Glyph) };
                item.Click += (_, _) => { _cars!.Set(k.Id, _cars.LookOf(_lamp)); RefreshCars(); };
                CopyMenu.Items.Add(item);
            }
            return;
        }
        foreach (var k in LightingMod.Kinds.Where(k => k.Id != _kind))
        {
            var item = new MenuFlyoutItem { Text = k.Name, Icon = Icon(k.Glyph) };
            item.Click += (_, _) => { _mod!.SetLook(k.Id, _mod.LookOf(_kind)); Refresh(); };
            CopyMenu.Items.Add(item);
            if (k.Id == LightingMod.Every) CopyMenu.Items.Add(new MenuFlyoutSeparator());
        }
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

    // ---- ready looks ----

    private sealed record ReadyLook(string Name, DayPart Shown, Look Look);

    private static ReadyLook Ready(string name, DayPart shown, params (string Key, string Parts, object Value)[] values)
    {
        var look = new Look();
        foreach (var (key, parts, value) in values)
            foreach (var p in Enum.GetValues<DayPart>())
                // Night, Rise, Day, Set, or * for all
                if (parts == "*" || parts.Contains("NRDS"[(int)p]))
                    look.Set(key, p, value is string hex
                        ? LightingMod.Bright(Convert.ToByte(hex[..2], 16) / 255f, Convert.ToByte(hex[2..4], 16) / 255f, Convert.ToByte(hex[4..], 16) / 255f)
                        : new[] { Convert.ToSingle(value) });
        return new(name, shown, look);
    }

    private static readonly ReadyLook[] Looks =
    {
        Ready("Neon nights", DayPart.Night, ("glow", "N", 3), ("glowColor", "N", "FF4FD8"), ("stars", "N", 300), ("windows", "N", 60), ("bloom", "N", 0.3), ("skyTint", "RS", "FF9ACB"), ("saturation", "*", 1.15)),
        Ready("Golden hour", DayPart.Sunset, ("sunColor", "RS", "FFB35C"), ("sun", "RS", 1.6), ("cloudTint", "RS", "FFA066"), ("tint", "RS", "FFE2BD"), ("tint", "D", "FFF2DC"), ("bloom", "RS", 0.28), ("contrast", "*", 1.08)),
        Ready("Film", DayPart.Day, ("contrast", "*", 1.2), ("saturation", "*", 0.88), ("shadows", "*", "C4E2FF"), ("highlights", "*", "FFEBCB"), ("grain", "*", 0.15), ("vignette", "*", 0.45)),
        Ready("Vivid", DayPart.Day, ("saturation", "*", 1.35), ("contrast", "*", 1.12), ("sun", "D", 1.15)),
        Ready("Clear and cold", DayPart.Day, ("tint", "*", "DCEBFF"), ("haze", "*", 0.4), ("contrast", "*", 1.15), ("saturation", "*", 0.92), ("stars", "N", 600), ("wisps", "RDS", 0.7)),
        Ready("Dusty heat", DayPart.Day, ("tint", "*", "FFE3B0"), ("haze", "RDS", 3), ("fog", "RDS", 14), ("fogHeight", "RDS", 300), ("skyTint", "RDS", "FFE0B0"), ("saturation", "*", 0.9)),
        Ready("Dream", DayPart.Sunrise, ("bloom", "*", 0.6), ("contrast", "*", 0.85), ("skyTint", "RDS", "FFC4E4"), ("fog", "*", 12), ("stars", "N", 800)),
        Ready("Noir", DayPart.Sunset, ("saturation", "*", 0), ("contrast", "*", 1.4), ("vignette", "*", 0.7), ("grain", "*", 0.3)),
        Ready("Dark nights", DayPart.Night, ("exposure", "N", -0.8), ("streets", "N", 4), ("nightSky", "N", 0.1), ("stars", "N", 400), ("contrast", "N", 1.15)),
        Ready("Bright nights", DayPart.Night, ("nightSky", "N", 2), ("moon", "N", 3), ("blueNight", "N", 15), ("stars", "N", 200)),
        Ready("Nightmare", DayPart.Night, ("fog", "*", 30), ("fogHeight", "*", 120), ("tint", "*", "FFC9BC"), ("saturation", "*", 0.45), ("exposure", "*", -0.6), ("glow", "N", 0.4), ("glowColor", "N", "FF2A12"), ("vignette", "*", 0.8)),
    };

    private void LookList_ItemClick(object sender, ItemClickEventArgs e) => Take((ReadyLook)((FrameworkElement)e.ClickedItem).Tag);

    /// <summary>A ready look replaces the weather's own, or only that of the open part of the day.</summary>
    private void Take(ReadyLook ready)
    {
        var look = ready.Look.Copy();
        if (_part is { } part)
        {
            look = _mod!.Looks.GetValueOrDefault(_kind)?.Copy() ?? new Look();
            foreach (var s in LightingMod.Settings) look.Set(s.Key, part, ready.Look.At(s.Key, part));
        }
        _mod!.SetLook(_kind, look);
        Refresh();
    }

#if DEBUG
    public async Task<string> TestAsync(string[] a)
    {
        if (a[1] == "cars") return await TestCarsAsync(a);
        switch (a[1])
        {
            case "weather": WeatherList.SelectedItem = _weathers[a[2]].Item; break;
            case "part": _part = a[2] == "-" ? null : Enum.Parse<DayPart>(a[2]); Refresh(); break;
            case "look": Take(Looks.First(l => l.Name == a[2])); break;
            case "set":
            {
                var r = _rows.First(x => x.Setting.Key == a[2]);
                if (r.Setting.IsColor) r.Picker!.Color = Color.FromArgb(255, Convert.ToByte(a[3][..2], 16), Convert.ToByte(a[3][2..4], 16), Convert.ToByte(a[3][4..], 16));
                else r.Number!.Value = double.Parse(a[3], System.Globalization.CultureInfo.InvariantCulture);
                break;
            }
            case "slide": _rows.First(x => x.Setting.Key == a[2]).Slider!.Value = double.Parse(a[3]); break;
            case "piece":
            {
                var box = _pieces.First(p => p.Piece.Tag == a[2]).Box;
                box.SelectedItem = box.Items.Cast<ComboBoxItem>().First(i => (string)i.Tag == a[3]);
                break;
            }
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "copy": _mod!.SetLook(a[2], _mod.LookOf(_kind)); Refresh(); break;
            case "expand": foreach (var x in SettingPane.Children.OfType<Expander>()) x.IsExpanded = ((TextBlock)x.Header).Text == a[2]; break;
            case "save": EditMod.Name = a[2]; return $"{await Mod.SaveAsync()}: {string.Join(", ", EditMod.Files())}";
            case "mod": return await Mod.TestName(a[2]);
        }
        await Task.Delay(500);
        static string Say(float[] v) => string.Join('/', v.Select(x => x.ToString("0.###")));
        return string.Join("; ", _mod!.Looks.Select(l => $"{l.Key}: {string.Join(", ", l.Value.Select(s => $"{s.Key}={string.Join(' ', s.Value.Select(v => v == null ? "-" : Say(v)))}"))}")
            .Concat(_mod.Swaps.Select(s => $"{s.Key} swaps {string.Join(", ", s.Value)}"))) + $" | changed {_mod.Changed} undo {_mod.CanUndo}";
    }
#endif
}
