using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using SharpDX.Direct3D11;
using Buffer = SharpDX.Direct3D11.Buffer;

namespace GTA6TechStudio.Services.World;

/// <summary>A picture of the world on the GPU. <see cref="View"/> is null until it is read.</summary>
public sealed class WorldTexture
{
    public ulong Key { get; init; }
    public ShaderResourceView? View;
    /// <summary>It can't be read: not asked for again.</summary>
    public bool Failed;
    public bool Asked;
    public long Seen;
    public long Bytes;
}

public enum PartKind : byte { Opaque, Cut, Glass }

public readonly record struct WorldPart(PartKind Kind, WorldTexture? Texture, int VertexStart, int IndexStart, int IndexCount);

/// <summary>A model as the backend bakes it (openvi-formats, bake.rs): on the GPU to draw, its bytes kept to pick by.</summary>
public sealed class WorldModel : IDisposable
{
    public const int Stride = 28;

    public ulong Key { get; init; }
    public string Name { get; private init; } = "";
    public Vector3 Centre { get; private init; }
    public float Radius { get; private init; }
    public WorldPart[] Parts { get; private init; } = Array.Empty<WorldPart>();
    public Buffer? Vertices { get; private init; }
    public Buffer? Indices { get; private init; }
    public long Bytes { get; private init; }
    /// <summary>Nothing to draw: it is missing from the archive, or empty.</summary>
    public bool IsNothing => Parts.Length == 0;

    // what this frame draws of it
    internal readonly List<Matrix4x4> Places = new();
    internal int First;
    public long Seen;

    private byte[] _vertices = Array.Empty<byte>(), _indices = Array.Empty<byte>();
    private (Vector3 Min, Vector3 Max)? _box;

    public static WorldModel Nothing(ulong key) => new() { Key = key };

    /// <summary>Makes the model from its bytes. Runs on any thread.</summary>
    public static WorldModel Read(Device device, ulong key, string name, ReadOnlySpan<byte> bytes, Func<ulong, WorldTexture> texture)
    {
        // flat pictures of trees for the distance: they need the game's own shader, and are white boxes without
        if (bytes.Length < 20 || name.EndsWith("_imposter", StringComparison.OrdinalIgnoreCase)) return new WorldModel { Key = key, Name = name };
        var centre = new Vector3(F(bytes, 0), F(bytes, 4), F(bytes, 8));
        float radius = F(bytes, 12);
        int count = I(bytes, 16), at = 20;
        var parts = new List<WorldPart>();
        using var vs = new MemoryStream();
        using var ix = new MemoryStream();
        for (int p = 0; p < count; p++)
        {
            var kind = (PartKind)Math.Min(bytes[at], (byte)2);
            ulong tex = BitConverter.ToUInt64(bytes.Slice(at + 4, 8));
            int nv = I(bytes, at + 12), ni = I(bytes, at + 16);
            at += 20;
            if (ni > 0) parts.Add(new(kind, tex == 0 ? null : texture(tex), (int)(vs.Length / Stride), (int)(ix.Length / 4), ni));
            vs.Write(bytes.Slice(at, nv * Stride));
            at += nv * Stride;
            ix.Write(bytes.Slice(at, ni * 4));
            at += ni * 4;
        }
        if (parts.Count == 0) return new WorldModel { Key = key, Name = name };
        byte[] v = vs.ToArray(), i = ix.ToArray();
        return new WorldModel
        {
            Key = key, Name = name, Centre = centre, Radius = radius, Parts = parts.ToArray(), _vertices = v, _indices = i, Bytes = v.Length + i.Length,
            Vertices = Buffer.Create(device, BindFlags.VertexBuffer, v, v.Length, ResourceUsage.Immutable),
            Indices = Buffer.Create(device, BindFlags.IndexBuffer, i, i.Length, ResourceUsage.Immutable)
        };
    }

    private static float F(ReadOnlySpan<byte> b, int at) => BitConverter.ToSingle(b.Slice(at, 4));
    private static int I(ReadOnlySpan<byte> b, int at) => BitConverter.ToInt32(b.Slice(at, 4));

    private Vector3 Corner(int vertex) => MemoryMarshal.Read<Vector3>(_vertices.AsSpan(vertex * Stride));

    /// <summary>The box about the model, in its own space.</summary>
    public (Vector3 Min, Vector3 Max) Box
    {
        get
        {
            if (_box is { } known) return known;
            Vector3 lo = new(float.MaxValue), hi = new(float.MinValue);
            for (int k = 0; k < _vertices.Length / Stride; k++)
            {
                var p = Corner(k);
                lo = Vector3.Min(lo, p);
                hi = Vector3.Max(hi, p);
            }
            if (lo.X > hi.X) lo = hi = Vector3.Zero;
            _box = (lo, hi);
            return _box.Value;
        }
    }

    /// <summary>How far along the ray it is met when it stands at <paramref name="place"/>, or null.</summary>
    public float? Hit(ViewRay ray, in Matrix4x4 place, float before)
    {
        if (IsNothing || !Matrix4x4.Invert(place, out var back)) return null;
        var o = Vector3.Transform(ray.Origin, back);
        var d = Vector3.TransformNormal(ray.Direction, back);   // not made a unit again: distances stay the world's
        float best = before;
        bool met = false;
        var idx = MemoryMarshal.Cast<byte, int>(_indices);
        foreach (var part in Parts)
            for (int i = part.IndexStart; i + 2 < part.IndexStart + part.IndexCount; i += 3)
            {
                var a = Corner(idx[i] + part.VertexStart);
                Vector3 e1 = Corner(idx[i + 1] + part.VertexStart) - a, e2 = Corner(idx[i + 2] + part.VertexStart) - a;
                var h = Vector3.Cross(d, e2);
                float det = Vector3.Dot(e1, h);
                if (MathF.Abs(det) < 1e-12f) continue;
                float f = 1 / det;
                var s = o - a;
                float u = f * Vector3.Dot(s, h);
                if (u < 0 || u > 1) continue;
                var q = Vector3.Cross(s, e1);
                float v = f * Vector3.Dot(d, q);
                if (v < 0 || u + v > 1) continue;
                float t = f * Vector3.Dot(e2, q);
                if (t > 1e-3f && t < best) { best = t; met = true; }
            }
        return met ? best : null;
    }

    /// <summary>Its triangles that reach into a box, when it stands at <paramref name="place"/>: a corner and the two sides from there.</summary>
    public void Within(in Matrix4x4 place, Vector3 lo, Vector3 hi, List<(Vector3 A, Vector3 E1, Vector3 E2)> to)
    {
        if (IsNothing) return;
        var idx = MemoryMarshal.Cast<byte, int>(_indices);
        foreach (var part in Parts)
            for (int i = part.IndexStart; i + 2 < part.IndexStart + part.IndexCount; i += 3)
            {
                Vector3 a = Vector3.Transform(Corner(idx[i] + part.VertexStart), place), b = Vector3.Transform(Corner(idx[i + 1] + part.VertexStart), place), c = Vector3.Transform(Corner(idx[i + 2] + part.VertexStart), place);
                Vector3 min = Vector3.Min(a, Vector3.Min(b, c)), max = Vector3.Max(a, Vector3.Max(b, c)), size = max - min;
                // a screw or a leaf stands in nobody's way
                if (MathF.Max(size.X, MathF.Max(size.Y, size.Z)) < 0.06f) continue;
                if (max.X < lo.X || max.Y < lo.Y || max.Z < lo.Z || min.X > hi.X || min.Y > hi.Y || min.Z > hi.Z) continue;
                to.Add((a, b - a, c - a));
            }
    }

    /// <summary>The models of an answer to `models`, in the order asked for.</summary>
    public static List<WorldModel> ReadAll(Device device, byte[] answer, IReadOnlyList<ulong> keys, Func<ulong, WorldTexture> texture)
    {
        var read = new List<WorldModel>();
        int at = 0;
        while (at + 16 <= answer.Length)
        {
            ulong key = (ulong)BitConverter.ToDouble(answer, at);
            int name = BitConverter.ToInt32(answer, at + 8), mesh = BitConverter.ToInt32(answer, at + 12);
            at += 16;
            var called = Encoding.UTF8.GetString(answer, at, name);
            at = (at + name + 3) & ~3;
            WorldModel model;
            try { model = Read(device, key, called, answer.AsSpan(at, mesh), texture); }
            catch (Exception ex) when (ex is ArgumentException or IndexOutOfRangeException or SharpDX.SharpDXException)
            {
                App.Log($"map: model {called}: {ex.Message}");
                model = Nothing(key);
            }
            at = (at + mesh + 3) & ~3;
            read.Add(model);
        }
        foreach (var key in keys.Except(read.Select(m => m.Key)).ToList()) read.Add(Nothing(key));
        return read;
    }

    public void Dispose()
    {
        Vertices?.Dispose();
        Indices?.Dispose();
    }
}
