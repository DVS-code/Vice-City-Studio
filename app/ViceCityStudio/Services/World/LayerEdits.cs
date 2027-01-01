using System.Globalization;
using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services.World;

/// <summary>Surfaces taken out of a part of a collision file: runs of their numbers (the first, how many).</summary>
public sealed record CollisionCut(string File, int Part, List<int[]> Runs, float[] Place);

/// <summary>One click's worth of collision taken out: from a file, and from its twin that has the same things.</summary>
public sealed record CollisionHole(string Name, List<CollisionCut> Cuts)
{
    [JsonIgnore] public Vector3 Place => new(Cuts[0].Place[0], Cuts[0].Place[1], Cuts[0].Place[2]);
}

/// <summary>
/// What the mod that is open changes of the world's two layers that aren't seen: where people walk, and what things bump
/// into. Kept in layers.json beside the mod's files. The files themselves are made by the backend (layers.rs), always from
/// the game's own, so nothing adds up when a mod is saved again and a change that is undone leaves nothing behind.
/// </summary>
public sealed class LayerEdits
{
    public const string FileName = "layers.json";
    private const string Holds = "collision and navigation";
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };

    private sealed record State
    {
        /// <summary>People walk around what the mod adds, and where something was that it takes away.</summary>
        public bool Fit { get; init; }
        /// <summary>Places nobody walks: each blocks the piece of ground it is on.</summary>
        public List<float[]> Blocked { get; init; } = new();
        public List<CollisionHole> Holes { get; init; } = new();
        /// <summary>The files in the mod that were written from this.</summary>
        public List<string> Files { get; init; } = new();
    }

    private sealed record Saved(List<string> Files, List<string> Notes, double Walkable);

    private State _now = new();
    private readonly Stack<State> _undo = new(), _redo = new();

    public event Action? Altered;
    public bool Unsaved { get; private set; }
    /// <summary>How many steps can be undone, and done again.</summary>
    public (int Undo, int Redo) Steps => (_undo.Count, _redo.Count);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public bool Fit => _now.Fit;
    public IReadOnlyList<float[]> Blocked => _now.Blocked;
    public IReadOnlyList<CollisionHole> Holes => _now.Holes;

    private void Set(State to)
    {
        _undo.Push(_now);
        _redo.Clear();
        Become(to);
    }

    private void Become(State to)
    {
        // the files in the mod are what they are, whatever is undone
        _now = to with { Files = _now.Files };
        Unsaved = true;
        Altered?.Invoke();
    }

    public void SetFit(bool fit) { if (fit != _now.Fit) Set(_now with { Fit = fit }); }
    public void Block(Vector3 place) => Set(_now with { Blocked = _now.Blocked.Append(new[] { place.X, place.Y, place.Z }).ToList() });
    public void Allow(float[] place) => Set(_now with { Blocked = _now.Blocked.Where(b => !Same(b, place)).ToList() });
    public void TakeOut(CollisionHole hole) => Set(_now with { Holes = _now.Holes.Append(hole).ToList() });
    /// <summary>A hole that takes the place of the one of the same name, or takes it away (one step to undo).</summary>
    public void Replace(string name, CollisionHole? hole)
    {
        if (hole == null && _now.Holes.All(h => h.Name != name)) return;
        Set(_now with { Holes = _now.Holes.Where(h => h.Name != name).Concat(hole == null ? [] : new[] { hole }).ToList() });
    }

    public void PutBack(CollisionHole hole) => Set(_now with { Holes = _now.Holes.Where(h => !ReferenceEquals(h, hole)).ToList() });

    /// <summary>The place as it is kept of one the backend gives back.</summary>
    private static bool Same(float[] a, float[] b) => Enumerable.Range(0, 3).All(k => MathF.Abs(a[k] - b[k]) < 0.01f);

    /// <summary>What was taken out with a surface.</summary>
    public CollisionHole? HoleOf(string file, int part, int surface) =>
        _now.Holes.LastOrDefault(h => h.Cuts.Any(c => c.File == file && c.Part == part && c.Runs.Any(r => r[0] <= surface && surface < r[0] + r[1])));

    public void Undo() { if (_undo.TryPop(out var s)) { _redo.Push(_now); Become(s); } }
    public void Redo() { if (_redo.TryPop(out var s)) { _undo.Push(_now); Become(s); } }

    /// <summary>Why the mod's changes aren't shown: its list can't be read. No save writes over it.</summary>
    public string? Damaged { get; private set; }

    public void Load(string folder)
    {
        _undo.Clear();
        _redo.Clear();
        (_now, Damaged) = (new(), null);
        try { _now = MapEdits.Kept<State>(folder, FileName, Json, Holds); }
        catch (ToolException ex) { Damaged = ex.Message; }
        Unsaved = false;
        Altered?.Invoke();
    }

    // ---------- what the backend is asked with ----------

    public static float[] Rows(Matrix4x4 m) => new[] { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };

    /// <summary>The changes as the backend takes them; null when there are none.</summary>
    public object? Request(MapEdits edits, string folder)
    {
        var things = new List<object>();
        if (_now.Fit)
            foreach (var e in edits.Changed)
            {
                var glb = e.Own == null ? null : Path.Combine(folder, e.Own);
                object Thing(Matrix4x4 at, bool gone) => new { name = e.Name, key = glb == null ? e.Model : (ulong?)null, glb, solid = glb == null ? null : OwnModels.SolidOf(glb), matrix = Rows(at), gone };
                if (e.Stock is { } was) things.Add(Thing(was, true));
                if (!e.Deleted) things.Add(Thing(e.Now, false));
            }
        if (things.Count == 0 && _now.Blocked.Count == 0 && _now.Holes.Count == 0) return null;
        return new
        {
            things,
            blocked = _now.Blocked,
            collision = _now.Holes.SelectMany(h => h.Cuts).Select(c => new { file = c.File, part = c.Part, runs = c.Runs, place = c.Place })
        };
    }

    private List<string>? _before;

    /// <summary>What the last save wrote was given up: it is still to be saved.</summary>
    public void NotSaved()
    {
        if (_before != null) _now = _now with { Files = _before };
        Unsaved = true;
    }

    /// <summary>Writes the files into the mod. What is the game's again is taken out of it.</summary>
    /// <returns>What there is to say about it.</returns>
    public async Task<List<string>> SaveAsync(string folder, MapEdits edits, WorldClient client)
    {
        var saved = new Saved(new(), new(), 0);
        var before = _now.Files;
        // what is changed while this is written stays unsaved
        Unsaved = false;
        try { await ProjectFolder.ReplaceAsync(folder, true, async stage =>
        {
            // a list that can't be read isn't written over
            MapEdits.Kept<State>(stage, FileName, Json, Holds);
            // made again whole: those from before go first
            foreach (var old in before)
            {
                var path = Path.Combine(stage, old.Replace('/', Path.DirectorySeparatorChar));
                if (File.Exists(path)) File.Delete(path);
                for (var dir = Path.GetDirectoryName(path); dir != null && dir.Length > stage.Length && Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any(); dir = Path.GetDirectoryName(dir))
                    Directory.Delete(dir);
            }
            if (Request(edits, folder) is { } request)
                saved = JsonSerializer.Deserialize<Saved>(await client.AskAsync("layer-save", new { edits = request, @out = stage, known = Array.Empty<string>() }), Json)!;
            var list = Path.Combine(stage, FileName);
            if (_now.Fit || _now.Blocked.Count > 0 || _now.Holes.Count > 0)
                await File.WriteAllTextAsync(list, JsonSerializer.Serialize(_now with { Files = saved.Files }, Json));
            else if (File.Exists(list)) File.Delete(list);
        }); }
        catch { Unsaved = true; throw; }
        _before = before;
        _now = _now with { Files = saved.Files };
        foreach (var note in saved.Notes) App.Log($"map layers: {note}");
        App.Log(string.Create(CultureInfo.InvariantCulture, $"map layers: {saved.Files.Count} files, {saved.Walkable:0.0} m² of walking ground"));
        return saved.Notes;
    }
}
