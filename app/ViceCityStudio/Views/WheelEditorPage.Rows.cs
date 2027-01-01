using GTA6TechStudio.Services;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.UI.Text;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>The right side: the rim's colours, and the sizes of the wheels.</summary>
public sealed partial class WheelEditorPage
{
    private TextBlock _title = null!, _about = null!;
    private SelectorBar _axle = null!;
    private readonly (TextBlock Name, Border Chip, Button Open, Button Reset, GridView List, ComboBox Finish)[] _paints = new (TextBlock, Border, Button, Button, GridView, ComboBox)[3];
    private readonly Dictionary<string, (TextBlock Name, Slider Slider, NumberBox Number, Button Reset)> _sizes = new();

    private static readonly string[] Layers = { "Colour", "Second colour", "Third colour" };

    private static void NameIt(DependencyObject o, string name) => Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(o, name);
    private static Brush BrushOf(int rgb) => new SolidColorBrush(Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb));
    private static FontWeight Weight(bool changed) => changed ? FontWeights.SemiBold : FontWeights.Normal;
    private static Visibility If(bool on) => on ? Visibility.Visible : Visibility.Collapsed;

    private static Button ResetButtonOf(string name, Action reset)
    {
        var b = new Button
        {
            Content = new FontIcon { Glyph = "", FontSize = 12 }, Width = 30, Height = 30, Padding = new Thickness(0),
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0)
        };
        ToolTipService.SetToolTip(b, "As the game has it");
        NameIt(b, $"Reset {name}");
        b.Click += (_, _) => reset();
        return b;
    }

    private static Grid RowGrid() => new()
    {
        ColumnSpacing = 6, MinHeight = 30,
        ColumnDefinitions = { new() { Width = new GridLength(1, GridUnitType.Star) }, new() { Width = GridLength.Auto }, new() { Width = new GridLength(20) }, new() { Width = new GridLength(30) } },
        RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto } }
    };

    private static void Place(Grid grid, FrameworkElement child, int column, int row = 0, int span = 1)
    {
        Grid.SetColumn(child, column);
        Grid.SetRow(child, row);
        Grid.SetColumnSpan(child, span);
        grid.Children.Add(child);
    }

    private void BuildRows()
    {
        _title = new TextBlock { FontSize = 16, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis };
        _about = new TextBlock { FontSize = 12, Opacity = 0.7, TextWrapping = TextWrapping.Wrap };
        Rows.Children.Add(new StackPanel { Spacing = 2, Children = { _title, _about } });

        for (int l = 0; l < 3; l++)
        {
            int layer = l;
            var grid = RowGrid();
            var name = new TextBlock { Text = Layers[l], VerticalAlignment = VerticalAlignment.Center };
            var chip = new Border { Width = 76, Height = 18, CornerRadius = new CornerRadius(4) };
            var list = new GridView { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = true, Width = 372, Height = 400, ItemContainerStyle = (Style)Resources["SwatchStyle"] };
            var finish = new ComboBox { Header = "Finish", HorizontalAlignment = HorizontalAlignment.Stretch, DisplayMemberPath = "Name" };
            var flyout = new Flyout { Content = new StackPanel { Spacing = 12, Children = { finish, list } }, Placement = FlyoutPlacementMode.Left };
            var open = new Button { Content = chip, Padding = new Thickness(6, 5, 6, 5), Flyout = flyout };
            NameIt(open, Layers[l]);
            flyout.Opening += (_, _) => FillPaints(layer);
            finish.SelectionChanged += (_, _) =>
            {
                if (!_filling && finish.SelectedItem is WheelFinish f) Change(x => x.WithPaint(layer, x.Paints[layer], f.Parts[layer]));
            };
            list.ItemClick += (_, a) => Paint(layer, (uint)((FrameworkElement)a.ClickedItem).Tag);
            var reset = ResetButtonOf(Layers[l], () => Change(x => x.WithPaint(layer, 0, 0)));
            Place(grid, name, 0);
            Place(grid, open, 1, span: 2);
            Place(grid, reset, 3);
            Rows.Children.Add(grid);
            _paints[l] = (name, chip, open, reset, list, finish);
        }

        _axle = new SelectorBar { HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 4, 0, -4) };
        foreach (var t in new[] { "Both axles", "Front", "Rear" }) _axle.Items.Add(new SelectorBarItem { Text = t });
        _axle.SelectedItem = _axle.Items[0];
        _axle.SelectionChanged += (_, _) => Refresh();
        Rows.Children.Add(_axle);
    }

    /// <summary>The rows of the sizes, as soon as the game's options are known.</summary>
    private void BuildSizes()
    {
        foreach (var s in _mod!.Catalog.Sizes)
        {
            var grid = RowGrid();
            var name = new TextBlock { Text = s.Name, VerticalAlignment = VerticalAlignment.Center };
            if (s.Tip.Length > 0) ToolTipService.SetToolTip(name, s.Tip);
            double a = Math.Round(s.Min * s.Scale, s.Decimals), b = Math.Round(s.Max * s.Scale, s.Decimals), low = Math.Min(a, b), high = Math.Max(a, b);
            var number = new NumberBox { Width = 76, Minimum = low, Maximum = high, FontSize = 12, MinHeight = 0, Height = 30 };
            NameIt(number, s.Name);
            number.ValueChanged += (_, e) => { if (!_filling) SetSize(s, double.IsNaN(e.NewValue) ? null : e.NewValue, null); };
            var slider = new Slider { Minimum = low, Maximum = high, StepFrequency = s.Decimals > 0 ? 0.5 : 1, IsThumbToolTipEnabled = false, Margin = new Thickness(0, -4, 0, -6) };
            NameIt(slider, s.Name);
            slider.ValueChanged += (_, e) => { if (!_filling) SetSize(s, e.NewValue, s.Id); };
            var reset = ResetButtonOf(s.Name, () => SetSize(s, null, null));
            Place(grid, name, 0);
            Place(grid, number, 1);
            Place(grid, new TextBlock { Text = s.Unit, FontSize = 12, Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center }, 2);
            Place(grid, reset, 3);
            Place(grid, slider, 0, 1, 4);
            Rows.Children.Add(grid);
            _sizes[s.Id] = (name, slider, number, reset);
        }
    }

    private int[] Axles => _axle.Items.IndexOf(_axle.SelectedItem) switch
    {
        1 => new[] { WheelCatalog.Front },
        2 => new[] { WheelCatalog.Rear },
        _ => new[] { WheelCatalog.Front, WheelCatalog.Rear }
    };

    /// <summary>Takes the game's option nearest to a number as it is shown; null for the vehicle's own.</summary>
    private void SetSize(WheelSize s, double? shown, string? merge)
    {
        Change(l =>
        {
            foreach (int axle in Axles) l = l.With(s.Id, axle, shown is { } v ? s.Nearest(axle, v / s.Scale)?.Value ?? 0 : null);
            return l;
        }, merge == null ? null : $"{merge} {Axles.Length}{Axles[0]}");
    }

    /// <summary>Gives a colour of the rim another paint. The finish is said with it, so that all versions of the vehicle get the same.</summary>
    private void Paint(int layer, uint paint)
    {
        var finish = _mod!.FinishOf(_at!.Info.Name, layer) ?? _mod.Catalog.Finishes[0];
        Change(x => x.WithPaint(layer, paint, finish.Parts[layer]));
    }

    private void FillPaints(int layer)
    {
        var list = _paints[layer].List;
        if (list.Items.Count > 0) return;
        // greys first, then around the colour wheel
        static (int, double) Order(int rgb)
        {
            double r = (rgb >> 16) / 255.0, g = (rgb >> 8 & 255) / 255.0, b = (rgb & 255) / 255.0, max = Math.Max(r, Math.Max(g, b)), d = max - Math.Min(r, Math.Min(g, b));
            if (max == 0 || d / max < 0.16) return (-1, 1 - max);
            double hue = max == r ? (g - b) / d : max == g ? 2 + (b - r) / d : 4 + (r - g) / d;
            return ((int)Math.Floor((hue + 6.5) % 6 * 2), 1 - max);
        }
        foreach (var p in _mod!.Catalog.Paints[layer].DistinctBy(p => p.Color).OrderBy(p => Order(p.Color)))
        {
            var chip = new Border { Width = 28, Height = 28, CornerRadius = new CornerRadius(4), Background = BrushOf(p.Color), Tag = p.Part };
            NameIt(chip, $"#{p.Color:X6}");
            ToolTipService.SetToolTip(chip, $"#{p.Color:X6}");
            list.Items.Add(chip);
        }
    }

    /// <param name="but">the step of what is being moved</param>
    private void Refresh(string? but = null)
    {
        _filling = true;
        if (_mod != null && _sizes.Count == 0) BuildSizes();
        var look = Look;
        Rows.Visibility = Shop.Visibility = If(_at != null);
        UndoButton.IsEnabled = _mod?.CanUndo == true;
        RedoButton.IsEnabled = _mod?.CanRedo == true;
        ResetButton.IsEnabled = !look.IsStock;
        Mod.Unsaved = _mod?.Changed == true;
        foreach (var v in _vehicles) v.Changed = _mod!.IsChanged(v.Info.Name);
        VehicleName.Text = _at?.Info.Title ?? "";
        if (_at != null)
        {
            var name = _at.Info.Name;
            _title.Text = !_mod!.Catalog.ModelParts.TryGetValue(look.Rim ?? _mod.RimOf(name) ?? 0, out var rim) ? "A rim of its own" : _mod.ImportOf(rim.Model) is { } own ? "Your rim: " + Path.GetFileNameWithoutExtension(own.From) : rim.Style == "Factory" ? $"Factory, {rim.Name}" : rim.Name;
            int n = _mod.Versions(name);
            _about.Text = $"{n} versions, all changed together";
            _about.Visibility = If(n > 1);
            var colors = _mod.ColorsOf(name);
            for (int l = 0; l < 3; l++)
            {
                var row = _paints[l];
                row.Chip.Background = colors[l] is { } c ? BrushOf(c) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                row.Chip.Child = colors[l] == null ? new TextBlock { Text = "Its own", FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center } : null;
                if (row.Finish.Items.Count == 0) foreach (var f in _mod.Catalog.Finishes) row.Finish.Items.Add(f);
                row.Finish.SelectedItem = _mod.FinishOf(name, l);
                row.Finish.PlaceholderText = "Its own";
                bool changed = look.Paints[l] != 0 || look.Finishes[l] != 0;
                row.Name.FontWeight = Weight(changed);
                row.Reset.Visibility = If(changed);
            }
            foreach (var s in _mod.Catalog.Sizes)
            {
                var row = _sizes[s.Id];
                var values = Axles.Select(a => _mod.SizeOf(name, s, a)).Distinct().ToList();
                bool changed = Axles.Any(a => look.Of(s.Id, a) != null);
                row.Name.FontWeight = Weight(changed);
                row.Reset.Visibility = If(changed);
                if (s.Id == WheelCatalog.Height)
                {
                    bool has = _mod.HasHeights(name);
                    row.Number.IsEnabled = row.Slider.IsEnabled = has;
                    row.Name.Opacity = has ? 1 : 0.5;
                    ToolTipService.SetToolTip(row.Name, has ? s.Tip : "The game has no ride heights for this vehicle");
                }
                // two axles that differ have no number in common
                row.Number.PlaceholderText = values.Count > 1 ? "differs" : s.Absolute ? "own" : "0";
                double At(double v) => Math.Round(v * s.Scale, s.Decimals) is var r && r == 0 ? 0 : r;
                row.Number.Value = values.Count == 1 && values[0] is { } one && (one != 0 || changed) ? At(one) : double.NaN;
                if (but == null || !but.StartsWith(s.Id + " ")) row.Slider.Value = At(values.FirstOrDefault(v => v != null) ?? (s.Absolute ? 0.72 : 0));
            }
        }
        _filling = false;
    }

#if DEBUG
    private ForzaCarDialog? _testDialog;

    internal async Task<string> TestAsync(string[] a)
    {
        float F(int i) => float.Parse(a[i], System.Globalization.CultureInfo.InvariantCulture);
        static double Far(int x, int y) => Enumerable.Range(0, 3).Sum(i => Math.Pow((x >> 8 * i & 255) - (y >> 8 * i & 255), 2));
        async Task Settle() { do await Task.Delay(300); while (_opening || _wheelsBusy || BusyPane.Visibility == Visibility.Visible); }
        switch (a[1])
        {
            case "open": await Settle(); return $"{_vehicles.Count} vehicles, {_mod?.Catalog.Models.Count} models, {EmptyText.Text}";
            case "mod": await EditMod.OpenAsync(a[2]); break;
            case "car": SearchBox.Text = ""; VehicleList.SelectedItem = _vehicles.First(v => v.Info.Name == a[2]); break;
            case "kind": Kind.SelectedItem = Kind.Items[int.Parse(a[2])]; break;
            case "style": StyleBox.SelectedItem = a[2]; break;
            case "model": ModelList.SelectedItem = ((List<WheelTile>)ModelList.ItemsSource).First(t => t.Model.Model == a[2]); break;
            case "axle": _axle.SelectedItem = _axle.Items[int.Parse(a[2])]; break;
            case "set": _sizes[a[2]].Number.Value = F(3); break;
            case "slide": _sizes[a[2]].Slider.Value = F(3); break;
            case "unset": SetSize(_mod!.Catalog.Sizes.First(s => s.Id == a[2]), null, null); break;
            case "paint": Paint(int.Parse(a[2]), _mod!.Catalog.Paints[int.Parse(a[2])].MinBy(p => Far(p.Color, Convert.ToInt32(a[3], 16)))!.Part); break;
            case "finish": _paints[int.Parse(a[2])].Finish.SelectedItem = _mod!.Catalog.Finishes.First(f => f.Name == string.Join(' ', a.Skip(3))); break;
            case "paints": { var b = _paints[int.Parse(a[2])].Open; b.Flyout.ShowAt(b); await Task.Delay(800); break; }
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "view": _orbit.GoTo(new SharpDX.BoundingBox(new(F(2), F(3), F(4)), new(F(5), F(6), F(7)))); break;
            case "import": { string? asked = null; var why = await ImportAsync(a[2], a.Contains("flip"), t => { asked = t; return Task.FromResult(a.Contains("share")); }); if (asked != null) App.Log($"test: asked: {asked}"); await Settle(); if (why != null) return "import failed: " + why + (asked != null ? $" (asked: {asked})" : ""); if (asked != null) return "asked: " + asked; break; }
            case "unimport": Unimport(_mod!.ImportOf(a[2])!); break;
            case "forza-wheels": { var all = Forza.Wheels(Forza.CarsFolder(App.Settings.ForzaFolder) ?? Forza.FindCars() ?? ""); var hit = all.Where(w => w.Title.Contains(a[2], StringComparison.CurrentCultureIgnoreCase)).ToList(); return $"{all.Count} wheels, {all.Count(w => w.Detail.StartsWith("Rim"))} rims; '{a[2]}': {string.Join(", ", hit.Take(5).Select(w => $"{w.Title} [{w.Detail}]"))}"; }
            case "forza-dialog": if (a[2] == "open") { _testDialog = new ForzaCarDialog(wheels: true); _ = _testDialog.ShowAsync(); await Task.Delay(2500); return "open"; } else { _testDialog?.Hide(); _testDialog = null; return "closed"; }
            case "turn": { var why = await TurnAsync(_mod!.ImportOf(a[2])!); await Settle(); if (why != null) return "turn failed: " + why; break; }
            case "imports": return string.Join("; ", _mod!.Imported.Select(i => $"{i.Model} {(i.Tyre ? "tyre" : "rim")} from {i.From}{(i.Flip ? " turned round" : "")}, picture {_importPictures.GetValueOrDefault(i.Model)}"));
            case "install": return await Mod.TestInstall();
            case "name": return await Mod.TestName(a[2]);
            case "save": { var t = System.Diagnostics.Stopwatch.StartNew(); await Mod.SaveAsync(); return $"{t.ElapsedMilliseconds} ms; {string.Join(", ", EditMod.Files())}"; }
        }
        await Settle();
        return $"{_at?.Info.Name}: {_title.Text}, {_fitting.Count} fit, marked {(ModelList.SelectedItem as WheelTile)?.Model.Model}; " + string.Join("; ", _mod!.Looks.Select(l =>
            $"{l.Key}: rim {l.Value.Rim:X8} tyre {l.Value.Tyre:X8} paints {string.Join(',', l.Value.Paints.Select(p => p.ToString("X8")))} finishes {string.Join(',', l.Value.Finishes.Select(p => p.ToString("X8")))} {string.Join(" ", l.Value.Sizes.Select(s => $"{s.Key.Id}{s.Key.Axle}={s.Value}"))}")) + $" | changed {_mod.Changed}";
    }
#endif
}
