using System.Numerics;
using System.Text.Json.Nodes;
using HelixToolkit.SharpDX.Core;
using SDX = SharpDX;

namespace GTA6TechStudio.Services;

/// <summary>
/// A glTF's first animation on its model: <see cref="Pose"/> works out where every point is at a time (off the UI thread), and <see cref="Apply"/> puts
/// that into the viewport's meshes.
/// </summary>
public sealed class ClipPlayer
{
    private sealed record Track(int Node, bool Turn, float[] Times, float[] Values);

    /// <summary>A mesh's points at rest, with the joints that move them.</summary>
    private sealed class Skin
    {
        public required ViewMesh Mesh;
        public required float[] Positions;
        public required float[] Normals;
        public required int[] Joints;
        public required float[] Weights;
        /// <summary>For each joint the node and what takes a point to it; one node for a mesh without a skin.</summary>
        public required int[] Nodes;
        public required Matrix4x4[] Inverse;
        public SDX.Vector3[] P = Array.Empty<SDX.Vector3>(), N = Array.Empty<SDX.Vector3>(), T = Array.Empty<SDX.Vector3>(), B = Array.Empty<SDX.Vector3>();
    }

    private readonly int[] _parents, _order;
    private readonly (Vector3 S, Quaternion R, Vector3 T)[] _rest;
    private readonly List<Track> _tracks = new();
    private readonly List<Skin> _skins = new();
    private readonly Dictionary<string, int> _named = new();

    public float Seconds { get; }

    /// <summary>What is added to the movement by hand.</summary>
    public PoseLayer? Layer { get; set; }

    /// <summary>A bone in the last pose: where it is and how it stands in the world, how its parent stands, and its own turn before the layer.</summary>
    public sealed record Joint(Vector3 At, Quaternion Turn, Quaternion Parent, Quaternion Base);

    private (Vector3[] At, Quaternion[] Turn, Quaternion[] Base)? _stance;

    /// <summary>The bones the clip turns.</summary>
    public IReadOnlySet<string> Turned { get; }

    public Joint? Bone(string name)
    {
        if (_stance is not { } s || !_named.TryGetValue(name, out int i)) return null;
        return new(s.At[i], s.Turn[i], _parents[i] >= 0 ? s.Turn[_parents[i]] : Quaternion.Identity, s.Base[i]);
    }

    public ClipPlayer(GltfDocument doc, ViewScene scene)
    {
        _parents = doc.Parents();
        int count = _parents.Length;
        int Depth(int n) { int d = 0; while ((n = _parents[n]) >= 0) d++; return d; }
        _order = Enumerable.Range(0, count).OrderBy(Depth).ToArray();
        _rest = Enumerable.Range(0, count).Select(i => Matrix4x4.Decompose(doc.LocalMatrix(i), out var s, out var r, out var t) ? (s, r, t) : (Vector3.One, Quaternion.Identity, doc.LocalMatrix(i).Translation)).ToArray();

        if (doc.Array("animations").FirstOrDefault() is JsonObject animation)
        {
            var samplers = animation["samplers"]!.AsArray();
            foreach (var c in animation["channels"]!.AsArray())
            {
                var path = c!["target"]!["path"]!.GetValue<string>();
                if (path is not ("rotation" or "translation")) continue;
                var s = samplers[c["sampler"]!.GetValue<int>()]!;
                var times = doc.ReadFloats(s["input"]!.GetValue<int>(), out _);
                _tracks.Add(new(c["target"]!["node"]!.GetValue<int>(), path == "rotation", times, doc.ReadFloats(s["output"]!.GetValue<int>(), out _)));
                if (times.Length > 0) Seconds = Math.Max(Seconds, times[^1]);
            }
        }

        for (int i = 0; i < count; i++) _named.TryAdd(doc.NodeName(i), i);
        Turned = _tracks.Where(t => t.Turn).Select(t => doc.NodeName(t.Node)).ToHashSet();

        // the node each mesh hangs on
        var nodes = doc.Array("nodes");
        var at = new Dictionary<int, int>();
        for (int i = 0; i < nodes.Count; i++)
            if (nodes[i]?["mesh"] is JsonNode m) at.TryAdd(m.GetValue<int>(), i);
        foreach (var mesh in scene.Meshes)
        {
            int node = at[mesh.Mesh];
            var attributes = doc.Array("meshes")[mesh.Mesh]!["primitives"]![mesh.Primitive]!["attributes"]!;
            var positions = doc.ReadFloats(attributes["POSITION"]!.GetValue<int>(), out _);
            var normals = attributes["NORMAL"] is JsonNode n ? doc.ReadFloats(n.GetValue<int>(), out _) : mesh.Geometry.Normals!.SelectMany(v => new[] { v.X, v.Y, v.Z }).ToArray();
            int[] joints, of = { node };
            float[] weights;
            var inverse = new[] { Matrix4x4.Identity };
            if (nodes[node]!["skin"] is JsonNode skin && attributes["JOINTS_0"] is JsonNode j && attributes["WEIGHTS_0"] is JsonNode w)
            {
                var s = doc.Array("skins")[skin.GetValue<int>()]!;
                (joints, weights) = (doc.ReadInts(j.GetValue<int>()), doc.ReadFloats(w.GetValue<int>(), out _));
                of = s["joints"]!.AsArray().Select(x => x!.GetValue<int>()).ToArray();
                var f = s["inverseBindMatrices"] is JsonNode b ? doc.ReadFloats(b.GetValue<int>(), out _) : null;
                inverse = of.Select((_, k) => f == null ? Matrix4x4.Identity : new Matrix4x4(f[k * 16], f[k * 16 + 1], f[k * 16 + 2], f[k * 16 + 3], f[k * 16 + 4], f[k * 16 + 5], f[k * 16 + 6], f[k * 16 + 7],
                    f[k * 16 + 8], f[k * 16 + 9], f[k * 16 + 10], f[k * 16 + 11], f[k * 16 + 12], f[k * 16 + 13], f[k * 16 + 14], f[k * 16 + 15])).ToArray();
            }
            else
            {
                joints = new int[positions.Length / 3 * 4];
                weights = new float[joints.Length];
                for (int i = 0; i < weights.Length; i += 4) weights[i] = 1;
            }
            _skins.Add(new Skin { Mesh = mesh, Positions = positions, Normals = normals, Joints = joints, Weights = weights, Nodes = of, Inverse = inverse });
        }
    }

    private static int Before(float[] times, float t)
    {
        int i = Array.BinarySearch(times, t);
        return i >= 0 ? i : ~i - 1;
    }

    /// <summary>Works out the model at <paramref name="t"/> seconds.</summary>
    public void Pose(float t)
    {
        var local = ((Vector3 S, Quaternion R, Vector3 T)[])_rest.Clone();
        foreach (var k in _tracks)
        {
            int last = k.Times.Length - 1, i = Math.Clamp(Before(k.Times, t), 0, Math.Max(0, last)), j = Math.Min(i + 1, last);
            if (last < 0) continue;
            float x = j > i ? Math.Clamp((t - k.Times[i]) / (k.Times[j] - k.Times[i]), 0, 1) : 0;
            var v = k.Values;
            if (k.Turn) local[k.Node].R = Quaternion.Slerp(new(v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]), new(v[j * 4], v[j * 4 + 1], v[j * 4 + 2], v[j * 4 + 3]), x);
            else local[k.Node].T = Vector3.Lerp(new(v[i * 3], v[i * 3 + 1], v[i * 3 + 2]), new(v[j * 3], v[j * 3 + 1], v[j * 3 + 2]), x);
        }
        var bases = System.Array.ConvertAll(local, l => l.R);
        if (Layer is { } layer)
            foreach (var bone in layer.Bones)
                if (_named.TryGetValue(bone, out int at))
                {
                    // as the backend writes it (anim.rs): on top of the movement
                    var (turn, move) = layer.At(bone, t);
                    local[at].R = Quaternion.Normalize(local[at].R * turn);
                    local[at].T += move;
                }
        var world = new Matrix4x4[local.Length];
        var stands = new Quaternion[local.Length];
        foreach (int i in _order)
        {
            stands[i] = _parents[i] >= 0 ? Quaternion.Normalize(stands[_parents[i]] * local[i].R) : local[i].R;
            var m = Matrix4x4.CreateScale(local[i].S) * Matrix4x4.CreateFromQuaternion(local[i].R);
            m.Translation = local[i].T;
            world[i] = _parents[i] >= 0 ? m * world[_parents[i]] : m;
        }
        _stance = (System.Array.ConvertAll(world, m => m.Translation), stands, bases);
        Parallel.ForEach(_skins, s => Move(s, world));
    }

    private static void Move(Skin s, Matrix4x4[] world)
    {
        var moves = new Matrix4x4[s.Nodes.Length];
        for (int k = 0; k < moves.Length; k++) moves[k] = s.Inverse[k] * world[s.Nodes[k]];
        int count = s.Positions.Length / 3;
        var g = s.Mesh.Geometry;
        bool tangents = g.Tangents?.Count == count && g.BiTangents?.Count == count;
        var (p, n) = (new SDX.Vector3[count], new SDX.Vector3[count]);
        var (t, b) = tangents ? (new SDX.Vector3[count], new SDX.Vector3[count]) : (s.T, s.B);
        Parallel.For(0, (count + 4095) / 4096, part =>
        {
            for (int v = part * 4096; v < Math.Min(count, (part + 1) * 4096); v++)
            {
                Matrix4x4 m = default;
                float total = 0;
                for (int k = v * 4; k < v * 4 + 4; k++)
                {
                    float w = s.Weights[k];
                    if (w <= 0 || s.Joints[k] >= moves.Length) continue;
                    m += moves[s.Joints[k]] * w;
                    total += w;
                }
                m = total > 0 ? m * (1 / total) : Matrix4x4.Identity;
                var at = Vector3.Transform(new Vector3(s.Positions[v * 3], s.Positions[v * 3 + 1], s.Positions[v * 3 + 2]), m);
                p[v] = new(at.X, at.Y, at.Z);
                n[v] = Turn(new(s.Normals[v * 3], s.Normals[v * 3 + 1], s.Normals[v * 3 + 2]), m);
                if (!tangents) continue;
                var (x, y) = (g.Tangents![v], g.BiTangents![v]);
                t[v] = Turn(new(x.X, x.Y, x.Z), m);
                b[v] = Turn(new(y.X, y.Y, y.Z), m);
            }
        });
        (s.P, s.N, s.T, s.B) = (p, n, t, b);
    }

    private static SDX.Vector3 Turn(Vector3 v, in Matrix4x4 m)
    {
        v = Vector3.Normalize(Vector3.TransformNormal(v, m));
        return float.IsFinite(v.X) ? new(v.X, v.Y, v.Z) : new(0, 1, 0);
    }

    /// <summary>Shows the last pose in the meshes of <paramref name="view"/>.</summary>
    public void Apply(PersonView view)
    {
        var shown = view.Parts.ToLookup(x => x.Mesh, x => x.Shown);
        foreach (var s in _skins)
        {
            if (s.P.Length == 0) continue;
            var (p, n) = (new Vector3Collection(s.P), new Vector3Collection(s.N));
            var (t, b) = s.T.Length > 0 ? (new Vector3Collection(s.T), new Vector3Collection(s.B)) : (null, null);
            foreach (var g in shown[s.Mesh])
            {
                // of these four the last one set sends them all to the graphics card
                if (t != null) { g.Tangents = t; g.BiTangents = b; }
                g.Normals = n;
                g.Positions = p;
            }
        }
    }

    /// <summary>The box the last pose is in.</summary>
    public SDX.BoundingBox Bounds()
    {
        var (min, max) = (new SDX.Vector3(float.MaxValue), new SDX.Vector3(float.MinValue));
        foreach (var p in _skins.SelectMany(s => s.P)) (min, max) = (SDX.Vector3.Min(min, p), SDX.Vector3.Max(max, p));
        return new(min, max);
    }
}
