using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.UI;
using D3D = SharpDX.Direct3D11;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>A window sticker in the list: the game's, as the mod has it, or one the mod adds.</summary>
public sealed class StickerTile : INotifyPropertyChanged
{
    public WindowSticker Of { get; init; } = null!;
    public StickerChange? Change { get; set; }
    private ImageSource? _picture;
    public ImageSource? Picture { get => _picture; set { _picture = value; Raise(nameof(Picture)); } }
    /// <summary>The picture's size in the list: of the shape it has on the glass.</summary>
    public double Width { get; init; }
    public double Height { get; init; }
    public string Name => Change?.Id != null ? Change.Title ?? "Own" : Of.Name;
    public string Note => Change == null ? "" : Change.Id != null ? "Added" : "Changed";
    public event PropertyChangedEventHandler? PropertyChanged;
    public void Raise(string name) => PropertyChanged?.Invoke(this, new(name));
}

/// <summary>The Livery Editor's window stickers: those the car's shop offers, what the mod makes of them, and the mod's own.</summary>
public sealed partial class LiveryEditorPage
{
    private StickerProject? _stickers;
    private WindowStickers? _game;
    private bool _stickersDirty, _tilesFilling, _cardFilling;
    private int _drawn;
    /// <summary>The car's windows as they are in the 3D view, by the pane's number, and the one sticker shown on them.</summary>
    private readonly Dictionary<int, (MeshGeometry3D Glass, SDX.Vector2 Low, SDX.Vector2 High)> _panes = new();
    private readonly List<MeshGeometryModel3D> _onGlass = new();

    private StickerTile? Tile => StickerList.SelectedItem as StickerTile;
    private string Window => (string?)WindowBar.SelectedItem?.Tag ?? WindowStickers.Windows[0].Id;
    private bool ShowsStickers => StickerMode.IsChecked == true;

    private static bool Unreadable(Exception ex) => ex is IOException or COMException or UnauthorizedAccessException;

    /// <summary>Shows the stickers of the open car, the same window's as before where it has one.</summary>
    private async Task ShowStickersAsync()
    {
        if (_vehicle is not { } vehicle) return;
        try
        {
            _game ??= await WindowStickers.GetAsync();
            if (vehicle != _vehicle) return;
            if (_stickers == null)
            {
                _stickers = StickerProject.Load(EditMod.Folder);
                // a mod made with 0.6.2: the lists it offers were not in the game's shop
                if (_stickers.OfferedAsParts(EditMod.Folder))
                {
                    await _stickers.SaveAsync(EditMod.Folder, _game, vehicle.Name);
                    App.Log($"stickers: {EditMod.Name} offers {string.Join(",", _stickers.Offered)} in the shop's list of groups now");
                    Mod.Show(InfoBarSeverity.Informational, "Stickers added to the shop again",
                        $"The window stickers {EditMod.Name} adds to the car's shop were not shown there. They are now: install the mod again.");
                }
            }
            var was = Window;
            _tilesFilling = true;
            WindowBar.Items.Clear();
            foreach (var (id, title, _) in WindowStickers.Windows)
                if (_game.Of(vehicle.Name, id, _stickers.More).Count > 0) WindowBar.Items.Add(new SelectorBarItem { Text = title, Tag = id });
            WindowBar.SelectedItem = WindowBar.Items.FirstOrDefault(i => (string)i.Tag == was) ?? WindowBar.Items.FirstOrDefault();
            _tilesFilling = false;
            NoStickers.Visibility = WindowBar.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            FillOffers(vehicle.Name);
            await FillTilesAsync(null);
        }
        catch (Exception ex)
        {
            App.Log($"stickers: {ex}");
            Mod.Show(InfoBarSeverity.Error, "Could not list the window stickers", ex.Message);
        }
        finally { _tilesFilling = false; }
    }

    /// <summary>
    /// The menu of windows the car's shop has no stickers for, which the mod can offer the game's stickers for: a converted car keeps the shop of the
    /// vehicle it is made of. Ticked: offered by this mod; unticking takes them away again, with the stickers the mod added to them.
    /// </summary>
    private void FillOffers(string vehicle)
    {
        OfferMenu.Items.Clear();
        if (_game is not { } game || _stickers is not { } own) return;
        foreach (var (id, title, _) in WindowStickers.Windows)
        {
            if (game.Of(vehicle, id).Count > 0 && id != "sides") continue;
            var mine = own.More.Where(g => game.Groups[g].Any(p => game.Parts.GetValueOrDefault(p)?.Window == id)).ToList();
            if (mine.Count == 0 && game.OfferFor(vehicle, id) is null) continue;
            var item = new ToggleMenuFlyoutItem { Text = title, IsChecked = mine.Count > 0, Tag = id };
            item.Click += Offer_Click;
            OfferMenu.Items.Add(item);
        }
        OfferButton.Visibility = OfferMenu.Items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void Offer_Click(object sender, RoutedEventArgs e)
    {
        if (sender is ToggleMenuFlyoutItem { Tag: string window } item) await OfferAsync(window, item.IsChecked);
    }

    /// <summary>Offers the game's stickers for a window in the car's shop, or takes them away again.</summary>
    private async Task OfferAsync(string window, bool on)
    {
        if (_game is not { } game || _stickers is not { } own || _vehicle is not { } vehicle) return;
        var of = own.More.Where(g => game.Groups[g].Any(p => game.Parts.GetValueOrDefault(p)?.Window == window)).Select(g => $"{g:X8}").ToHashSet();
        // only for a window the car's own shop has none for; and the sides, which the 22 cars that list them don't show without the menu the mod adds
        if (on && of.Count == 0 && (game.Of(vehicle.Name, window).Count == 0 || window == "sides") && game.OfferFor(vehicle.Name, window) is { } list) own.Offered.Add($"{list:X8}");
        if (!on)
        {
            own.Offered.RemoveAll(of.Contains);
            own.Stickers.RemoveAll(c => c.List != null && of.Contains(c.List));
        }
        _stickersDirty = true;
        await ShowStickersAsync();
        if (on && WindowBar.Items.FirstOrDefault(i => (string)i.Tag == window) is { } tab) WindowBar.SelectedItem = tab;
    }

    private async void WindowBar_SelectionChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (!_tilesFilling) await FillTilesAsync(null);
    }

    /// <summary>The tiles of the window that is picked: the mod's own first.</summary>
    /// <param name="select">the key of the one to select, or null for the first, with the car turned to the window</param>
    private async Task FillTilesAsync(string? select)
    {
        if (_game is not { } game || _stickers is not { } own || _vehicle is not { } vehicle) return;
        var tiles = new List<StickerTile>();
        if (WindowBar.Items.Count > 0)
        {
            var lists = game.GroupsOf(vehicle.Name, own.More).Select(g => $"{g:X8}").ToHashSet();
            tiles.AddRange(own.Stickers.Where(c => c.Id != null && c.List != null && lists.Contains(c.List) && game.Parts.GetValueOrDefault(c.Of)?.Window == Window)
                .Select(c => TileOf(game.Parts[c.Of], c)));
            tiles.AddRange(game.Of(vehicle.Name, Window, own.More).Select(s => TileOf(s, own.Of(s))));
        }
        _tilesFilling = true;
        StickerList.ItemsSource = tiles;
        StickerList.SelectedItem = tiles.FirstOrDefault(t => select != null && (t.Change?.Key ?? $"{t.Of.Part:X8}") == select) ?? tiles.FirstOrDefault(t => Fits(t.Of)) ?? tiles.FirstOrDefault();
        _tilesFilling = false;
        if (StickerList.SelectedItem != null) StickerList.ScrollIntoView(StickerList.SelectedItem);
        FillStickerCard();
        UpdateButtons();
        if (select == null) LookAtWindow();
        await PaintGlassAsync();
        int run = ++_drawn;
        foreach (var tile in tiles)
        {
            if (run != _drawn) return;
            await DrawTileAsync(tile);
        }
    }

    private StickerTile TileOf(WindowSticker of, StickerChange? change)
    {
        double aspect = _game!.Spots[of.Layout].Aspect * (of.Window == "sides" ? 2 : 1), width = Math.Min(148, 52 * aspect);
        return new() { Of = of, Change = change, Width = width, Height = width / aspect };
    }

    private async Task DrawTileAsync(StickerTile tile)
    {
        try
        {
            var (w, h, px, _) = await StickerPictures.PaintAsync(tile.Of, tile.Change, EditMod.Folder, _game!.Spots[tile.Of.Layout], 256);
            // both sides' pictures are in one: the left one's
            if (tile.Of.Window == "sides") h /= 2;
            for (int i = 0; i < 4 * w * h; i += 4)
                for (int k = 0; k < 3; k++) px[i + k] = (byte)(px[i + k] * px[i + 3] / 255);
            var b = new WriteableBitmap(w, h);
            using (var s = b.PixelBuffer.AsStream()) s.Write(px, 0, 4 * w * h);
            tile.Picture = b;
        }
        catch (Exception ex) when (Unreadable(ex)) { App.Log($"stickers: {tile.Name}: {ex.Message}"); }
    }

    private async void Sticker_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_tilesFilling) return;
        FillStickerCard();
        UpdateButtons();
        await PaintGlassAsync();
    }

    // ---------- on the car ----------

    /// <summary>Takes the windows of the car that is shown now.</summary>
    private void TakeGlass(ViewScene? glass)
    {
        _panes.Clear();
        _onGlass.Clear();
        foreach (var mesh in glass?.Meshes ?? new())
            // 63: glass that is no window
            if (mesh.Piece.StartsWith("pane ") && int.TryParse(mesh.Piece.AsSpan(5), out int pane) && pane != 63 && mesh.Geometry.TextureCoordinates is { Count: > 0 } on)
                _panes[pane] = (mesh.Geometry, on.Aggregate(SDX.Vector2.Min), on.Aggregate(SDX.Vector2.Max));
    }

    /// <summary>The windows of the car that a place is on: those that reach over a good part of it. Half the cars with side stickers have
    /// their only side window behind the door where others have the quarter window, under the rear door's number: the number doesn't tell.</summary>
    private List<MeshGeometry3D> Under(StickerSpot spot)
    {
        float Across(SDX.Vector2 low, SDX.Vector2 high, int k) => Math.Max(0, Math.Min(high[k], spot.At[k] + spot.Size[k] / 2) - Math.Max(low[k], spot.At[k] - spot.Size[k] / 2)) / spot.Size[k];
        return _panes.Values.Where(p => Across(p.Low, p.High, 0) * Across(p.Low, p.High, 1) >= 0.2f).Select(p => p.Glass).ToList();
    }

    /// <summary>Turns the car so that the window that is picked is seen.</summary>
    private void LookAtWindow()
    {
        if (!ShowsStickers || _viewport == null || Tile is not { } tile) return;
        var boxes = Under(_game!.Spots[tile.Of.Layout]).Select(g => g.Bound).ToList();
        bool front = Window is "windscreen" or "sunstrip";
        if (boxes.Count == 0) { _orbit.Frame(_bounds, front); return; }
        var box = Window == "sides" ? boxes[0] : boxes.Aggregate(SDX.BoundingBox.Merge);
        float side = (box.Minimum.X + box.Maximum.X) / 2 > (_bounds.Minimum.X + _bounds.Maximum.X) / 2 ? MathF.PI / 2 : -MathF.PI / 2;
        _orbit.LookFrom(box, Window == "sides" ? side : front ? MathF.PI - 0.25f : 0.25f, Window == "sides" ? 0.1f : 0.35f, 1.5f);
    }

    /// <summary>Puts the selected sticker on the car's glass, where the game has it.</summary>
    private async Task PaintGlassAsync()
    {
        foreach (var mesh in _onGlass) { _viewport?.Items.Remove(mesh); _meshes.Remove(mesh); }
        _onGlass.Clear();
        if (_viewport == null || !ShowsStickers || _game == null || Tile is not { } tile) return;
        var (place, change) = (_game.Spots[tile.Of.Layout], tile.Change);
        var spot = change?.On(place) ?? place;
        TextureModel picture;
        try
        {
            var (w, h, px, _) = await StickerPictures.PaintAsync(tile.Of, change, EditMod.Folder, spot, 1024);
            picture = new TextureModel(new MemoryStream(await Pictures.PngAsync(w, h, px)), autoCloseStream: false);
        }
        catch (Exception ex) when (Unreadable(ex)) { App.Log($"stickers: {tile.Name}: {ex.Message}"); return; }
        // something else was picked or changed meanwhile, and is drawn by its own call
        if (_viewport == null || Tile != tile || tile.Change != change || _onGlass.Count > 0) return;
        // the game draws it on the windows of its place, wherever on them it is
        foreach (var from in Under(place))
        {
            var mesh = new MeshGeometryModel3D
            {
                Geometry = new MeshGeometry3D
                {
                    Positions = from.Positions, Normals = from.Normals, Indices = from.Indices,
                    TextureCoordinates = new Vector2Collection(from.TextureCoordinates!.Select(u => new SDX.Vector2((u.X - spot.At[0]) / spot.Size[0] + 0.5f, (u.Y - spot.At[1]) / spot.Size[1] + 0.5f))),
                },
                Material = new PhongMaterial
                {
                    DiffuseColor = new SDX.Color4(1, 1, 1, 1), AmbientColor = new SDX.Color4(0.6f, 0.6f, 0.6f, 1f), SpecularColor = new SDX.Color4(0, 0, 0, 1f), DiffuseMap = picture,
                    // nothing past the picture's edges
                    DiffuseMapSampler = new D3D.SamplerStateDescription
                    {
                        AddressU = D3D.TextureAddressMode.Border, AddressV = D3D.TextureAddressMode.Border, AddressW = D3D.TextureAddressMode.Border, BorderColor = new SDX.Color4(0, 0, 0, 0),
                        Filter = D3D.Filter.Anisotropic, MaximumAnisotropy = 8, MaximumLod = float.MaxValue, ComparisonFunction = D3D.Comparison.Never,
                    },
                },
                IsTransparent = true, CullMode = D3D.CullMode.None, DepthBias = -100,
            };
            _onGlass.Add(mesh);
            _meshes.Add(mesh);
            _viewport.Items.Add(mesh);
        }
    }

    // ---------- the selected one ----------

    private static Color Rgb(string hex) => Color.FromArgb(255, Convert.ToByte(hex[..2], 16), Convert.ToByte(hex.Substring(2, 2), 16), Convert.ToByte(hex.Substring(4, 2), 16));

    /// <summary>How large a place on the glass is on the open car, in centimetres; null where it has no such window.</summary>
    private (double Width, double Height)? SizeOf(StickerSpot place, double times)
    {
        double area = 0, flat = 0;
        foreach (var g in Under(place))
            for (int i = 0; i + 2 < g.Indices!.Count; i += 3)
            {
                var (a, b, c) = (g.Indices[i], g.Indices[i + 1], g.Indices[i + 2]);
                var (u, v) = (g.TextureCoordinates![b] - g.TextureCoordinates[a], g.TextureCoordinates[c] - g.TextureCoordinates[a]);
                area += SDX.Vector3.Cross(g.Positions![b] - g.Positions[a], g.Positions[c] - g.Positions[a]).Length();
                flat += Math.Abs(u.X * v.Y - u.Y * v.X);
            }
        if (flat <= 0) return null;
        double cm = 100 * times * Math.Sqrt(area / flat);
        return (place.Size[0] * cm, place.Size[1] * cm);
    }

    /// <summary>The glass a place is on, as it is seen from outside: the UVs at its left and right edges and at its lower and upper ones.
    /// Null where the car has no such window.</summary>
    private (float Left, float Right, float Down, float Up)? GlassOf(WindowSticker s)
    {
        var glass = Under(_game!.Spots[s.Layout]);
        if (glass.Count == 0) return null;
        // which way the UVs run: how the position changes along them, over all of the glass
        SDX.Vector3 alongU = default, alongV = default;
        foreach (var g in glass)
            for (int i = 0; i + 2 < g.Indices!.Count; i += 3)
            {
                var (a, b, c) = (g.Indices[i], g.Indices[i + 1], g.Indices[i + 2]);
                var (u, v) = (g.TextureCoordinates![b] - g.TextureCoordinates[a], g.TextureCoordinates[c] - g.TextureCoordinates[a]);
                var (p, q) = (g.Positions![b] - g.Positions[a], g.Positions[c] - g.Positions[a]);
                float flat = u.X * v.Y - u.Y * v.X;
                alongU += (p * v.Y - q * u.Y) * Math.Sign(flat);
                alongV += (q * u.X - p * v.X) * Math.Sign(flat);
            }
        var (low, high) = (new SDX.Vector2(float.MaxValue), new SDX.Vector2(float.MinValue));
        foreach (var uv in glass.SelectMany(g => g.TextureCoordinates!)) (low, high) = (SDX.Vector2.Min(low, uv), SDX.Vector2.Max(high, uv));
        var box = glass.Select(g => g.Bound).Aggregate(SDX.BoundingBox.Merge);
        // one who looks at the car from that end has its right hand there
        var right = SDX.Vector3.Cross(SDX.Vector3.UnitY, new(0, 0, box.Center.Z - _bounds.Center.Z));
        bool u1 = SDX.Vector3.Dot(alongU, right) > 0, v1 = alongV.Y > 0;
        return (u1 ? low.X : high.X, u1 ? high.X : low.X, v1 ? low.Y : high.Y, v1 ? high.Y : low.Y);
    }

    private static double Share(float at, float from, float to) => Math.Clamp(100.0 * (at - from) / (to - from), 0, 100);

    /// <summary>Puts the sliders to where the sticker is. Side windows have none: both sides' stickers are in one picture.</summary>
    private void FillMove(StickerTile tile)
    {
        var glass = tile.Of.Window == "sides" ? null : GlassOf(tile.Of);
        MoveRow.Visibility = glass == null ? Visibility.Collapsed : Visibility.Visible;
        if (glass is not { } g) return;
        var at = (tile.Change?.On(_game!.Spots[tile.Of.Layout]) ?? _game!.Spots[tile.Of.Layout]).At;
        (StickerXSlider.Value, StickerYSlider.Value) = (Share(at[0], g.Left, g.Right), Share(at[1], g.Down, g.Up));
        StickerSizeSlider.Value = 100 * (tile.Change?.Scale ?? 1);
    }

    private void Move_Changed(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (_cardFilling || Tile is not { } tile || _game is not { } game || GlassOf(tile.Of) is not { } g) return;
        var (place, was) = (game.Spots[tile.Of.Layout], tile.Change ?? new StickerChange { Part = $"{tile.Of.Part:X8}" });
        if (sender == StickerSizeSlider) was = was with { Scale = Math.Abs(e.NewValue - 100) < 0.5 ? null : (float)e.NewValue / 100 };
        else
        {
            var at = (was.At ?? place.At).ToArray();
            int k = sender == StickerXSlider ? 0 : 1;
            var (from, to) = k == 0 ? (g.Left, g.Right) : (g.Down, g.Up);
            at[k] = from + (to - from) * (float)e.NewValue / 100;
            // back on the game's place, as near as the slider goes
            if (Math.Abs(at[k] - place.At[k]) <= Math.Abs(to - from) * 0.0026f) at[k] = place.At[k];
            was = was with { At = at.SequenceEqual(place.At) ? null : at };
        }
        Take(tile, was);
        StickerText.Text = TextOf(tile);
    }

    private string TextOf(StickerTile tile)
    {
        int shared = _game!.VehiclesWith(tile.Change?.Id != null ? new[] { Convert.ToUInt32(tile.Change.List, 16) } : _game.ListsWith(tile.Of.Part));
        return $"{PlaceName(tile.Of, tile.Change?.Scale ?? 1)}. {(shared == 1 ? "Only this vehicle has it." : $"The shops offer it for {shared} vehicles.")}";
    }

    /// <summary>Whether the car has a window the sticker goes on: a list for the side windows has some for rear doors and some for quarter windows.</summary>
    private bool Fits(WindowSticker s) => Under(_game!.Spots[s.Layout]).Count > 0;

    private string PlaceName(WindowSticker s) => PlaceName(s, 1);

    private string PlaceName(WindowSticker s, double times)
    {
        var spot = _game!.Spots[s.Layout];
        double sides = s.Window == "sides" ? 2 : 1;
        return SizeOf(spot, times) is { } cm ? $"About {cm.Width:0} × {cm.Height / sides:0} cm" : $"{spot.Aspect * sides:0.#} : 1, on a window this model does not have";
    }

    /// <summary>The places an added sticker of this window can have: one of the game's stickers for each.</summary>
    private List<WindowSticker> Places(string window) => _game!.Of(_vehicle!.Name, window, _stickers?.More).GroupBy(s => s.Layout).Select(g => g.First()).OrderByDescending(Fits).ThenByDescending(s => _game.Spots[s.Layout].Size[0]).ToList();

    private async void FillStickerCard()
    {
        StickerCard.Visibility = Tile == null || !ShowsStickers ? Visibility.Collapsed : Visibility.Visible;
        if (Tile is not { } tile || _game is not { } game) return;
        _cardFilling = true;
        StickerTitle.Text = tile.Name;
        bool own = tile.Change?.File != null, added = tile.Change?.Id != null;
        StickerText.Text = TextOf(tile);
        FillMove(tile);
        PlaceBox.Visibility = added ? Visibility.Visible : Visibility.Collapsed;
        if (added)
        {
            var places = Places(tile.Of.Window);
            PlaceBox.ItemsSource = places.Select(p => PlaceName(p)).ToList();
            PlaceBox.SelectedIndex = places.FindIndex(p => p.Layout == tile.Of.Layout);
        }
        StretchBox.Visibility = own ? Visibility.Visible : Visibility.Collapsed;
        StretchBox.IsChecked = tile.Change?.Stretch == true;
        RestoreStickerButton.Visibility = added ? Visibility.Collapsed : Visibility.Visible;
        RestoreStickerButton.IsEnabled = tile.Change != null;
        DeleteStickerButton.Visibility = added ? Visibility.Visible : Visibility.Collapsed;
        ColourRow.Visibility = Visibility.Collapsed;
        _cardFilling = false;
        if (own || !tile.Of.Look.Tint) return;
        bool[] used;
        try { (_, _, _, used) = await StickerPictures.PaintAsync(tile.Of, null, EditMod.Folder, game.Spots[tile.Of.Layout], 256); }
        catch (Exception ex) when (Unreadable(ex)) { return; }
        if (Tile != tile || tile.Change?.File != null) return;
        ColourRow.Children.Clear();
        for (int i = 0; i < 3; i++)
            if (used[i]) ColourRow.Children.Add(ColourButton(tile, i));
        ColourRow.Visibility = ColourRow.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private Button ColourButton(StickerTile tile, int i)
    {
        var now = Rgb((tile.Change?.Colours ?? tile.Of.Look.Colours)[i]);
        var button = new Button { Width = 44, Height = 32, Padding = new Thickness(0), Background = new SolidColorBrush(now) };
        // the button keeps its colour under the pointer
        button.Resources["ButtonBackgroundPointerOver"] = button.Resources["ButtonBackgroundPressed"] = button.Background;
        ToolTipService.SetToolTip(button, "Change this colour");
        AutomationProperties.SetName(button, $"Colour {i + 1}");
        var picker = new ColorPicker { Color = now, IsAlphaEnabled = false, IsMoreButtonVisible = false };
        picker.ColorChanged += (_, a) =>
        {
            ((SolidColorBrush)button.Background).Color = a.NewColor;
            SetColour(tile, i, $"{a.NewColor.R:X2}{a.NewColor.G:X2}{a.NewColor.B:X2}");
        };
        button.Flyout = new Flyout { Content = picker };
        return button;
    }

    private void SetColour(StickerTile tile, int i, string hex)
    {
        var colours = (tile.Change?.Colours ?? tile.Of.Look.Colours).ToArray();
        if (colours[i] == hex) return;
        colours[i] = hex;
        Take(tile, (tile.Change ?? new StickerChange { Part = $"{tile.Of.Part:X8}" }) with { Colours = colours.SequenceEqual(tile.Of.Look.Colours) ? null : colours });
    }

    private CancellationTokenSource? _repaint;

    /// <summary>The sticker of a tile is now this; it is drawn again a moment after the last change.</summary>
    private void Take(StickerTile tile, StickerChange change)
    {
        _stickers!.Set(change);
        tile.Change = change.Nothing ? null : change;
        tile.Raise(nameof(StickerTile.Note));
        tile.Raise(nameof(StickerTile.Name));
        _stickersDirty = true;
        RestoreStickerButton.IsEnabled = tile.Change != null;
        UpdateButtons();
        _repaint?.Cancel();
        var cancel = _repaint = new CancellationTokenSource();
        _ = Later();
        async Task Later()
        {
            try { await Task.Delay(120, cancel.Token); } catch (TaskCanceledException) { return; }
            await DrawTileAsync(tile);
            if (Tile == tile) await PaintGlassAsync();
        }
    }

    private async void StickerPicture_Click(object sender, RoutedEventArgs e)
    {
        if (Tile is { } tile && await Pictures.PickAsync() is { } file) UsePicture(tile, file);
    }

    /// <summary>An own picture on a sticker, the game's or an added one.</summary>
    private void UsePicture(StickerTile tile, string file)
    {
        var was = tile.Change ?? new StickerChange { Part = $"{tile.Of.Part:X8}" };
        Take(tile, Roomed(was with { File = file, Title = Path.GetFileNameWithoutExtension(file), Colours = null }, tile.Of));
        FillStickerCard();
    }

    /// <summary>The change with a texture for its picture.</summary>
    private StickerChange Roomed(StickerChange change, WindowSticker of) => StickerProject.WithRoom(change, _game!.Spots[of.Layout].Aspect);

    private async Task AddStickerAsync(string file)
    {
        if (_game is not { } game || _stickers is not { } own || _vehicle is not { } vehicle || game.ListFor(vehicle.Name, Window, own.More) is not { } list) return;
        // the place most of them have, of those on the car
        var of = Places(Window).OrderByDescending(Fits).ThenByDescending(p => game.Of(vehicle.Name, Window, own.More).Count(s => s.Layout == p.Layout)).First();
        var change = new StickerChange { Id = Guid.NewGuid().ToString("N")[..10], Part = $"{of.Part:X8}", List = $"{list:X8}", File = file, Title = Path.GetFileNameWithoutExtension(file) };
        var roomed = Roomed(change, of);
        own.Set(roomed);
        _stickersDirty = true;
        await FillTilesAsync(roomed.Key);
    }

    private async void Place_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_cardFilling || Tile is not { Change: { Id: not null } change } || PlaceBox.SelectedIndex < 0) return;
        var of = Places(Window)[PlaceBox.SelectedIndex];
        if (of.Part == change.Of) return;
        var roomed = Roomed(change with { Part = $"{of.Part:X8}", At = null, Scale = null }, of);
        _stickers!.Set(roomed);
        _stickersDirty = true;
        await FillTilesAsync(roomed.Key);
    }

    private void Stretch_Click(object sender, RoutedEventArgs e)
    {
        if (!_cardFilling && Tile is { Change: { } change } tile) Take(tile, change with { Stretch = StretchBox.IsChecked == true });
    }

    private void RestoreSticker_Click(object sender, RoutedEventArgs e)
    {
        if (Tile is not { } tile) return;
        Take(tile, new StickerChange { Part = $"{tile.Of.Part:X8}" });
        FillStickerCard();
    }

    private async void DeleteSticker_Click(object sender, RoutedEventArgs e)
    {
        if (Tile is not { Change: { Id: not null } change } || _stickers == null) return;
        _stickers.Stickers.RemoveAll(c => c.Key == change.Key);
        _stickersDirty = true;
        await FillTilesAsync(null);
    }

    private async Task SaveStickersAsync()
    {
        if (!_stickersDirty || _stickers == null || _game == null || _vehicle == null) return;
        await _stickers.SaveAsync(EditMod.Folder, _game, _vehicle.Name);
        _stickersDirty = false;
        // the pictures are the mod's copies now
        foreach (var tile in StickerList.ItemsSource as List<StickerTile> ?? new())
            if (tile.Change is { } c) tile.Change = _stickers.Stickers.FirstOrDefault(x => x.Key == c.Key);
    }

#if DEBUG
    private async Task<string> TestStickersAsync(string[] a)
    {
        async Task<string> Now()
        {
            await Task.Delay(700);
            return $"{_vehicle?.Name} {Window}: {StickerList.Items.Count} stickers, {Tile?.Name} ({Tile?.Note}; {StickerText.Text}), {(ColourRow.Visibility == Visibility.Visible ? ColourRow.Children.Count : 0)} colours, "
                + $"{_onGlass.Count} on glass of panes {string.Join(",", _panes.Keys)}; {_stickers?.Stickers.Count} in {EditMod.Name}, unsaved {_stickersDirty}";
        }
        switch (a[2])
        {
            case "window": WindowBar.SelectedItem = WindowBar.Items.First(i => (string)i.Tag == a[3]); await Task.Delay(2500); return await Now();
            case "select": StickerList.SelectedIndex = int.Parse(a[3]); return await Now();
            case "name": StickerList.SelectedItem = ((List<StickerTile>)StickerList.ItemsSource).First(t => t.Name == a[3]); StickerList.ScrollIntoView(Tile); return await Now();
            case "colour": SetColour(Tile!, int.Parse(a[3]), a[4]); FillStickerCard(); return await Now();
            case "picture": UsePicture(Tile!, a[3]); return await Now();
            case "add": await AddStickerAsync(a[3]); return await Now();
            case "place": PlaceBox.SelectedIndex = int.Parse(a[3]); await Task.Delay(1500); return $"{string.Join(" | ", (List<string>)PlaceBox.ItemsSource)}; {await Now()}";
            case "move":
                (StickerXSlider.Value, StickerYSlider.Value, StickerSizeSlider.Value) = (double.Parse(a[3]), double.Parse(a[4]), double.Parse(a[5]));
                return await Now();
            case "glass": return $"{GlassOf(Tile!.Of)}; sliders {MoveRow.Visibility} {StickerXSlider.Value} {StickerYSlider.Value} {StickerSizeSlider.Value}; at {string.Join(",", Tile.Change?.At ?? new float[0])} x {Tile.Change?.Scale}";
            case "stretch": StretchBox.IsChecked = StretchBox.IsChecked != true; Stretch_Click(this, null!); return await Now();
            case "restore": RestoreSticker_Click(this, null!); return await Now();
            case "delete": DeleteSticker_Click(this, null!); return await Now();
            case "save": await SaveAsync(); return await Now();
            case "offer": await OfferAsync(a[3], a.Length < 5 || a[4] != "off"); return $"offered {string.Join(",", _stickers?.Offered ?? new())}, menu {string.Join(",", OfferMenu.Items.OfType<ToggleMenuFlyoutItem>().Select(i => $"{i.Tag}{(i.IsChecked ? "+" : "")}"))}; {await Now()}";
            case "state": return await Now();
        }
        return "?";
    }
#endif
}
