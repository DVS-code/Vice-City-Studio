using System.Globalization;
using System.Numerics;
using System.Text.Json;
using GTA6TechStudio.Services;
using GTA6TechStudio.Services.World;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace GTA6TechStudio.Views;

/// <summary>The Map Editor inside a building: which interior and room the camera is in, clearing it, and what its things are written into.</summary>
public sealed partial class MapPage
{
    private WorldInterior? _interior;
    private int _room = -1;

    /// <summary>Where something new goes: a map file, or an interior's definition.</summary>
    private readonly record struct Into(string File, uint? Interior = null, Matrix4x4? Placed = null)
    {
        public MapTarget Target(uint archetype, Matrix4x4 now)
        {
            var g = FlyCamera.ToGame(now.Translation);
            return new(File, "entity", archetype, new[] { g.X, g.Y, g.Z }, Interior);
        }

        /// <summary>Where an edit is written, for another at its place.</summary>
        public static Into Of(MapEdit e) => new(e.Targets[0].File, e.Targets[0].Interior, e.Placed);
    }

    private async Task<Into> IntoAsync(Vector3 at) =>
        _scene?.InteriorAt(at) is { File: { } file } of ? new Into(file, of.Archetype, of.Placed) : new Into(await FileNearAsync(at));

    /// <summary>The change something of an interior would be.</summary>
    private static MapEdit DraftOf(WorldInterior of, WorldInterior.Thing t) => new()
    {
        Name = t.Name, Model = t.Key ?? 0, Archetype = t.Archetype, Stock = t.Place, Now = t.Place, Placed = of.Placed,
        // the same thing in other groups changes with it, and what stands for it from far away: the game shows that inside too once the thing is gone
        Targets = of.File == null ? new() : of.Same(t).Select(s => new MapTarget(of.File, "entity", s.Archetype, s.Position, of.Archetype, s.Set))
            .Concat((t.Also ?? Array.Empty<WorldInterior.Beside>()).Select(b => new MapTarget(b.File, b.Kind, b.Archetype, b.Position, Copy: b.Placed))).ToList()
    };

    /// <summary>Goes into an interior, by its name.</summary>
    private async Task GoInsideAsync(WorldPlace place)
    {
        if (_scene is not { } scene || _info is not { } info) return;
        InteriorsBox.IsChecked = scene.Interiors = true;
        var of = await scene.InteriorAsync(Array.IndexOf(info.Interiors, place));
        if (_scene != scene || of == null) return;
        var (eye, middle) = of.View();
        _camera.Position = eye;
        var way = Vector3.Normalize(middle - eye);
        (_camera.Yaw, _camera.Pitch) = (MathF.Atan2(way.X, -way.Z), MathF.Asin(way.Y));
        _redraw = true;
        ShowPlace();
        Surface.Focus(FocusState.Programmatic);
        // where its walls are is known once its models are there: then the best place to stand in it is looked for
        var from = _camera.Position;
        // (up to 20 s, for a PC that is busy with a game)
        for (int i = 0, still = 0; i < 130 && _scene == scene && _camera.Position == from; i++)
        {
            await Task.Delay(150);
            still = scene.Waiting == 0 ? still + 1 : 0;
            if (i > 3 && (still > 3 || scene.IsWhole(of))) break;
        }
        if (_scene != scene || _camera.Position != from) return;
        var shown = scene.Shown.Where(d => Vector3.Distance(Vector3.Transform(d.Model.Centre, d.Place), middle) - d.Model.Radius * 1.5f < 20).ToList();
        if (await Task.Run(() => Stand(shown, of, middle)) is not { } best || _scene != scene || _camera.Position != from) return;
        (_camera.Position, _camera.Yaw, _camera.Pitch) = (best.Eye, best.Yaw, -0.08f);
        _redraw = true;
        ShowPlace();
    }

    /// <summary>The place in a room, on its floor and clear of everything, from which one sees most of it.</summary>
    private static (Vector3 Eye, float Yaw)? Stand(List<Drawn> shown, WorldInterior of, Vector3 middle)
    {
        const float eyes = 1.65f, far = 14;
        const int ways = 12;
        var triangles = new List<(Vector3 A, Vector3 E1, Vector3 E2)>();
        foreach (var d in shown) d.Model.Within(d.Place, middle - new Vector3(far, 3.5f, far), middle + new Vector3(far, 1.8f, far), triangles);
        float Free(Vector3 from, Vector3 way, float reach)
        {
            foreach (var (a, e1, e2) in triangles)
            {
                var h = Vector3.Cross(way, e2);
                float det = Vector3.Dot(e1, h);
                if (MathF.Abs(det) < 1e-9f) continue;
                var s = from - a;
                float u = Vector3.Dot(s, h) / det;
                if (u < 0 || u > 1) continue;
                var q = Vector3.Cross(s, e1);
                float v = Vector3.Dot(way, q) / det, t = Vector3.Dot(e2, q) / det;
                if (v >= 0 && u + v <= 1 && t > 1e-3f && t < reach) reach = t;
            }
            return reach;
        }
        int room = of.RoomAt(middle);
        var found = new System.Collections.Concurrent.ConcurrentBag<(float See, Vector3 Eye, float Yaw)>();
        Parallel.For(0, 49, i =>
        {
            int x = i % 7 - 3, z = i / 7 - 3;
            var at = middle + new Vector3(x * 2.2f, 0.6f, z * 2.2f);
            float floor = Free(at, -Vector3.UnitY, 3.5f);
            if (floor >= 3.5f || room >= 0 && of.RoomAt(at) != room) return;
            at.Y += eyes - floor;
            var clear = new float[ways];
            for (int k = 0; k < ways; k++) clear[k] = Free(at, new Vector3(MathF.Sin(k * MathF.Tau / ways), -0.05f, -MathF.Cos(k * MathF.Tau / ways)), far);
            if (clear.Min() < 0.7f) return;
            for (int k = 0; k < ways; k++)
            {
                // the width of the view: this way and the ones beside it; and the nearest of them counts most
                float a = clear[(k + ways - 1) % ways], b = clear[k], c = clear[(k + 1) % ways], see = a + b + c + 2 * MathF.Min(a, MathF.Min(b, c));
                found.Add((see, at, k * MathF.Tau / ways));
            }
        });
        return found.IsEmpty ? null : found.MaxBy(f => f.See) is var most ? (most.Eye, most.Yaw) : null;
    }

    private int InteriorCopies(MapEdit e) => _scene?.InteriorsShown.FirstOrDefault(of => IsOf(e, of))?.Copies ?? 1;

    private static bool IsOf(MapEdit e, WorldInterior of) => e.Placed != null && e.Targets.FirstOrDefault()?.Interior == of.Archetype;

    /// <summary>The card of the interior the camera is in.</summary>
    private void ShowInterior(bool anew = false)
    {
        var of = _scene?.InteriorAt(_camera.Position);
        int room = of?.RoomAt(_camera.Position) ?? -1;
        if (!anew && of == _interior && room == _room) return;
        if (of != _interior)
        {
            GroupList.Children.Clear();
            for (int i = 0; of != null && i < of.Sets.Length; i++)
            {
                if (of.Sets[i].Things == 0) continue;
                int set = i;
                var box = new CheckBox { Content = $"Group {i + 1} ({of.Sets[i].Things} things)", IsChecked = of.Shown.Contains(i) };
                box.Click += (_, _) =>
                {
                    if (box.IsChecked == true) of.Shown.Add(set); else of.Shown.Remove(set);
                    _scene?.Regroup(of);
                };
                GroupList.Children.Add(box);
            }
            GroupsButton.Visibility = GroupList.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        }
        (_interior, _room) = (of, room);
        InteriorCard.Visibility = of == null ? Visibility.Collapsed : Visibility.Visible;
        if (of == null) return;
        // most have no name in the game's files, only the hash of one
        InteriorName.Text = of.Name.Length == 8 && uint.TryParse(of.Name, NumberStyles.HexNumber, null, out _) ? $"Interior {of.Name}" : of.Name;
        InteriorDetail.Text = string.Create(CultureInfo.CurrentCulture, $"{of.Things.Count(t => t.Set == null):N0} things in {of.Rooms.Length} rooms")
            + (of.Copies > 1 ? $"\nThe game uses it {of.Copies} times: all change together." : "") + (of.File == null ? "\nIts file isn't known, so it can't be edited." : "");
        ClearRoomButton.IsEnabled = of.File != null && room >= 0;
        ClearAllButton.IsEnabled = of.File != null;
        InteriorResetButton.IsEnabled = _edits.Changed.Any(e => IsOf(e, of));
        LeftoverButton.IsEnabled = _edits.Changed.Any(e => IsOf(e, of) && e.Stock != null);
    }

    private void ClearRoom_Click(object sender, RoutedEventArgs e) => ClearInterior(_room);
    private void ClearAll_Click(object sender, RoutedEventArgs e) => ClearInterior(null);

    /// <summary>Takes out what stands in a room, or in all of them: everything but the building itself.</summary>
    private void ClearInterior(int? room)
    {
        if (_interior is not { File: not null } of || room < 0) return;
        var known = _edits.All.Where(e => IsOf(e, of) && !e.IsNew).ToList();
        var put = new List<MapEdit>();
        foreach (var t in of.Things)
        {
            // groups too, shown here or not: the game shows some of them on its own
            if (t.Key == null || t.Hidden || Building.Is(t.Name)) continue;
            if (room is { } r && (t.Room ?? of.RoomAt(t.Place.Translation)) != r) continue;
            // two at one spot are one change, in one group or in several: both go
            if (put.Any(e => e.Archetype == t.Archetype && MapEdits.Near(e.Stock!.Value, t.Place))) continue;
            var whole = DraftOf(of, t);
            var was = known.FirstOrDefault(e => e.Archetype == t.Archetype && MapEdits.Near(e.Stock!.Value, t.Place));
            // a project of 0.7.4 has only the one group
            var missing = was == null ? new() : whole.Targets.Where(w => w.Interior != null && !was.Targets.Any(x => x.Interior == w.Interior && x.Set == w.Set)).ToList();
            if (was is { Deleted: true } && missing.Count == 0) continue;
            put.Add(was == null ? whole with { Deleted = true } : was with { Deleted = true, Targets = was.Targets.Concat(missing).ToList() });
        }
        if (put.Count == 0) { Say("There is no furniture here."); return; }
        Select(null, null);
        _edits.Put(put, new HashSet<Guid>());
        Say($"Took out {put.Count} things. Clear their collision too, or it still blocks the way.");
    }

    private static string LeftoverOf(WorldInterior of) => $"Furniture of {of.Name}";

    private void Leftover_Click(object sender, RoutedEventArgs e) => _ = Try(ClearLeftoverAsync());

    /// <summary>Takes out the collision of what isn't where it was any more: the building has it in a file of its own.</summary>
    private async Task ClearLeftoverAsync()
    {
        if (_interior is not { } of || _scene is not { } scene || _client is not { } client) return;
        var gone = _edits.Changed.Where(e => IsOf(e, of) && e.Stock != null).ToList();
        if (gone.Count == 0) return;
        static object Thing(ulong key, Matrix4x4 at) => new { key, matrix = LayerEdits.Rows(at) };
        var stays = of.Things.Where(t => t is { Key: not null, Hidden: false } && !gone.Any(e => e.Model == t.Key && MapEdits.Near(e.Stock!.Value, t.Place))).Select(t => Thing(t.Key!.Value, t.Place));
        LeftoverButton.IsEnabled = false;
        Say("Finding the collision left behind…");
        try
        {
            var told = JsonDocument.Parse(await client.AskAsync("leftover", new
            {
                archetype = of.Archetype, placed = LayerEdits.Rows(of.Placed), gone = gone.Select(e => Thing(e.Model, e.Stock!.Value)), stays
            })).RootElement;
            if (_scene != scene) return;
            var cuts = told.GetProperty("cuts").EnumerateArray().Select(c => new CollisionCut(c.GetProperty("file").GetString()!, c.GetProperty("part").GetInt32(),
                c.GetProperty("runs").EnumerateArray().Select(r => new[] { r[0].GetInt32(), r[1].GetInt32() }).ToList(), c.GetProperty("place").EnumerateArray().Select(v => v.GetSingle()).ToArray())).ToList();
            _layers.Replace(LeftoverOf(of), cuts.Count == 0 ? null : new CollisionHole(LeftoverOf(of), cuts));
            Say(cuts.Count == 0 ? "Nothing was left behind here." : $"Cleared {told.GetProperty("surfaces").GetInt32():N0} surfaces of collision.");
        }
        finally { ShowInterior(true); }
    }

    private void InteriorReset_Click(object sender, RoutedEventArgs e)
    {
        if (_interior is not { } of) return;
        Select(null, null);
        _layers.Replace(LeftoverOf(of), null);
        _edits.Put(Array.Empty<MapEdit>(), _edits.All.Where(x => IsOf(x, of)).Select(x => x.Id).ToHashSet());
    }

    /// <summary>
    /// A model of the game for an interior that hasn't got it: made one of the mod's own, since the files an interior needs are only loaded with
    /// what the game has in it.
    /// </summary>
    private async Task<(string Name, string Kept, WorldModel Model)> AsOwnAsync(string name, ulong key)
    {
        if (_scene is not { } scene || _client is not { } client) throw new ToolException("The map was closed.");
        var glb = Path.Combine(App.Settings.WorkFolder, "own-models", name + ".glb");
        Directory.CreateDirectory(Path.GetDirectoryName(glb)!);
        await client.AskAsync("asset", new { key, @out = glb });
        // once a mod: the same model for each of them
        var own = "vcs_" + name.ToLowerInvariant();
        if (_edits.All.FirstOrDefault(e => e.Own != null && e.Name == own) is { } had) return (own, had.Own!, await scene.ModelAsync(had.Model));
        own = OwnModels.NameFor(glb, _edits.All);
        var kept = OwnModels.Keep(glb, EditMod.Folder, own);
        OwnModels.SetSolid(Path.Combine(EditMod.Folder, kept), "boxes");
        scene.Own(OwnModels.Key(own), own, Path.Combine(EditMod.Folder, kept));
        return (own, kept, await scene.ModelAsync(OwnModels.Key(own)));
    }

#if DEBUG
    private async Task<string> TestInteriorAsync(string[] a)
    {
        switch (a[2])
        {
            case "go":
                await GoInsideAsync(_info!.Interiors.First(i => i.Name.Equals(a[3], StringComparison.OrdinalIgnoreCase)));
                await Task.Delay(400);
                goto default;
            case "clear": ClearInterior(a.Length > 3 && a[3] == "room" ? _room : null); return $"{_said}; {ChangesTitle.Text}";
            case "stays": return string.Join(" ", _interior!.Things.Where(t => Building.Is(t.Name)).Select(t => t.Name).Distinct().Order());
            case "goes": return string.Join(" ", _interior!.Things.Where(t => !Building.Is(t.Name)).Select(t => t.Name).Distinct().Order());
            case "leftover": await ClearLeftoverAsync(); return $"{_said}; {_layers.Holes.Sum(h => h.Cuts.Count)} cuts; {string.Join(" ", _layers.Holes.SelectMany(h => h.Cuts).Select(c => $"{Path.GetFileName(c.File)}#{c.Part}:{c.Runs.Sum(r => r[1])}"))}";
            case "near":   // every interior within a house's length of the camera
            {
                var at = new Vector3(_camera.Position.X, -_camera.Position.Z, _camera.Position.Y);
                return string.Join("\n", _info!.Interiors.Where(i => Vector3.Distance(new(i.Position[0], i.Position[1], i.Position[2]), at) < 25).Select(i => $"{i} {string.Join(",", i.Position)}"));
            }
            case "reset": InteriorReset_Click(this, null!); return ChangesTitle.Text;
            case "group": _interior!.Shown.Add(int.Parse(a[3])); _scene!.Regroup(_interior); return "ok";
            // another copy of the one the camera is in
            case "other":
            {
                var here = _interior!;
                int at = Enumerable.Range(0, _info!.Interiors.Length).First(i => _info.Interiors[i].Name == here.Name && Vector3.Distance(FlyCamera.FromGame(new Vector3(_info.Interiors[i].Position[0], _info.Interiors[i].Position[1], _info.Interiors[i].Position[2])), here.Placed.Translation) > 1);
                await GoInsideAsync(_info.Interiors[at]);
                await Task.Delay(400);
                goto default;
            }
            default: ShowInterior(true); return $"{InteriorCard.Visibility}: {InteriorName.Text}: {InteriorDetail.Text}; room {_room}; {_camera.Position}; {_interior?.File}";
        }
    }
#endif
}
