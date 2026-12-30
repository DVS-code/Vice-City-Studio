using System.Numerics;
using System.Runtime.InteropServices;

namespace GTA6TechStudio.Services.World;

/// <summary>A model with all of its materials, as the backend bakes it for the ray tracer (openvi-formats' studio.rs).</summary>
public sealed class TraceModel
{
    public const int MaterialBytes = 128, CornerBytes = 40, TriangleBytes = 16, NodeBytes = 32;
    /// <summary>In a material's flags: it is a layer of the ground, which no triangle has (studio.rs).</summary>
    public const uint Layer = 1 << 11;

    [StructLayout(LayoutKind.Sequential, Size = MaterialBytes)]
    public unsafe struct Material
    {
        /// <summary>Colour, bumps, metal and roughness, glow; then colour, bumps, metal and roughness of the second layer.</summary>
        public fixed ulong Textures[7];
        public Vector4 Base;
        public Vector3 Glow;
        public float Roughness, Metal, Bumps;
        public uint Kind, Flags, Shader, Place;
    }

    [StructLayout(LayoutKind.Sequential, Size = NodeBytes)]
    public struct Node { public Vector3 Lo; public uint First; public Vector3 Hi; public uint Count; }

    public string Name { get; init; } = "";
    public Vector3 Lo { get; private init; }
    public Vector3 Hi { get; private init; }
    public Material[] Materials { get; private init; } = Array.Empty<Material>();
    public byte[] Bytes { get; private init; } = Array.Empty<byte>();
    public int CornersAt { get; private init; }
    public int CornerCount { get; private init; }
    public int TrianglesAt { get; private init; }
    public int TriangleCount { get; private init; }
    public int NodesAt { get; private init; }
    public int NodeCount { get; private init; }

    /// <summary>Reads a baked model; null when there is nothing to draw.</summary>
    public static TraceModel? Read(string name, byte[] bytes)
    {
        if (bytes.Length < 44) return null;
        if (BitConverter.ToUInt32(bytes, 0) != 0x31534356) throw new ToolException($"{name} isn't a baked model.");
        float F(int at) => BitConverter.ToSingle(bytes, 4 + at * 4);
        int N(int at) => BitConverter.ToInt32(bytes, 28 + at * 4);
        int materials = N(0), corners = N(1), triangles = N(2), nodes = N(3);
        int cornersAt = 44 + materials * MaterialBytes, trianglesAt = cornersAt + corners * CornerBytes, nodesAt = trianglesAt + triangles * TriangleBytes;
        if ((long)nodesAt + (long)nodes * NodeBytes != bytes.Length) throw new ToolException($"{name} is cut short.");
        return new TraceModel
        {
            Name = name, Lo = new(F(0), F(1), F(2)), Hi = new(F(3), F(4), F(5)), Bytes = bytes,
            Materials = MemoryMarshal.Cast<byte, Material>(bytes.AsSpan(44, materials * MaterialBytes)).ToArray(),
            CornersAt = cornersAt, CornerCount = corners, TrianglesAt = trianglesAt, TriangleCount = triangles, NodesAt = nodesAt, NodeCount = nodes
        };
    }

    public ReadOnlySpan<Node> Nodes => MemoryMarshal.Cast<byte, Node>(Bytes.AsSpan(NodesAt, NodeCount * NodeBytes));
    public ReadOnlySpan<uint> Triangles => MemoryMarshal.Cast<byte, uint>(Bytes.AsSpan(TrianglesAt, TriangleCount * TriangleBytes));
    public Vector3 Corner(uint at) => MemoryMarshal.Read<Vector3>(Bytes.AsSpan(CornersAt + (int)at * CornerBytes, 12));

    /// <summary>The same triangles with other materials: for one that is being changed.</summary>
    public TraceModel With(Material[] materials) => new()
    {
        Name = Name, Lo = Lo, Hi = Hi, Bytes = Bytes, Materials = materials, CornersAt = CornersAt, CornerCount = CornerCount, TrianglesAt = TrianglesAt,
        TriangleCount = TriangleCount, NodesAt = NodesAt, NodeCount = NodeCount
    };
}

/// <summary>A lamp of a scene, in the view's space (Y up).</summary>
public sealed record TraceLamp
{
    public enum Shape : uint { Point = 1, Cone = 2, Tube = 4, Panel = 6 }

    public Shape Kind { get; init; } = Shape.Point;
    public Vector3 At { get; init; }
    /// <summary>Which way it shines (a cone, a panel), or lies (a tube).</summary>
    public Vector3 Along { get; init; } = -Vector3.UnitY;
    /// <summary>Of a panel: along one of its sides.</summary>
    public Vector3 Side { get; init; } = Vector3.UnitX;
    /// <summary>Linear, with how strong it is.</summary>
    public Vector3 Colour { get; init; } = Vector3.One;
    public float Range { get; init; } = 100;
    /// <summary>Degrees from the middle of a cone: full until the first, none after the second.</summary>
    public float Inner { get; init; } = 30;
    public float Outer { get; init; } = 45;
    /// <summary>Half the size of a panel; of others, half the length and the size of the bulb.</summary>
    public Vector2 Size { get; init; } = new(0, 0.05f);
}

/// <summary>What the ray tracer draws.</summary>
public sealed class TraceScene
{
    public sealed record Thing(TraceModel Model, Matrix4x4 At, int Tag = -1);

    public List<Thing> Things { get; } = new();
    public List<TraceLamp> Lamps { get; } = new();
    /// <summary>A baked texture by its key: blocks as studio.rs writes them.</summary>
    public Dictionary<ulong, byte[]> Textures { get; set; } = new();

    /// <summary>Where it is looked at from: what shines there matters most.</summary>
    public Vector3? Eye { get; set; }
    public Vector3 Sun { get; set; } = Vector3.Normalize(new(0.4f, 0.8f, 0.3f));
    /// <summary>None: there is no sun.</summary>
    public Vector3 SunLight { get; set; }
    public float SunSize { get; set; } = 0.008f;
    public Vector3 Zenith { get; set; }
    public Vector3 Horizon { get; set; }
    public Vector3 Ground { get; set; }
    /// <summary>The sky is <see cref="Horizon"/> all over.</summary>
    public bool PlainSky { get; set; }

    /// <summary>A floor under everything that fades into the sky: for one object alone.</summary>
    public bool Floor { get; set; }
    public float FloorY { get; set; }
    public float FloorReach { get; set; } = 50;
    public Vector3 FloorColour { get; set; } = new(0.23f, 0.23f, 0.24f);
    public float FloorRough { get; set; } = 0.5f;

    /// <summary>What glows shines this much for each unit of the game's strength.</summary>
    public float Glow { get; set; } = 0.02f;

    /// <summary>The keys of the textures the things need and the scene hasn't yet.</summary>
    public unsafe List<ulong> Missing()
    {
        var keys = new HashSet<ulong>();
        foreach (var model in Things.Select(t => t.Model).Distinct())
            foreach (var m in model.Materials)
                for (int i = 0; i < 7; i++)
                    if (m.Textures[i] != 0 && !Textures.ContainsKey(m.Textures[i])) keys.Add(m.Textures[i]);
        return keys.ToList();
    }

    /// <summary>The box about everything.</summary>
    public (Vector3 Lo, Vector3 Hi) Box()
    {
        var (lo, hi) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
        foreach (var t in Things)
        {
            var (a, b) = Around(t.Model.Lo, t.Model.Hi, t.At);
            (lo, hi) = (Vector3.Min(lo, a), Vector3.Max(hi, b));
        }
        return Things.Count > 0 ? (lo, hi) : (Vector3.Zero, Vector3.One);
    }

    public static (Vector3 Lo, Vector3 Hi) Around(Vector3 lo, Vector3 hi, Matrix4x4 m)
    {
        var (a, b) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
        for (int i = 0; i < 8; i++)
        {
            var p = Vector3.Transform(new Vector3((i & 1) == 0 ? lo.X : hi.X, (i & 2) == 0 ? lo.Y : hi.Y, (i & 4) == 0 ? lo.Z : hi.Z), m);
            (a, b) = (Vector3.Min(a, p), Vector3.Max(b, p));
        }
        return (a, b);
    }

    /// <summary>One object on a floor under three large lamps, as things are photographed.</summary>
    public static TraceScene Studio(TraceModel model)
    {
        var scene = new TraceScene { PlainSky = true, Floor = true, Horizon = new Vector3(0.75f, 0.82f, 0.95f) * 0.45f };
        scene.Things.Add(new(model, Matrix4x4.Identity));
        var middle = (model.Lo + model.Hi) / 2;
        float k = MathF.Max((model.Hi - model.Lo).Length() / 2, 0.05f);
        scene.FloorY = model.Lo.Y;
        scene.FloorReach = k * 30;
        void Panel(Vector3 at, float side, float watts, Vector3 colour)
        {
            var from = middle + at * k;
            var along = Vector3.Normalize(middle - from);
            float half = side * k / 2;
            // a lamp of so many watts gives this much from each square metre, each way
            scene.Lamps.Add(new() { Kind = TraceLamp.Shape.Panel, At = from, Along = along, Side = Vector3.Normalize(Vector3.Cross(along, Vector3.UnitY)), Size = new(half), Colour = colour * (watts * k * k / (4 * half * half) / MathF.PI) });
        }
        // to the left and in front, to the right, and behind: x across, y up, z towards the eye
        Panel(new(-2.2f, 2.8f, 1.6f), 1.4f, 95, new(1, 0.95f, 0.88f));
        Panel(new(2.6f, 1.6f, 1.2f), 1.2f, 40, new(0.85f, 0.92f, 1));
        Panel(new(0.4f, 2.4f, -2.6f), 1.0f, 60, new(0.9f, 0.9f, 1));
        return scene;
    }
}
