using System.Numerics;
using System.Text.Json;

namespace GTA6TechStudio.Services.World;

/// <summary>What stands inside the buildings: read for the interiors near the camera, shown for the one it is in or in front of.</summary>
public sealed partial class WorldScene
{
    private sealed class Inside
    {
        public required WorldInterior Of;
        public required Cell Cell;
        /// <summary>The thing of the interior each part of the cell is.</summary>
        public int[] Which = Array.Empty<int>();
        public bool Near;
    }

    private const float InteriorsWithin = 60, InteriorsDrop = 140, InteriorShown = 12, ThingsWithin = 110;

    private readonly Dictionary<int, Inside?> _insides = new();   // null: nothing to show, or on its way
    private WorldPlace[] _places = Array.Empty<WorldPlace>();
    private bool _askingInside;

    /// <summary>Whether the insides of the buildings are shown.</summary>
    public bool Interiors { get; set; } = true;
    /// <summary>Whether what the game has in a building for a part of the story only is shown.</summary>
    public bool Story { get; set; }

    private bool IsPassing(ulong key, Vector3 at)
    {
        foreach (var i in _insides.Values)
            if (i != null && i.Of.IsPassing(key, at)) return true;
        return false;
    }

    /// <summary>An interior was read: its changes are brought to it before it is shown.</summary>
    public Action<WorldInterior>? Entered { get; set; }

    private IEnumerable<Cell> Everything => !Interiors ? _cells.Values : _cells.Values.Concat(_insides.Values.Where(i => i is { Near: true }).Select(i => i!.Cell));

    /// <summary>The interior a place is in, if it is shown.</summary>
    public WorldInterior? InteriorAt(Vector3 at) =>
        !Interiors ? null : _insides.Values.Where(i => i is { Near: true } && i.Of.Away(at) == 0).MinBy(i => Vector3.Distance(i!.Of.Placed.Translation, at))?.Of;

    public IEnumerable<WorldInterior> InteriorsShown => !Interiors ? [] : _insides.Values.Where(i => i is { Near: true }).Select(i => i!.Of);

    /// <summary>Whether everything in it is there to be drawn.</summary>
    public bool IsWhole(WorldInterior of) => _insides.Values.Any(i => i is { Cell.Whole: true } && i.Of == of);

    /// <summary>The interior something shown is a thing of.</summary>
    public (WorldInterior Of, WorldInterior.Thing Thing)? InteriorOf(Drawn d)
    {
        if (!Interiors || d.Node >= 0) return null;
        foreach (var i in _insides.Values)
            if (i is { Near: true, Cell.Parts: { } parts })
                for (int k = 0; k < parts.Length; k++)
                    if (parts[k].Key == d.Model.Key && MapEdits.Near(parts[k].Place, d.Place)) return (i.Of, i.Of.Things[i.Which[k]]);
        return null;
    }

    /// <summary>Reads an interior now, by its place in what `open` told.</summary>
    public async Task<WorldInterior?> InteriorAsync(int place)
    {
        if (_insides.TryGetValue(place, out var known) && known != null) return known.Of;
        _insides[place] = null;
        var of = JsonSerializer.Deserialize<WorldInterior>(await _client.AskAsync("interior", new { place }), new JsonSerializerOptions(JsonSerializerDefaults.Web))!;
        if (_gone) return null;
        Entered?.Invoke(of);
        var inside = new Inside { Of = of, Cell = new Cell() };
        Fill(inside);
        _insides[place] = inside;
        if (of.Story.Length > 0) foreach (var cell in _cells.Values) HideIn(cell);
        Dirty = true;
        return of;
    }

    /// <summary>The parts of an interior again, after another group of it is shown.</summary>
    public void Regroup(WorldInterior of)
    {
        foreach (var i in _insides.Values.Where(i => i?.Of == of)) Fill(i!);
        Dirty = true;
    }

    private void Fill(Inside i)
    {
        var things = i.Of.Things.Select((t, k) => (t, k)).Where(x => x.t is { Key: not null, Hidden: false } && (x.t.Set is not { } s || i.Of.Shown.Contains(s))).ToList();
        i.Which = things.Select(x => x.k).ToArray();
        i.Cell.Parts = things.Select(x => new Part { Key = x.t.Key!.Value, Place = x.t.Place, Far = ThingsWithin, Parent = -1, Scale = ScaleOf(x.t.Place) }).ToArray();
        HideIn(i.Cell);
    }

    private void AskInterior(Vector3 eye)
    {
        if (!Interiors) return;
        foreach (var i in _insides.Values) if (i != null) i.Near = i.Of.Away(eye) < InteriorShown;
        if (_askingInside) return;
        foreach (var (place, i) in _insides.Where(i => i.Value is { Near: false } && Vector3.Distance(i.Value.Of.Placed.Translation, eye) > InteriorsDrop).ToList()) _insides.Remove(place);
        int nearest = -1;
        float best = InteriorsWithin;
        for (int i = 0; i < _places.Length; i++)
        {
            var p = _places[i].Position;
            float away = Vector3.Distance(eye, FlyCamera.FromGame(new Vector3(p[0], p[1], p[2])));
            if (away < best && !_insides.ContainsKey(i)) (best, nearest) = (away, i);
        }
        if (nearest >= 0) _ = ReadInteriorAsync(nearest);
    }

    private async Task ReadInteriorAsync(int place)
    {
        _askingInside = true;
        try { await InteriorAsync(place); }
        // some are placed without a definition in the game's files: it isn't asked for again
        catch (ToolException ex) { App.Log($"map interior {place}: {ex.Message}"); }
        finally { _askingInside = false; }
    }
}
