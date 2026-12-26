using System.Globalization;
using System.Numerics;
using System.Text.Json;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;

namespace GTA6TechStudio.Views;

/// <summary>A place the Go to box found an object at.</summary>
public sealed record MapPlaceRow(string Name, Vector3 At, string Text, string Away);

/// <summary>The Map Editor's two search boxes: where to go, with the objects of the map by name, and what to add, with a picture of each model.</summary>
public sealed partial class MapPage
{
    // ---------- where to go ----------

    /// <summary>What the backend's `places` tells: how many objects there are, their models, and the nearest places.</summary>
    /// <param name="Grouped">models that match and that the map only has in groups, whose places aren't known</param>
    private sealed record PlacesFound(int Count, PlacedModel[] Models, PlaceFound[] Places, int Grouped);
    private sealed record PlacedModel(string Name, int Count);
    private sealed record PlaceFound(string Name, float[] Position);

    /// <summary>A line under the Go to box: an interior, or a model of the map.</summary>
    private sealed record GoRow(string Name, WorldPlace? Interior, int Count)
    {
        public override string ToString() => Interior != null ? $"{Name} · interior" : string.Create(CultureInfo.InvariantCulture, $"{Name} · {Count:N0} placed");
    }

    private int _goAsk;
    /// <summary>The place gone to, marked in the view while its list is open (Y up).</summary>
    private Vector3? _mark;

    private async Task<PlacesFound> PlacesAsync(string words, bool exact)
    {
        var from = FlyCamera.ToGame(_camera.Position);
        return JsonSerializer.Deserialize<PlacesFound>(await _client!.AskAsync("places", new { words, exact, from = new[] { from.X, from.Y, from.Z } }), Web)!;
    }

    private async void GoBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput || _info is not { } info) return;
        int ask = ++_goAsk;
        ShowFound(null, null);
        var text = sender.Text.Trim();
        if (Numbers(text) != null || text.Length < 2)
        {
            sender.ItemsSource = null;
            return;
        }
        var rows = info.Interiors.Where(i => i.Name.Contains(text, StringComparison.OrdinalIgnoreCase)).DistinctBy(i => i.Name).Take(20).Select(i => new GoRow(i.Name, i, 1)).ToList();
        sender.ItemsSource = rows;
        // the map's objects once the typing rests
        await Task.Delay(250);
        if (ask != _goAsk || _client == null) return;
        await Try(ModelsToo());
        async Task ModelsToo()
        {
            var found = await PlacesAsync(text, false);
            if (ask == _goAsk) sender.ItemsSource = rows.Concat(found.Models.Select(m => new GoRow(m.Name, null, m.Count))).ToList();
        }
    }

    private async void GoBox_QuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var row = args.ChosenSuggestion as GoRow;
        var text = args.QueryText.Trim();
        if (row == null && Numbers(text) is { } n)
        {
            GoFlyout.Hide();
            GoTo(n[0], n[1], n.Length > 2 ? n[2] : null);
        }
        else if ((row != null ? row.Interior : _info?.Interiors.FirstOrDefault(i => i.Name.Equals(text, StringComparison.OrdinalIgnoreCase))) is { } place)
        {
            GoFlyout.Hide();
            GoTo(place.Position[0], place.Position[1], place.Position[2] + 1.5f);
        }
        else if (row != null || text.Length >= 2) await Try(FindPlacesAsync(row?.Name ?? text, row != null));
    }

    /// <summary>Lists where the objects of a name are.</summary>
    private async Task FindPlacesAsync(string words, bool exact)
    {
        if (_client is not { } client) return;
        int ask = ++_goAsk;
        var eye = FlyCamera.ToGame(_camera.Position);
        var found = await PlacesAsync(words, exact);
        if (ask != _goAsk || _client != client) return;
        GoBox.IsSuggestionListOpen = false;
        bool one = found.Models.Length == 1;
        var rows = found.Places.Select(p =>
        {
            var at = new Vector3(p.Position[0], p.Position[1], p.Position[2]);
            float away = Vector3.Distance(at, eye);
            return new MapPlaceRow(p.Name, at, one ? string.Create(CultureInfo.InvariantCulture, $"{at.X:0}, {at.Y:0}, {at.Z:0}") : p.Name,
                away < 1000 ? string.Create(CultureInfo.InvariantCulture, $"{away:0} m") : string.Create(CultureInfo.InvariantCulture, $"{away / 1000:0.0} km"));
        }).ToList();
        ShowFound(found.Count == 0 ? (found.Grouped > 0 ? $"The map has {words} only in groups, which can't be listed." : $"The map has no object named {words}.")
            : string.Create(CultureInfo.InvariantCulture, $"{(one ? found.Models[0].Name + ": " : "")}{found.Count:N0} placed, {(found.Count > rows.Count ? $"the nearest {rows.Count}" : "nearest first")}{(found.Grouped > 0 ? "; trees and others in groups aren't listed" : "")}"), rows);
    }

    private void ShowFound(string? title, List<MapPlaceRow>? rows)
    {
        FoundPanel.Visibility = title == null ? Visibility.Collapsed : Visibility.Visible;
        PlaceList.Visibility = title == null ? Visibility.Visible : Visibility.Collapsed;
        FoundTitle.Text = title ?? "";
        FoundList.ItemsSource = rows;
        (_mark, _redraw) = (null, true);
    }

    private async void FoundList_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is MapPlaceRow row) await Try(GoToObjectAsync(row));
    }

    /// <summary>Goes to a place found, as near as the object's size asks for. The list stays open for the next.</summary>
    private async Task GoToObjectAsync(MapPlaceRow row)
    {
        if (_scene is not { } scene || _client is not { } client) return;
        var key = JsonSerializer.Deserialize<ModelKey>(await client.AskAsync("model-key", new { name = row.Name }), Web)!;
        var model = await scene.ModelAsync(key.Key);
        if (_scene != scene) return;
        var at = FlyCamera.FromGame(row.At);
        _camera.Pitch = -0.35f;
        _camera.LookAt(at + new Vector3(0, model.Centre.Y, 0), Math.Clamp(model.Radius * 2.5f, 3, 400));
        (_mark, _redraw) = (at, true);
        ShowPlace();
    }

    private void PaintMark()
    {
        if (_mark is not { } at) return;
        float r = Vector3.Distance(at, _camera.Position) * 0.05f;
        foreach (var axis in new[] { Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ }) _paint.Line(at - axis * r, at + axis * r, PickedColour, 2);
    }

    private void GoFlyout_Closed(object sender, object e) => (_mark, _redraw) = (null, true);

    // ---------- what to add ----------

    private static readonly string[] StandIns = { "_lod", "_slod", "_slod1", "_slod2", "_slod3", "_slod4", "_batchlod", "_imposter", "_l1", "_l2", "_l3" };

    /// <summary>The map's models that can be added (no stand-ins), for the map they were read of.</summary>
    private (WorldInfo Info, string[] Names)? _addable;
    private int _addAsk;
    private ModelPictures? _pictures;
    /// <summary>What each tile that shows waits for: cancelled when it scrolls away.</summary>
    private readonly Dictionary<object, CancellationTokenSource> _tiles = new();

    private async void AddBox_TextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        await SearchModelsAsync(sender.Text);
    }

    private async Task SearchModelsAsync(string text)
    {
        if (_info is not { } info) return;
        var words = text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var ask = ++_addAsk;
        if (words.Length == 0 || words[0].Length < 2) { ShowModels(null); return; }
        // the map has some 318,000 models: they are looked through off the UI thread, and only the last key's answer shows
        var known = _addable is { } a && a.Info == info ? a.Names : null;
        var (names, found) = await Task.Run(() =>
        {
            var names = known ?? info.Models.Where(n => !StandIns.Any(x => n.EndsWith(x, StringComparison.OrdinalIgnoreCase))).ToArray();
            return (names, names.Where(n => words.All(w => n.Contains(w, StringComparison.OrdinalIgnoreCase)))
                .OrderBy(n => n.StartsWith(words[0], StringComparison.OrdinalIgnoreCase) ? 0 : 1).ThenBy(n => n.Length).ThenBy(n => n, StringComparer.Ordinal).Take(400).ToList());
        });
        if (_info != info) return;
        _addable = (info, names);
        if (ask == _addAsk) ShowModels(found);
    }

    private void ShowModels(List<string>? names)
    {
        // the tiles of the last search are taken for other models without a word when the list is another
        foreach (var t in _tiles.Values) t.Cancel();
        _tiles.Clear();
        AddList.ItemsSource = names;
        AddList.Visibility = names is { Count: > 0 } ? Visibility.Visible : Visibility.Collapsed;
    }

    private void AddList_ContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        var tile = args.ItemContainer;
        if (_tiles.Remove(tile, out var was)) was.Cancel();
        if (tile.ContentTemplateRoot is not Grid grid) return;
        var image = (Image)((Border)grid.Children[0]).Child;
        image.Source = null;
        if (args.InRecycleQueue || args.Item is not string name || _client is not { } client || _renderer is not { } renderer) return;
        ((TextBlock)grid.Children[1]).Text = name;
        ToolTipService.SetToolTip(tile, name);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(tile, name);
        _pictures ??= new ModelPictures(client, renderer);
        var until = _tiles[tile] = new CancellationTokenSource();
        _ = ShowPictureAsync(_pictures.FileAsync(name, until.Token), image, until.Token);
        args.Handled = true;
    }

    private static async Task ShowPictureAsync(Task<string?> asked, Image image, CancellationToken until)
    {
        try
        {
            if (await asked is { } file && !until.IsCancellationRequested) image.Source = new BitmapImage(new Uri(file));
        }
        catch (OperationCanceledException) { }
    }

    private async void AddBox_QuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var name = args.QueryText.Trim();
        if (_info?.Models.Contains(name) == true) await AddFoundAsync(name);
    }

    private async void AddList_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is string name) await AddFoundAsync(name);
    }

    private async Task AddFoundAsync(string name)
    {
        AddFlyout.Hide();
        Say($"Adding {name}…");
        await Try(AddAsync(name));
    }

    /// <summary>The map is closed: nothing of it is asked for any more.</summary>
    private void CloseFinds()
    {
        _goAsk++;
        _addAsk++;
        _pictures?.Dispose();
        _pictures = null;
        ShowModels(null);
        ShowFound(null, null);
    }

    // ---------- what there is to say about an own model ----------

    private int _notesAsk;

    /// <summary>What of an own model doesn't come into the game as it is, and what to size it by when it looks made in another unit.</summary>
    private async void ShowOwnNotes(MapEdit? edit, WorldModel? model)
    {
        int ask = ++_notesAsk;
        if (edit is not { Own: { } file, Deleted: false } || model is not { IsNothing: false })
        {
            LossBar.IsOpen = UnitBar.IsOpen = false;
            SolidPick.Visibility = Visibility.Collapsed;
            return;
        }
        ShowSolid(file);
        var (lo, hi) = model.Box;
        var size = (hi - lo) * new Vector3(new Vector3(edit.Now.M11, edit.Now.M12, edit.Now.M13).Length(), new Vector3(edit.Now.M21, edit.Now.M22, edit.Now.M23).Length(), new Vector3(edit.Now.M31, edit.Now.M32, edit.Now.M33).Length());
        var unit = OwnModels.Unit(size);
        if (unit is { } u)
        {
            UnitBar.Message = string.Create(CultureInfo.InvariantCulture, $"It is {MathF.Max(size.X, MathF.Max(size.Y, size.Z)):0} m large: was it made in {u.Unit}?");
            UnitButton.Content = string.Create(CultureInfo.InvariantCulture, $"Scale to {u.By * 100:0.#} %");
            UnitButton.Tag = u.By;
        }
        UnitBar.IsOpen = unit != null;
        try
        {
            var loss = await OwnModels.LossAsync(EditMod.Folder, file);
            if (ask != _notesAsk) return;
            LossBar.Message = loss ?? "";
            LossBar.IsOpen = loss != null;
        }
        catch (Exception ex) when (ex is ToolException or IOException) { App.Log($"map: own model {file}: {ex.Message}"); }
    }

    /// <summary>What the own model is solid as; one in a prop's place is always a box.</summary>
    private void ShowSolid(string file)
    {
        SolidPick.Visibility = OwnModels.AddOns ? Visibility.Visible : Visibility.Collapsed;
        if (SolidPick.Items.Count == 0)
            foreach (var s in OwnModels.Solids) SolidPick.Items.Add(s.Name);
        var glb = Path.Combine(EditMod.Folder, file);
        SolidPick.Tag = null;
        SolidPick.SelectedIndex = Array.FindIndex(OwnModels.Solids, s => s.Id == OwnModels.SolidOf(glb));
        SolidPick.Tag = glb;
    }

    private void SolidPick_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (SolidPick.Tag is not string glb || SolidPick.SelectedIndex < 0) return;
        try
        {
            OwnModels.SetSolid(glb, OwnModels.Solids[SolidPick.SelectedIndex].Id);
            LookForStale();
            Say("Save puts it into the mod.");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { Say(ex.Message); }
    }

    private void Unit_Click(object sender, RoutedEventArgs e)
    {
        if (!_editable || _selected is not { } s || _selectedModel is not { } m || UnitButton.Tag is not float by) return;
        // its foot stays where it is
        var (lo, hi) = m.Box;
        var foot = new Vector3((lo.X + hi.X) / 2, lo.Y, (lo.Z + hi.Z) / 2);
        var now = Matrix4x4.CreateScale(by) * s.Now;
        now.Translation += Vector3.Transform(foot, s.Now) - Vector3.Transform(foot, now);
        Change(s with { Now = now });
        Closer_Click(sender, e);
    }

#if DEBUG
    /// <summary>find | text: what the Go to box suggests; find | list | words [| exact]; find | go | n: to the n-th place of the list; find | state; find | hide.</summary>
    private async Task<string> TestFindAsync(string[] a)
    {
        switch (a[2])
        {
            case "list":
                GoFlyout.ShowAt(GoButton);
                await FindPlacesAsync(a[3], a.Length > 4 && a[4] == "exact");
                await Task.Delay(500);
                return $"{FoundTitle.Text}; {string.Join(" / ", FoundList.Items.Take(4).Cast<MapPlaceRow>().Select(r => $"{r.Text} {r.Away}"))}";
            case "go":
            {
                var row = (MapPlaceRow)FoundList.Items[int.Parse(a[3])];
                await GoToObjectAsync(row);
                return $"{row.Name} at {row.At}, camera at {FlyCamera.ToGame(_camera.Position)}, list open {GoFlyout.IsOpen}";
            }
            case "hide": GoFlyout.Hide(); return "ok";
            // the list under the box is a window of its own, which a picture of the app's doesn't show
            case "state":
                return $"suggestions open {GoBox.IsSuggestionListOpen}: {string.Join(" / ", (GoBox.ItemsSource as IEnumerable<GoRow>)?.Take(5) ?? [])}; popups {string.Join(", ", Microsoft.UI.Xaml.Media.VisualTreeHelper.GetOpenPopupsForXamlRoot(XamlRoot).Select(p => $"{p.Child?.ActualSize}"))}";
            default:
                return string.Join(" / ", (await PlacesAsync(a[2], false)).Models.Take(6).Select(m => new GoRow(m.Name, null, m.Count)));
        }
    }

    /// <summary>models | words [| seconds]: searches in Add object and waits for the pictures of the tiles that show; models | scroll | n; models | hide.</summary>
    private async Task<string> TestModelsAsync(string[] a)
    {
        if (a[2] == "hide") { AddFlyout.Hide(); return "ok"; }
        var clock = System.Diagnostics.Stopwatch.StartNew();
        int before = _pictures?.Made ?? 0;
        if (a[2] == "scroll") AddList.ScrollIntoView(AddList.Items[int.Parse(a[3])], ScrollIntoViewAlignment.Leading);
        else
        {
            AddFlyout.ShowAt(AddButton);
            await SearchModelsAsync(a[2]);
        }
        long listed = clock.ElapsedMilliseconds;
        int seconds = a.Length > 3 && a[2] != "scroll" ? int.Parse(a[3]) : 30;
        List<Image> Shown() => AddList.ItemsPanelRoot is not Panel p ? new() : p.Children.OfType<GridViewItem>().Where(_tiles.ContainsKey).Select(t => (Image)((Border)((Grid)t.ContentTemplateRoot).Children[0]).Child).ToList();
        long worst = 0, last = clock.ElapsedMilliseconds;
        while (clock.Elapsed.TotalSeconds < seconds)
        {
            await Task.Delay(10);
            worst = Math.Max(worst, clock.ElapsedMilliseconds - last);
            last = clock.ElapsedMilliseconds;
            if (last > listed + 400 && Shown() is { Count: > 0 } s && s.All(i => i.Source != null)) break;
        }
        var all = Shown();
        return $"{AddList.Items.Count} found in {listed} ms; {all.Count(i => i.Source != null)} of {all.Count} tiles have pictures after {clock.ElapsedMilliseconds} ms, {(_pictures?.Made ?? 0) - before} drawn; the page was busy {worst} ms at most";
    }
#endif
}
