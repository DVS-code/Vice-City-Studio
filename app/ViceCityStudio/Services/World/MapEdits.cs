using System.Globalization;
using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Xml;
using System.Xml.Linq;

namespace GTA6TechStudio.Services.World;

/// <summary>Where a map file has an object. <paramref name="Position"/> is the game's own place of it, in the game's space.</summary>
/// <param name="Kind">`entity`, or `instance` (one of a batch)</param>
public sealed record MapTarget(string File, string Kind, uint Archetype, float[] Position,
    // of what stands in an interior: the hash of its definition, which File (a type file) has, and the group of it (none: the interior's own list). Position is then the definition's.
    uint? Interior = null, int? Set = null,
    // of what stands for such a thing in a map file: where the interior is that it belongs to (the view's matrix, 16 numbers)
    float[]? Copy = null);

/// <summary>An object of the world that is changed, or new.</summary>
public sealed record MapEdit
{
    public Guid Id { get; init; } = Guid.NewGuid();
    public string Name { get; init; } = "";
    /// <summary>The number its model goes by (see the backend's model_key).</summary>
    public ulong Model { get; init; }
    public uint Archetype { get; init; }
    /// <summary>Where the game has it (Y up); null for one that is new.</summary>
    public Matrix4x4? Stock { get; init; }
    public Matrix4x4 Now { get; init; } = Matrix4x4.Identity;
    public bool Deleted { get; init; }
    /// <summary>Metres it is drawn within, when the game says.</summary>
    public float Far { get; init; }
    /// <summary>The stand-in this is, and the one that stands for this alone, in the world's tree; -1 for none.</summary>
    public int Node { get; init; } = -1;
    public int StandIn { get; init; } = -1;
    /// <summary>How often the game has the object at that place, the same way round: they look like one, and change together.</summary>
    public int Times { get; init; } = 1;
    /// <summary>The game has it there only for a part of the story or an event: its file is switched by the game's scripts.</summary>
    public bool Switched { get; init; }
    /// <summary>What is written: the object, and what stands in for it alone. Of a new one: the file it goes into.</summary>
    public List<MapTarget> Targets { get; init; } = new();
    /// <summary>Of a new one: a file that has the same model, which tells what the model needs.</summary>
    public string? Like { get; init; }
    /// <summary>Of a model of the user's own: its .glb in the mod's folder (the file's name there). See <see cref="OwnModels"/>.</summary>
    public string? Own { get; init; }

    /// <summary>Of what stands in an interior: where the interior is (Y up). The places here are the world's, those of its file the interior's own.</summary>
    public Matrix4x4? Placed { get; init; }

    /// <summary>A placement of the view as the object's file has it.</summary>
    public Matrix4x4 InFile(Matrix4x4 view)
    {
        var m = MapEdits.GameMatrix(view);
        return Placed is { } p && Matrix4x4.Invert(MapEdits.GameMatrix(p), out var back) ? m * back : m;
    }

    /// <summary>A placement of the view as a target's file has it.</summary>
    public Matrix4x4 InFile(MapTarget t, Matrix4x4 view) =>
        t.Interior != null ? InFile(view) : t.Copy is { Length: 16 } c ? InFile(view) * MapEdits.GameMatrix(WorldInterior.Read(c)) : MapEdits.GameMatrix(view);

    /// <summary>All of the model at the place are meant, however they are turned.</summary>
    [JsonIgnore] public bool AnyTurn { get; init; }

    [JsonIgnore] public bool IsNew => Stock == null;
    [JsonIgnore] public bool IsInstance => Targets.Count > 0 && Targets[0].Kind == "instance";
    [JsonIgnore] public bool IsChanged => IsNew ? !Deleted : Deleted || Stock != Now;

    /// <summary>The mark of a new object in its file: 8 bytes, as the files have them.</summary>
    [JsonIgnore] public string Mark => Convert.ToHexString(Id.ToByteArray(), 0, 8).ToLowerInvariant();
}

/// <summary>
/// The changes to the world in the mod that is open. They are kept in map.json beside the mod's files, and written into the
/// map files (.zmap) as vicerpf gives them: XML in which values may change and things may be added at the end of a list.
/// Nothing is ever taken out of a list, since files point at each other's objects by number: a deleted one goes under the map.
/// </summary>
public sealed class MapEdits
{
    public const string FileName = "map.json";
    private const float Under = 400;   // metres

    private static readonly JsonSerializerOptions Json = new()
    {
        WriteIndented = true, PropertyNamingPolicy = JsonNamingPolicy.CamelCase, DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, Converters = { new MatrixJson() }
    };

    private sealed class MatrixJson : JsonConverter<Matrix4x4>
    {
        public override Matrix4x4 Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options)
        {
            var m = JsonSerializer.Deserialize<float[]>(ref reader)!;
            if (m.Length != 12) throw new JsonException("a placement has 12 numbers");
            return new(m[0], m[1], m[2], 0, m[3], m[4], m[5], 0, m[6], m[7], m[8], 0, m[9], m[10], m[11], 1);
        }

        public override void Write(Utf8JsonWriter writer, Matrix4x4 m, JsonSerializerOptions options)
        {
            writer.WriteStartArray();
            foreach (var v in new[] { m.M11, m.M12, m.M13, m.M21, m.M22, m.M23, m.M31, m.M32, m.M33, m.M41, m.M42, m.M43 }) writer.WriteNumberValue(v);
            writer.WriteEndArray();
        }
    }

    private List<MapEdit> _all = new();
    private readonly Stack<List<MapEdit>> _undo = new(), _redo = new();

    public event Action? Altered;

    public IReadOnlyList<MapEdit> All => _all;
    public IEnumerable<MapEdit> Changed => _all.Where(e => e.IsChanged);
    /// <summary>How many steps can be undone, and done again.</summary>
    public (int Undo, int Redo) Steps => (_undo.Count, _redo.Count);
    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public bool Unsaved { get; private set; }

    public MapEdit? Find(Guid id) => _all.FirstOrDefault(e => e.Id == id);

    /// <summary>The change of what the game has at a place.</summary>
    public MapEdit? Of(ulong model, Vector3 stockAt) => _all.FirstOrDefault(e => e.Stock is { } s && e.Model == model && Vector3.DistanceSquared(s.Translation, stockAt) < 1e-4f);

    /// <summary>Puts a change in place of the one with its id, or adds it.</summary>
    public void Set(MapEdit edit)
    {
        Step();
        int at = _all.FindIndex(e => e.Id == edit.Id);
        if (at >= 0) _all[at] = edit;
        else _all.Add(edit);
        Touched();
    }

    /// <summary>Adds several new objects as one step.</summary>
    public void Add(IReadOnlyCollection<MapEdit> edits)
    {
        Step();
        _all.AddRange(edits);
        Touched();
    }

    /// <summary>Changes and adds several as one step.</summary>
    public void Put(IReadOnlyCollection<MapEdit> edits, IReadOnlySet<Guid> gone)
    {
        Step();
        _all.RemoveAll(e => gone.Contains(e.Id));
        foreach (var e in edits)
            if (_all.FindIndex(x => x.Id == e.Id) is var at and >= 0) _all[at] = e;
            else _all.Add(e);
        Touched();
    }

    /// <summary>For what is shown while it is dragged: no step to undo. Null takes it out.</summary>
    public void Swap(Guid id, MapEdit? edit)
    {
        int at = _all.FindIndex(e => e.Id == id);
        if (at >= 0) _all.RemoveAt(at);
        if (edit != null) _all.Insert(at >= 0 ? at : _all.Count, edit);
    }

    public void Forget(Guid id)
    {
        Step();
        _all.RemoveAll(e => e.Id == id);
        Touched();
    }

    /// <summary>
    /// An interior the world has several times is changed in all of them at once: its changes are shown in the one gone to. No step to undo.
    /// </summary>
    public void Bring(uint interior, Matrix4x4 placed)
    {
        MapEdit There(MapEdit e)
        {
            if (e.Placed is not { } was || was == placed || e.Targets.FirstOrDefault()?.Interior != interior || !Matrix4x4.Invert(was, out var back)) return e;
            return e with { Placed = placed, Now = e.Now * back * placed, Stock = e.Stock is { } s ? s * back * placed : null };
        }
        if (!_all.Concat(_undo.Concat(_redo).SelectMany(l => l)).Any(e => !ReferenceEquals(There(e), e))) return;
        _all = _all.Select(There).ToList();
        foreach (var stack in new[] { _undo, _redo })
        {
            var lists = stack.Reverse().Select(l => l.Select(There).ToList()).ToList();
            stack.Clear();
            lists.ForEach(stack.Push);
        }
        Altered?.Invoke();
    }

    private void Step()
    {
        _undo.Push(_all.ToList());
        _redo.Clear();
    }

    private void Touched()
    {
        Unsaved = true;
        Altered?.Invoke();
    }

    public void Undo() => Swap(_undo, _redo);
    public void Redo() => Swap(_redo, _undo);

    private void Swap(Stack<List<MapEdit>> from, Stack<List<MapEdit>> to)
    {
        if (!from.TryPop(out var was)) return;
        to.Push(_all);
        _all = was;
        Touched();
    }

    // ---------- the mod's folder ----------

    /// <summary>
    /// A list the editor keeps in the mod; a new one when there is none. One that can't be read is an error, or it would
    /// pass for a mod without changes and the next save would write over it.
    /// </summary>
    internal static T Kept<T>(string folder, string name, JsonSerializerOptions? options = null, string what = "map") where T : new()
    {
        var file = Path.Combine(folder, name);
        if (!File.Exists(file)) return new();
        try { return JsonSerializer.Deserialize<T>(File.ReadAllText(file), options) ?? throw new JsonException("it is empty"); }
        catch (Exception ex) when (ex is JsonException or IOException)
        {
            App.Log($"{file}: {ex.Message}");
            throw new ToolException($"This mod's {name} is damaged, so its {what} can't be saved until you repair or delete that file.");
        }
    }

    private static List<MapEdit> Read(string folder) => Kept<List<MapEdit>>(folder, FileName, Json);

    /// <summary>Why the mod's changes aren't shown: its list can't be read. No save writes over it.</summary>
    public string? Damaged { get; private set; }

    public void Load(string folder)
    {
        (_all, Damaged) = (new(), null);
        try { _all = Read(folder); }
        catch (ToolException ex) { Damaged = ex.Message; }
        _undo.Clear();
        _redo.Clear();
        Unsaved = false;
        Altered?.Invoke();
    }

    /// <summary>What the last save wrote was given up: it is still to be saved.</summary>
    public void NotSaved() => Unsaved = true;

    /// <summary>Writes the changes into the mod's map files. What was changed before and isn't now becomes the game's again.</summary>
    public async Task SaveAsync(string folder)
    {
        // what is changed while this is written stays unsaved
        Unsaved = false;
        try { await ProjectFolder.ReplaceAsync(folder, true, WriteAsync); }
        catch { Unsaved = true; throw; }
    }

    private async Task WriteAsync(string folder)
    {
        var saved = Read(folder).Where(e => e.IsChanged).ToList();
        var ours = _all.Where(e => e.IsChanged).ToList();
        var (donors, freed) = await OwnModels.AssignAsync(folder, ours);
        var clock = System.Diagnostics.Stopwatch.StartNew();
        void Took(string what) { if (clock.ElapsedMilliseconds > 300) App.Log($"map save: {what} {clock.ElapsedMilliseconds} ms"); clock.Restart(); }
        // the donors' own placements go (and a freed one's come back: it was among the edits before)
        var before = saved.Concat(OwnModels.Removals(freed.Concat(donors.Values))).ToList();
        var now = ours.Concat(OwnModels.Removals(donors.Values)).ToList();
        // the game's files that new things are taken from: often the same one for many
        var likes = new Dictionary<string, MapFile>();
        async Task<MapFile> StockAsync(string entry)
        {
            if (likes.TryGetValue(entry, out var known)) return known;
            var stock = (await GameFiles.OpenAsync(entry)).Stock;
            return likes[entry] = await Task.Run(() => new MapFile(stock));
        }
        var paths = before.Concat(now).SelectMany(e => e.Targets).Select(t => t.File).Distinct().ToList();
        // asked for together they are read out of the game together
        await Task.WhenAll(paths.Select(GameFiles.OpenAsync));
        Took($"reading {paths.Count} files out of the game:");
        foreach (var path in paths)
        {
            var file = await GameFiles.OpenAsync(path);
            var mine = file.In(folder);
            var (stock, map) = await Task.Run(() => (new MapFile(file.Stock), new MapFile(File.Exists(mine) ? mine : file.Stock)));
            Took($"reading {file.Name}");
            foreach (var e in before)
                foreach (var t in e.Targets.Where(t => t.File == path))
                {
                    var (its, theirs) = (map.For(t), stock.For(t));
                    if (e.IsNew || t.Interior != null) its.Remove(e.Mark, theirs);
                    if (!e.IsNew)
                        foreach (int at in theirs.IndicesOf(t, e.AnyTurn ? null : e.InFile(t, e.Stock!.Value))) its.Restore(t, at, theirs);
                }
            foreach (var e in now)
                foreach (var t in e.Targets.Where(t => t.File == path))
                    if (t.Interior != null) await InsideAsync(e, t, map.For(t), stock.For(t));
                    else if (e.IsNew && e.Own != null)
                    {
                        if (donors.TryGetValue(e.Name, out var donor))
                        {
                            // A donor can be known only in the map sectors that load its metadata archive. Copy that
                            // map's resource dependencies along with the donor model identity, or the game drops the
                            // new entity in a sector that doesn't otherwise load the donor's type file.
                            var donorTarget = donor.Placements.SelectMany(p => p.Targets).FirstOrDefault()
                                ?? throw new ToolException($"No original map placement is available for own model donor {donor.Name}.");
                            var like = await StockAsync(donorTarget.File);
                            App.Log($"own model {e.Name}: adding donor {donor.Name} using map dependencies from {donorTarget.File}");
                            map.Add(e.Mark, Vehicles.Joaat(donor.Name), GameMatrix(e.Now), e.Far, like);
                        }
                        else
                        {
                            // each material of the model is a piece of its own, all placed alike
                            var pieces = await OwnModels.PieceNamesAsync(folder, e.Name, e.Own, true);
                            for (int k = 0; k < pieces.Count; k++) map.AddOwn(MapFile.PieceMark(e.Mark, k), pieces[k], GameMatrix(e.Now), e.Far);
                        }
                    }
                    else if (e.IsNew)
                    {
                        var like = await StockAsync(e.Like ?? path);
                        map.Add(e.Mark, e.Archetype, GameMatrix(e.Now), e.Far, like);
                    }
                    else
                    {
                        var all = stock.IndicesOf(t, e.AnyTurn ? null : e.InFile(t, e.Stock!.Value));
                        if (all.Count == 0) throw new ToolException($"{e.Name} isn't in {file.Name} any more: the game was updated. Undo this change to go on.");
                        foreach (int at in all)
                        {
                            var was = stock.Matrix(t, at);
                            var to = e.Deleted ? was * Matrix4x4.CreateTranslation(0, 0, -Under) : Moved(was, e.InFile(t, e.Stock!.Value), e.InFile(t, e.Now));
                            map.Place(t, at, to, !e.Deleted);
                        }
                    }
            Took($"changing {file.Name}");
            await Task.Run(() =>
            {
                if (map.Same(stock))
                {
                    if (File.Exists(mine)) File.Delete(mine);
                }
                else
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(mine)!);
                    map.Save(mine);
                }
            });
            Took($"writing {file.Name}");
        }
        // a change to something in an interior's definition: the same list and marks as a map file's, and what is new belongs to a room
        async Task InsideAsync(MapEdit e, MapTarget t, MapFile map, MapFile stock)
        {
            if (e.IsNew && e.Own != null)
            {
                if (donors.ContainsKey(e.Name)) throw new ToolException("Own models in an interior need to be add-ons: turn off taking over props in Game Setup.");
                var pieces = await OwnModels.PieceNamesAsync(folder, e.Name, e.Own, true);
                for (int k = 0; k < pieces.Count; k++) map.AddOwn(MapFile.PieceMark(e.Mark, k), pieces[k], e.InFile(e.Now), e.Far);
                return;
            }
            if (e.IsNew)
            {
                map.AddCopy(e.Mark, stock.Find(t.Interior!.Value, e.Archetype), e.InFile(e.Now));
                return;
            }
            var all = stock.IndicesOf(t, e.InFile(e.Stock!.Value));
            if (all.Count == 0) throw new ToolException($"{e.Name} isn't in {Path.GetFileName(t.File)} any more: the game was updated. Undo this change to go on.");
            for (int k = 0; k < all.Count; k++)
            {
                var was = stock.Matrix(t, all[k]);
                var under = was * Matrix4x4.CreateTranslation(0, 0, -Under);
                var to = e.Deleted ? under : Moved(was, e.InFile(e.Stock!.Value), e.InFile(e.Now));
                // the game draws a thing with its room, and it can't be taken out of that room's list: a new one goes into the other room
                bool leaves = !e.Deleted && t.Set == null && stock.LeavesRoom(all[k], to.Translation);
                map.Place(t, all[k], leaves ? under : to, false);
                if (leaves) map.AddCopy(MapFile.PieceMark(e.Mark, k), stock.Item(all[k]), to);
            }
        }
        await OwnModels.SaveAsync(folder, saved, ours, donors, freed);
        var list = Path.Combine(folder, FileName);
        if (ours.Count > 0)
        {
            Directory.CreateDirectory(folder);
            await File.WriteAllTextAsync(list, JsonSerializer.Serialize(ours, Json));
        }
        else if (File.Exists(list)) File.Delete(list);
    }

    /// <summary>Where something goes that stands with what went from one place to another.</summary>
    private static Matrix4x4 Moved(Matrix4x4 what, Matrix4x4 from, Matrix4x4 to)
    {
        if (Near(what, from)) return to;
        // about the object itself, for the sake of the digits
        var at = Matrix4x4.CreateTranslation(-from.Translation);
        var back = Matrix4x4.CreateTranslation(from.Translation);
        return Matrix4x4.Invert(from * at, out var inverse) ? what * at * inverse * (to * at) * back : what;
    }

    /// <summary>The same place, turned and sized the same way.</summary>
    public static bool Near(Matrix4x4 a, Matrix4x4 b) =>
        Vector3.Distance(a.Translation, b.Translation) < 0.01f && MathF.Abs(a.M11 - b.M11) + MathF.Abs(a.M12 - b.M12) + MathF.Abs(a.M22 - b.M22) + MathF.Abs(a.M33 - b.M33) + MathF.Abs(a.M31 - b.M31) < 0.01f;

    private static readonly Matrix4x4 YUp = new(1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1);   // (x, y, z) to (x, z, -y)

    /// <summary>A placement in the game's space (Z up), from one in the view's.</summary>
    public static Matrix4x4 GameMatrix(Matrix4x4 view) => YUp * view * Matrix4x4.Transpose(YUp);

    public static Matrix4x4 ViewMatrix(Matrix4x4 game) => Matrix4x4.Transpose(YUp) * game * YUp;
}

/// <summary>A map file as XML.</summary>
public sealed class MapFile
{
    // the names the game's files have as hashes
    private const string Entities = "_0xCCAB9307", Batches = "_0x9920DC29", BatchList = "_0xD3AF3360", Instances = "_0x1C080BB9", Rows = "_0x7EE6CC43", Corners = "_0x6ECEBA6E",
        ArchetypeHash = "_0xA023A02C", ModelId = "_0xC8A7B90A", ScaleXY = "_0x9CA32637", ScaleZ = "_0x10FB7C42", Parent = "_0xD89231BD", ParentObject = "_0xE74C3C23", DrawDistance = "_0xBF74DFA7",
        ChildDistance = "_0xCA974BCD", Children = "_0xA687AC89", Level = "_0x6C8F1715", Needs = "_0x75D16ADF", NeedIds = "_0x86AAB4BF", OneOverScale = "_0x95D3A60C",
        StreamMin = "_0xDD22821F", StreamMax = "_0xA22EA335", BoxMin = "_0x1C75BCF1", BoxMax = "_0x6D074437";

    /// <summary>The flags most of the game's objects have.</summary>
    private const string PlainFlags = "1573008";

    // of an interior's definition: the list it is in, its rooms and its groups
    private const string Definitions = "_0x018A3B1B", Definition = "_0x10506455", Rooms = "_0xCD20D7A8", RoomMin = "_0xD9EF8236", RoomMax = "_0xE78AA618", InRoom = "_0x8E05312C", Sets = "_0x45BCB930";

    private readonly XDocument _xml;
    /// <summary>What has the list of objects: the file, or an interior's definition or a group of it.</summary>
    private XElement Root { get; }
    private readonly Dictionary<(uint, int?), MapFile> _inside = new();

    public MapFile(string path)
    {
        _xml = XDocument.Load(path, LoadOptions.PreserveWhitespace);
        Root = _xml.Root!;
    }

    private MapFile(XDocument xml, XElement root) => (_xml, Root) = (xml, root);

    /// <summary>What of this file has the list the target is in: the file itself, or an interior of it.</summary>
    public MapFile For(MapTarget t)
    {
        if (t.Interior is not { } archetype) return this;
        if (_inside.TryGetValue((archetype, t.Set), out var known)) return known;
        var one = _xml.Root!.Element(Definitions)?.Elements("Item").FirstOrDefault(i => i.Attribute("type")?.Value == Definition && i.Element("name")?.Value.Trim() is { Length: > 2 } n && Convert.ToUInt32(n[2..], 16) == archetype)
            ?? throw new ToolException("The interior isn't in its file any more: the game was updated.");
        if (t.Set is { } set) one = one.Element(Sets)?.Elements("Item").ElementAtOrDefault(set) ?? throw new ToolException("The interior's file has changed: the game was updated.");
        return _inside[(archetype, t.Set)] = new MapFile(_xml, one);
    }

    /// <summary>An object of a model in an interior, in its own list or a group's.</summary>
    public XElement Find(uint interior, uint archetype)
    {
        var one = For(new MapTarget("", "entity", archetype, Array.Empty<float>(), interior)).Root;
        return one.Element(Entities)?.Elements("Item").Concat(one.Element(Sets)?.Elements("Item").SelectMany(s => s.Element(Entities)?.Elements("Item") ?? []) ?? []).FirstOrDefault(i => Hash(i) == archetype)
            ?? throw new ToolException("An interior only takes models it has already, or models of your own.");
    }

    public XElement Item(int i) => Entity(i);

    private List<(XElement List, Vector3 Lo, Vector3 Hi)>? _rooms;
    private List<(XElement List, Vector3 Lo, Vector3 Hi)> AllRooms => _rooms ??= Root.Element(Rooms)?.Elements("Item").Where(r => r.Element(InRoom) != null).Select(r =>
    {
        float[] a = Numbers(r.Element(RoomMin)!), b = Numbers(r.Element(RoomMax)!);
        return (r.Element(InRoom)!, new Vector3(a[0], a[1], a[2]), new Vector3(b[0], b[1], b[2]));
    }).ToList() ?? new();

    private static bool Holds((XElement List, Vector3 Lo, Vector3 Hi) r, Vector3 at) => Vector3.Clamp(at, r.Lo, r.Hi) == at;

    /// <summary>The smallest room a place is in, or the nearest one.</summary>
    private int RoomOf(Vector3 at)
    {
        var real = AllRooms.Select((r, i) => (r, i, Size: (r.Hi.X - r.Lo.X) * (r.Hi.Y - r.Lo.Y) * (r.Hi.Z - r.Lo.Z))).Where(x => x.Size > 0.001f).ToList();
        if (real.Count == 0) return AllRooms.Count - 1;
        var inside = real.Where(x => Holds(x.r, at)).ToList();
        return inside.Count > 0 ? inside.MinBy(x => x.Size).i : real.MinBy(x => Vector3.Distance(at, Vector3.Clamp(at, x.r.Lo, x.r.Hi))).i;
    }

    private static bool Has(XElement list, int index) => list.Elements("Item").Any(i => i.Value.Trim() == index.ToString(CultureInfo.InvariantCulture));

    /// <summary>Whether an object would stand in another room than the ones that have it.</summary>
    public bool LeavesRoom(int index, Vector3 at)
    {
        var its = AllRooms.Where(r => Has(r.List, index)).ToList();
        if (its.Count == 0 || its.Any(r => Holds(r, at))) return false;
        return !its.Any(r => r.List == AllRooms[RoomOf(at)].List);
    }

    /// <summary>Puts a copy of an object of an interior at the end of the list, and into its room.</summary>
    public void AddCopy(string mark, XElement source, Matrix4x4 m)
    {
        TakeOut(mark);
        var item = new XElement(source);
        item.Element("ID")!.Value = mark;
        SetEntity(item, m);
        Append(item, m.Translation);
    }

    private void Append(XElement item, Vector3 at)
    {
        List.Elements("Item").Last().AddAfterSelf(new XText("\n    "), item);
        Count(List);
        if (AllRooms.Count == 0) return;
        var room = AllRooms[RoomOf(at)].List;
        room.Add(new XElement("Item", (List.Elements("Item").Count() - 1).ToString(CultureInfo.InvariantCulture)), new XText("\n    "));
        Count(room);
    }

    private XElement List => Root.Element(Entities) ?? throw new ToolException("This map file holds no objects.");

    private static string T(float v) => v.ToString("0.#######", CultureInfo.InvariantCulture);
    private static float F(string s) => float.Parse(s, CultureInfo.InvariantCulture);
    private static float[] Numbers(XElement e) => e.Value.Split(',').Select(v => F(v.Trim())).ToArray();
    private static string Text(params float[] v) => string.Join(", ", v.Select(T));
    private static uint Hash(XElement item) => item.Element(ArchetypeHash)?.Value is { Length: > 2 } s ? Convert.ToUInt32(s.Trim()[2..], 16) : 0;

    private IEnumerable<(XElement Batch, XElement One)> AllInstances() =>
        Root.Element(Batches)?.Element(BatchList)?.Elements("Item").SelectMany(b => b.Element(Instances)?.Elements("Item").Select(i => (b, i)) ?? Array.Empty<(XElement, XElement)>()) ?? Array.Empty<(XElement, XElement)>();

    private static Vector3 At(XElement instance)
    {
        var r = instance.Element(Rows)!.Elements("Item").Select(Numbers).ToArray();
        return new(r[0][3], r[1][3], r[2][3]);
    }

    private ILookup<(bool Entity, uint Archetype), (int I, Vector3 At)>? _places;

    /// <summary>
    /// The numbers of an object in its list, none when it isn't there. The game has some objects several times at one place:
    /// all that stand there as <paramref name="placed"/> are given, or all there are when none does (what stands in for an
    /// object is placed its own way) or it is null. Only for a file of the game, that nothing was changed in.
    /// </summary>
    public List<int> IndicesOf(MapTarget t, Matrix4x4? placed)
    {
        _places ??= List.Elements("Item").Select((e, i) => (Key: (true, Hash(e)), One: (i, Numbers(e.Element("position")!) is var p ? new Vector3(p[0], p[1], p[2]) : default)))
            .Concat(AllInstances().Select((x, i) => (Key: (false, Hash(x.Batch)), One: (i, At(x.One))))).ToLookup(x => x.Key, x => x.One);
        var at = new Vector3(t.Position[0], t.Position[1], t.Position[2]);
        var found = _places[(t.Kind == "entity", t.Archetype)].Select(x => (x.I, x.At, Away: Vector3.Distance(x.At, at))).Where(x => x.Away < 0.05f).OrderBy(x => x.Away).ToList();
        var there = found.Where(x => Vector3.Distance(x.At, found[0].At) < 0.01f).Select(x => x.I).ToList();
        if (there.Count < 2 || placed is not { } p) return there;
        var same = there.Where(i => MapEdits.Near(Matrix(t, i), p)).ToList();
        return same.Count > 0 ? same : there;
    }

    private XElement Entity(int i) => List.Elements("Item").ElementAt(i);

    /// <summary>The placement of an object, in the game's space.</summary>
    public Matrix4x4 Matrix(MapTarget t, int index)
    {
        if (t.Kind == "entity")
        {
            var e = Entity(index);
            float[] q = Numbers(e.Element("rotation")!), p = Numbers(e.Element("position")!);
            float xy = F(e.Element(ScaleXY)!.Value), z = F(e.Element(ScaleZ)!.Value);
            return Matrix4x4.CreateScale(xy, xy, z) * Matrix4x4.CreateFromQuaternion(Quaternion.Conjugate(new(q[0], q[1], q[2], q[3]))) * Matrix4x4.CreateTranslation(p[0], p[1], p[2]);
        }
        var r = AllInstances().ElementAt(index).One.Element(Rows)!.Elements("Item").Select(Numbers).ToArray();
        return new(r[0][0], r[1][0], r[2][0], 0, r[0][1], r[1][1], r[2][1], 0, r[0][2], r[1][2], r[2][2], 0, r[0][3], r[1][3], r[2][3], 1);
    }

    public void Place(MapTarget t, int index, Matrix4x4 m, bool grow)
    {
        if (t.Kind == "entity") SetEntity(Entity(index), m);
        else
        {
            var (batch, one) = AllInstances().ElementAt(index);
            var was = At(one);
            var rows = one.Element(Rows)!.Elements("Item").ToArray();
            rows[0].Value = Text(m.M11, m.M21, m.M31, m.M41);
            rows[1].Value = Text(m.M12, m.M22, m.M32, m.M42);
            rows[2].Value = Text(m.M13, m.M23, m.M33, m.M43);
            if (one.Element(OneOverScale) is { } over)
                over.Value = T(1 / MathF.Max(1e-4f, MathF.Max(new Vector3(m.M11, m.M12, m.M13).Length(), MathF.Max(new Vector3(m.M21, m.M22, m.M23).Length(), new Vector3(m.M31, m.M32, m.M33).Length()))));
            if (batch.Element("position") is { } at && Numbers(at) is var p && Vector3.Distance(new(p[0], p[1], p[2]), was) < 0.01f) at.Value = Text(m.M41, m.M42, m.M43);
            if (grow && batch.Element(Corners) is { } box)
            {
                // the corners about the batch: wide enough for where it is now, with the room it had about it before
                var ends = box.Elements().ToArray();
                if (ends.Length == 2) Grow(ends[0], ends[1], m.Translation, 8);
            }
        }
        if (grow) GrowFor(m.Translation, 0);
    }

    private static void SetEntity(XElement e, Matrix4x4 m)
    {
        Matrix4x4.Decompose(m, out var size, out var turn, out var at);
        turn = Quaternion.Conjugate(Quaternion.Normalize(turn));   // the files have it the other way round
        if (turn.W < 0) turn = -turn;
        e.Element("rotation")!.Value = Text(turn.X, turn.Y, turn.Z, turn.W);
        e.Element("position")!.Value = Text(at.X, at.Y, at.Z);
        e.Element(ScaleXY)!.Value = T((size.X + size.Y) / 2);
        e.Element(ScaleZ)!.Value = T(size.Z);
    }

    private static void Grow(XElement lo, XElement hi, Vector3 at, float room)
    {
        float[] a = Numbers(lo), b = Numbers(hi);
        if (a.Length < 3 || b.Length < 3) return;
        bool changed = false;
        for (int k = 0; k < 3; k++)
        {
            float v = k == 0 ? at.X : k == 1 ? at.Y : at.Z;
            if (v - room < a[k]) { a[k] = v - room; changed = true; }
            if (v + room > b[k]) { b[k] = v + room; changed = true; }
        }
        if (!changed) return;
        if (a.Length > 3) (a[3], b[3]) = (a[0], b[0]);   // the files repeat the first there
        lo.Value = Text(a);
        hi.Value = Text(b);
    }

    /// <summary>The file's boxes take in a place: the one of its objects, and the one it is loaded within.</summary>
    private void GrowFor(Vector3 at, float far)
    {
        if (Root.Element(BoxMin) is { } lo && Root.Element(BoxMax) is { } hi)
        {
            // how much farther the file is loaded than its objects stand
            float spare = Root.Element(StreamMin) is { } s ? MathF.Max(60, Numbers(lo)[0] - Numbers(s)[0]) : 60;
            Grow(lo, hi, at, 25);
            if (Root.Element(StreamMin) is { } a && Root.Element(StreamMax) is { } b) Grow(a, b, at, MathF.Max(far, MathF.Min(spare, 600)));
        }
    }

    public void Restore(MapTarget t, int index, MapFile stock)
    {
        if (t.Kind == "entity") Entity(index).ReplaceWith(new XElement(stock.Entity(index)));
        else
        {
            var (batch, one) = AllInstances().ElementAt(index);
            var (stockBatch, stockOne) = stock.AllInstances().ElementAt(index);
            foreach (var name in new[] { "position", Corners })
                if (batch.Element(name) is { } e && stockBatch.Element(name) is { } s) e.ReplaceWith(new XElement(s));
            one.ReplaceWith(new XElement(stockOne));
        }
        Shrink(stock);
    }

    /// <summary>The boxes as the game has them; what is changed still grows them again.</summary>
    private void Shrink(MapFile stock)
    {
        foreach (var name in new[] { StreamMin, StreamMax, BoxMin, BoxMax })
            if (Root.Element(name) is { } e && stock.Root.Element(name) is { } s) e.Value = s.Value;
    }

    /// <summary>Takes an object out that was added.</summary>
    /// <param name="stock">the file as the game has it: what it needs is that again</param>
    public void Remove(string mark, MapFile stock)
    {
        var marks = List.Elements("Item").Select(e => e.Element("ID")?.Value.Trim()).ToHashSet();
        // and the further pieces of an own model
        for (int k = 0; k < 64; k++)
            if (PieceMark(mark, k) is var piece && marks.Contains(piece)) TakeOut(piece);
        foreach (var name in new[] { Needs, NeedIds })
            if (Root.Element(name) is { } have && stock.Root.Element(name) is { } theirs) have.ReplaceWith(new XElement(theirs));
        Shrink(stock);
    }

    private void TakeOut(string mark)
    {
        var item = List.Elements("Item").FirstOrDefault(e => e.Element("ID")?.Value.Trim() == mark);
        if (item == null) return;
        if (AllRooms.Count > 0)
        {
            // only new ones are taken out, which are at the end: those after it move up by one
            int gone = item.ElementsBeforeSelf("Item").Count();
            foreach (var (list, _, _) in AllRooms)
                foreach (var one in list.Elements("Item").ToList())
                    if (int.Parse(one.Value, CultureInfo.InvariantCulture) is var i && i > gone) one.Value = (i - 1).ToString(CultureInfo.InvariantCulture);
                    else if (i == gone)
                    {
                        if (one.NextNode is XText after) after.Remove();
                        one.Remove();
                        Count(list);
                    }
        }
        if (item.PreviousNode is XText space) space.Remove();
        item.Remove();
        Count(List);
    }

    private static void Count(XElement list) => list.SetAttributeValue("n", list.Elements("Item").Count());

    /// <summary>Puts a new object at the end of the list: the copy of one that is there, as <paramref name="like"/> has the model.</summary>
    public void Add(string mark, uint archetype, Matrix4x4 m, float far, MapFile like)
    {
        var source = like.List.Elements("Item").FirstOrDefault(e => Hash(e) == archetype)
            ?? like.Root.Element(Batches)?.Element(BatchList)?.Elements("Item").FirstOrDefault(b => Hash(b) == archetype) ?? throw new ToolException("The model isn't in the map file it was found in.");
        Put(mark, source.Element(ModelId)!.Value, source.Element(ArchetypeHash)!.Value, m, far);

        // what has to be loaded for the model
        if (Root.Element(Needs) is { } needs && like.Root.Element(Needs) is { } theirs)
        {
            // each with its id in the list beside it
            var have = needs.Elements("Item").Select(e => e.Value.Trim()).ToHashSet();
            var ids = Root.Element(NeedIds)?.Attribute("items");
            var theirIds = like.Root.Element(NeedIds)?.Attribute("items")?.Value.Split(' ') ?? Array.Empty<string>();
            foreach (var (e, i) in theirs.Elements("Item").Select((e, i) => (e, i)).Where(x => have.Add(x.e.Value.Trim())).ToList())
            {
                if (ids == null || i >= theirIds.Length) throw new ToolException("The map file there can't take another model. Put it a little farther off.");
                needs.Add(new XText("  "), new XElement("Item", e.Value.Trim()), new XText("\n  "));
                ids.Value += " " + theirIds[i];
            }
            Count(needs);
        }
        GrowFor(m.Translation, far > 0 ? far : 150);
    }

    /// <summary>The mark of piece <paramref name="k"/> of a new own model (the first has the object's own mark).</summary>
    public static string PieceMark(string mark, int k) =>
        k == 0 ? mark : (ulong.Parse(mark, NumberStyles.HexNumber, CultureInfo.InvariantCulture) ^ ((ulong)k << 56 | 0x00A5_0000_0000_0000UL)).ToString("x16", CultureInfo.InvariantCulture);

    /// <summary>Puts a model of the user's own at the end of the list. It needs no other map file: its type file is always loaded.</summary>
    public void AddOwn(string mark, string name, Matrix4x4 m, float far)
    {
        Put(mark, OwnModels.ModelId(name), $"0x{Vehicles.Joaat(name):X8}", m, far);
        GrowFor(m.Translation, far > 0 ? far : 150);
    }

    private void Put(string mark, string model, string archetype, Matrix4x4 m, float far)
    {
        TakeOut(mark);
        var all = List.Elements("Item").ToList();
        var pattern = all.FirstOrDefault(e => e.Element(Level)?.Value == "5" && !e.Element("Extensions")!.HasElements)
            ?? all.FirstOrDefault(e => !e.Element("Extensions")!.HasElements) ?? throw new ToolException("The map file there has no object to go by. Put it a little farther off.");
        var item = new XElement(pattern);
        item.Element("ID")!.Value = mark;
        item.Element(ModelId)!.Value = model;
        item.Element(ArchetypeHash)!.Value = archetype;
        foreach (var (name, value) in new[] { (Parent, "-1"), (ParentObject, "-1"), (DrawDistance, far > 0 ? T(far) : "-1"), (ChildDistance, "0"), (Children, "0"), (Level, "5") })
            if (item.Element(name) is { } e) e.Value = value;
        // not those of the object it goes by: with bit 4 on the game leaves out the collision in the model, and nothing stands on it
        item.Element("flags")!.Value = PlainFlags;
        SetEntity(item, m);
        Append(item, m.Translation);
    }

    public bool Same(MapFile other)
    {
        static string Plain(XElement e) => string.Concat(e.DescendantsAndSelf().Select(x => $"<{x.Name.LocalName}>{(x.HasElements ? "" : x.Value.Trim())}"));
        return Plain(_xml.Root!) == Plain(other._xml.Root!);
    }

    public void Save(string path)
    {
        using var s = new StreamWriter(path, false, new UTF8Encoding(false));
        using var w = XmlWriter.Create(s, new XmlWriterSettings { Indent = false, Encoding = new UTF8Encoding(false), NewLineHandling = NewLineHandling.None, OmitXmlDeclaration = false });
        _xml.Save(w);
    }
}
