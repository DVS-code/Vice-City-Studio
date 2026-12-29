using System.Numerics;
using System.Text.Json;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Xaml;

namespace GTA6TechStudio.Views;

/// <summary>The Map Editor's side of the asset editor: opens it for what is picked, and puts what it made into the map.</summary>
public sealed partial class MapPage
{

    /// <summary>More than so many aren't replaced at once: each is two entries in a map file.</summary>
    private const int MostCopies = 2000;

    private async void Asset_Click(object sender, RoutedEventArgs e)
    {
        AssetButton.IsEnabled = false;
        await Try(OpenAssetAsync());
        AssetButton.IsEnabled = _selected is not null && _selectedModel is { IsNothing: false };
    }

    private async Task OpenAssetAsync()
    {
        if (_selected is not { } edit || _selectedModel is not { IsNothing: false } model || _client is not { } client) throw new ToolException("Nothing is selected.");
        int copies = 1;
        if (edit is { Placed: not null, Own: null }) copies = _scene!.InteriorsShown.FirstOrDefault(of => IsOf(edit, of))?.Things.Count(t => t.Archetype == edit.Archetype && !t.Hidden) ?? 1;
        else if (edit.Own != null) copies = _edits.Changed.Count(e => !e.Deleted && e.Own == edit.Own);
        else if (_editable && (await PlacesAsync(edit.Name, true)) is { Grouped: 0, Count: <= MostCopies } found) copies = found.Count;
        if (_client != client) return;
        _down.Clear();
        try { await Asset.OpenAsync(client, model.Name.Length == 0 ? edit.Name : model.Name, model.Key, edit.Own != null ? Path.Combine(EditMod.Folder, edit.Own) : null, copies); }
        catch { Asset.Close(); throw; }
        // a stand-in of the distance, or one whose file isn't known, has no place of its own to be put at
        Asset.CanUse = _editable;
    }

    /// <summary>Puts a .glb of the asset editor where the picked object is, or in the place of every copy of it: a model of the mod's own.</summary>
    private async Task UseAssetAsync(string glb, bool all)
    {
        if (_scene is not { } scene || _selected is not { Deleted: false } old || !_editable) throw new ToolException("Pick the object in the map again.");
        var stem = OwnModels.StemFor(old.Name, old.Own != null, EditMod.Folder);
        var named = Path.Combine(Path.GetDirectoryName(glb)!, stem + ".glb");
        File.Copy(glb, named, true);
        var name = OwnModels.NameFor(named, _edits.All);
        var kept = OwnModels.Keep(named, EditMod.Folder, name);
        var path = Path.Combine(EditMod.Folder, kept);
        // as solid as before; the game's own is what it looks like, and one box for a small thing: each box more is another object
        OwnModels.SetSolid(path, old.Own != null ? OwnModels.SolidOf(Path.Combine(EditMod.Folder, old.Own)) : _selectedModel is { Radius: < 1.2f } ? "box" : "boxes");
        var key = OwnModels.Key(name);
        scene.Own(key, name, path);
        var model = await scene.ModelAsync(key);
        if (_scene != scene) return;
        if (model.IsNothing) throw new ToolException("This model has nothing to draw.");

        MapEdit New(Matrix4x4 now, Into into) => new()
        {
            Name = name, Model = key, Archetype = Vehicles.Joaat(name), Now = now, Far = OwnModels.Far, Own = kept, Placed = into.Placed, Targets = new() { into.Target(Vehicles.Joaat(name), now) }
        };

        var put = new List<MapEdit>();
        var gone = new HashSet<Guid>();
        MapEdit mine;
        if (old.Own != null)
        {
            // models of the mod's own: the same objects with the new model
            foreach (var e in all ? _edits.Changed.Where(e => !e.Deleted && e.Own == old.Own).ToList() : new List<MapEdit> { old }) put.Add(New(e.Now, Into.Of(e)) with { Id = e.Id });
            mine = put.First(e => e.Id == old.Id);
        }
        else
        {
            mine = New(old.IsInstance ? Straight(old.Now) : old.Now, old.IsNew || !old.IsInstance ? Into.Of(old) : new Into(await FileNearAsync(old.Now.Translation)));
            put.Add(mine);
            if (old.IsNew) gone.Add(old.Id);
            else put.Add(old with { Deleted = true });
            if (all) await OthersAsync();
        }
        if (_scene != scene) return;
        _edits.Put(put, gone);
        Select(mine, model);
        int n = put.Count(e => e.Own != null);
        Say(n == 1 ? $"{name} took its place. Save puts it into the mod." : $"{name} took the place of {n} objects. Save puts them into the mod.");

        async Task OthersAsync()
        {
            // those added in this mod
            foreach (var e in _edits.Changed.Where(e => e.IsNew && e.Id != old.Id && e.Model == old.Model).ToList())
            {
                put.Add(New(e.Now, Into.Of(e)));
                gone.Add(e.Id);
            }
            if (old.Placed != null)
            {
                // of an interior: those in it
                var of = _scene!.InteriorsShown.First(of => IsOf(old, of));
                foreach (var t in of.Things.Where(t => t.Archetype == old.Archetype && !t.Hidden && !(old.Stock is { } s && MapEdits.Near(s, t.Place))))
                {
                    var known = _edits.All.FirstOrDefault(e => IsOf(e, of) && e.Stock is { } s && e.Archetype == t.Archetype && MapEdits.Near(s, t.Place));
                    if (known is { Deleted: true } || put.Any(e => e.Stock is { } s && e.Archetype == t.Archetype && MapEdits.Near(s, t.Place))) continue;
                    var gives = known ?? DraftOf(of, t);
                    put.Add(gives with { Deleted = true });
                    put.Add(New(gives.Now, Into.Of(gives)));
                }
                return;
            }
            Asset.Told("Finding its copies…");
            var found = JsonSerializer.Deserialize<List<Found>>(await _client!.AskAsync("copies", new { name = old.Name }), Web)!;
            foreach (var same in found.GroupBy(f => Rounded(f.Place)))
            {
                var f = same.OrderBy(x => x.Kind == "entity" ? 0 : 1).First();
                // the picked one, and those the mod deleted already
                if (MapEdits.Near(f.Place, MapEdits.GameMatrix(old.Stock ?? old.Now))) continue;
                var known = _edits.All.FirstOrDefault(e => e.Stock is { } s && e.Archetype == old.Archetype && MapEdits.Near(f.Place, MapEdits.GameMatrix(s)));
                if (known is { Deleted: true }) continue;
                var stock = MapEdits.ViewMatrix(f.Place);
                var gives = known ?? new MapEdit
                {
                    Name = old.Name, Model = old.Model, Archetype = old.Archetype, Stock = stock, Now = stock, Targets = same.Select(x => x.Target).Concat(same.SelectMany(x => x.Far ?? Array.Empty<MapTarget>())).DistinctBy(t => (t.File, t.Kind, t.Archetype)).ToList(),
                    Times = same.Count(), Switched = same.All(x => x.Switched)
                };
                put.Add(gives with { Deleted = true });
                bool entity = f.Kind == "entity";
                put.Add(New(entity ? gives.Now : Straight(gives.Now), new Into(entity ? f.File : await FileNearAsync(stock.Translation))));
            }
        }

        static (int, int, int, int, int, int) Rounded(Matrix4x4 m) =>
            ((int)MathF.Round(m.M41 * 50), (int)MathF.Round(m.M42 * 50), (int)MathF.Round(m.M43 * 50), (int)MathF.Round(m.M11 * 20), (int)MathF.Round(m.M12 * 20), (int)MathF.Round(m.M33 * 20));
    }
}
