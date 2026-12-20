using System.Numerics;
using System.Runtime.InteropServices.WindowsRuntime;
using GTA6TechStudio.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Views;

/// <summary>
/// Moves the points of a model on its texture: the layout on the left, the model with it on the right. The mouse on the
/// layout is in UvEditorPage.Layout.cs, the 3D view in UvEditorPage.Model.cs.
/// </summary>
public sealed partial class UvEditorPage : Page
{
    private UvModel? _model;
    private UvPiece? _piece;
    private bool[] _picked = Array.Empty<bool>();
    private bool _filling, _opening;
    private readonly Dictionary<UvPiece, Border> _dots = new();

    public UvEditorPage()
    {
        InitializeComponent();
        NavigationCacheMode = Microsoft.UI.Xaml.Navigation.NavigationCacheMode.Required;
        Mod.Bind(this, SaveAsync, ReloadAsync);
        BuildButtons();
        BuildOverlay();
        _orbit = new OrbitCamera(InputSurface);
        _orbit.FrameRequested += FramePiece;
        _orbit.Clicked += PickOnModel;
        // the viewport lives only as long as the page is shown (see ViewportPage)
        Loaded += (_, _) => EnsureViewport();
        Unloaded += (_, _) => { if (!IsLoaded) ReleaseViewport(); };
        Refresh();
    }

    // ---- opening and saving ----

    private async void Open_Click(object sender, RoutedEventArgs e) => await ChooseAsync();

    private async void OpenKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        await ChooseAsync();
    }

    private async Task ChooseAsync()
    {
        if (_opening) return;
        if (!App.Settings.GameFolderValid) { EmptyText.Text = "Set up the game first"; return; }
        if (await new GameFileDialog(new[] { "zft", "zdd", "zdr" }).PickAsync() is not { } entry) return;
        // what is changed stays in the mod
        if (_model?.Unsaved == true && !await Mod.SaveAsync()) return;
        await OpenAsync(entry);
    }

    private async void OpenConverted_Click(object sender, RoutedEventArgs e)
    {
        if (_opening) return;
        if (!App.Settings.GameFolderValid) { EmptyText.Text = "Set up the game first"; return; }
        var cars = await Task.Run(SavedPartsMods.Conversions);
        if (cars.Count == 0)
        {
            await App.ShowMessageAsync("No converted cars yet", "Convert a car in the Car Converter and save it in the Part Editor: it shows up here.");
            return;
        }
        if (await SavedPartsModDialog.PickAsync(XamlRoot, "Open a converted car", cars) is { } car) await OpenConvertedAsync(car);
    }

    /// <summary>
    /// A car of the Car Converter: its mod becomes the one edited, and its own model opens, so the UVs are those of the
    /// converted body and are saved into that mod.
    /// </summary>
    private async Task OpenConvertedAsync(SavedPartsMod car)
    {
        if (car.AddOn != null)
        {
            Mod.Show(InfoBarSeverity.Error, "It is a new car of its own", $"The UV Editor opens a converted car only where it takes a game car's place. Save {car.Name} without \"Add it as a new car\" to change its UVs.");
            return;
        }
        if (car.ModelEntry() is not { } entry)
        {
            Mod.Show(InfoBarSeverity.Error, "No model in it", $"{car.Name} holds no model of the {car.Vehicle}. Save it again in the Part Editor.");
            return;
        }
        if (_model?.Unsaved == true && !await Mod.SaveAsync()) return;
        Take(null);
        if (!await Mod.SwitchToAsync(car.Name)) return;
        await OpenAsync(entry);
        if (_model?.Own == true)
            Mod.Show(InfoBarSeverity.Informational, "UVs of the converted car",
                $"Changes are saved into {car.Name}. Saving the car again in the Part Editor builds it new and takes them out, so change UVs last.");
    }

    private async Task OpenAsync(string entry)
    {
        if (_opening) return;
        _opening = true;
        Busy("Looking it up…");
        UvModel? model = null;
        try
        {
            model = await UvModel.OpenAsync(entry, Busy);
        }
        catch (Exception ex)
        {
            App.Log($"uv {entry}: {ex}");
            EmptyText.Text = ex.Message;
        }
        Take(model);
        _opening = false;
        Busy(null);
    }

    private void Busy(string? text)
    {
        BusyPane.Visibility = text != null ? Visibility.Visible : Visibility.Collapsed;
        BusyText.Text = text ?? "";
        EmptyPane.Visibility = text == null && _model == null ? Visibility.Visible : Visibility.Collapsed;
        Stage.Opacity = text != null || _model == null ? 0 : 1;
    }

    private void Take(UvModel? model)
    {
        _filling = true;
        _model = model;
        _piece = null;
        _picked = Array.Empty<bool>();
        _drag = Drag.None;
        _shown.Clear();
        _own.Clear();
        _dots.Clear();
        PieceList.Items.Clear();
        ModelName.Text = model == null ? "" : model.Own ? $"{model.Name} · the model of {EditMod.Name}" : model.Name;
        ToolTipService.SetToolTip(ModelName, model == null ? null : string.Join("\n", model.Followers.Select(f => "and " + f).Prepend(model.Entry)));
        if (model != null)
            foreach (var p in model.Pieces)
            {
                var (item, dot) = PieceRow(p);
                PieceList.Items.Add(item);
                _dots[p] = dot;
            }
        _filling = false;
        ShowModel();
        // the piece with the most to see: a large one with a texture
        var first = model?.Pieces.OrderByDescending(p => p.Triangles.Length * (p.Material.BaseColorImage != null ? 100L : 1)).FirstOrDefault();
        if (first != null)
        {
            PieceList.SelectedIndex = model!.Pieces.ToList().IndexOf(first);
            PieceList.UpdateLayout();
            PieceList.ScrollIntoView(PieceList.SelectedItem);
        }
        else Refresh();
    }

    private static (ListViewItem, Border) PieceRow(UvPiece p)
    {
        var dot = new Border { Width = 7, Height = 7, CornerRadius = new CornerRadius(4), Background = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"], Visibility = Visibility.Collapsed };
        static byte B(float v) => (byte)(Math.Clamp(v, 0, 1) * 255);
        var c = p.Material.BaseColor;
        var chip = new Border
        {
            Width = 28, Height = 28, CornerRadius = new CornerRadius(4), BorderThickness = new Thickness(1), BorderBrush = new SolidColorBrush(Color.FromArgb(60, 255, 255, 255)),
            Background = new SolidColorBrush(Color.FromArgb(255, B(c.Red), B(c.Green), B(c.Blue)))
        };
        if (p.Material.BaseColorImage is { } image)
        {
            var bitmap = new BitmapImage { DecodePixelWidth = 56 };
            _ = bitmap.SetSourceAsync(new MemoryStream(image).AsRandomAccessStream());
            chip.Child = new Image { Source = bitmap, Stretch = Stretch.UniformToFill };
        }
        var text = new StackPanel
        {
            Children =
            {
                new TextBlock { Text = p.Name, TextTrimming = TextTrimming.CharacterEllipsis },
                new TextBlock { Text = $"{p.Triangles.Length / 3:N0} triangles", FontSize = 11, Opacity = 0.6 }
            }
        };
        var row = new Grid { ColumnSpacing = 10, Padding = new Thickness(0, 5, 0, 5), ColumnDefinitions = { new() { Width = GridLength.Auto }, new() { Width = new GridLength(1, GridUnitType.Star) }, new() { Width = GridLength.Auto } } };
        Grid.SetColumn(text, 1);
        Grid.SetColumn(dot, 2);
        row.Children.Add(chip);
        row.Children.Add(text);
        row.Children.Add(dot);
        var item = new ListViewItem { Content = row, Tag = p, HorizontalContentAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(8, 0, 8, 0) };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(item, p.Name);
        ToolTipService.SetToolTip(item, $"{p.Name}\n{p.Material.Name}");
        return (item, dot);
    }

    private async Task SaveAsync()
    {
        if (_model is not { Unsaved: true } model) return;
        await model.SaveAsync();
        Refresh();
    }

    private async Task ReloadAsync()
    {
        if (_model != null) await OpenAsync(_model.Entry);
    }

    private async void SaveKey_Invoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (Mod.Unsaved) await Mod.SaveAsync();
    }

    // ---- pieces and textures ----

    /// <summary>What is shown on a piece in place of its own texture, and the own ones read so far.</summary>
    private readonly Dictionary<UvPiece, (UvTexture Texture, byte[] File)> _shown = new();
    private readonly Dictionary<UvPiece, UvTexture> _own = new();
    private static UvTexture? _checker;
    private static byte[]? _checkerFile;
    private UvTexture? _texture;

    private async void PieceList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_filling || (PieceList.SelectedItem as ListViewItem)?.Tag is not UvPiece piece || piece == _piece) return;
        await ShowPieceAsync(piece);
        ShowWhole();
    }

    /// <summary>Goes to another piece, with nothing selected on it.</summary>
    private async Task ShowPieceAsync(UvPiece piece)
    {
        _drag = Drag.None;
        _piece = piece;
        _picked = new bool[piece.Uv.Length];
        if (_model!.Pieces.ToList().IndexOf(piece) is var at && at != PieceList.SelectedIndex)
        {
            _filling = true;
            PieceList.SelectedIndex = at;
            PieceList.ScrollIntoView(PieceList.SelectedItem);
            _filling = false;
        }
        await TakeTextureAsync();
        if (_piece != piece) return;
        PaintPieces();
        Highlight();
        Refresh();
    }

    private async Task TakeTextureAsync()
    {
        if (_piece is not { } piece) return;
        if (_checker == null)
        {
            var made = await Task.Run(UvTexture.Checker);
            _checkerFile = await Pictures.PngAsync(made.Width, made.Height, made.Pixels);
            _checker = made;
        }
        var texture = _checker;
        if (_shown.TryGetValue(piece, out var s)) texture = s.Texture;
        else if (piece.Material.BaseColorImage is { } file)
        {
            if (!_own.TryGetValue(piece, out var own))
            {
                try
                {
                    var (w, h, px) = await Pictures.PixelsAsync(file);
                    own = await Task.Run(() => new UvTexture(w, h, px));
                }
                catch (Exception ex) { App.Log($"uv texture: {ex.Message}"); own = _checker; }
                _own[piece] = own;
            }
            texture = own;
        }
        if (_piece == piece) _texture = texture;
    }

    private async void OwnTexture_Click(object sender, RoutedEventArgs e) => await ShowTextureAsync(null);
    private async void CheckerTexture_Click(object sender, RoutedEventArgs e) => await ShowTextureAsync((_checker!, _checkerFile!));

    private async void PictureTexture_Click(object sender, RoutedEventArgs e)
    {
        if (await Pictures.PickAsync() is { } file) await ShowPictureAsync(file);
        Refresh();
    }

    private async Task ShowPictureAsync(string path)
    {
        try
        {
            var file = await File.ReadAllBytesAsync(path);
            var (w, h, px) = await Pictures.PixelsAsync(file);
            await ShowTextureAsync((await Task.Run(() => new UvTexture(w, h, px)), file));
        }
        catch (Exception ex) { Mod.Show(InfoBarSeverity.Error, "Can't read the picture", ex.Message); }
    }

    private async Task ShowTextureAsync((UvTexture, byte[])? texture)
    {
        if (_piece == null) return;
        if (texture is { } t) _shown[_piece] = t; else _shown.Remove(_piece);
        await TakeTextureAsync();
        PaintPieces();
        Refresh();
    }

    private async void Layout_Click(object sender, RoutedEventArgs e)
    {
        if (_piece == null) return;
        var picker = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = $"{Path.GetFileNameWithoutExtension(_model!.Name)} {_piece.Name} layout" };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        picker.FileTypeChoices.Add("PNG", new List<string> { ".png" });
        if (await picker.PickSaveFileAsync() is not { } file) return;
        try { await SaveLayoutAsync(file.Path); }
        catch (Exception ex) { Mod.Show(InfoBarSeverity.Error, "Not saved", ex.Message); }
    }

    /// <summary>In the texture's own size, or a larger one where that is small.</summary>
    private async Task SaveLayoutAsync(string path)
    {
        var (piece, t) = (_piece!, _texture!);
        int by = Math.Max(1, 2048 / Math.Max(t.Width, t.Height)), w = t.Width * by, h = t.Height * by;
        var uv = (Vector2[])piece.Uv.Clone();
        var px = await Task.Run(() => UvPicture.Layout(w, h, uv, piece.Edges));
        await File.WriteAllBytesAsync(path, await Pictures.PngAsync(w, h, px));
    }

    // ---- the tools on the right ----

    private void BuildButtons()
    {
        (string Name, string Tip, Func<Vector2[], (Vector2 Min, Vector2 Max), Vector2[]> Do)[] all =
        {
            ("↺ 90°", "Turn left", (uv, b) => UvMoves.Turn(uv, _picked, (b.Min + b.Max) / 2, -90, Aspect)),
            ("↻ 90°", "Turn right", (uv, b) => UvMoves.Turn(uv, _picked, (b.Min + b.Max) / 2, 90, Aspect)),
            ("Flip ↔", "Mirror left and right", (uv, b) => UvMoves.Scale(uv, _picked, (b.Min + b.Max) / 2, new(-1, 1))),
            ("Flip ↕", "Mirror top and bottom", (uv, b) => UvMoves.Scale(uv, _picked, (b.Min + b.Max) / 2, new(1, -1))),
            ("Fit", "As large as the texture, in the same shape", (uv, _) => UvMoves.Fit(uv, _picked, Vector2.Zero, Vector2.One, true)),
            ("Fill", "Over the whole texture", (uv, _) => UvMoves.Fit(uv, _picked, Vector2.Zero, Vector2.One, false)),
            ("Tile ×2", "The texture twice as often", (uv, b) => UvMoves.Scale(uv, _picked, (b.Min + b.Max) / 2, new(2))),
            ("Flatten", "Lays each island out new, as seen from straight ahead", (uv, _) => UvMoves.Flatten(_piece!, uv, _picked, Aspect)),
        };
        for (int i = 0; i < all.Length; i++)
        {
            var (name, tip, work) = all[i];
            var button = new Button { Content = name, HorizontalAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(2, 6, 2, 6), FontSize = 13 };
            ToolTipService.SetToolTip(button, tip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, tip);
            button.Click += (_, _) => Do(work);
            Grid.SetColumn(button, i % 4);
            Grid.SetRow(button, i / 4);
            Buttons.Children.Add(button);
        }
    }

    /// <summary>One change to the selection, with undo.</summary>
    private void Do(Func<Vector2[], (Vector2 Min, Vector2 Max), Vector2[]> work)
    {
        if (_piece == null || _drag != Drag.None || UvMoves.Box(_piece.Uv, _picked) is not { } box) return;
        var before = (Vector2[])_piece.Uv.Clone();
        if (Try(work(before, box))) _model!.Keep(_piece, before);
        else Mod.Show(InfoBarSeverity.Warning, "Too far out", $"The game takes UVs up to {UvModel.Limit:0} textures away.");
        Refresh();
    }

    private void Place_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs e)
    {
        if (_filling) return;
        if (double.IsNaN(e.NewValue)) { Refresh(); return; }
        Do((uv, b) =>
        {
            var middle = (b.Min + b.Max) / 2;
            return UvMoves.Shift(uv, _picked, sender == XBox ? new((float)e.NewValue - middle.X, 0) : new(0, (float)e.NewValue - middle.Y));
        });
    }

    private void Size_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs e)
    {
        if (_filling) return;
        if (double.IsNaN(e.NewValue) || e.NewValue <= 0) { Refresh(); return; }
        Do((uv, b) =>
        {
            var size = b.Max - b.Min;
            float was = sender == WBox ? size.X : size.Y;
            if (was < 1e-6f) return uv;
            float by = (float)e.NewValue / was;
            return UvMoves.Scale(uv, _picked, (b.Min + b.Max) / 2, KeepShape.IsChecked == true ? new(by) : sender == WBox ? new(by, 1) : new(1, by));
        });
    }

    private void Turn_ValueChanged(NumberBox sender, NumberBoxValueChangedEventArgs e)
    {
        if (_filling || double.IsNaN(e.NewValue) || e.NewValue == 0) return;
        Do((uv, b) => UvMoves.Turn(uv, _picked, (b.Min + b.Max) / 2, (float)e.NewValue, Aspect));
    }

    private void Reset_Click(object sender, RoutedEventArgs e)
    {
        if (_piece == null || _drag != Drag.None) return;
        bool some = _picked.Any(p => p);
        var before = (Vector2[])_piece.Uv.Clone();
        Try(before.Select((uv, i) => !some || _picked[i] ? _piece.Stock[i] : uv).ToArray());
        _model!.Keep(_piece, before);
        Refresh();
    }

    private async void Undo_Click(object sender, RoutedEventArgs e) => await StepAsync(undo: true);
    private async void Redo_Click(object sender, RoutedEventArgs e) => await StepAsync(undo: false);

    private async Task StepAsync(bool undo)
    {
        if (_drag != Drag.None || _opening || (undo ? _model?.Undo() : _model?.Redo()) is not { } piece) return;
        ShowUvs(piece);
        if (piece != _piece)
        {
            await ShowPieceAsync(piece);
            ShowWhole();
        }
        Refresh();
    }

#if DEBUG
    internal async Task<string> TestAsync(string[] a)
    {
        static float F(string s) => float.Parse(s, System.Globalization.CultureInfo.InvariantCulture);
        string Say() => _model == null ? $"none: {EmptyText.Text}" : $"{_model.Name} +[{string.Join(",", _model.Followers)}] pieces {_model.Pieces.Count} [{string.Join("; ", _model.Pieces.Select(p => $"{p.Name} {p.Triangles.Length / 3}t {p.Islands}i{(p.Changed ? "*" : "")}").Take(8))}] at {_piece?.Name}, {PickedText.Text} x {XBox.Value} y {YBox.Value} w {WBox.Value} h {HBox.Value} unsaved {_model.Unsaved} undo {_model.CanUndo}";
        Vector2 S(int i) => ToScreen(new Vector2(F(a[i]), F(a[i + 1])));
        async Task Pull(Vector2 from, Vector2 to)
        {
            Press(from, true, false);
            for (int i = 1; i <= 10; i++) { MoveTo(Vector2.Lerp(from, to, i / 10f), a.Contains("shift"), a.Contains("ctrl")); await Task.Delay(20); }
            Release(to, false);
        }
        switch (a[1])
        {
            case "open": { var t = System.Diagnostics.Stopwatch.StartNew(); await OpenAsync(a[2]); await Task.Delay(1500); return $"{t.ElapsedMilliseconds - 1500} ms {Say()}"; }
            case "converted":
            {
                var cars = SavedPartsMods.Conversions();
                if (a.Length < 3) return string.Join(", ", cars.Select(c => $"{c.Name}={c.ModelEntry()}"));
                var t = System.Diagnostics.Stopwatch.StartNew();
                await OpenConvertedAsync(cars.First(c => c.Name == a[2]));
                await Task.Delay(1500);
                return $"{t.ElapsedMilliseconds - 1500} ms own {_model?.Own} mod {EditMod.Name} {Say()}";
            }
            case "files": return string.Join(", ", EditMod.Files().Select(f => $"{f}={GameFile.Revision(Path.Combine(EditMod.Folder, f.Replace('/', Path.DirectorySeparatorChar)))?[..12]}"));
            case "piece": PieceList.SelectedIndex = int.Parse(a[2]); break;
            case "all": All(); break;
            case "click": Press(S(2), true, a.Length > 4); Release(S(2), a.Length > 4); break;
            case "drag": await Pull(S(2), S(4)); break;
            case "handle": // side x, side y (9 is the knob), then how far in pixels
            {
                var b = ScreenBox()!.Value;
                var from = F(a[3]) > 5 ? HandleAt(b, new(0, -1)) - new Vector2(0, KnobAway) : HandleAt(b, new(F(a[2]), F(a[3])));
                await Pull(from, from + new Vector2(F(a[4]), F(a[5])));
                break;
            }
            case "model": PickOnModel(new(F(a[2]) * (float)InputSurface.ActualWidth, F(a[3]) * (float)InputSurface.ActualHeight), false); break;
            case "mode": Mode_Click(a[2] == "points" ? PointMode : IslandMode, null!); break;
            case "button": ((Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider)new Microsoft.UI.Xaml.Automation.Peers.ButtonAutomationPeer((Button)Buttons.Children[int.Parse(a[2])])).Invoke(); break;
            case "set": ((NumberBox)FindName(a[2])).Value = F(a[3]); break;
            case "zoom": Zoom(S(2), F(a[4])); break;
            case "checker": CheckerTexture_Click(this, null!); break;
            case "own": OwnTexture_Click(this, null!); break;
            case "picture": await ShowPictureAsync(a[2]); break;
            case "layout": await SaveLayoutAsync(a[2]); break;
            case "undo": Undo_Click(this, null!); break;
            case "redo": Redo_Click(this, null!); break;
            case "reset": Reset_Click(this, null!); break;
            case "save": { EditMod.Name = a[2]; var t = System.Diagnostics.Stopwatch.StartNew(); bool ok = await Mod.SaveAsync(); return $"{ok} {t.ElapsedMilliseconds} ms: {string.Join(", ", EditMod.Files())}"; }
            case "reload": await ReloadAsync(); break;
        }
        await Task.Delay(700);
        return Say();
    }
#endif
}
