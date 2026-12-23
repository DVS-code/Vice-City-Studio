using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>The keys posed by hand on a clip, by the clip's own time line: what the backend's anim.rs (Pose) writes, worked out here so that the view follows
/// the pointer.</summary>
public sealed class PoseLayer
{
    private readonly Dictionary<string, PoseKey[]> _keys;
    private readonly double _start, _end, _speed, _seconds, _blend;
    private readonly bool _reverse;

    /// <param name="whole">seconds of the movement the clip is made of</param>
    public PoseLayer(ClipChange change, double whole)
    {
        _keys = change.Pose.GroupBy(k => k.Bone).ToDictionary(g => g.Key, g => g.OrderBy(k => k.At).ToArray());
        (_start, _end, _speed, _reverse) = (change.Start ?? 0, change.End ?? whole, change.Speed, change.Reverse);
        _seconds = (_end - _start) / _speed;
        _blend = Math.Min(change.LoopBlend, _seconds / 2);
    }

    public IEnumerable<string> Bones => _keys.Keys;

    /// <summary>The movement's time at a time of the clip, and back.</summary>
    public double Source(double t) => _reverse ? _end - t * _speed : _start + t * _speed;
    public double Clip(double source) => (_reverse ? _end - source : source - _start) / _speed;

    public (Quaternion Turn, Vector3 Move) At(string bone, double t)
    {
        var now = Sample(bone, Source(t));
        if (_blend <= 0 || t <= _seconds - _blend) return now;
        var first = Sample(bone, Source(0));
        float k = Ease((t - (_seconds - _blend)) / _blend);
        return (Quaternion.Lerp(now.Turn, first.Turn, k), Vector3.Lerp(now.Move, first.Move, k));
    }

    /// <summary>What is added to a bone at a time of the movement.</summary>
    public (Quaternion Turn, Vector3 Move) Sample(string bone, double at)
    {
        if (!_keys.TryGetValue(bone, out var keys)) return (Quaternion.Identity, Vector3.Zero);
        int i = Array.FindIndex(keys, k => k.At > at);
        if (i <= 0) return Of(keys[i < 0 ? ^1 : 0]);
        var (a, b) = (Of(keys[i - 1]), Of(keys[i]));
        float x = Ease((at - keys[i - 1].At) / (keys[i].At - keys[i - 1].At));
        return (Quaternion.Lerp(a.Turn, b.Turn, x), Vector3.Lerp(a.Move, b.Move, x));
    }

    private static float Ease(double x) { x = Math.Clamp(x, 0, 1); return (float)(x * x * (3 - 2 * x)); }
    private static (Quaternion Turn, Vector3 Move) Of(PoseKey k) => (new(k.Turn[0], k.Turn[1], k.Turn[2], k.Turn[3]), new(k.Move[0], k.Move[1], k.Move[2]));
}

/// <summary>Changes to a pose, and which part of the body is which bone.</summary>
public static class Posing
{
    public const string Body = "SKEL_ROOT";
    /// <summary>Keys nearer than this are one.</summary>
    public const double Same = 0.02;

    /// <summary>The parts that can be posed. Small: a finger's, shown with its hand only.</summary>
    public static readonly IReadOnlyList<BodyPart> Parts = Make();

    private static List<BodyPart> Make()
    {
        var all = new List<BodyPart>
        {
            new("Whole body", Body), new("Hips", "SKEL_Pelvis"), new("Lower back", "SKEL_Spine1"), new("Middle back", "SKEL_Spine3"), new("Chest", "SKEL_Spine5"),
            new("Neck", "SKEL_Neck1"), new("Head", "SKEL_Head"),
        };
        foreach (var (side, s) in new[] { ("Left", "L"), ("Right", "R") })
            foreach (var (title, bone) in new[] { ("shoulder", "Clavicle"), ("upper arm", "UpperArm"), ("forearm", "Forearm"), ("hand", "Hand"), ("thigh", "Thigh"), ("shin", "Calf"), ("foot", "Foot"), ("toes", "Toe0") })
                all.Add(new($"{side} {title}", $"SKEL_{s}_{bone}"));
        foreach (var (side, s) in new[] { ("Left", "L"), ("Right", "R") })
            foreach (var (title, f) in new[] { ("thumb", 0), ("index finger", 1), ("middle finger", 2), ("ring finger", 3), ("little finger", 4) })
                for (int k = 1; k <= 3; k++) all.Add(new($"{side} {title} {k}", $"SKEL_{s}_Finger{f}{(f == 0 ? k - 1 : k)}", $"SKEL_{s}_Hand"));
        return all;
    }

    /// <summary>The two bones above a hand or a foot, which bend to take it somewhere.</summary>
    public static (string Upper, string Lower)? Limb(string bone)
    {
        var m = System.Text.RegularExpressions.Regex.Match(bone, "^SKEL_([LR])_(Hand|Foot)$");
        if (!m.Success) return null;
        var s = m.Groups[1].Value;
        return m.Groups[2].Value == "Hand" ? ($"SKEL_{s}_UpperArm", $"SKEL_{s}_Forearm") : ($"SKEL_{s}_Thigh", $"SKEL_{s}_Calf");
    }

    public static bool CanMove(string bone) => bone == Body || Limb(bone) != null;

    /// <summary>The change with a key on a bone, in place of one that is at that time.</summary>
    public static ClipChange WithKey(ClipChange change, string bone, double at, Quaternion turn, Vector3 move)
    {
        var key = new PoseKey(bone, Math.Round(at, 4), new[] { turn.X, turn.Y, turn.Z, turn.W }, new[] { move.X, move.Y, move.Z });
        return change with { Pose = change.Pose.Where(k => k.Bone != bone || Math.Abs(k.At - at) >= Same).Append(key).OrderBy(k => k.At).ToList() };
    }

    /// <summary>What to add to a bone so that it stands as <paramref name="world"/>, under a parent that stands as <paramref name="parent"/>.</summary>
    public static Quaternion Offset(Quaternion world, Quaternion parent, Quaternion own) =>
        Quaternion.Normalize(Quaternion.Conjugate(own) * Quaternion.Conjugate(parent) * world);

    /// <summary>How the two bones of an arm or a leg have to stand for its end to come to <paramref name="target"/>: bent at the middle joint the way they are
    /// bent now, then swung.</summary>
    public static (Quaternion Upper, Quaternion Lower) Reach(ClipPlayer.Joint upper, ClipPlayer.Joint lower, Vector3 end, Vector3 target)
    {
        Vector3 a = upper.At, b = lower.At;
        float ab = Vector3.Distance(a, b), bc = Vector3.Distance(b, end);
        float far = Math.Clamp(Vector3.Distance(a, target), MathF.Abs(ab - bc) + 0.01f, (ab + bc) * 0.999f);
        static float Between(Vector3 u, Vector3 v) => MathF.Acos(Math.Clamp(Vector3.Dot(Vector3.Normalize(u), Vector3.Normalize(v)), -1, 1));
        static float Corner(float beside1, float beside2, float across) => MathF.Acos(Math.Clamp((beside1 * beside1 + beside2 * beside2 - across * across) / (2 * beside1 * beside2), -1, 1));
        var axis = Vector3.Cross(b - a, end - b);
        // a straight limb: about whatever lies across it
        axis = axis.LengthSquared() > 1e-8f ? Vector3.Normalize(axis) : Vector3.Normalize(Vector3.Cross(b - a, MathF.Abs(Vector3.Normalize(b - a).Z) < 0.9f ? Vector3.UnitZ : Vector3.UnitX));
        // about that axis the elbow opens from its corner now to the one wanted, the shoulder the other way
        float open = Corner(ab, bc, far) - Between(a - b, end - b);
        float lift = Between(end - a, b - a) - Corner(ab, far, bc);
        var bend = Quaternion.CreateFromAxisAngle(axis, -open);
        var raise = Quaternion.CreateFromAxisAngle(axis, lift);
        var middle = a + Vector3.Transform(b - a, raise);
        var tip = middle + Vector3.Transform(end - b, raise * bend);
        var swing = Arc(tip - a, target - a);
        return (Quaternion.Normalize(swing * raise * upper.Turn), Quaternion.Normalize(swing * raise * bend * lower.Turn));
    }

    /// <summary>The shortest turn from one direction to another.</summary>
    private static Quaternion Arc(Vector3 from, Vector3 to)
    {
        if (from.LengthSquared() < 1e-12f || to.LengthSquared() < 1e-12f) return Quaternion.Identity;
        (from, to) = (Vector3.Normalize(from), Vector3.Normalize(to));
        float d = Vector3.Dot(from, to);
        if (d < -0.9999f) return Quaternion.CreateFromAxisAngle(Vector3.Normalize(Vector3.Cross(from, MathF.Abs(from.X) < 0.9f ? Vector3.UnitX : Vector3.UnitY)), MathF.PI);
        var c = Vector3.Cross(from, to);
        return Quaternion.Normalize(new(c.X, c.Y, c.Z, 1 + d));
    }
}

/// <param name="Hand">for a finger's joint, the hand it is on</param>
public sealed record BodyPart(string Title, string Bone, string? Hand = null);
