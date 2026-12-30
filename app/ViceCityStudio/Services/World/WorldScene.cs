using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using SharpDX.Direct3D11;
using Buffer = SharpDX.Direct3D11.Buffer;

namespace GTA6TechStudio.Services.World;

/// <summary>Something drawn: the model, where it stands (Y up), and what it is in the world's tree (-1: an object up close).</summary>
public readonly record struct Drawn(WorldModel Model, Matrix4x4 Place, int Node, float Away)
{
    /// <summary>The ball about it, in the world.</summary>
    public readonly Vector3 Centre = Vector3.Transform(Model.Centre, Place);
    public readonly float Radius = Model.Radius * WorldScene.ScaleOf(Place);
    /// <summary>It is a thing of a building's inside: the light of the room is on it, not the sky's.</summary>
    public bool Inside { get; init; }
}

/// <summary>The rest of what `open` tells.</summary>
public sealed record WorldInfo(int Entities, int Nodes, int Roads, int Lights, string[] Models, WorldPlace[] Interiors);

public sealed record WorldPlace(string Name, float[] Position);

/// <summary>
/// What of the world is in view, and what has to be read for it. As the game does it (and OpenVI's world view, worldScene.ts
/// and worldTree.ts, which this follows): a tree of stand-ins from a few hundred models for everything down to one for each
/// block, each giving way to its children once one is near enough and they are all there, and up close the objects
/// themselves, read by squares. What is far is read first, so that the world is whole at once and sharpens around the camera.
/// Everything here runs on the page's thread but the reading of answers.
/// </summary>
public sealed partial class WorldScene : IDisposable
{
    private sealed class Cell
    {
        public int Column, Row, Size, Kind;
        public Part[]? Parts;
        public bool Whole;
    }

    private struct Part
    {
        public ulong Key;
        public Matrix4x4 Place;
        public float Near, Far, Scale;
        public int Parent;
        public bool Hidden, Passing;
    }

    private sealed class Piece
    {
        public Buffer? Corners;
        public int Count;
        public bool Asked, Old;
    }

    private sealed class PieceLayer
    {
        public bool Shown, Asked;
        public (ulong Offset, Vector3 Min, Vector3 Max)[]? All;   // in the game's space
        public readonly Dictionary<int, Piece> Near = new();
    }

    // detail, side, read within, dropped beyond
    private static readonly (string Detail, int Size, float Within, float Drop)[] Cells =
    {
        ("high", 128, 170, 420), ("low", 512, 900, 1900), ("far", 2048, 2600, 6000)
    };

    private const float Seen = 0.0035f;             // smaller than this from here, it is left out
    private const float PiecesWithin = 130, PiecesDrop = 280;
    private const int AtOnce = 3, InOne = 40;
    private const long ModelRoom = 1_200_000_000;
    private long TextureRoom => _renderer.TextureRoom;

    private readonly WorldClient _client;
    private readonly WorldRenderer _renderer;
    private readonly Dictionary<ulong, WorldModel?> _models = new();   // null: on its way
    private readonly Dictionary<(ulong, bool), WorldTexture> _textures = new();
    private readonly Dictionary<ulong, (float First, bool Far)> _wanted = new();
    private readonly Dictionary<(int Kind, int Column, int Row), Cell> _cells = new();
    private readonly Dictionary<(int Kind, int Column, int Row), DateTime> _retry = new();
    private readonly PieceLayer[] _pieces = { new(), new() };
    private int _asking, _askingTextures;
    private bool _askingCell;
    private bool _gone;
    private long _round;
    private long _modelBytes, _textureBytes;

    // the tree
    private int _count;
    private ulong[] _key = Array.Empty<ulong>();
    private Matrix4x4[] _place = Array.Empty<Matrix4x4>();
    private float[] _near = Array.Empty<float>(), _far = Array.Empty<float>(), _scale = Array.Empty<float>();
    private int[] _parent = Array.Empty<int>(), _first = Array.Empty<int>(), _next = Array.Empty<int>(), _roots = Array.Empty<int>(), _children = Array.Empty<int>();
    private byte[] _level = Array.Empty<byte>();
    private bool[] _open = Array.Empty<bool>(), _hiddenNode = Array.Empty<bool>();
    private readonly Stack<int> _stack = new();

    private readonly List<Drawn> _shown = new();      // everything there, also behind the camera
    private readonly List<WorldModel> _active = new();
    private Vector3 _eye = new(float.NaN);

    /// <summary>Stretches the distances of the levels of detail: 1 is the game's own.</summary>
    public float Detail { get; set; } = 1;
    /// <summary>Only this level is drawn (0 the objects themselves, 1 to 5 the stand-ins), or all as the game does (-1).</summary>
    public int OnlyLevel { get; set; } = -1;

    public WorldLayers Layers { get; } = new();
    /// <summary>What the editor has changed: drawn where it is now, and hidden where the game has it.</summary>
    public MapEdits? Edits { get; set; }
    /// <summary>What the mod changes of collision and navigation, as the backend takes it; null when it changes nothing.</summary>
    public Func<object?>? LayerEdits { get; set; }

    /// <summary>Something new is there to draw.</summary>
    public bool Dirty { get; set; } = true;
    public int Waiting => _wanted.Count + _asking;
    /// <summary>Models or pictures of what is seen are on their way.</summary>
    public bool Loading => Waiting > 0 || _askingTextures > 0;
    /// <summary>For tests.</summary>
    public string Room => $"{_modelBytes >> 20} MB of models, {_textureBytes >> 20} of {TextureRoom >> 20} MB of pictures";
    public bool Reading => _askingCell || _askingInside || _pieces.Any(p => p.Asked);
    public string? Wrong { get; private set; }
    public IReadOnlyList<Drawn> Shown => _shown;
    private int _stamp, _news;
    /// <summary>The interior the eye is in.</summary>
    private WorldInterior? _here;
    /// <summary>Another number when what is there, or a picture on it, isn't what it was.</summary>
    public long Stamp => (long)_stamp << 32 | (uint)_news;
    /// <summary>As <see cref="Stamp"/>, of the models alone: which they are and where.</summary>
    public int Set => _stamp;

    public WorldScene(WorldClient client, WorldRenderer renderer) => (_client, _renderer) = (client, renderer);

    // ---------- loading ----------

    public async Task<WorldInfo> OpenAsync()
    {
        var told = await _client.AskAsync("open");
        var info = JsonSerializer.Deserialize<WorldInfo>(told, new JsonSerializerOptions(JsonSerializerDefaults.Web))!;
        _places = info.Interiors;
        var tree = await _client.AskAsync("tree");
        await Task.Run(() => ReadTree(tree));
        Dirty = true;
        return info;
    }

    public async Task LoadRoadsAsync() { var b = await _client.AskAsync("roads"); if (!_gone) _renderer.SetRoads(b); Dirty = true; }
    public async Task LoadLightsAsync() { var b = await _client.AskAsync("lights"); if (!_gone) _renderer.SetLights(b); Dirty = true; }

    private void ReadTree(byte[] b)
    {
        _count = b.Length / 64;
        _key = new ulong[_count];
        _place = new Matrix4x4[_count];
        _near = new float[_count];
        _far = new float[_count];
        _scale = new float[_count];
        _parent = new int[_count];
        _first = new int[_count];
        _next = new int[_count];
        _children = new int[_count];
        _level = new byte[_count];
        _open = new bool[_count];
        _hiddenNode = new bool[_count];
        Array.Fill(_first, -1);
        Array.Fill(_next, -1);
        var roots = new List<int>();
        for (int n = 0; n < _count; n++)
        {
            var s = b.AsSpan(n * 64, 64);
            float F(ReadOnlySpan<byte> from, int at) => BinaryPrimitives.ReadSingleLittleEndian(from[at..]);
            _key[n] = (ulong)BinaryPrimitives.ReadDoubleLittleEndian(s);
            var size = new Vector3(F(s, 36), F(s, 40), F(s, 44));
            _place[n] = Matrix4x4.CreateScale(size) * Matrix4x4.CreateFromQuaternion(new Quaternion(F(s, 20), F(s, 24), F(s, 28), F(s, 32))) * Matrix4x4.CreateTranslation(F(s, 8), F(s, 12), F(s, 16));
            _scale[n] = MathF.Max(MathF.Abs(size.X), MathF.Max(MathF.Abs(size.Y), MathF.Abs(size.Z)));
            _near[n] = F(s, 48);
            _far[n] = F(s, 52);
            int parent = _parent[n] = BinaryPrimitives.ReadInt32LittleEndian(s[56..]);
            _level[n] = (byte)BinaryPrimitives.ReadUInt32LittleEndian(s[60..]);
            if (parent < 0 || parent >= n) roots.Add(n);
            else
            {
                _next[n] = _first[parent];
                _first[parent] = n;
                _children[parent]++;
            }
        }
        _roots = roots.ToArray();
    }

    public int LevelOf(int node) => node < 0 ? 0 : _level[node];
    public int ParentOf(int node) => node < 0 ? -1 : _parent[node];
    public ulong KeyOf(int node) => _key[node];
    public Matrix4x4 PlaceOf(int node) => _place[node];

    /// <summary>
    /// The stand-in of an object up close, or -1. <paramref name="alone"/>: it stands for nothing else. Where the game has
    /// the object several times, so it may have the stand-in: then none of them stands for anything else.
    /// </summary>
    public int StandInOf(ulong key, Matrix4x4 place, out bool alone)
    {
        alone = false;
        foreach (var cell in _cells.Values)
            if (cell is { Kind: 0, Parts: { } parts })
            {
                bool Is(Part p) => p.Key == key && MapEdits.Near(p.Place, place);
                var parents = parts.Where(p => Is(p) && p.Parent >= 0).Select(p => p.Parent).Distinct().ToList();
                if (parents.Count == 0) continue;
                alone = parents.All(n => _children[n] == 0 && Same(n, parents[0]) && parts.All(p => p.Parent != n || Is(p)));
                return parents[0];
            }
        return -1;
    }

    /// <summary>Whether two stand-ins are the same model, placed alike.</summary>
    private bool Same(int a, int b) => _key[a] == _key[b] && MapEdits.Near(_place[a], _place[b]);

    private WorldTexture TextureOf(ulong key, bool colour)
    {
        lock (_textures)
        {
            if (!_textures.TryGetValue((key, colour), out var t)) _textures[(key, colour)] = t = new WorldTexture { Key = key, Colour = colour };
            return t;
        }
    }

    private readonly Dictionary<ulong, (string Name, string Glb)> _own = new();

    /// <summary>Makes a .glb of the user's own drawable under <paramref name="key"/> (see <see cref="OwnModels"/>); read again when it changes.</summary>
    public void Own(ulong key, string name, string glb)
    {
        if (_own.TryGetValue(key, out var had) && had.Glb == glb && _models.ContainsKey(key)) return;
        _own[key] = (name, glb);
        if (_models.Remove(key, out var old) && old != null)
        {
            _shown.RemoveAll(d => ReferenceEquals(d.Model, old));
            _active.Remove(old);
            _modelBytes -= old.Bytes;
            old.Dispose();
        }
        Dirty = true;
    }

    private async Task<WorldModel> ReadOwnAsync(ulong key)
    {
        var (name, glb) = _own[key];
        var answer = await _client.AskAsync("own-model", new { glb });
        if (answer.Length == 0) return WorldModel.Nothing(key);
        return await Task.Run(() => WorldModel.Read(_renderer.Device, key, name, answer, TextureOf));
    }

    /// <summary>The model, read when it isn't there yet.</summary>
    public async Task<WorldModel> ModelAsync(ulong key)
    {
        if (_models.TryGetValue(key, out var known) && known != null) return known;
        List<WorldModel> made;
        if (_own.ContainsKey(key)) made = new() { await ReadOwnAsync(key) };
        else
        {
            var answer = await _client.AskAsync("models", new { keys = new[] { key }, far = new[] { false } });
            made = await Task.Run(() => WorldModel.ReadAll(_renderer.Device, answer, new[] { key }, TextureOf));
        }
        if (_models.TryGetValue(key, out known) && known != null) { made[0].Dispose(); return known; }
        Keep(made[0]);
        return made[0];
    }

    private void Keep(WorldModel m)
    {
        _models[m.Key] = m;
        m.Seen = _round;
        _modelBytes += m.Bytes;
    }

    private bool Ready(ulong key) => _models.TryGetValue(key, out var m) && m != null;

    private void Want(ulong key, float first, bool far)
    {
        if (_models.ContainsKey(key)) return;
        if (!_wanted.TryGetValue(key, out var had) || first < had.First) _wanted[key] = (first, far);
    }

    private void Pump()
    {
        while (_asking < AtOnce && _wanted.Count > 0)
        {
            var next = _wanted.OrderBy(w => w.Value.First).Take(InOne).ToList();
            foreach (var (key, _) in next)
            {
                _wanted.Remove(key);
                _models[key] = null;
            }
            _ = ReadModelsAsync(next.Select(n => n.Key).ToArray(), next.Select(n => n.Value.Far).ToArray());
        }
        while (_askingTextures < 2)
        {
            List<WorldTexture> next;
            // what isn't there yet first, then what is seen from nearer than it was read for
            lock (_textures) next = _textures.Values.Where(t => !t.Asked && !t.Failed && t.Seen >= _round - 8 && (t.View == null || t.Want > t.Side)).OrderBy(t => t.View == null ? 0 : 1).ThenByDescending(t => t.Want).Take(64).ToList();
            if (next.Count == 0) break;
            foreach (var t in next) t.Asked = true;
            _ = ReadTexturesAsync(next);
        }
    }

    private async Task ReadModelsAsync(ulong[] keys, bool[] far)
    {
        _asking++;
        var made = new List<WorldModel>();
        try
        {
            foreach (var key in keys.Where(_own.ContainsKey))
            {
                try { made.Add(await ReadOwnAsync(key)); }
                catch (Exception ex) when (ex is ToolException or ArgumentException or IndexOutOfRangeException)
                {
                    Wrong = ex.Message;
                    App.Log($"map: own model {_own[key].Name}: {ex.Message}");
                    made.Add(WorldModel.Nothing(key));
                }
            }
            var theirs = keys.Where(k => !_own.ContainsKey(k)).ToArray();
            if (theirs.Length > 0)
            {
                var answer = await _client.AskAsync("models", new { keys = theirs, far = keys.Zip(far).Where(p => !_own.ContainsKey(p.First)).Select(p => p.Second).ToArray() });
                if (_gone) return;
                made.AddRange(await Task.Run(() => WorldModel.ReadAll(_renderer.Device, answer, theirs, TextureOf)));
            }
            if (_gone) return;
            foreach (var m in made)
            {
                if (_gone || Ready(m.Key)) m.Dispose();
                else Keep(m);
            }
            made.Clear();
        }
        catch (Exception ex) when (ex is ToolException or SharpDX.SharpDXException)
        {
            if (_gone) return;
            Wrong = ex.Message;
            App.Log($"map models: {ex.Message}");
            foreach (var k in keys) _models[k] = WorldModel.Nothing(k);
        }
        finally
        {
            foreach (var m in made) m.Dispose();
            _asking--;
            Dirty = true;
        }
    }

    private async Task ReadTexturesAsync(List<WorldTexture> list)
    {
        _askingTextures++;
        var sides = list.Select(t => Math.Max(t.Want, 256)).ToArray();
        try
        {
            var answer = await _client.AskAsync("textures", new { keys = list.Select(t => t.Key.ToString("x16")).ToArray(), sides });
            if (_gone) return;
            var views = await Task.Run(() =>
            {
                var made = new List<(ShaderResourceView?, long)>();
                int at = 0;
                foreach (var t in list)
                {
                    int size = at + 4 <= answer.Length ? BitConverter.ToInt32(answer, at) : 0;
                    made.Add((size == 0 ? null : _renderer.Texture(answer.AsSpan(at + 4, size), t.Colour), size));
                    at = (at + 4 + size + 3) & ~3;
                }
                return made;
            });
            for (int i = 0; i < list.Count; i++)
            {
                if (_gone) { views[i].Item1?.Dispose(); continue; }
                var t = list[i];
                t.Side = sides[i];
                if (views[i].Item1 == null) { t.Failed = t.View == null; continue; }
                t.View?.Dispose();
                _textureBytes += views[i].Item2 - t.Bytes;
                (t.View, t.Bytes) = views[i];
            }
            _news++;
        }
        catch (Exception ex) when (ex is ToolException or SharpDX.SharpDXException)
        {
            App.Log($"map textures: {ex.Message}");
            foreach (var t in list) (t.Failed, t.Side) = (t.View == null, int.MaxValue);
        }
        finally
        {
            foreach (var t in list) t.Asked = false;
            _askingTextures--;
            Dirty = true;
        }
    }

    // ---------- squares up close ----------

    private float Away(Cell c, Vector3 eye) => Away(c.Column, c.Row, c.Size, eye);

    private static float Away(int column, int row, int size, Vector3 eye)
    {
        float x = eye.X, y = -eye.Z;
        float dx = MathF.Max(MathF.Max(column * size - x, 0), x - (column + 1) * size), dy = MathF.Max(MathF.Max(row * size - y, 0), y - (row + 1) * size);
        return MathF.Sqrt(dx * dx + dy * dy);
    }

    private void AskCell(Vector3 eye)
    {
        foreach (var (key, cell) in _cells.Where(c => c.Value.Parts != null && Away(c.Value, eye) > Cells[c.Value.Kind].Drop * MathF.Max(1, Detail)).ToList()) _cells.Remove(key);
        if (_askingCell) return;
        var now = DateTime.UtcNow;
        for (int kind = 0; kind < Cells.Length; kind++)
        {
            var (detail, size, within, _) = Cells[kind];
            float reach = within * (kind == 0 ? Detail : 1);
            int column = (int)MathF.Floor(eye.X / size), row = (int)MathF.Floor(-eye.Z / size), rings = (int)MathF.Ceiling(reach / size);
            (int, int)? nearest = null;
            float best = reach;
            for (int c = column - rings; c <= column + rings; c++)
                for (int r = row - rings; r <= row + rings; r++)
                {
                    float away = Away(c, r, size, eye);
                    if (away > best || _cells.ContainsKey((kind, c, r)) || _retry.TryGetValue((kind, c, r), out var until) && until > now) continue;
                    if (nearest != null && away >= best) continue;
                    best = away;
                    nearest = (c, r);
                }
            if (nearest is { } n)
            {
                _ = ReadCellAsync(kind, n.Item1, n.Item2, size, detail);
                return;
            }
        }
    }

    private async Task ReadCellAsync(int kind, int column, int row, int size, string detail)
    {
        _askingCell = true;
        var cell = _cells[(kind, column, row)] = new Cell { Kind = kind, Column = column, Row = row, Size = size };
        try
        {
            var b = await _client.AskAsync("cell", new { column, row, size, detail });
            cell.Parts = await Task.Run(() =>
            {
                var parts = new Part[b.Length / 84];
                for (int i = 0; i < parts.Length; i++)
                {
                    int at = i * 84;
                    ref var p = ref parts[i];
                    p.Key = (ulong)BitConverter.ToDouble(b, at);
                    p.Place = MemoryMarshal.Read<Matrix4x4>(b.AsSpan(at + 8));
                    p.Near = BitConverter.ToSingle(b, at + 72);
                    p.Far = BitConverter.ToSingle(b, at + 76);
                    p.Parent = BitConverter.ToInt32(b, at + 80);
                    p.Scale = ScaleOf(p.Place);
                }
                return parts;
            });
            HideIn(cell);
            Wrong = null;
        }
        catch (ToolException ex)
        {
            Wrong = ex.Message;
            App.Log($"map cell {detail} {column},{row}: {ex.Message}");
            _cells.Remove((kind, column, row));
            _retry[(kind, column, row)] = DateTime.UtcNow.AddSeconds(30);
        }
        finally
        {
            _askingCell = false;
            Dirty = true;
        }
    }

    internal static float ScaleOf(in Matrix4x4 m) => MathF.Sqrt(MathF.Max(m.M11 * m.M11 + m.M12 * m.M12 + m.M13 * m.M13, MathF.Max(m.M21 * m.M21 + m.M22 * m.M22 + m.M23 * m.M23, m.M31 * m.M31 + m.M32 * m.M32 + m.M33 * m.M33)));

    /// <summary>After an edit: what the game has there is hidden, the rest shown again.</summary>
    public void EditsChanged()
    {
        foreach (var cell in _cells.Values.Concat(_insides.Values.Where(i => i != null).Select(i => i!.Cell))) HideIn(cell);
        Array.Clear(_hiddenNode);
        if (Edits != null)
            foreach (var e in Edits.Changed)
            {
                if (e.Node >= 0 && e.Node < _count) _hiddenNode[e.Node] = true;
                if (e.StandIn >= 0 && e.StandIn < _count)
                    for (int n = 0; n < _count; n++)
                        if (Same(n, e.StandIn)) _hiddenNode[n] = true;
            }
        Dirty = true;
    }

    private void HideIn(Cell cell)
    {
        if (cell.Parts == null) return;
        var hidden = Edits?.Changed.Where(e => e.Stock != null).Select(e => (e.Model, e.Stock!.Value)).ToList();
        foreach (ref var p in cell.Parts.AsSpan())
        {
            p.Hidden = false;
            p.Passing = IsPassing(p.Key, p.Place.Translation);
            if (hidden == null) continue;
            foreach (var (key, at) in hidden)
                if (key == p.Key && MapEdits.Near(at, p.Place)) { p.Hidden = true; break; }
        }
    }

    // ---------- what is drawn ----------

    private bool CloseUpReady(int node)
    {
        var at = _place[node].Translation;
        return _cells.TryGetValue((0, (int)MathF.Floor(at.X / 128), (int)MathF.Floor(-at.Z / 128)), out var cell) && cell.Whole;
    }

    /// <summary>Works out what is there from here, and asks for what is missing.</summary>
    public void Update(Vector3 eye)
    {
        _round++;
        // what is on the screen is in use, also while nothing is drawn anew
        foreach (var m in _active)
        {
            foreach (var p in m.Parts) foreach (var t in p.Textures) if (t != null) t.Seen = _round - 1;
        }
        _eye = eye;
        if (_count == 0) return;
        _wanted.Clear();
        _shown.Clear();
        AskInterior(eye);
        foreach (var cell in Everything)
        {
            if (cell.Parts == null) continue;
            bool all = true;
            foreach (ref var p in cell.Parts.AsSpan())
            {
                float away = Vector3.Distance(p.Place.Translation, eye);
                if (away > p.Far * Detail || away < p.Near * Detail || Ready(p.Key)) continue;
                all = false;
                Want(p.Key, 1 + away / MathF.Max(p.Far, 40), false);
            }
            cell.Whole = all;
        }

        Array.Clear(_open);
        foreach (int root in _roots)
        {
            float away = Vector3.Distance(_place[root].Translation, eye);
            if (away > _far[root] * Detail) continue;
            _stack.Push(root);
            while (_stack.TryPop(out int node)) Visit(node, eye);
        }
        _here = InteriorAt(eye);
        var insides = !Interiors ? new() : _insides.Values.Where(i => i is { Near: true }).Select(i => i!.Cell).ToHashSet();
        foreach (var cell in Everything)
        {
            if (cell.Parts == null || OnlyLevel > 0) continue;
            bool inside = insides.Contains(cell);
            foreach (ref var p in cell.Parts.AsSpan())
            {
                if (p.Hidden) continue;
                float away = Vector3.Distance(p.Place.Translation, eye);
                if (away > p.Far * Detail || away < p.Near * Detail || p.Parent >= 0 && !_open[p.Parent] && OnlyLevel < 0) continue;
                if (!_models.TryGetValue(p.Key, out var m) || m is not { IsNothing: false }) continue;
                // what a mission leaves in a building isn't how the building is
                if (p.Passing && !Story && InteriorAt(Vector3.Transform(m.Centre, p.Place)) != null) continue;
                Show(m, p.Place, -1, away, p.Scale, inside);
            }
        }
        if (Edits != null)
            foreach (var e in Edits.Changed)
            {
                if (e.Deleted) continue;
                float away = Vector3.Distance(e.Now.Translation, eye);
                if (away > MathF.Max(600, e.Far)) continue;
                if (_models.TryGetValue(e.Model, out var m) && m is { IsNothing: false }) _shown.Add(new(m, e.Now, e.Node, away) { Inside = InteriorAt(e.Now.Translation) != null });
                else Want(e.Model, 0, false);
            }
        // also what is behind the camera: dropped, it would be read again at once
        foreach (ref readonly var d in CollectionsMarshal.AsSpan(_shown)) d.Model.Seen = _round;
        // whether anything is different from the last time, for what the renderer keeps
        var told = new HashCode();
        foreach (ref readonly var d in CollectionsMarshal.AsSpan(_shown)) { told.Add(d.Model.Key); told.Add(d.Place.Translation); told.Add(d.Radius); }
        foreach (var e in Edits?.Changed ?? Enumerable.Empty<MapEdit>()) told.Add(e.Now);
        _stamp = told.ToHashCode();
        Pump();
        AskCell(eye);
        for (int k = 0; k < 2; k++) StreamPieces(k, eye);
        if (_round % 64 == 0) Forget();
    }

    private void Visit(int node, Vector3 eye)
    {
        float away = Vector3.Distance(_place[node].Translation, eye);
        if (OnlyLevel >= 0)
        {
            // one level by itself: everything of it within its distance
            if (_level[node] == OnlyLevel)
            {
                ShowNode(node, away);
                return;
            }
            _open[node] = true;
            for (int c = _first[node]; c >= 0; c = _next[c]) _stack.Push(c);
            return;
        }
        if (_near[node] > 0 && away < _near[node] * Detail)
        {
            bool all = true;
            for (int c = _first[node]; c >= 0; c = _next[c])
                if (!Ready(_key[c]))
                {
                    all = false;
                    WantNode(c, Vector3.Distance(_place[c].Translation, eye));
                }
            if (_first[node] < 0) all = CloseUpReady(node);
            if (all)
            {
                _open[node] = true;
                for (int c = _first[node]; c >= 0; c = _next[c]) _stack.Push(c);
                return;
            }
        }
        ShowNode(node, away);
    }

    private void ShowNode(int node, float away)
    {
        if (!_models.TryGetValue(_key[node], out var m) || m == null) WantNode(node, away);
        else if (!m.IsNothing && !_hiddenNode[node] && !StandsInside(m, _place[node], away)) Show(m, _place[node], node, away, _scale[node]);
    }

    // a far version of what a mission leaves in a building: the building's inside is drawn itself
    private bool StandsInside(WorldModel m, in Matrix4x4 place, float away) =>
        !Story && OnlyLevel < 0 && away < 200 && m.Radius < 40 && InteriorAt(Vector3.Transform(m.Centre, place)) != null;

    // the coarsest first: the whole world, then the rest
    private void WantNode(int node, float away) =>
        Want(_key[node], (_level[node] >= 4 ? -100 : 0) + away / MathF.Max(MathF.Max(_near[node], _far[node]), 100), _level[node] >= 2);

    private void Show(WorldModel m, in Matrix4x4 place, int node, float away, float scale, bool inside = false)
    {
        float radius = m.Radius * scale;
        if (radius / MathF.Max(away - radius, 0.01f) < Seen) return;
        var d = new Drawn(m, place, node, away) { Inside = inside };
        // doors and the like stand in a building but aren't its interior's own
        if (!inside && _here != null && away < 60 && radius < 5 && _here.Away(d.Centre) < 0.7f) d = d with { Inside = true };
        _shown.Add(d);
    }

    /// <summary>What the camera sees of it, sorted by model, for the renderer.</summary>
    public IReadOnlyCollection<WorldModel> InSight(FlyCamera camera)
    {
        foreach (var m in _active) m.Places.Clear();
        _active.Clear();
        foreach (ref readonly var d in CollectionsMarshal.AsSpan(_shown))
        {
            if (!camera.Sees(d.Centre, d.Radius)) continue;
            if (d.Model.Places.Count == 0)
            {
                _active.Add(d.Model);
                d.Model.Seen = _round;
                d.Model.Nearest = float.MaxValue;
            }
            d.Model.Nearest = MathF.Min(d.Model.Nearest, Vector3.Distance(d.Centre, camera.Position) - d.Radius);
            var place = d.Place;
            // a number of the matrix that is always 0 tells the shader
            if (d.Inside) place.M14 = 1;
            d.Model.Places.Add(place);
        }
        // each picture as large as its nearest surface shows it
        foreach (var m in _active)
        {
            int side = m.Nearest < 24 ? 1024 : m.Nearest < 80 ? 512 : 256;
            foreach (var p in m.Parts)
                foreach (var t in p.Textures)
                    if (t != null) (t.Want, t.Seen) = (t.Seen == _round ? Math.Max(t.Want, side) : side, _round);
        }
        Layers.Pieces.Clear();
        for (int k = 0; k < 2; k++)
            if (_pieces[k].Shown)
                foreach (var p in _pieces[k].Near.Values)
                    if (p.Corners != null) Layers.Pieces.Add((p.Corners, p.Count, k == 1));
        return _active;
    }

    /// <summary>The first thing the ray meets, and how far along it.</summary>
    /// <param name="not">what is looked through</param>
    public (Drawn Thing, float Distance)? Pick(ViewRay ray, float within = 4000, Func<Drawn, bool>? not = null)
    {
        (Drawn, float)? best = null;
        float limit = within;
        foreach (var d in _shown)
        {
            var centre = d.Centre;
            float radius = d.Radius + 0.01f, along = Vector3.Dot(centre - ray.Origin, ray.Direction);
            if (along < -radius || along - radius > limit || Vector3.DistanceSquared(ray.Origin + ray.Direction * along, centre) > radius * radius) continue;
            if (not?.Invoke(d) == true) continue;
            if (d.Model.Hit(ray, d.Place, limit) is { } t) { limit = t; best = (d, t); }
        }
        return best;
    }

    /// <summary>The nearest objects of the game to a place, also when they are small.</summary>
    public IEnumerable<(ulong Model, Vector3 At)> Around(Vector3 at) =>
        _cells.Values.Where(c => c is { Kind: 0, Parts: not null }).SelectMany(c => c.Parts!).Select(p => (p.Key, p.Place.Translation)).OrderBy(p => Vector3.DistanceSquared(p.Translation, at));

    private void Forget()
    {
        if (_modelBytes > ModelRoom)
            foreach (var m in _models.Values.Where(m => m is { Bytes: > 0 } && m.Seen < _round - 100 && !_own.ContainsKey(m.Key)).OrderBy(m => m!.Seen).ToList())
            {
                if (_modelBytes < ModelRoom * 0.8) break;
                _models.Remove(m!.Key);
                _modelBytes -= m.Bytes;
                _shown.RemoveAll(d => ReferenceEquals(d.Model, m));
                _active.Remove(m);
                m.Dispose();
            }
        if (_textureBytes > TextureRoom)
            lock (_textures)
                foreach (var t in _textures.Values.Where(t => t.View != null && t.Seen < _round - 100).OrderBy(t => t.Seen).ToList())
                {
                    if (_textureBytes < TextureRoom * 0.8) break;
                    t.View!.Dispose();
                    t.View = null;
                    _textureBytes -= t.Bytes;
                    (t.Bytes, t.Side) = (0, 0);
                }
    }

    // ---------- collision and navigation ----------

    private static readonly string[] Kinds = { "collision", "navigation" };

    public void ShowPieces(int kind, bool shown)
    {
        _pieces[kind].Shown = shown;
        Dirty = true;
    }

    /// <summary>The pieces drawn are read again, since the mod changes them now in another way: all, or those at a place of the game's space.</summary>
    public void RenewPieces(int kind, Vector3? at = null)
    {
        var layer = _pieces[kind];
        foreach (var (i, piece) in layer.Near)
            if (at is not { } p || Vector3.Distance(p, Vector3.Clamp(p, layer.All![i].Min, layer.All[i].Max)) < 1) piece.Old = true;
    }

    /// <summary>What a ray of the view meets first of a layer that is shown (0 collision, 1 navigation), as the backend tells it.</summary>
    public async Task<JsonElement?> LayerHitAsync(int kind, ViewRay ray)
    {
        var layer = _pieces[kind];
        if (!layer.Shown || layer.All == null) return null;
        Vector3 from = FlyCamera.ToGame(ray.Origin), along = FlyCamera.ToGame(ray.Direction);
        bool Meets(int i)
        {
            float first = 0, last = 2000;
            for (int k = 0; k < 3; k++)
            {
                float lo = layer.All[i].Min[k] - 1, hi = layer.All[i].Max[k] + 1;
                if (MathF.Abs(along[k]) < 1e-6f) { if (from[k] < lo || from[k] > hi) return false; continue; }
                float a = (lo - from[k]) / along[k], b = (hi - from[k]) / along[k];
                first = MathF.Max(first, MathF.Min(a, b));
                last = MathF.Min(last, MathF.Max(a, b));
            }
            return first <= last;
        }
        var offsets = layer.Near.Where(p => p.Value.Corners != null && Meets(p.Key)).Select(p => layer.All[p.Key].Offset).ToArray();
        if (offsets.Length == 0) return null;
        var answer = await _client.AskAsync("layer-hit", new { kind = Kinds[kind], offsets, from = new[] { from.X, from.Y, from.Z }, along = new[] { along.X, along.Y, along.Z }, edits = LayerEdits?.Invoke() ?? new object() });
        var told = JsonDocument.Parse(answer).RootElement;
        return told.ValueKind == JsonValueKind.Object ? told : null;
    }

    private void StreamPieces(int kind, Vector3 eye)
    {
        var layer = _pieces[kind];
        if (!layer.Shown) return;
        if (layer.All == null)
        {
            if (!layer.Asked) _ = ReadLayerAsync(kind);
            return;
        }
        var at = FlyCamera.ToGame(eye);
        float Distance(int i) => Vector3.Distance(at, Vector3.Clamp(at, layer.All[i].Min, layer.All[i].Max));
        foreach (var (i, p) in layer.Near.Where(p => p.Value.Corners != null && Distance(p.Key) > PiecesDrop).ToList())
        {
            p.Corners!.Dispose();
            layer.Near.Remove(i);
            Dirty = true;
        }
        if (layer.Near.Values.Count(p => p.Asked) >= 3) return;
        // drawn as they were until they are read again
        foreach (int i in layer.Near.Where(p => p.Value is { Old: true, Asked: false }).Select(p => p.Key).OrderBy(Distance).Take(3).ToList()) _ = ReadPieceAsync(kind, i);
        foreach (int i in Enumerable.Range(0, layer.All.Length).Where(i => !layer.Near.ContainsKey(i) && Distance(i) < PiecesWithin).OrderBy(Distance).Take(3).ToList()) _ = ReadPieceAsync(kind, i);
    }

    private async Task ReadLayerAsync(int kind)
    {
        var layer = _pieces[kind];
        layer.Asked = true;
        try
        {
            var b = await _client.AskAsync("shapes", new { kind = Kinds[kind] });
            layer.All = Enumerable.Range(0, b.Length / 32).Select(i => ((ulong)BitConverter.ToDouble(b, i * 32),
                MemoryMarshal.Read<Vector3>(b.AsSpan(i * 32 + 8)), MemoryMarshal.Read<Vector3>(b.AsSpan(i * 32 + 20)))).ToArray();
        }
        catch (ToolException ex)
        {
            layer.Shown = false;
            Wrong = ex.Message;
        }
        finally { layer.Asked = false; }
    }

    private async Task ReadPieceAsync(int kind, int i)
    {
        var layer = _pieces[kind];
        if (!layer.Near.TryGetValue(i, out var piece)) piece = layer.Near[i] = new Piece();
        piece.Asked = true;
        piece.Old = false;
        try
        {
            var edits = LayerEdits?.Invoke();
            ulong offset = layer.All![i].Offset;
            var b = await _client.AskAsync("shape", edits == null ? (object)new { kind = Kinds[kind], offset } : new { kind = Kinds[kind], offset, edits });
            if (_gone) return;
            var corners = b.Length == 0 ? null : await Task.Run(() => _renderer.Fixed(b));
            if (_gone || !layer.Near.TryGetValue(i, out var still) || still != piece)
            {
                corners?.Dispose();
                return;
            }
            piece.Corners?.Dispose();
            piece.Corners = corners;
            piece.Count = b.Length / 16;
        }
        catch (Exception ex) when (ex is ToolException or SharpDX.SharpDXException) { App.Log($"map piece: {ex.Message}"); }
        finally
        {
            piece.Asked = false;
            Dirty = true;
        }
    }

    public void Dispose()
    {
        _gone = true;
        foreach (var m in _models.Values) m?.Dispose();
        foreach (var t in _textures.Values) t.View?.Dispose();
        foreach (var p in _pieces.SelectMany(l => l.Near.Values)) p.Corners?.Dispose();
        _models.Clear();
        _shown.Clear();
    }
}
