using System.Globalization;
using System.Numerics;
using System.Text;
using System.Xml;
using System.Xml.Linq;

namespace GTA6TechStudio.Services.World;

/// <summary>A point of the road graph the game's traffic drives along, in the game's space (Z up).</summary>
public sealed class RoadNode
{
    public required int Tile { get; init; }
    public required int Index { get; init; }
    public required Vector3 Stock { get; init; }
    public Vector3 Position { get; set; }
    /// <summary>The 8 bytes of its flags, as the file has them (hex).</summary>
    public required string Flags { get; init; }
    public required XElement Place { get; init; }
    public string Name => $"{Tile}:{Index}";
}

/// <summary>A way from one node to another, kept in the file of the node it starts at.</summary>
public sealed class RoadLink
{
    public required (int Tile, int Index) From { get; init; }
    public required (int Tile, int Index) To { get; init; }
    public required int LanesTo { get; init; }
    public required int LanesFrom { get; init; }
    public required XElement Length { get; init; }
}

/// <summary>
/// The traffic's road nodes, for moving them (KNOWLEDGE.md, "Traffic"). They are in 512 m tiles,
/// levels.rpf/levels/americas/road_nodes.rpf/nodes&lt;row × 60 + column&gt;.zmt, edited in the form vicerpf converts them
/// to (XML). A node is at its own tile and index; a link's length is the distance between its nodes in whole metres, as
/// the game's are (run rd3, 2026-12-18: with three nodes moved off the road, a scooter left the road there).
/// The game also has a coarser graph of the whole map (b5ba1e807ba60bba.zmt); it is left as it is.
/// </summary>
public sealed class RoadNodes
{
    public const string Folder = "levels.rpf/levels/americas/road_nodes.rpf/";
    private const string At = "_0x0C928991", Me = "_0x65F1B6A3", Area = "_0x9E70E58E", Number = "_0x3DBCF2F4", FlagsTag = "_0x4B621302";
    private const string LinkFrom = "_0xA0227AD4", LinkTo = "_0x888306FE", LengthTag = "_0x75B2CEA8", LanesToTag = "_0x5E323133", LanesFromTag = "_0xD85153A7";

    private sealed class TileFile
    {
        public required GameFile File { get; init; }
        public required XDocument Xml { get; init; }
        public List<RoadNode> Nodes { get; } = new();
        public List<RoadLink> Links { get; } = new();
        public bool Changed;
    }

    private readonly Dictionary<int, TileFile?> _tiles = new();
    private readonly Dictionary<(int, int), RoadNode> _nodes = new();
    private readonly Stack<(RoadNode Node, Vector3 From, Vector3 To)> _undo = new(), _redo = new();
    private HashSet<string>? _known;

    public event Action? Altered;
    public bool Unsaved { get; private set; }
    /// <summary>How many steps can be undone, and done again.</summary>
    public (int Undo, int Redo) Steps => (_undo.Count, _redo.Count);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public IEnumerable<RoadNode> Nodes => _tiles.Values.Where(t => t != null).SelectMany(t => t!.Nodes);
    public IEnumerable<RoadLink> Links => _tiles.Values.Where(t => t != null).SelectMany(t => t!.Links);
    public IEnumerable<RoadNode> Moved => Nodes.Where(n => n.Position != n.Stock);
    public RoadNode? Find(int tile, int index) => _nodes.GetValueOrDefault((tile, index));

    /// <summary>The tile a place of the game is in: 512 m squares, 60 to a row, from (-15360, -20480).</summary>
    public static int TileAt(float x, float y) => (int)MathF.Floor((y + 20480) / 512) * 60 + (int)MathF.Floor((x + 15360) / 512);

    /// <summary>Forgets what was read: the mod's files are read again.</summary>
    public void Clear()
    {
        _tiles.Clear();
        _nodes.Clear();
        _undo.Clear();
        _redo.Clear();
        Unsaved = false;
        Altered?.Invoke();
    }

    /// <summary>Reads the tile a place is in and the eight around it (a link may end in the next one).</summary>
    public async Task LoadAroundAsync(float x, float y, string modFolder)
    {
        int centre = TileAt(x, y);
        foreach (int dy in new[] { 0, -1, 1 })
            foreach (int dx in new[] { 0, -1, 1 })
                await TileAsync(centre + dy * 60 + dx, modFolder);
    }

    private async Task TileAsync(int id, string modFolder)
    {
        if (_tiles.ContainsKey(id)) return;
        _known ??= (await GameFiles.AllAsync()).Select(r => r.Path).Where(p => p.StartsWith(Folder, StringComparison.OrdinalIgnoreCase)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        string entry = $"{Folder}nodes{id}.zmt";
        if (!_known.Contains(entry))
        {
            _tiles[id] = null;
            return;
        }
        var file = await GameFiles.OpenAsync(entry);
        if (_tiles.ContainsKey(id)) return;
        var mine = file.In(modFolder);
        var stock = await Task.Run(() => XDocument.Load(file.Stock, LoadOptions.PreserveWhitespace));
        var xml = File.Exists(mine) ? await Task.Run(() => XDocument.Load(mine, LoadOptions.PreserveWhitespace)) : new XDocument(stock);
        var stockAt = Places(stock).ToDictionary(p => p.Key, p => p.At);
        var tile = new TileFile { File = file, Xml = xml };
        foreach (var item in xml.Root!.Descendants("Item"))
        {
            if (item.Element(At) is { } place && Address(item.Element(Me)) is { } me)
            {
                var now = Vector(place.Value);
                var node = new RoadNode { Tile = me.Tile, Index = me.Index, Stock = stockAt.GetValueOrDefault(me, now), Position = now, Flags = item.Element(FlagsTag)?.Value ?? "", Place = place };
                tile.Nodes.Add(node);
                _nodes[me] = node;
            }
            else if (Address(item.Element(LinkFrom)) is { } from && Address(item.Element(LinkTo)) is { } to && item.Element(LengthTag) is { } length)
                tile.Links.Add(new RoadLink { From = from, To = to, Length = length, LanesTo = Int(item.Element(LanesToTag)), LanesFrom = Int(item.Element(LanesFromTag)) });
        }
        _tiles[id] = tile;
        Altered?.Invoke();
    }

    private static IEnumerable<((int Tile, int Index) Key, Vector3 At)> Places(XDocument xml) =>
        xml.Root!.Descendants("Item").Where(i => i.Element(At) != null && Address(i.Element(Me)) != null).Select(i => (Address(i.Element(Me))!.Value, Vector(i.Element(At)!.Value)));

    private static (int Tile, int Index)? Address(XElement? e) =>
        e?.Element(Area) is { } a && e.Element(Number) is { } n && int.TryParse(a.Value, out int t) && int.TryParse(n.Value, out int i) ? (t, i) : null;

    private static int Int(XElement? e) => e != null && int.TryParse(e.Value, out int v) ? v : 0;

    private static Vector3 Vector(string text)
    {
        var p = text.Split(',').Select(s => float.Parse(s.Trim(), CultureInfo.InvariantCulture)).ToArray();
        return new Vector3(p[0], p[1], p[2]);
    }

    private static string Text(Vector3 v) => string.Join(", ", new[] { v.X, v.Y, v.Z }.Select(f => f.ToString("R", CultureInfo.InvariantCulture)));

    /// <summary>Moves a node; the links to and from it in the tiles read get its new length. Read the tiles around it first.</summary>
    public void Move(RoadNode node, Vector3 to, bool step = true)
    {
        if (node.Position == to) return;
        if (step)
        {
            _undo.Push((node, node.Position, to));
            _redo.Clear();
        }
        Put(node, to);
    }

    private void Put(RoadNode node, Vector3 to)
    {
        node.Position = to;
        node.Place.Value = Text(to);
        _tiles[node.Tile]!.Changed = true;
        var key = (node.Tile, node.Index);
        foreach (var tile in _tiles.Values.Where(t => t != null))
            foreach (var link in tile!.Links.Where(l => l.From == key || l.To == key))
                if (Find(link.From.Tile, link.From.Index) is { } a && Find(link.To.Tile, link.To.Index) is { } b)
                {
                    link.Length.Value = ((int)MathF.Round(Vector3.Distance(a.Position, b.Position), MidpointRounding.AwayFromZero)).ToString(CultureInfo.InvariantCulture);
                    tile.Changed = true;
                }
        Unsaved = true;
        Altered?.Invoke();
    }

    public void Undo()
    {
        if (_undo.TryPop(out var s)) { _redo.Push(s); Put(s.Node, s.From); }
    }

    public void Redo()
    {
        if (_redo.TryPop(out var s)) { _undo.Push(s); Put(s.Node, s.To); }
    }

    /// <summary>Writes the tiles that changed into the mod; a tile that is the game's again is taken out of it.</summary>
    public async Task SaveAsync(string modFolder)
    {
        var changed = _tiles.Values.Where(t => t is { Changed: true }).Select(t => t!).ToList();
        if (changed.Count == 0) return;
        // written as they are now: what is moved meanwhile stays unsaved
        var now = changed.Select(t => (Tile: t, Xml: new System.Xml.Linq.XDocument(t.Xml), Stock: t.Nodes.All(n => n.Position == n.Stock) && Same(t))).ToList();
        foreach (var tile in changed) tile.Changed = false;
        _written = changed;
        Unsaved = false;
        try { await ProjectFolder.ReplaceAsync(modFolder, true, stage => Task.Run(() =>
        {
            foreach (var (tile, xml, stock) in now)
            {
                var path = tile.File.In(stage);
                if (stock)
                {
                    if (File.Exists(path)) File.Delete(path);
                    // and the folders it leaves empty
                    for (var dir = Path.GetDirectoryName(path); dir != null && dir.Length > stage.Length && Directory.Exists(dir) && !Directory.EnumerateFileSystemEntries(dir).Any(); dir = Path.GetDirectoryName(dir))
                        Directory.Delete(dir);
                    continue;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                using var s = new StreamWriter(path, false, new UTF8Encoding(false));
                using var w = XmlWriter.Create(s, new XmlWriterSettings { Indent = false, Encoding = new UTF8Encoding(false), NewLineHandling = NewLineHandling.None });
                xml.Save(w);
            }
        })); }
        catch
        {
            NotSaved();
            throw;
        }
    }

    private List<TileFile> _written = new();

    /// <summary>What the last save wrote was given up: it is still to be saved.</summary>
    public void NotSaved()
    {
        foreach (var tile in _written) tile.Changed = true;
        if (_written.Count > 0) Unsaved = true;
    }

    /// <summary>Whether its lengths are the game's too.</summary>
    private static bool Same(TileFile tile)
    {
        var stock = XDocument.Load(tile.File.Stock);
        var lengths = stock.Root!.Descendants(LengthTag).Select(e => e.Value);
        return lengths.SequenceEqual(tile.Xml.Root!.Descendants(LengthTag).Select(e => e.Value));
    }
}
