using GTA6TechStudio.Services;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>The colour, brightness, reach and width of a lamp's light, beside what the game has.</summary>
public sealed partial class LampLookPanel : StackPanel
{
    private sealed record Row(string Name, string Tip, string Unit, double Min, double Max, Func<LampTune, double> Get, Func<LampTune, double, LampTune> Set, Func<LightValues, double> Game)
    {
        public TextBlock Title = null!;
        public Slider Slider = null!;
        public NumberBox Number = null!;
        public Button Reset = null!;
    }

    private readonly Row[] _rows =
    {
        new("Brightness", "Times what the game has", "×", 0, 10, t => t.Power, (t, v) => t with { Power = v }, _ => 1),
        new("Reach", "How far the light goes, in metres", "m", 0.1, 5, t => t.Reach, (t, v) => t with { Reach = v }, l => l.Reach),
        new("Beam width", "Where the beam ends, in degrees", "°", 0.2, 2, t => t.Width, (t, v) => t with { Width = v }, l => l.Outer)
    };
    private readonly TextBlock _colourName = new() { VerticalAlignment = VerticalAlignment.Center };
    private readonly Button _colourReset;
    private readonly ColorPicker _ring;
    private bool _filling;
    private LightValues _game = new(new double[] { 255, 255, 255 }, 1, 1, 10, 50);

    /// <summary>A change to make, and what it goes by: changes in a row of one name undo as one.</summary>
    public event Action<Func<LampTune, LampTune>, string>? Changed;

    public LampLookPanel()
    {
        Spacing = 10;
        var head = LightingPage.RowGrid();
        _colourReset = ResetOf("colour", t => t with { Colour = null });
        head.Children.Add(_colourName);
        head.Children.Add(_colourReset);
        _ring = new ColorPicker
        {
            IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorSliderVisible = false, IsColorChannelTextInputVisible = false, IsColorPreviewVisible = false,
            ColorSpectrumShape = ColorSpectrumShape.Ring
        };
        _ring.ColorChanged += (_, a) =>
        {
            if (_filling) return;
            var c = LightingMod.Bright(a.NewColor.R / 255f, a.NewColor.G / 255f, a.NewColor.B / 255f);
            Change(t => t with { Colour = LampTune.Hex(c[0], c[1], c[2]) }, "colour");
        };
        var chips = new Grid { ColumnSpacing = 4 };
        foreach (var (name, hex) in LightingPage.Chips)
        {
            var parts = LampTune.Parts(hex);
            var chip = new Button
            {
                Width = 24, Height = 24, Padding = new Thickness(0), CornerRadius = new CornerRadius(12),
                Background = new SolidColorBrush(Color.FromArgb(255, (byte)(parts[0] * 255), (byte)(parts[1] * 255), (byte)(parts[2] * 255)))
            };
            // the button keeps its colour under the pointer
            chip.Resources["ButtonBackgroundPointerOver"] = chip.Resources["ButtonBackgroundPressed"] = chip.Background;
            ToolTipService.SetToolTip(chip, name);
            AutomationProperties.SetName(chip, name);
            chip.Click += (_, _) => Change(t => t with { Colour = hex }, "");
            chips.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(chip, chips.Children.Count);
            chips.Children.Add(chip);
        }
        Children.Add(head);
        Children.Add(chips);
        // the ring is never smaller than 256 and the panel is narrower: shrunk, not cut off
        Children.Add(new Viewbox { Child = _ring, MaxWidth = 210, HorizontalAlignment = HorizontalAlignment.Center });

        foreach (var r in _rows)
        {
            var grid = LightingPage.RowGrid();
            r.Title = new TextBlock { VerticalAlignment = VerticalAlignment.Center };
            ToolTipService.SetToolTip(r.Title, r.Tip);
            r.Number = new NumberBox { Width = 76, SmallChange = 0.1, LargeChange = 1, FontSize = 12, MinHeight = 0, Height = 30 };
            AutomationProperties.SetName(r.Number, r.Name);
            r.Number.ValueChanged += (_, a) =>
            {
                if (_filling) return;
                var was = Math.Max(r.Game(_game), 1e-6);
                Change(t => r.Set(t, double.IsNaN(a.NewValue) ? 1 : Math.Round(Math.Clamp(a.NewValue / was, r.Min, r.Max), 3)), "");
            };
            Grid.SetColumn(r.Number, 1);
            // the middle of the slider is the game's own
            r.Slider = new Slider { Minimum = -1000, Maximum = 1000, IsThumbToolTipEnabled = false, Margin = new Thickness(0, -4, 0, -6) };
            AutomationProperties.SetName(r.Slider, r.Name);
            r.Slider.ValueChanged += (_, a) =>
            {
                if (!_filling) Change(t => r.Set(t, Math.Round(LightingPage.Factor(r.Min, r.Max, a.NewValue / 1000), 2)), r.Name);
            };
            Grid.SetRow(r.Slider, 1);
            Grid.SetColumnSpan(r.Slider, 3);
            r.Reset = ResetOf(r.Name, t => r.Set(t, 1));
            foreach (var c in new UIElement[] { r.Title, r.Number, r.Reset, r.Slider }) grid.Children.Add(c);
            Children.Add(grid);
        }
    }

    private Button ResetOf(string name, Func<LampTune, LampTune> reset)
    {
        var b = new Button
        {
            Content = new FontIcon { Glyph = "\uE777", FontSize = 12 }, Width = 30, Height = 30, Padding = new Thickness(0),
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0)
        };
        ToolTipService.SetToolTip(b, "As the game has it");
        AutomationProperties.SetName(b, $"Reset {name}");
        b.Click += (_, _) => Change(reset, "");
        Grid.SetColumn(b, 2);
        return b;
    }

    /// <summary>The control in use: it isn't moved under the pointer.</summary>
    private string _using = "";

    private void Change(Func<LampTune, LampTune> change, string key)
    {
        _using = key;
        Changed?.Invoke(change, key);
        _using = "";
    }

    public void Show(LampTune tune, LightValues game)
    {
        _filling = true;
        _game = game;
        static Windows.UI.Text.FontWeight Weight(bool changed) => changed ? FontWeights.SemiBold : FontWeights.Normal;
        var c = tune.Colour != null ? LampTune.Parts(tune.Colour) : game.Colour.Select(v => (float)(v / 255)).ToArray();
        _colourName.Text = tune.Colour == null ? "Colour: the game's" : $"Colour: #{tune.Colour}";
        _colourName.FontWeight = Weight(tune.Colour != null);
        _colourReset.Visibility = tune.Colour != null ? Visibility.Visible : Visibility.Collapsed;
        if (_using != "colour") _ring.Color = Color.FromArgb(255, (byte)(c[0] * 255 + 0.5f), (byte)(c[1] * 255 + 0.5f), (byte)(c[2] * 255 + 0.5f));
        foreach (var r in _rows)
        {
            var f = r.Get(tune);
            r.Title.Text = r.Unit == "×" ? r.Name : $"{r.Name}, {r.Unit}";
            r.Title.FontWeight = Weight(f != 1);
            r.Reset.Visibility = f != 1 ? Visibility.Visible : Visibility.Collapsed;
            r.Number.Value = Math.Round(f * r.Game(game), 2);
            if (_using != r.Name) r.Slider.Value = LightingPage.Place(r.Min, r.Max, f) * 1000;
        }
        _filling = false;
    }

#if DEBUG
    internal void Test(string what, string value)
    {
        var number = what == "colour" ? 0 : double.Parse(value, System.Globalization.CultureInfo.InvariantCulture);
        if (what == "colour") _ring.Color = Color.FromArgb(255, Convert.ToByte(value[..2], 16), Convert.ToByte(value[2..4], 16), Convert.ToByte(value[4..], 16));
        else if (what == "slide") _rows[0].Slider.Value = number;
        else _rows.First(r => r.Name.StartsWith(what, StringComparison.OrdinalIgnoreCase)).Number.Value = number;
    }
#endif
}
