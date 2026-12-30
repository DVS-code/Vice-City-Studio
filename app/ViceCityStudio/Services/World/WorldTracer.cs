using System.Numerics;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using SharpDX.D3DCompiler;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using Buffer = SharpDX.Direct3D11.Buffer;
using Device = SharpDX.Direct3D11.Device;
using MapFlags = SharpDX.Direct3D11.MapFlags;

namespace GTA6TechStudio.Services.World;

/// <summary>Where a ray-traced picture is taken from.</summary>
/// <param name="Fov">How much it sees from top to bottom, degrees; 0: straight lines, <paramref name="Span"/> metres of them</param>
/// <param name="Cut">What is above this height isn't seen from above it: into a room through its ceiling</param>
public readonly record struct TraceView(Vector3 Eye, Vector3 Ahead, Vector3 Up, float Fov, float Span = 0, float? Cut = null);

/// <summary>
/// Draws a scene by following light: soft shadows, reflections, glass and what glows light the picture as they would a photo.
/// It has a graphics device of its own, so that it can work beside the map view, and works in short strokes, so that the
/// screen never waits for it. Not to be used by two threads at once.
/// </summary>
public sealed unsafe partial class WorldTracer : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct FrameData
    {
        public Vector3 Eye; public uint Sample;
        public Vector3 Ahead; public uint Width;
        public Vector3 Across; public uint Height;
        public Vector3 Up; public uint Flags;
        public uint TileX, TileY, Root, Rects;
        public Vector3 Sun; public float SunSize;
        public Vector3 SunLight; public float Bright;
        public Vector3 Zenith; public float FloorY;
        public Vector3 Horizon; public float FloorReach;
        public Vector3 Ground; public float Cut;
        public Vector3 Middle; public float Step;
        public Vector3 GridLo; public float GridCell;
        public uint GridX, GridY, GridZ, Turns;
        public Vector3 FloorColour; public float FloorRough;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct InstanceData { public Vector4 W0, W1, W2, O0, O1, O2; public uint Node, Triangles, Corners, Materials; }

    [StructLayout(LayoutKind.Sequential)]
    private struct MaterialData { public fixed uint T0[4]; public fixed uint T1[4]; public Vector4 Base; public Vector3 Glow; public float Rough, Metal, Bumps; public uint Kind, Flags; }

    [StructLayout(LayoutKind.Sequential)]
    private struct LampData { public Vector3 At; public float Range; public Vector3 Colour; public uint Kind; public Vector3 Along; public float Inner; public Vector3 Side; public float Outer; public Vector2 Size, Spare; }

    /// <summary>A triangle as a ray meets it: a corner and its two sides, and the kind (from bit 30) and number of its material.</summary>
    [StructLayout(LayoutKind.Sequential)] private struct ThreeData { public Vector3 At; public uint Material; public Vector3 E1; public uint Spare1; public Vector3 E2; public uint Spare2; }

    [StructLayout(LayoutKind.Sequential)] private struct EmitterData { public uint Kind, First, Count; public float Power; }
    [StructLayout(LayoutKind.Sequential)] private struct GlowData { public uint Instance, Triangle; public float Sum, Area; }
    [StructLayout(LayoutKind.Sequential)] private struct ChanceData { public uint Emitter; public float Sum; }

    private const int Shelves = 18, FirstShelf = 10, Threes = FirstShelf + Shelves;
    private static readonly int[] Sides = { 16, 128, 256, 512, 1024, 2048 };

    private readonly Device _device;
    private readonly DeviceContext _gpu;
    private readonly Dictionary<string, ComputeShader> _cs = new();
    private readonly Buffer _frame;
    private readonly SamplerState _sampler;
    private readonly Query[] _done = new Query[4];
    private readonly Query _clock, _from, _to;
    private readonly List<IDisposable> _scene = new();
    private readonly ShaderResourceView?[] _views = new ShaderResourceView?[FirstShelf + Shelves + 1];

    private (Buffer Buffer, UnorderedAccessView View)[] _sums = Array.Empty<(Buffer, UnorderedAccessView)>();
    private readonly (Buffer Buffer, UnorderedAccessView View) _meter;
    private Texture2D? _shown, _back;
    private UnorderedAccessView? _shownView;

    private FrameData _data;
    private bool _loaded;
    private int _tile = 384;
    private double _pixel;

    public int Width { get; private set; }
    public int Height { get; private set; }
    /// <summary>Samples of each pixel so far.</summary>
    public int Samples => (int)_data.Sample;
    /// <summary>How much brighter or darker than it would be by itself, in stops.</summary>
    public float Stops { get; set; }
    /// <summary>The brightness is the scene's own, not fitted to the picture.</summary>
    public bool Plain { get; set; }
    public bool Smooth { get; set; } = true;
    /// <summary>What the last scene left out, since the graphics card has no room for it.</summary>
    public int LeftOut { get; private set; }

    /// <param name="cache">A folder to keep the compiled shaders in: that takes seconds</param>
    public WorldTracer(string? cache = null)
    {
        _device = new Device(DriverType.Hardware, DeviceCreationFlags.None, FeatureLevel.Level_11_1, FeatureLevel.Level_11_0);
        _gpu = _device.ImmediateContext;
        foreach (var name in new[] { "TraceC", "MeterC", "StartC", "CalmC", "ShowC" }) _cs[name] = new ComputeShader(_device, Compiled(name, cache));
        _frame = new Buffer(_device, Marshal.SizeOf<FrameData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        _sampler = new SamplerState(_device, new SamplerStateDescription
        {
            Filter = Filter.MinMagMipLinear, AddressU = TextureAddressMode.Wrap, AddressV = TextureAddressMode.Wrap, AddressW = TextureAddressMode.Clamp, ComparisonFunction = Comparison.Never, MaximumLod = float.MaxValue
        });
        for (int i = 0; i < _done.Length; i++) _done[i] = new Query(_device, new QueryDescription { Type = QueryType.Event });
        _clock = new Query(_device, new QueryDescription { Type = QueryType.TimestampDisjoint });
        _from = new Query(_device, new QueryDescription { Type = QueryType.Timestamp });
        _to = new Query(_device, new QueryDescription { Type = QueryType.Timestamp });
        _meter = Writable(4, 1);
    }

    private static byte[] Compiled(string name, string? cache)
    {
        var hash = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(name + "\n" + Code)))[..16];
        var file = cache == null ? null : Path.Combine(cache, $"{name}.{hash}.cso");
        if (file != null && File.Exists(file)) return File.ReadAllBytes(file);
        using var made = ShaderBytecode.Compile(Code, name, "cs_5_0", ShaderFlags.OptimizationLevel3 | ShaderFlags.IeeeStrictness);
        if (made.Bytecode == null) throw new ToolException($"The ray tracer's {name} doesn't compile: {made.Message}");
        var bytes = made.Bytecode.Data;
        if (file != null)
        {
            Directory.CreateDirectory(cache!);
            foreach (var old in Directory.EnumerateFiles(cache!, name + ".*.cso")) try { File.Delete(old); } catch (IOException) { }
            File.WriteAllBytes(file, bytes);
        }
        return bytes;
    }

    private (Buffer, UnorderedAccessView) Writable(int stride, int count)
    {
        var buffer = new Buffer(_device, stride * count, ResourceUsage.Default, BindFlags.UnorderedAccess, CpuAccessFlags.None, ResourceOptionFlags.BufferStructured, stride);
        return (buffer, new UnorderedAccessView(_device, buffer));
    }

    private void Give<T>(int slot, T[] of, bool raw = false) where T : unmanaged
    {
        if (of.Length == 0) of = new T[1];
        fixed (T* p = of) Give(slot, (IntPtr)p, (long)of.Length * sizeof(T), sizeof(T), raw);
    }

    private void Give(int slot, IntPtr from, long bytes, int stride, bool raw)
    {
        var buffer = new Buffer(_device, from, new BufferDescription
        {
            SizeInBytes = checked((int)bytes), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource,
            OptionFlags = raw ? ResourceOptionFlags.BufferAllowRawViews : ResourceOptionFlags.BufferStructured, StructureByteStride = raw ? 0 : stride
        });
        _scene.Add(buffer);
        var view = raw
            ? new ShaderResourceView(_device, buffer, new ShaderResourceViewDescription
            {
                Format = Format.R32_Typeless, Dimension = ShaderResourceViewDimension.ExtendedBuffer,
                BufferEx = new() { FirstElement = 0, ElementCount = (int)(bytes / 4), Flags = ShaderResourceViewExtendedBufferFlags.Raw }
            })
            : new ShaderResourceView(_device, buffer);
        _scene.Add(view);
        _views[slot] = view;
    }

    // ---------- the scene ----------

    /// <summary>Puts a scene on the graphics card. Its textures have to be there (<see cref="TraceScene.Missing"/>); one that isn't leaves its plain colour.</summary>
    public void Load(TraceScene scene)
    {
        foreach (var old in _scene) old.Dispose();
        _scene.Clear();
        Array.Clear(_views);
        _loaded = false;
        LeftOut = 0;

        // corners: the largest thing by far, and what a buffer can hold ends at 2 GB
        var models = new List<TraceModel>();
        var number = new Dictionary<TraceModel, int>();
        long room = 1L << 30, corners = 0, triangles = 0;
        var things = new List<TraceScene.Thing>();
        foreach (var thing in scene.Things)
        {
            if (!Matrix4x4.Invert(thing.At, out _)) continue;
            if (!number.ContainsKey(thing.Model))
            {
                if ((corners + thing.Model.CornerCount) * TraceModel.CornerBytes > room || triangles + thing.Model.TriangleCount > 20_000_000) { LeftOut++; continue; }
                number[thing.Model] = models.Count;
                models.Add(thing.Model);
                corners += thing.Model.CornerCount;
                triangles += thing.Model.TriangleCount;
            }
            things.Add(thing);
        }
        if (things.Count == 0) throw new ToolException("There is nothing to draw here.");

        var clock = System.Diagnostics.Stopwatch.StartNew();
        Times = "";
        void Took(string what) { Times += $" {what} {clock.ElapsedMilliseconds} ms,"; clock.Restart(); }
        var refs = Shelve(scene, models);
        Took("pictures");
        var firsts = new (uint Corner, uint Triangle, uint Material, uint Node)[models.Count];
        var allCorners = new byte[Math.Max(corners, 1) * TraceModel.CornerBytes];
        var allTriangles = new byte[Math.Max(triangles, 1) * TraceModel.TriangleBytes];
        var materials = new List<MaterialData>();
        // boxes go in pairs, so that a ray reads both at once: a model's first, alone, has an empty one beside it
        int top = things.Count * 2, nodeCount = top + models.Sum(m => m.NodeCount + 1);
        var threes = new ThreeData[Math.Max(triangles, 1)];
        var nodes = new TraceModel.Node[nodeCount];
        uint corner = 0, triangle = 0, node = (uint)top;
        for (int k = 0; k < models.Count; k++)
        {
            var m = models[k];
            firsts[k] = (corner, triangle, (uint)materials.Count, node);
            System.Buffer.BlockCopy(m.Bytes, m.CornersAt, allCorners, (int)corner * TraceModel.CornerBytes, m.CornerCount * TraceModel.CornerBytes);
            System.Buffer.BlockCopy(m.Bytes, m.TrianglesAt, allTriangles, (int)triangle * TraceModel.TriangleBytes, m.TriangleCount * TraceModel.TriangleBytes);
            var own = m.Nodes;
            for (int i = 0; i < own.Length; i++)
            {
                var n = own[i];
                if (n.Count == 0) n.First += node + 1;
                n.Count = Math.Min(n.Count, 31);
                nodes[node + (i == 0 ? 0 : i + 1)] = n;
            }
            var list = m.Triangles;
            for (int i = 0; i < m.TriangleCount; i++)
            {
                Vector3 a = m.Corner(list[i * 4]);
                uint which = list[i * 4 + 3];
                threes[triangle + i] = new() { At = a, E1 = m.Corner(list[i * 4 + 1]) - a, E2 = m.Corner(list[i * 4 + 2]) - a, Material = which | m.Materials[which].Kind << 30 };
            }
            foreach (var one in m.Materials) materials.Add(Written(one, refs, scene.Glow));
            corner += (uint)m.CornerCount;
            triangle += (uint)m.TriangleCount;
            node += (uint)m.NodeCount + 1;
        }
        Took("shapes");
        var instances = new InstanceData[things.Count];
        var boxes = new (Vector3 Lo, Vector3 Hi)[things.Count];
        Parallel.For(0, things.Count, i =>
        {
            var (model, at, _) = things[i];
            var f = firsts[number[model]];
            Matrix4x4.Invert(at, out var o);
            instances[i] = new()
            {
                W0 = new(at.M11, at.M21, at.M31, at.M41), W1 = new(at.M12, at.M22, at.M32, at.M42), W2 = new(at.M13, at.M23, at.M33, at.M43),
                O0 = new(o.M11, o.M21, o.M31, o.M41), O1 = new(o.M12, o.M22, o.M32, o.M42), O2 = new(o.M13, o.M23, o.M33, o.M43),
                Node = nodes[f.Node].First | nodes[f.Node].Count << 27, Triangles = f.Triangle, Corners = f.Corner, Materials = f.Material
            };
            boxes[i] = TraceScene.Around(model.Lo, model.Hi, at);
        });
        Tree(boxes, nodes);

        var (lamps, emitters, glows) = Shining(scene, things, number, firsts, boxes);
        Took("lamps");
        // each window of a city is a lamp of its own: those that give the place looked from little light aren't asked
        int shining = emitters.Count;
        if (shining > MostShining && scene.Eye is { } eye)
            emitters = emitters.OrderByDescending(e => e.Data.Power / (Vector3.DistanceSquared(e.At, eye) + 4)).Take(MostShining).ToList();
        Grid(boxes, lamps, emitters);
        Took($"grid of {emitters.Count} of {shining}");
        fixed (byte* p = allCorners) Give(1, (IntPtr)p, allCorners.Length, 0, true);
        fixed (byte* p = allTriangles) Give(2, (IntPtr)p, allTriangles.Length, TraceModel.TriangleBytes, false);
        fixed (TraceModel.Node* p = nodes) Give(0, (IntPtr)p, (long)nodes.Length * TraceModel.NodeBytes, TraceModel.NodeBytes * 2, false);
        Give(Threes, threes);
        Give(3, instances);
        Give(4, materials.ToArray());
        Give(5, lamps);
        Give(6, emitters.Select(e => e.Data).ToArray());
        Give(7, glows);

        Took("handing over");
        _tags = things.Select(t => t.Tag).ToArray();
        _data.Root = nodes[0].First | nodes[0].Count << 27;
        _data.Rects = (uint)lamps.TakeWhile(l => l.Kind == (uint)TraceLamp.Shape.Panel).Count();
        (_data.Sun, _data.SunLight, _data.SunSize) = (Vector3.Normalize(scene.Sun), scene.SunLight, scene.SunSize);
        (_data.Zenith, _data.Horizon, _data.Ground) = (scene.Zenith, scene.Horizon, scene.Ground);
        (_data.FloorY, _data.FloorReach, _data.FloorColour, _data.FloorRough) = (scene.FloorY, scene.FloorReach, scene.FloorColour, scene.FloorRough);
        var (lo, hi) = scene.Box();
        _data.Middle = (lo + hi) / 2;
        _flags = (scene.Floor ? 1u : 0) | (scene.SunLight != Vector3.Zero ? 2u : 0) | (scene.PlainSky ? 64u : 0);
        _data.Sample = 0;
        _loaded = true;
    }

    /// <summary>How long each step of the last <see cref="Load"/> took, for the log.</summary>
    public string Times { get; private set; } = "";
    private const int MostShining = 4000;

    private uint _flags;
    private int[] _tags = Array.Empty<int>();

    private static MaterialData Written(in TraceModel.Material m, Dictionary<ulong, uint> refs, float glow)
    {
        var d = new MaterialData { Base = m.Base, Glow = m.Glow * glow, Rough = m.Roughness, Metal = m.Metal, Bumps = m.Bumps, Kind = m.Kind, Flags = m.Flags };
        // a layer of the ground: how it is tinted stands where another's glow does
        bool layer = (m.Flags & TraceModel.Layer) != 0;
        if (layer) d.Glow = m.Glow;
        for (int i = 0; i < 7; i++)
        {
            uint to = m.Textures[i] != 0 && refs.TryGetValue(m.Textures[i], out var known) ? known : 0;
            if (i < 4) d.T0[i] = to; else d.T1[i - 4] = to;
        }
        // metal and roughness of a texture that isn't there: as most things are
        if (!layer && m.Textures[2] != 0 && d.T0[2] == 0) (d.Metal, d.Rough) = (0, 0.6f);
        return d;
    }

    /// <summary>Puts the textures of the models on their shelves, one for each size and form; where each is, by its key.</summary>
    private Dictionary<ulong, uint> Shelve(TraceScene scene, List<TraceModel> models)
    {
        var refs = new Dictionary<ulong, uint>();
        var on = Enumerable.Range(0, Shelves).Select(_ => new List<byte[]>()).ToArray();
        long bytes = 0, most = 3L << 30;
        foreach (var model in models)
            foreach (var m in model.Materials)
                for (int i = 0; i < 7; i++)
                {
                    ulong key = m.Textures[i];
                    if (key == 0 || refs.ContainsKey(key) || !scene.Textures.TryGetValue(key, out var file) || file.Length < 8) continue;
                    int shelf = file[0] * Sides.Length + file[1], size = file.Length - 4;
                    if (file[0] > 2 || file[1] >= Sides.Length || size != Size(shelf) || on[shelf].Count >= 2048 || bytes + size > most) continue;
                    refs[key] = 0x80000000 | (uint)shelf << 16 | (uint)on[shelf].Count;
                    on[shelf].Add(file);
                    bytes += size;
                }
        for (int shelf = 0; shelf < Shelves; shelf++)
        {
            if (on[shelf].Count == 0) continue;
            int side = Sides[shelf % Sides.Length], form = shelf / Sides.Length;
            var pins = new List<GCHandle>();
            try
            {
                var boxes = on[shelf].Select(file =>
                {
                    var pin = GCHandle.Alloc(file, GCHandleType.Pinned);
                    pins.Add(pin);
                    return new SharpDX.DataBox(pin.AddrOfPinnedObject() + 4, side / 4 * (form == 0 ? 8 : 16), 0);
                }).ToArray();
                var texture = new Texture2D(_device, new Texture2DDescription
                {
                    Width = side, Height = side, ArraySize = boxes.Length, MipLevels = 1, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource,
                    Format = form switch { 0 => Format.BC1_UNorm, 1 => Format.BC3_UNorm, _ => Format.BC7_UNorm }
                }, boxes);
                _scene.Add(texture);
                var view = new ShaderResourceView(_device, texture, new ShaderResourceViewDescription
                {
                    Format = texture.Description.Format, Dimension = ShaderResourceViewDimension.Texture2DArray, Texture2DArray = new() { ArraySize = boxes.Length, MipLevels = 1 }
                });
                _scene.Add(view);
                _views[FirstShelf + shelf] = view;
            }
            finally { foreach (var pin in pins) pin.Free(); }
        }
        return refs;
    }

    private static int Size(int shelf) => (Sides[shelf % Sides.Length] / 4) * (Sides[shelf % Sides.Length] / 4) * (shelf < Sides.Length ? 8 : 16);

    /// <summary>The tree of boxes over the things, at the start of <paramref name="nodes"/>: each at the end of it holds one.</summary>
    private static void Tree((Vector3 Lo, Vector3 Hi)[] boxes, TraceModel.Node[] nodes)
    {
        var order = Enumerable.Range(0, boxes.Length).ToArray();
        int used = 2;
        void Split(int node, int from, int count)
        {
            var (lo, hi) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
            var (mlo, mhi) = (lo, hi);
            for (int i = from; i < from + count; i++)
            {
                var b = boxes[order[i]];
                (lo, hi) = (Vector3.Min(lo, b.Lo), Vector3.Max(hi, b.Hi));
                var mid = (b.Lo + b.Hi) / 2;
                (mlo, mhi) = (Vector3.Min(mlo, mid), Vector3.Max(mhi, mid));
            }
            nodes[node].Lo = lo; nodes[node].Hi = hi;
            if (count == 1) { nodes[node].First = (uint)order[from]; nodes[node].Count = 1; return; }
            // sorted along each way in turn, and cut where the halves are the smallest; many are cut in the middle
            float best = float.MaxValue; int bestAxis = 0, bestAt = count / 2;
            static float Area(Vector3 a, Vector3 b) { var d = Vector3.Max(b - a, Vector3.Zero); return d.X * d.Y + d.Y * d.Z + d.Z * d.X; }
            int[]? kept = null;
            float Middle(int thing, int axis) => axis == 0 ? boxes[thing].Lo.X + boxes[thing].Hi.X : axis == 1 ? boxes[thing].Lo.Y + boxes[thing].Hi.Y : boxes[thing].Lo.Z + boxes[thing].Hi.Z;
            for (int axis = 0; axis < 3; axis++)
            {
                var sorted = order.AsSpan(from, count).ToArray();
                Array.Sort(sorted.Select(t => Middle(t, axis)).ToArray(), sorted);
                var after = new float[count];
                var (a, b) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
                for (int i = count - 1; i > 0; i--)
                {
                    (a, b) = (Vector3.Min(a, boxes[sorted[i]].Lo), Vector3.Max(b, boxes[sorted[i]].Hi));
                    after[i] = Area(a, b) * (count - i);
                }
                (a, b) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
                int least = count > 64 ? count / 8 : 1;   // never so uneven that the tree gets too deep
                for (int i = 1; i < count; i++)
                {
                    (a, b) = (Vector3.Min(a, boxes[sorted[i - 1]].Lo), Vector3.Max(b, boxes[sorted[i - 1]].Hi));
                    float cost = Area(a, b) * i + after[i];
                    if (i >= least && count - i >= least && cost < best) (best, bestAxis, bestAt, kept) = (cost, axis, i, sorted);
                }
            }
            if (kept != null) kept.CopyTo(order.AsSpan(from, count));
            if (count > 16 && count <= 64 && (bestAt < 2 || count - bestAt < 2)) bestAt = count / 2;
            int first = used;
            used += 2;
            nodes[node].First = (uint)first; nodes[node].Count = 0;
            Split(first, from, bestAt);
            Split(first + 1, from + bestAt, count - bestAt);
        }
        Split(0, 0, boxes.Length);
    }

    private readonly record struct Shiner(EmitterData Data, Vector3 At, float Size, float Range);

    /// <summary>Everything that gives light: the lamps (panels first), and the glowing triangles of each material of each thing.</summary>
    private (LampData[] Lamps, List<Shiner> Emitters, GlowData[] Glows) Shining(TraceScene scene, List<TraceScene.Thing> things, Dictionary<TraceModel, int> number,
        (uint Corner, uint Triangle, uint Material, uint Node)[] firsts, (Vector3 Lo, Vector3 Hi)[] boxes)
    {
        static float Light(Vector3 c) => Vector3.Dot(c, new(0.2126f, 0.7152f, 0.0722f));
        var emitters = new List<Shiner>();
        var ordered = scene.Lamps.OrderBy(l => l.Kind == TraceLamp.Shape.Panel ? 0 : 1).ToList();
        var lamps = ordered.Select(l => new LampData
        {
            At = l.At, Range = l.Range, Colour = l.Colour, Kind = (uint)l.Kind, Along = Vector3.Normalize(l.Along), Side = Vector3.Normalize(l.Side), Size = l.Size,
            Inner = MathF.Cos(l.Inner * MathF.PI / 180), Outer = MathF.Cos(MathF.Min(l.Outer, 179) * MathF.PI / 180)
        }).ToArray();
        for (int i = 0; i < lamps.Length; i++)
        {
            var l = ordered[i];
            float power = Light(l.Colour) * (l.Kind == TraceLamp.Shape.Panel ? 4 * l.Size.X * l.Size.Y : 1);
            if (power > 0) emitters.Add(new(new() { Kind = 0, First = (uint)i, Power = power }, l.At, l.Kind == TraceLamp.Shape.Point ? 0.2f : MathF.Max(l.Size.X, 0.2f), l.Kind == TraceLamp.Shape.Panel ? 1e6f : l.Range));
        }
        // the glowing triangles of each model once, by material
        var glowing = new Dictionary<TraceModel, List<(int Material, List<(int Triangle, Vector3 Middle, Vector3 Double)> Triangles)>>();
        foreach (var model in number.Keys)
        {
            var bright = Enumerable.Range(0, model.Materials.Length).Where(i => (model.Materials[i].Flags & TraceModel.Layer) == 0 && Light(model.Materials[i].Glow) > 0).ToHashSet();
            if (bright.Count == 0) continue;
            var found = bright.ToDictionary(i => i, _ => new List<(int, Vector3, Vector3)>());
            var all = model.Triangles;
            for (int t = 0; t < model.TriangleCount; t++)
            {
                int m = (int)all[t * 4 + 3];
                if (!bright.Contains(m)) continue;
                Vector3 a = model.Corner(all[t * 4]), b = model.Corner(all[t * 4 + 1]), c = model.Corner(all[t * 4 + 2]);
                found[m].Add((t, (a + b + c) / 3, Vector3.Cross(b - a, c - a)));
            }
            glowing[model] = found.Where(f => f.Value.Count > 0).Select(f => (f.Key, f.Value)).ToList();
        }
        var glows = new List<GlowData>();
        for (int i = 0; i < things.Count && glows.Count < 4_000_000; i++)
        {
            if (!glowing.TryGetValue(things[i].Model, out var groups)) continue;
            var at = things[i].At;
            float size = MathF.Pow(MathF.Abs(at.GetDeterminant()), 2f / 3);
            uint first = firsts[number[things[i].Model]].Triangle;
            foreach (var (material, triangles) in groups)
            {
                // a long strip of light is several, so that each lights what is near it
                var middle = triangles.Aggregate(Vector3.Zero, (s, t) => s + t.Middle) / triangles.Count;
                const float Piece = 1.5f;
                foreach (var part in triangles.GroupBy(t => (X: MathF.Floor((t.Middle.X - middle.X) / Piece), Y: MathF.Floor((t.Middle.Y - middle.Y) / Piece), Z: MathF.Floor((t.Middle.Z - middle.Z) / Piece))))
                {
                    int start = glows.Count;
                    float sum = 0; var centre = Vector3.Zero;
                    foreach (var (t, m, twice) in part)
                    {
                        float area = twice.Length() / 2 * size;
                        if (area <= 0) continue;
                        sum += area;
                        centre += m * area;
                        glows.Add(new() { Instance = (uint)i, Triangle = first + (uint)t, Sum = sum, Area = area });
                    }
                    if (sum <= 0) continue;
                    var p = Vector3.Transform(centre / sum, at);
                    emitters.Add(new(new() { Kind = 1, First = (uint)start, Count = (uint)(glows.Count - start), Power = Light(things[i].Model.Materials[material].Glow) * scene.Glow * sum }, p, MathF.Sqrt(sum), 1e6f));
                }
            }
        }
        return (lamps, emitters, glows.ToArray());
    }

    /// <summary>Which emitters matter where: for each cell of a grid the ones that give it the most, with how likely each is asked.</summary>
    private void Grid((Vector3 Lo, Vector3 Hi)[] boxes, LampData[] lamps, List<Shiner> emitters)
    {
        const int Most = 40;
        if (emitters.Count == 0)
        {
            (_data.GridX, _data.GridY, _data.GridZ) = (0, 0, 0);
            Give(8, new Vector2[1]);
            Give(9, new ChanceData[1]);
            return;
        }
        var (lo, hi) = (boxes.Aggregate(boxes[0].Lo, (a, b) => Vector3.Min(a, b.Lo)), boxes.Aggregate(boxes[0].Hi, (a, b) => Vector3.Max(a, b.Hi)));
        var size = Vector3.Max(hi - lo, new(0.1f));
        float cell = MathF.Max(MathF.Pow(size.X * size.Y * size.Z / 24_000, 1f / 3), MathF.Max(size.X, MathF.Max(size.Y, size.Z)) / 96);
        int nx = Math.Max(1, (int)MathF.Ceiling(size.X / cell)), ny = Math.Max(1, (int)MathF.Ceiling(size.Y / cell)), nz = Math.Max(1, (int)MathF.Ceiling(size.Z / cell));
        var lists = new ChanceData[nx * ny * nz][];
        var all = emitters.ToArray();
        float half = cell * 0.87f;
        Parallel.For(0, lists.Length, () => (new float[Most], new int[Most]), (c, _, room) =>
        {
            var (weight, index) = room;
            var at = lo + new Vector3(c % nx + 0.5f, c / nx % ny + 0.5f, c / (nx * ny) + 0.5f) * cell;
            int many = 0;
            for (int i = 0; i < all.Length; i++)
            {
                ref readonly var e = ref all[i];
                float d = Vector3.Distance(e.At, at);
                if (d - half - e.Size > e.Range) continue;
                float near = MathF.Max(d - half * 0.5f, 0);
                float gives = -e.Data.Power / (near * near + half * half * 0.3f + e.Size * e.Size * 0.1f);
                if (many < Most)
                {
                    (weight[many], index[many]) = (gives, i);
                    if (++many == Most) Array.Sort(weight, index, 0, Most);
                    continue;
                }
                // the strongest so far stand in order: a stronger one moves in, and the last falls out
                if (gives >= weight[Most - 1]) continue;
                int to = Most - 1;
                for (; to > 0 && weight[to - 1] > gives; to--) (weight[to], index[to]) = (weight[to - 1], index[to - 1]);
                (weight[to], index[to]) = (gives, i);
            }
            if (many < Most) Array.Sort(weight, index, 0, many);
            int kept = many;
            var list = new ChanceData[kept];
            float sum = 0, least = many > 0 ? -weight[0] * 0.004f : 0;
            for (int i = 0; i < kept; i++) list[i] = new() { Emitter = (uint)index[i], Sum = sum += MathF.Max(-weight[i], least) };
            lists[c] = list;
            return room;
        }, _ => { });
        var cells = new (uint First, uint Count)[lists.Length];
        var chances = new List<ChanceData>();
        for (int i = 0; i < lists.Length; i++)
        {
            cells[i] = ((uint)chances.Count, (uint)lists[i].Length);
            chances.AddRange(lists[i]);
        }
        Give(8, cells);
        Give(9, chances.ToArray());
        (_data.GridLo, _data.GridCell) = (lo, cell);
        (_data.GridX, _data.GridY, _data.GridZ) = ((uint)nx, (uint)ny, (uint)nz);
    }

    // ---------- the picture ----------

    /// <summary>Starts a picture anew.</summary>
    public void Look(TraceView view, int width, int height, int turns = 8)
    {
        if (width != Width || height != Height)
        {
            foreach (var (buffer, old) in _sums) { old.Dispose(); buffer.Dispose(); }
            _shownView?.Dispose(); _shown?.Dispose(); _back?.Dispose();
            _sums = Enumerable.Range(0, 5).Select(_ => Writable(16, width * height)).Append(Writable(8, width * height)).ToArray();
            var form = new Texture2DDescription { Width = width, Height = height, ArraySize = 1, MipLevels = 1, SampleDescription = new(1, 0), Format = Format.R8G8B8A8_UNorm, Usage = ResourceUsage.Default, BindFlags = BindFlags.UnorderedAccess };
            _shown = new Texture2D(_device, form);
            _shownView = new UnorderedAccessView(_device, _shown);
            form.Usage = ResourceUsage.Staging; form.BindFlags = BindFlags.None; form.CpuAccessFlags = CpuAccessFlags.Read;
            _back = new Texture2D(_device, form);
            (Width, Height) = (width, height);
        }
        var ahead = Vector3.Normalize(view.Ahead);
        var across = Vector3.Normalize(Vector3.Cross(ahead, MathF.Abs(Vector3.Dot(ahead, Vector3.Normalize(view.Up))) > 0.999f ? Vector3.UnitZ : view.Up));
        var up = Vector3.Cross(across, ahead);
        float high = view.Fov > 0 ? MathF.Tan(view.Fov * MathF.PI / 360) : view.Span / 2;
        (_data.Eye, _data.Ahead, _data.Across, _data.Up) = (view.Eye, ahead, across * (high * width / height), up * high);
        (_data.Width, _data.Height, _data.Turns, _data.Sample) = ((uint)width, (uint)height, (uint)turns, 0);
        _data.Cut = view.Cut ?? 0;
        _viewFlags = (view.Fov > 0 ? 0 : 8u) | (view.Cut != null ? 16u : 0);
    }

    private uint _viewFlags;

    private void Bind()
    {
        _gpu.ComputeShader.SetConstantBuffer(0, _frame);
        _gpu.ComputeShader.SetSampler(0, _sampler);
        _gpu.ComputeShader.SetShaderResources(0, _views!);
        _gpu.ComputeShader.SetUnorderedAccessViews(0, _sums[0].View, _sums[1].View, _sums[2].View, _sums[3].View, _sums[4].View, _meter.View, _sums[5].View, _shownView);
    }

    private void Tell(float step = 0)
    {
        var d = _data;
        d.Flags = _flags | _viewFlags | (Smooth ? 4u : 0) | (Plain ? 32u : 0);
        d.Bright = MathF.Pow(2, Stops);
        d.Step = step;
        _gpu.UpdateSubresource(ref d, _frame);
    }

    private void Run(string name, int width, int height)
    {
        _gpu.ComputeShader.Set(_cs[name]);
        _gpu.Dispatch((width + 7) / 8, (height + 7) / 8, 1);
    }

    /// <summary>Hands the stroke over and waits for an earlier one, not for this: to be told of an end takes up to 16 ms, in which the card would idle.</summary>
    private void Queue()
    {
        _gpu.End(_done[_strokes % _done.Length]);
        _gpu.Flush();
        if (++_strokes >= _done.Length) Wait(_done[_strokes % _done.Length]);
    }

    private int _strokes;

    private void Finish()
    {
        for (int i = Math.Max(0, _strokes - _done.Length); i < _strokes; i++) Wait(_done[i % _done.Length]);
        _strokes = 0;
    }

    private void Wait(Query done)
    {
        while (!_gpu.GetData(done, AsynchronousFlags.None, out int _))
        {
            if (_device.DeviceRemovedReason.Failure) throw new ToolException("The graphics card stopped the ray tracer.");
            Thread.Sleep(0);
        }
    }

    /// <summary>One more sample of every pixel, in strokes of about <paramref name="stroke"/> ms. False when it was called off.</summary>
    public bool Step(CancellationToken off = default, double stroke = 45)
    {
        if (!_loaded || Width == 0) return false;
        Bind();
        // how long the card itself works on the slowest-looking stroke, the one in the middle: by the clock on the wall most would be waiting
        int measured = 0;
        double took = 0;
        for (uint y = 0; y < Height; y += (uint)_tile)
            for (uint x = 0; x < Width;)
            {
                if (off.IsCancellationRequested) { Finish(); return false; }
                (_data.TileX, _data.TileY) = (x, y);
                Tell();
                int across = Math.Min(_tile, Width - (int)x), down = Math.Min(_tile, Height - (int)y);
                bool measure = measured == 0 && x + across > Width / 2 && y + down > Height / 2;
                if (measure) { measured = across * down; _gpu.Begin(_clock); _gpu.End(_from); }
                Run("TraceC", across, down);
                if (measure) { _gpu.End(_to); _gpu.End(_clock); }
                Queue();
                x += (uint)_tile;
            }
        Finish();
        if (_gpu.GetData(_clock, AsynchronousFlags.None, out QueryDataTimestampDisjoint rate) && !rate.Disjoint && _gpu.GetData(_from, AsynchronousFlags.None, out long from) && _gpu.GetData(_to, AsynchronousFlags.None, out long to))
            took = (to - from) * 1000.0 / rate.Frequency;
        // another program's work on the card in between counts as ours: one slow stroke is not believed at once
        if (took > 0) _pixel = _pixel > 0 ? Math.Min(took / measured, _pixel * 1.3) : took / measured;
        if (_pixel > 0) _tile = Math.Clamp((int)Math.Sqrt(stroke / _pixel) / 8 * 8, 256, 4096);
        _data.Sample++;
        if (_data.Sample is 1 or 2 or 4 or 8 || _data.Sample % 16 == 0) { Tell(); Run("MeterC", 1, 1); }
        return true;
    }

    /// <summary>The picture so far: rows of blue, green, red and 255, from the top.</summary>
    public byte[] Picture()
    {
        Bind();
        Tell();
        if (Smooth)
        {
            Run("StartC", Width, Height);
            for (int i = 0; i < 5; i++)
            {
                Tell(1 << i);
                Run("CalmC", Width, Height);
                // what it wrote is read by the next
                (_sums[3], _sums[4]) = (_sums[4], _sums[3]);
                _gpu.ComputeShader.SetUnorderedAccessViews(3, _sums[3].View, _sums[4].View);
            }
        }
        Run("ShowC", Width, Height);
        _gpu.ComputeShader.SetUnorderedAccessViews(0, new UnorderedAccessView?[8]!);
        _gpu.CopyResource(_shown, _back);
        var box = _gpu.MapSubresource(_back, 0, MapMode.Read, MapFlags.None);
        try
        {
            var picture = new byte[Width * Height * 4];
            for (int y = 0; y < Height; y++) Marshal.Copy(box.DataPointer + y * box.RowPitch, picture, y * Width * 4, Width * 4);
            return picture;
        }
        finally { _gpu.UnmapSubresource(_back, 0); }
    }

    /// <summary>The thing (its tag) and the material seen at a pixel; null where there is none.</summary>
    public (int Tag, int Material)? At(int x, int y)
    {
        if (_data.Sample == 0 || x < 0 || y < 0 || x >= Width || y >= Height) return null;
        using var one = new Buffer(_device, new BufferDescription { SizeInBytes = 8, Usage = ResourceUsage.Staging, CpuAccessFlags = CpuAccessFlags.Read, StructureByteStride = 8, OptionFlags = ResourceOptionFlags.BufferStructured });
        int at = (y * Width + x) * 8;
        _gpu.CopySubresourceRegion(_sums[5].Buffer, 0, new ResourceRegion(at, 0, 0, at + 8, 1, 1), one, 0);
        var box = _gpu.MapSubresource(one, 0, MapMode.Read, MapFlags.None);
        uint thing = (uint)Marshal.ReadInt32(box.DataPointer), material = (uint)Marshal.ReadInt32(box.DataPointer, 4);
        _gpu.UnmapSubresource(one, 0);
        return thing < _tags.Length ? (_tags[thing], (int)material) : null;
    }

    public void Dispose()
    {
        foreach (var one in _scene) one.Dispose();
        foreach (var (buffer, view) in _sums.Append(_meter)) { view.Dispose(); buffer.Dispose(); }
        foreach (var shader in _cs.Values) shader.Dispose();
        _shownView?.Dispose(); _shown?.Dispose(); _back?.Dispose();
        foreach (var one in _done) one.Dispose(); _clock.Dispose(); _from.Dispose(); _to.Dispose(); _sampler.Dispose(); _frame.Dispose();
        _gpu.ClearState(); _gpu.Flush(); _gpu.Dispose(); _device.Dispose();
    }
}
