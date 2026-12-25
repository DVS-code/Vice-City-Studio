using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>How one source joint ends up on the GTA VI skeleton.</summary>
public sealed record BoneMapping(string Source, string Target, string Rule);

public sealed class ConversionResult
{
    public string OutputGlb { get; init; } = "";
    public string BoneMapFile { get; init; } = "";
    public string ReportFile { get; init; } = "";
    public List<BoneMapping> Mappings { get; init; } = new();
    public List<string> Warnings { get; init; } = new();
    public float Scale { get; init; }
    public int Vertices { get; init; }
    public int Triangles { get; init; }
}

/// <summary>
/// Re-rigs a humanoid glTF onto the GTA VI ped skeleton (SKEL_* bone names): the joint naming of Mixamo, Unreal /
/// MetaHuman, VRM, Sketchfab and the Khronos samples is recognised (after the FH6 Character Converter's
/// humanoid_import), and joints the skeleton has no place for hand their weights to their nearest mapped ancestor. The
/// model is laid onto the target character's body, bone by bone: in its pose, its size and its place, as Model Swap
/// and the game need it. The result is a GLB with the game's own skeleton.
/// </summary>
public static class CharacterConverter
{
    // ---------- naming ----------

    /// <summary>The Unreal-style canonical name of a humanoid joint (pelvis, spine_01, upperarm_l, index_01_r…), or the name itself.</summary>
    public static string Canonical(string name)
    {
        if (name.StartsWith("SKEL_")) return name;
        var direct = CanonicalCore(name);
        if (direct != name) return direct;
        // Sketchfab and some exporters append a node number (mixamorig_Hips_01, mixamorig_LeftForeArm_010): try without it.
        var stripped = Regex.Replace(name, @"_\d+$", "");
        if (stripped != name)
        {
            var again = CanonicalCore(stripped);
            if (again != stripped) return again;
        }
        return name;
    }

    private static string CanonicalCore(string name)
    {
        var raw = Regex.Replace(name, @"_\d+$", "");
        if (Regex.IsMatch(name, @"^(?:.*:)?(?:Hips|Spine\d*|Neck\d*|Head|Left\w+|Right\w+)_\d+$")) name = raw;
        if (raw is "root" or "pelvis" or "head" ||
            Regex.IsMatch(raw, @"^(spine|neck)_\d\d$|^(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball)_[lr]$|^(thumb|index|middle|ring|pinky)_(\d\d|metacarpal)_[lr]$"))
            return raw;

        var key = Regex.Replace(name.Split(':').Last().ToLowerInvariant(), "[^a-z0-9]", "");
        key = Regex.Replace(key, @"^mixamorig\d*", "");
        // Rigify counts the trunk from the hips up to the head
        if (Regex.Match(name, @"^(?:DEF|ORG)[-_]spine(?:[._](\d{3}))?$", RegexOptions.IgnoreCase) is { Success: true } rigify)
            return rigify.Groups[1].Value switch { "" => "pelvis", "001" => "spine_01", "002" => "spine_03", "003" => "spine_05", "004" => "neck_01", "005" => "neck_02", _ => "head" };
        // Blender's Rigify / DEF- prefixes and "bip01" style rigs.
        foreach (var prefix in new[] { "valvebiped", "def", "bip001", "bip01", "armature", "jnt", "bn", "skel", "ccbase", "jbipc", "jbip" })
            if (key.StartsWith(prefix) && key.Length > prefix.Length + 2) key = key[prefix.Length..];

        var center = new Dictionary<string, string>
        {
            ["hips"] = "pelvis", ["hip"] = "pelvis", ["pelvis"] = "pelvis", ["spine"] = "spine_01", ["spine1"] = "spine_03",
            ["spine2"] = "spine_05", ["spine3"] = "spine_05", ["chest"] = "spine_03", ["upperchest"] = "spine_05",
            ["spine01"] = "spine_03", ["spine02"] = "spine_05", ["waist"] = "spine_01",
            ["neck"] = "neck_01", ["neck1"] = "neck_02", ["necktwist01"] = "neck_01", ["necklower"] = "neck_01", ["neckupper"] = "neck_02", ["head"] = "head", ["head1"] = "head", ["root"] = "root", ["rootjoint"] = "root"
        };
        if (center.TryGetValue(key, out var c)) return c;

        var sample = key.StartsWith("skeleton") ? key["skeleton".Length..] : key;
        var centers = new Dictionary<string, string>
        {
            ["torsojoint1"] = "pelvis", ["torsojoint2"] = "spine_03", ["torsojoint3"] = "spine_05", ["neckjoint1"] = "neck_01", ["neckjoint2"] = "head"
        };
        if (centers.TryGetValue(sample, out var sc)) return sc;

        if (Finger(key) is { } finger) return finger;

        foreach (var (side, longSide) in new[] { ("l", "left"), ("r", "right") })
        {
            foreach (var (n, bone) in new[] { ("1", "thigh"), ("2", "calf"), ("3", "foot"), ("5", "ball") })
                if (sample == $"legjoint{side}{n}") return $"{bone}_{side}";
            foreach (var (n, bone) in new[] { ("1", "upperarm"), ("2", "lowerarm"), ("3", "hand") })
                if (sample == $"armjoint{side}{n}") return $"{bone}_{side}";

            var aliases = new (string Suffix, string Target)[]
            {
                ("shoulder", "clavicle"), ("clavicle", "clavicle"), ("collar", "clavicle"), ("shldrbend", "upperarm"), ("forearmbend", "lowerarm"), ("thighbend", "thigh"), ("elbow", "lowerarm"), ("hip", "thigh"), ("upperarm", "upperarm"), ("arm", "upperarm"),
                ("forearm", "lowerarm"), ("lowerarm", "lowerarm"), ("hand", "hand"), ("wrist", "hand"),
                ("upleg", "thigh"), ("upperleg", "thigh"), ("thigh", "thigh"), ("leg", "calf"), ("lowerleg", "calf"),
                ("shin", "calf"), ("knee", "calf"), ("calf", "calf"), ("foot", "foot"), ("ankle", "foot"),
                ("toebase", "ball"), ("toe", "ball"), ("toe0", "ball"), ("toes", "ball"), ("ball", "ball")
            };
            foreach (var (suffix, target) in aliases)
                if (key == longSide + suffix || key == suffix + longSide || key == side + suffix || key == suffix + side ||
                    key == suffix + "_" + side)
                    return $"{target}_{side}";
        }
        return name;
    }

    private static readonly string[] FingerNames = { "thumb", "index", "middle", "ring", "pinky" };

    /// <summary>A finger's joint by any of the usual names (LeftHandIndex1, f_index.01.L, leftIndexProximal, index_01_l, L Finger11).</summary>
    private static string? Finger(string key)
    {
        const string Sides = "(left|right|l|r)";
        static string Side(Match m, int a, int b) => m.Groups[a].Success == m.Groups[b].Success ? "" : (m.Groups[a].Success ? m.Groups[a] : m.Groups[b]).Value[..1];
        // 3ds Max's Biped: the finger's number, then the joint's, which the first has none of
        var m = Regex.Match(key, $"^{Sides}?finger([0-4])([1-3])?{Sides}?$");
        if (m.Success && Side(m, 1, 4) is { Length: > 0 } s)
        {
            int joint = m.Groups[3].Success ? int.Parse(m.Groups[3].Value) + 1 : 1;
            return $"{FingerNames[int.Parse(m.Groups[2].Value)]}_{(joint > 3 ? "end" : $"{joint:00}")}_{s}";
        }
        m = Regex.Match(key, $"^{Sides}?(?:hand|f)?(thumb|index|middle|mid|ring|pinky|little)(?:finger)?(0*[1-4]|metacarpal|proximal|intermediate|distal){Sides}?$");
        if (!m.Success || Side(m, 1, 4) is not { Length: > 0 } side) return null;
        var name = m.Groups[2].Value switch { "mid" => "middle", "little" => "pinky", var n => n };
        var part = m.Groups[3].Value switch
        {
            "metacarpal" => name == "thumb" ? "01" : "metacarpal",
            "proximal" => name == "thumb" ? "02" : "01",
            "intermediate" => "02",
            "distal" => "03",
            var n => int.Parse(n) is var i and < 4 ? $"{i:00}" : "end"
        };
        return $"{name}_{part}_{side}";
    }

    /// <summary>The GTA VI ped bone for a canonical name, or null.</summary>
    public static string? Gta6Bone(string canonical)
    {
        if (canonical.StartsWith("SKEL_")) return canonical;
        switch (canonical)
        {
            case "root": return "SKEL_ROOT";
            case "pelvis": return "SKEL_Pelvis";
            case "spine_01": return "SKEL_Spine1";
            case "spine_02": return "SKEL_Spine2";
            case "spine_03": return "SKEL_Spine3";
            case "spine_04": return "SKEL_Spine4";
            case "spine_05": return "SKEL_Spine5";
            case "neck_01": return "SKEL_Neck0";
            case "neck_02": return "SKEL_Neck1";
            case "head": return "SKEL_Head";
        }
        var m = Regex.Match(canonical, @"^(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball)_([lr])$");
        if (m.Success)
        {
            var side = m.Groups[2].Value == "l" ? "L" : "R";
            return m.Groups[1].Value switch
            {
                "clavicle" => $"SKEL_{side}_Clavicle",
                "upperarm" => $"SKEL_{side}_UpperArm",
                "lowerarm" => $"SKEL_{side}_Forearm",
                "hand" => $"SKEL_{side}_Hand",
                "thigh" => $"SKEL_{side}_Thigh",
                "calf" => $"SKEL_{side}_Calf",
                "foot" => $"SKEL_{side}_Foot",
                "ball" => $"SKEL_{side}_Toe0",
                _ => null
            };
        }
        // Fingers: thumb 0 (three joints), index 1, middle 2, ring 3, pinky 4 (metacarpal then three joints).
        m = Regex.Match(canonical, @"^(thumb|index|middle|ring|pinky)_(metacarpal|\d\d)_([lr])$");
        if (m.Success)
        {
            var side = m.Groups[3].Value == "l" ? "L" : "R";
            int finger = Array.IndexOf(FingerNames, m.Groups[1].Value);
            var part = m.Groups[2].Value;
            int joint;
            if (finger == 0) joint = part == "metacarpal" ? 0 : Math.Min(int.Parse(part) - 1, 2);
            else joint = part == "metacarpal" ? 0 : Math.Min(int.Parse(part), 3);
            return $"SKEL_{side}_Finger{finger}{joint}";
        }
        return null;
    }

    /// <summary>GTA V's own skeleton, told by its one neck bone: GTA VI has three, by other names.</summary>
    private static bool IsGtaV(IEnumerable<string> names)
    {
        var all = names.ToHashSet();
        return all.Contains("SKEL_Neck_1") && !all.Contains("SKEL_Neck0");
    }

    /// <summary>
    /// The GTA VI bone that a bone of GTA V's skeleton is, where the names mislead: that one has one neck bone, four in the back, and none inside
    /// the palm, so its first finger joints are the second here. Null where both games mean the same by the name.
    /// </summary>
    private static string? FromGtaV(string name) => name switch
    {
        "SKEL_Neck_1" => "SKEL_Neck0",
        "SKEL_Spine0" => "SKEL_Spine1",
        "SKEL_Spine1" => "SKEL_Spine3",
        "SKEL_Spine2" => "SKEL_Spine4",
        "SKEL_Spine3" => "SKEL_Spine5",
        _ => Regex.Match(name, "^(SKEL_[LR]_Finger[1-4])([0-2])$") is { Success: true } f ? f.Groups[1].Value + (f.Groups[2].Value[0] - '0' + 1) : null
    };

    /// <summary>Which of the game's bones the bones of a file are, by their names; those that already have the game's names for them are left out.</summary>
    public static Dictionary<string, string> GameBones(IReadOnlyCollection<string> names)
    {
        bool gtaV = IsGtaV(names);
        var bones = new Dictionary<string, string>();
        foreach (var name in names.Where(n => n.Length > 0))
            if ((!name.StartsWith("SKEL_") ? Gta6Bone(Canonical(name)) : gtaV ? FromGtaV(name) : null) is { } bone) bones[name] = bone;
        return bones;
    }

    private static readonly string[] Required =
    {
        "SKEL_Pelvis", "SKEL_Head", "SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_R_UpperArm", "SKEL_R_Forearm",
        "SKEL_R_Hand", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot"
    };

    // ---------- the pose ----------

    /// <summary>How what hangs on one bone moves onto the game's body (as garment.rs <c>Way</c> does for clothes).</summary>
    private abstract record Way
    {
        public abstract Vector3 Place(Vector3 v);
        public abstract Vector3 Direct(Vector3 n);
    }

    /// <summary>From one joint to the game's: longer along the bone, turned, and twisted more and more towards its end.</summary>
    private sealed record Limb(Vector3 From, Vector3 To, Vector3 Along, float Long, float Wide, Quaternion Turn) : Way
    {
        /// <summary>For a foot: how its height grows, so that the sole stays flat on the ground. 0: as its width.</summary>
        public float High { get; init; }
        public Vector3 Axis { get; init; } = Vector3.UnitY;
        public float Twist { get; init; }
        public float Length { get; init; } = 1;

        public override Vector3 Place(Vector3 v)
        {
            var d = v - From;
            float a = Vector3.Dot(d, Along);
            var p = (d - Along * a) * Wide + Along * (a * Long);
            if (High > 0) p.Y = d.Y * High;
            p = Vector3.Transform(p, Turn);
            if (Twist != 0) p = Vector3.Transform(p, Quaternion.CreateFromAxisAngle(Axis, Twist * Math.Clamp(a / Length, 0, 1)));
            return To + p;
        }

        public override Vector3 Direct(Vector3 n)
        {
            n = Vector3.Transform(n, Turn);
            return Twist == 0 ? n : Vector3.Transform(n, Quaternion.CreateFromAxisAngle(Axis, Twist / 2));
        }
    }

    /// <summary>The trunk: its own width and height, and where its middle line is at each height.</summary>
    private sealed record Trunk(Vector3 From, Vector3 FromEnd, Vector3 To, Vector3 ToEnd, float Wide, float Deep) : Way
    {
        public override Vector3 Place(Vector3 v)
        {
            float t = (v.Y - From.Y) / (FromEnd.Y - From.Y), c = Math.Clamp(t, -0.3f, 1.2f);
            var (a, b) = (Vector3.Lerp(From, FromEnd, c), Vector3.Lerp(To, ToEnd, c));
            return new(b.X + (v.X - a.X) * Wide, To.Y + (ToEnd.Y - To.Y) * t, b.Z + (v.Z - a.Z) * Deep);
        }

        public override Vector3 Direct(Vector3 n) => n;
    }

    /// <summary>The turn that takes a direction to another by the shortest way.</summary>
    private static Quaternion TurnTo(Vector3 a, Vector3 b)
    {
        (a, b) = (Vector3.Normalize(a), Vector3.Normalize(b));
        float c = Vector3.Dot(a, b);
        if (c < -0.9999f) return Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI);
        return Quaternion.Normalize(new Quaternion(Vector3.Cross(a, b), 1 + c));
    }

    /// <summary>The turn of a frame: what +X, +Y and +Z become.</summary>
    private static Quaternion Frame(Vector3 x, Vector3 y, Vector3 z) =>
        Quaternion.Normalize(Quaternion.CreateFromRotationMatrix(new Matrix4x4(x.X, x.Y, x.Z, 0, y.X, y.Y, y.Z, 0, z.X, z.Y, z.Z, 0, 0, 0, 0, 1)));

    /// <summary>The turn that stands the source up as the game's bodies stand: +Y up, +Z ahead, their left at +X.</summary>
    private static Quaternion Upright(Dictionary<string, Vector3> at)
    {
        var up = at["SKEL_Head"] - (at["SKEL_L_Thigh"] + at["SKEL_R_Thigh"]) / 2;
        var left = at["SKEL_L_Thigh"] - at["SKEL_R_Thigh"] + at["SKEL_L_UpperArm"] - at["SKEL_R_UpperArm"];
        if (up.Length() < 1e-9f || left.Length() < 1e-9f) throw new InvalidDataException("The model's bones are all in one place, so its pose can't be read.");
        up = Vector3.Normalize(up);
        left = Vector3.Normalize(left - up * Vector3.Dot(left, up));
        // a model that stands along the axes leans a little at most: it is not straightened
        static Vector3 Snap(Vector3 v)
        {
            foreach (var axis in new[] { Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ })
                if (Math.Abs(Vector3.Dot(v, axis)) > 0.9f) return axis * Math.Sign(Vector3.Dot(v, axis));
            return v;
        }
        var (u, l) = (Snap(up), Snap(left));
        if (Math.Abs(Vector3.Dot(u, l)) < 1e-3f) (up, left) = (u, l);
        return Quaternion.Inverse(Frame(left, up, Vector3.Cross(left, up)));
    }

    /// <summary>How what hangs on each bone goes onto the game's body, and how much larger that is.</summary>
    /// <param name="soles">the height of the sole under each foot of the source, and of the game's body</param>
    private static (Dictionary<string, Way> Ways, float Scale) Ways(Dictionary<string, Vector3> from, Dictionary<string, Vector3> to, Dictionary<string, float> soles, float ground)
    {
        Vector3 Hip(Dictionary<string, Vector3> j) => (j["SKEL_L_Thigh"] + j["SKEL_R_Thigh"]) / 2;
        // a model without a neck bone: where the arms begin
        Vector3 Neck(Dictionary<string, Vector3> j) => from.ContainsKey("SKEL_Neck0") ? j["SKEL_Neck0"] : (j["SKEL_L_UpperArm"] + j["SKEL_R_UpperArm"]) / 2;
        var (a0, a1, b0, b1) = (Hip(from), Neck(from), Hip(to), Neck(to));
        if (a1.Y - a0.Y < 1e-6f) throw new InvalidDataException("The model's neck isn't above its hips, so its pose can't be read.");

        float sum = a1.Y - a0.Y, game = b1.Y - b0.Y;
        foreach (var s in new[] { "L", "R" })
            foreach (var (p, q) in new[] { ("UpperArm", "Forearm"), ("Forearm", "Hand"), ("Thigh", "Calf"), ("Calf", "Foot") })
            {
                sum += Vector3.Distance(from[$"SKEL_{s}_{p}"], from[$"SKEL_{s}_{q}"]);
                game += Vector3.Distance(to[$"SKEL_{s}_{p}"], to[$"SKEL_{s}_{q}"]);
            }
        float whole = game / sum;
        float Across(Dictionary<string, Vector3> j) => Vector3.Distance(j["SKEL_L_UpperArm"], j["SKEL_R_UpperArm"]);
        float wide = Across(from) < 1e-6f ? whole : Math.Clamp(Across(to) / Across(from), whole * 0.85f, whole * 1.15f);

        var ways = new Dictionary<string, Way>();
        var trunk = new Trunk(a0, a1, b0, b1, wide, whole);
        foreach (var b in new[] { "SKEL_ROOT", "SKEL_Pelvis", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Spine2", "SKEL_Spine3", "SKEL_Spine4", "SKEL_Spine5", "SKEL_Spine6" }) ways[b] = trunk;
        Limb Still(string b) => new(from[b], to[b], Vector3.UnitY, whole, whole, Quaternion.Identity);
        Limb Along(string b, string end, Quaternion before)
        {
            var (d, e) = (from[end] - from[b], to[end] - to[b]);
            if (d.Length() < 1e-6f) return Still(b) with { Turn = before };
            return new Limb(from[b], to[b], Vector3.Normalize(d), e.Length() / d.Length(), whole, Quaternion.Normalize(TurnTo(Vector3.Transform(d, before), e) * before))
                { Axis = Vector3.Normalize(e), Length = d.Length() };
        }

        ways["SKEL_Head"] = Still("SKEL_Head");
        if (from.ContainsKey("SKEL_Neck0")) ways["SKEL_Neck0"] = ways["SKEL_Neck1"] = ways["SKEL_Neck2"] = Along("SKEL_Neck0", "SKEL_Head", Quaternion.Identity);
        foreach (var s in new[] { "L", "R" })
        {
            string B(string n) => $"SKEL_{s}_{n}";
            ways[B("Clavicle")] = Still(B("UpperArm"));
            var arm = Along(B("UpperArm"), B("Forearm"), Quaternion.Identity);
            var forearm = Along(B("Forearm"), B("Hand"), arm.Turn);
            var hand = Hand(B, forearm);
            // what the hand is turned about the forearm goes along the forearm, not into the wrist
            var rest = Quaternion.Normalize(hand.Turn * Quaternion.Inverse(forearm.Turn));
            float twist = 2 * MathF.Atan2(Vector3.Dot(new(rest.X, rest.Y, rest.Z), forearm.Axis), rest.W);
            if (twist > MathF.PI) twist -= 2 * MathF.PI;
            if (twist < -MathF.PI) twist += 2 * MathF.PI;
            ways[B("UpperArm")] = arm;
            ways[B("Forearm")] = forearm with { Twist = twist };
            ways[B("Hand")] = hand;
            for (int f = 0; f < 5; f++)
            {
                var before = hand.Turn;
                for (int j = 0; j < 4; j++)
                {
                    var (bone, next) = (B($"Finger{f}{j}"), B($"Finger{f}{j + 1}"));
                    if (!from.ContainsKey(bone) || !to.ContainsKey(bone)) continue;
                    var way = from.ContainsKey(next) && to.ContainsKey(next) ? Along(bone, next, before) : Still(bone) with { Turn = before };
                    ways[bone] = way;
                    before = way.Turn;
                }
            }

            var thigh = Along(B("Thigh"), B("Calf"), Quaternion.Identity);
            ways[B("Thigh")] = thigh;
            ways[B("Calf")] = Along(B("Calf"), B("Foot"), thigh.Turn);
            var (foot, there) = (from[B("Foot")], to[B("Foot")]);
            float over = foot.Y - soles[s];
            float high = over > 1e-6f ? Math.Clamp((there.Y - ground) / over, whole * 0.5f, whole * 2f) : whole;
            var ahead = Vector3.UnitZ;
            var (length, turn) = (whole, Quaternion.Identity);
            if (from.TryGetValue(B("Toe0"), out var toe) && to.TryGetValue(B("Toe0"), out var ball))
            {
                Vector3 d = new(toe.X - foot.X, 0, toe.Z - foot.Z), e = new(ball.X - there.X, 0, ball.Z - there.Z);
                if (d.Length() > over * 0.2f && d.Length() > 1e-6f)
                {
                    ahead = Vector3.Normalize(d);
                    length = Math.Clamp(e.Length() / d.Length(), whole * 0.7f, whole * 1.4f);
                    turn = TurnTo(d, e);
                }
            }
            ways[B("Foot")] = ways[B("Toe0")] = new Limb(foot, there, ahead, length, whole, turn) { High = high };
        }
        return (ways, whole);

        // a hand as its fingers lie; one without fingers goes on as the forearm
        Limb Hand(Func<string, string> b, Limb forearm)
        {
            var goesOn = Still(b("Hand")) with { Turn = forearm.Turn };
            string[] knuckles = { b("Finger11"), b("Finger21"), b("Finger41") };
            if (!knuckles.All(k => from.ContainsKey(k) && to.ContainsKey(k))) return goesOn;
            Quaternion? Lies(Dictionary<string, Vector3> j)
            {
                var ahead = j[knuckles[1]] - j[b("Hand")];
                var side = j[knuckles[0]] - j[knuckles[2]];
                var up = Vector3.Cross(ahead, side);
                if (up.Length() < 1e-9f) return null;
                (ahead, up) = (Vector3.Normalize(ahead), Vector3.Normalize(up));
                return Frame(ahead, up, Vector3.Cross(ahead, up));
            }
            if (Lies(from) is not { } mine || Lies(to) is not { } theirs) return goesOn;
            var d = from[knuckles[1]] - from[b("Hand")];
            return new Limb(from[b("Hand")], to[b("Hand")], Vector3.Normalize(d), Vector3.Distance(to[knuckles[1]], to[b("Hand")]) / d.Length(), whole,
                Quaternion.Normalize(theirs * Quaternion.Inverse(mine)));
        }
    }

    // ---------- conversion ----------

    private sealed record Piece(string Name, JsonObject Primitive, Vector3[] Position, Vector3[]? Normal, Vector3[]? Tangent, float[]? Hand, (string Bone, float Weight)[][] Weights);

    /// <summary>
    /// Puts <paramref name="sourcePath"/> onto the skeleton of the character in <paramref name="targetGlb"/>, in its pose, size and place, into
    /// <paramref name="outFolder"/>. <paramref name="boneMap"/> overrides names: source joint name to a canonical or SKEL_ name.
    /// </summary>
    public static ConversionResult Convert(string sourcePath, string targetGlb, string outFolder, string outName,
        IReadOnlyDictionary<string, string>? boneMap = null)
    {
        var doc = GltfDocument.Load(sourcePath);
        if (doc.Json["extensionsRequired"] is JsonArray needs && needs.Select(n => n!.GetValue<string>()).FirstOrDefault(n => n is "KHR_draco_mesh_compression" or "EXT_meshopt_compression") is { } packed)
            throw new InvalidDataException($"The model is compressed ({packed}). Export it again without compression.");
        var warnings = new List<string>();
        var skins = doc.Array("skins").Select(s => s!.AsObject()).ToList();
        if (skins.Count == 0)
            throw new InvalidDataException("The model has no skeleton (no glTF skin). Rig it in Blender first (for example with Mixamo's auto-rigger), then export a GLB.");
        var parents = doc.Parents();
        var world = doc.WorldMatrices();
        var jointsOf = skins.Select(s => (s["joints"] as JsonArray)!.Select(j => j!.GetValue<int>()).ToArray()).ToList();
        var joints = jointsOf.SelectMany(j => j).Distinct().ToArray();

        // each joint's bone, by name; the table of a VRM and the user's map come before that
        var target = joints.ToDictionary(j => j, j => Gta6Bone(Canonical(doc.NodeName(j))));
        ApplyChains(doc, joints, parents, target);
        ApplyVrm(doc, target);
        if (boneMap != null)
            foreach (var j in joints)
                if (boneMap.TryGetValue(doc.NodeName(j), out var mapped))
                    target[j] = string.IsNullOrWhiteSpace(mapped) ? null : mapped.StartsWith("SKEL_") ? mapped : Gta6Bone(Canonical(mapped));

        // the game's body
        var game = GltfDocument.Load(targetGlb);
        var gameWorld = game.WorldMatrices();
        var gameNode = new Dictionary<string, int>();
        for (int i = 0; i < gameWorld.Length; i++)
            if (game.NodeName(i) is var n && n.StartsWith("SKEL_")) gameNode.TryAdd(n, i);
        // the animals' bones have the names of people's too, but no hands above their knees
        float Height(string bone) => gameWorld[gameNode[bone]].Translation.Y;
        if (Required.Append("SKEL_L_Finger20").Any(r => !gameNode.ContainsKey(r)) || Height("SKEL_L_Hand") < Height("SKEL_L_Calf"))
            throw new InvalidDataException("The character to replace isn't built like a person. Choose another.");
        foreach (var j in joints)
            if (target[j] is { } bone && !gameNode.ContainsKey(bone))
            {
                if (boneMap?.ContainsKey(doc.NodeName(j)) == true) warnings.Add($"The game's skeleton has no {bone}: {doc.NodeName(j)} goes with its parent.");
                target[j] = null;
            }

        Directory.CreateDirectory(outFolder);
        var mapFile = Path.Combine(outFolder, outName + "_bones.json");
        var pretty = new JsonSerializerOptions { WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        var names = new Dictionary<string, string>();
        foreach (var j in joints) names.TryAdd(doc.NodeName(j), target[j] ?? "");
        File.WriteAllText(mapFile, JsonSerializer.Serialize(names, pretty));

        // the joint closest to the root says where a bone is
        var first = new Dictionary<string, int>();
        foreach (var j in joints.OrderBy(j => Depth(j, parents)))
            if (target[j] is { } bone) first.TryAdd(bone, j);
        var missing = Required.Where(r => !first.ContainsKey(r)).ToList();
        if (missing.Count > 0)
            throw new InvalidDataException($"These bones were not found: {string.Join(", ", missing)}. Write the model's own bones for them into {Path.GetFileName(mapFile)}, in the export folder, and choose it as the bone map.");

        // The pose the mesh was bound in, which is cleaner than the one the file happens to stand in. Of the skin with the most of the body;
        // every other node follows the joint it hangs on.
        int main = Enumerable.Range(0, skins.Count).MaxBy(s => jointsOf[s].Select(j => target[j]).Where(b => b != null && Required.Contains(b)).Distinct().Count());
        var bound = new Dictionary<int, Matrix4x4>();
        var binds = skins.Select(Inverse).ToList();
        if (binds[main] is { } inverse)
            for (int k = 0; k < jointsOf[main].Length; k++)
                if (Matrix4x4.Invert(inverse[k], out var m)) bound.TryAdd(jointsOf[main][k], m);
        if (Required.Any(r => !bound.TryGetValue(first[r], out var m) || !Matrix4x4.Invert(world[first[r]], out var w) || (w * m).GetDeterminant() <= 0)) bound.Clear();
        Matrix4x4 Pose(int node)
        {
            if (bound.Count == 0) return world[node];
            int at = node;
            while (at >= 0 && !bound.ContainsKey(at)) at = parents[at];
            if (at < 0) at = first["SKEL_Pelvis"];
            if (at == node) return bound[at];
            return Matrix4x4.Invert(world[at], out var back) ? world[node] * back * bound[at] : world[node];
        }
        var pose = Enumerable.Range(0, world.Length).Select(Pose).ToArray();

        // what isn't on a bone of the game goes with the nearest joint above it that is
        string Bone(int node)
        {
            for (int at = node; at >= 0; at = parents[at])
                if (target.TryGetValue(at, out var b) && b != null) return b;
            return "SKEL_Pelvis";
        }
        var mappings = joints.Select(j => new BoneMapping(doc.NodeName(j), Bone(j), target[j] != null ? "named" : "nearest_mapped_ancestor")).ToList();

        var stand = Upright(first.ToDictionary(b => b.Key, b => pose[b.Value].Translation));
        var from = first.ToDictionary(b => b.Key, b => Vector3.Transform(pose[b.Value].Translation, stand));
        var to = gameNode.ToDictionary(b => b.Key, b => gameWorld[b.Value].Translation);

        // every mesh, standing as the game's bodies do
        var pieces = Read(doc, pose, jointsOf, binds, Bone, stand, warnings);
        if (pieces.Count == 0) throw new InvalidDataException("The model has no mesh.");
        var soles = new[] { "L", "R" }.ToDictionary(s => s, s => pieces.SelectMany(p => p.Position.Where((_, v) => p.Weights[v].Any(w => w.Weight > 0.5f && (w.Bone == $"SKEL_{s}_Foot" || w.Bone == $"SKEL_{s}_Toe0"))))
            .Select(v => v.Y).DefaultIfEmpty(from[$"SKEL_{s}_Foot"].Y).Min());
        float ground = Lowest(game, gameWorld, Math.Min(to["SKEL_L_Foot"].Y, to["SKEL_R_Foot"].Y));
        var (ways, scale) = Ways(from, to, soles, ground);

        if (doc.Json["animations"] is JsonArray { Count: > 0 } clips) warnings.Add($"{clips.Count} animation{(clips.Count == 1 ? " was" : "s were")} left out.");
        var (made, vertices, triangles) = Build(doc, pieces, ways, game, gameWorld, gameNode);
        var outGlb = Path.Combine(outFolder, outName + "_gta6.glb");
        made.SaveGlb(outGlb);

        var report = new StringBuilder();
        report.AppendLine($"Source:  {sourcePath}");
        report.AppendLine($"Target:  {targetGlb}");
        report.AppendLine($"Output:  {outGlb}");
        report.AppendLine($"Scale:   {scale:0.#####}");
        report.AppendLine($"Joints:  {joints.Length} in the source, {mappings.Count(m => m.Rule == "named")} on GTA VI bones");
        report.AppendLine($"Mesh:    {vertices:N0} vertices, {triangles:N0} triangles");
        foreach (var w in warnings) report.AppendLine("Note:    " + w);
        report.AppendLine();
        foreach (var m in mappings) report.AppendLine($"{m.Source,-40} -> {m.Target,-22} {m.Rule}");
        var reportFile = Path.Combine(outFolder, outName + "_report.txt");
        File.WriteAllText(reportFile, report.ToString());

        return new ConversionResult { OutputGlb = outGlb, BoneMapFile = mapFile, ReportFile = reportFile, Mappings = mappings, Warnings = warnings, Scale = scale, Vertices = vertices, Triangles = triangles };

        Matrix4x4[]? Inverse(JsonObject skin)
        {
            if (skin["inverseBindMatrices"] is not JsonNode at) return null;
            var f = doc.ReadFloats(at.GetValue<int>(), out _);
            return Enumerable.Range(0, f.Length / 16).Select(i => Matrix(f.AsSpan(i * 16, 16))).ToArray();
        }
    }

    private static Matrix4x4 Matrix(ReadOnlySpan<float> f) => new(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);

    /// <summary>The lowest point of the game's character: what it stands on.</summary>
    private static float Lowest(GltfDocument game, Matrix4x4[] world, float feet)
    {
        float low = feet;
        var nodes = game.Array("nodes");
        for (int n = 0; n < nodes.Count; n++)
        {
            if (nodes[n]!["mesh"] is not JsonNode mesh) continue;
            // the parts are drawn where they lie: their joints are at rest
            var at = nodes[n]!["skin"] == null ? world[n] : Matrix4x4.Identity;
            foreach (var p in (game.Array("meshes")[mesh.GetValue<int>()]!["primitives"] as JsonArray)!)
                if (p!["attributes"]?["POSITION"] is JsonNode pos)
                    foreach (var v in Vectors(game.ReadFloats(pos.GetValue<int>(), out _), 3)) low = Math.Min(low, Vector3.Transform(v, at).Y);
        }
        // hair or a bag below the feet by far isn't the ground
        return Math.Max(low, feet - 0.25f);
    }

    private static Vector3[] Vectors(float[] f, int stride)
    {
        var v = new Vector3[f.Length / stride];
        for (int i = 0; i < v.Length; i++) v[i] = new(f[i * stride], f[i * stride + 1], f[i * stride + 2]);
        return v;
    }

    /// <summary>Every primitive of the scene in the pose of its joints, turned by <paramref name="stand"/>, its points with the bones they follow.</summary>
    private static List<Piece> Read(GltfDocument doc, Matrix4x4[] pose, List<int[]> jointsOf, List<Matrix4x4[]?> binds, Func<int, string> bone, Quaternion stand, List<string> warnings)
    {
        var pieces = new List<Piece>();
        var nodes = doc.Array("nodes");
        bool shapes = false;
        for (int n = 0; n < nodes.Count; n++)
        {
            if (nodes[n]!["mesh"] is not JsonNode meshRef) continue;
            int? skin = nodes[n]!["skin"]?.GetValue<int>();
            foreach (var primNode in (doc.Array("meshes")[meshRef.GetValue<int>()]!["primitives"] as JsonArray)!)
            {
                var prim = primNode!.AsObject();
                var attributes = prim["attributes"]!.AsObject();
                // lines and points draw nothing on a character
                if (attributes["POSITION"] is not JsonNode posRef || (prim["mode"]?.GetValue<int>() ?? 4) != 4) continue;
                shapes |= prim["targets"] is JsonArray { Count: > 0 };
                float[]? Floats(string name, out int parts)
                {
                    parts = 0;
                    return attributes[name] is JsonNode at ? doc.ReadFloats(at.GetValue<int>(), out parts) : null;
                }
                var pos = Vectors(doc.ReadFloats(posRef.GetValue<int>(), out _), 3);
                var normals = Floats("NORMAL", out _) is { } nf ? Vectors(nf, 3) : null;
                var tf = Floats("TANGENT", out _);
                var tangents = tf == null ? null : Vectors(tf, 4);
                var hand = tf?.Where((_, i) => i % 4 == 3).ToArray();
                var weights = new (string, float)[pos.Length][];

                if (skin is { } s && attributes["JOINTS_0"] != null && attributes["WEIGHTS_0"] != null)
                {
                    var js = jointsOf[s];
                    var bones = js.Select(bone).ToArray();
                    var move = js.Select((j, k) => (binds[s] is { } b && k < b.Length ? b[k] : Matrix4x4.Identity) * pose[j]).ToArray();
                    var sets = Enumerable.Range(0, 4).Where(i => attributes[$"JOINTS_{i}"] != null && attributes[$"WEIGHTS_{i}"] != null)
                        .Select(i => (J: doc.ReadInts(attributes[$"JOINTS_{i}"]!.GetValue<int>()), W: doc.ReadFloats(attributes[$"WEIGHTS_{i}"]!.GetValue<int>(), out _))).ToList();
                    var sum = new Dictionary<string, float>(8);
                    for (int v = 0; v < pos.Length; v++)
                    {
                        sum.Clear();
                        var m = new Matrix4x4();
                        float all = 0;
                        foreach (var (j, w) in sets)
                            for (int k = v * 4; k < v * 4 + 4; k++)
                            {
                                if (w[k] <= 0 || j[k] >= js.Length) continue;
                                m += move[j[k]] * w[k];
                                all += w[k];
                                sum[bones[j[k]]] = sum.GetValueOrDefault(bones[j[k]]) + w[k];
                            }
                        if (all <= 0)
                        {
                            (m, all) = (move[0], 1);
                            sum["SKEL_Pelvis"] = 1;
                        }
                        Move(v, m * (1 / all));
                        var top = sum.OrderByDescending(x => x.Value).Take(4).ToArray();
                        float kept = top.Sum(x => x.Value);
                        weights[v] = top.Select(x => (x.Key, x.Value / kept)).ToArray();
                    }
                }
                else
                {
                    var rigid = new[] { (bone(n), 1f) };
                    for (int v = 0; v < pos.Length; v++)
                    {
                        Move(v, pose[n]);
                        weights[v] = rigid;
                    }
                }
                pieces.Add(new(doc.NodeName(n), prim, pos, normals, tangents, hand, weights));

                void Move(int v, in Matrix4x4 m)
                {
                    pos[v] = Vector3.Transform(Vector3.Transform(pos[v], m), stand);
                    if (normals != null) normals[v] = Vector3.Transform(Unit(Vector3.TransformNormal(normals[v], m)), stand);
                    if (tangents != null) tangents[v] = Vector3.Transform(Unit(Vector3.TransformNormal(tangents[v], m)), stand);
                }
            }
        }
        if (shapes) warnings.Add("Shape keys (faces, expressions) were left out.");
        return pieces;
    }

    private static Vector3 Unit(Vector3 v) => v.Length() is > 1e-12f and var l ? v / l : Vector3.UnitY;

    /// <summary>The model on the game's skeleton: the pieces placed, with only the bones they follow and those above.</summary>
    private static (GltfDocument Made, int Vertices, int Triangles) Build(GltfDocument doc, List<Piece> pieces, Dictionary<string, Way> ways, GltfDocument game, Matrix4x4[] gameWorld, Dictionary<string, int> gameNode)
    {
        var bin = new MemoryStream();
        var (views, accessors, meshes, nodes) = (new JsonArray(), new JsonArray(), new JsonArray(), new JsonArray());
        int View(byte[] data)
        {
            while (bin.Length % 4 != 0) bin.WriteByte(0);
            views.Add(new JsonObject { ["buffer"] = 0, ["byteOffset"] = bin.Length, ["byteLength"] = data.Length });
            bin.Write(data);
            return views.Count - 1;
        }
        int Accessor(byte[] data, int componentType, string type, int count, float[]? corners = null)
        {
            var a = new JsonObject { ["bufferView"] = View(data), ["componentType"] = componentType, ["type"] = type, ["count"] = count };
            if (corners != null) (a["min"], a["max"]) = (MinMax(corners, true), MinMax(corners, false));
            accessors.Add(a);
            return accessors.Count - 1;
        }
        static float[] Flat(Vector3[] v) => System.Runtime.InteropServices.MemoryMarshal.Cast<Vector3, float>(v).ToArray();

        // the bones, each with all above it
        var gameParents = game.Parents();
        var used = pieces.SelectMany(p => p.Weights.SelectMany(w => w)).Select(w => w.Bone).Concat(Required).Distinct().Where(gameNode.ContainsKey).ToHashSet();
        var bones = new List<int>();
        void Take(int n)
        {
            if (n < 0 || bones.Contains(n) || gameParents[n] < 0 && !game.NodeName(n).StartsWith("SKEL_")) return;
            Take(gameParents[n]);
            bones.Add(n);
        }
        foreach (var b in used) Take(gameNode[b]);
        var number = bones.Select((n, i) => (Name: game.NodeName(n), i)).GroupBy(x => x.Name).ToDictionary(g => g.Key, g => g.First().i);
        var roots = new JsonArray();
        for (int i = 0; i < bones.Count; i++)
        {
            int parent = bones.IndexOf(gameParents[bones[i]]);
            var local = gameWorld[bones[i]];
            if (parent >= 0 && Matrix4x4.Invert(gameWorld[bones[parent]], out var back)) local *= back;
            nodes.Add(new JsonObject { ["name"] = game.NodeName(bones[i]), ["matrix"] = new JsonArray(Values(local).Select(v => (JsonNode)v).ToArray()) });
            if (parent < 0) roots.Add(i);
            else
            {
                var above = nodes[parent]!.AsObject();
                if (above["children"] is not JsonArray children) above["children"] = children = new JsonArray();
                children.Add(i);
            }
        }
        var inverse = new float[bones.Count * 16];
        for (int i = 0; i < bones.Count; i++)
        {
            Matrix4x4.Invert(gameWorld[bones[i]], out var m);
            Values(m).CopyTo(inverse, i * 16);
        }

        int vertices = 0, triangles = 0;
        foreach (var p in pieces)
        {
            int count = p.Position.Length;
            var (pos, nrm, tan) = (new Vector3[count], p.Normal == null ? null : new Vector3[count], p.Tangent == null ? null : new Vector3[count]);
            var (js, ws) = (new ushort[count * 4], new float[count * 4]);
            for (int v = 0; v < count; v++)
            {
                Vector3 at = default, n = default, t = default;
                for (int k = 0; k < p.Weights[v].Length; k++)
                {
                    var (bone, w) = p.Weights[v][k];
                    var way = ways.TryGetValue(bone, out var own) ? own : ways["SKEL_Pelvis"];
                    at += way.Place(p.Position[v]) * w;
                    if (nrm != null) n += way.Direct(p.Normal![v]) * w;
                    if (tan != null) t += way.Direct(p.Tangent![v]) * w;
                    (js[v * 4 + k], ws[v * 4 + k]) = ((ushort)number[bone], w);
                }
                pos[v] = at;
                if (nrm != null) nrm[v] = Unit(n);
                if (tan != null) tan[v] = Unit(t);
            }
            var flat = Flat(pos);
            var made = new JsonObject { ["POSITION"] = Accessor(FloatBytes(flat), 5126, "VEC3", count, flat) };
            if (nrm != null) made["NORMAL"] = Accessor(FloatBytes(Flat(nrm)), 5126, "VEC3", count);
            if (tan != null) made["TANGENT"] = Accessor(FloatBytes(tan.SelectMany((t, i) => new[] { t.X, t.Y, t.Z, p.Hand![i] }).ToArray()), 5126, "VEC4", count);
            foreach (var (name, at) in p.Primitive["attributes"]!.AsObject())
                if (name.StartsWith("TEXCOORD_") || name.StartsWith("COLOR_"))
                {
                    var data = doc.ReadFloats(at!.GetValue<int>(), out int parts);
                    made[name] = Accessor(FloatBytes(data), 5126, $"VEC{parts}", data.Length / parts);
                }
            var joints = new byte[js.Length * 2];
            Buffer.BlockCopy(js, 0, joints, 0, joints.Length);
            made["JOINTS_0"] = Accessor(joints, 5123, "VEC4", count);
            made["WEIGHTS_0"] = Accessor(FloatBytes(ws), 5126, "VEC4", count);
            var primitive = new JsonObject { ["attributes"] = made };
            int corners = count;
            if (p.Primitive["indices"] is JsonNode indices)
            {
                var list = doc.ReadIndices(indices.GetValue<int>());
                corners = list.Length;
                var bytes = new byte[list.Length * 4];
                Buffer.BlockCopy(list, 0, bytes, 0, bytes.Length);
                primitive["indices"] = Accessor(bytes, 5125, "SCALAR", list.Length);
            }
            if (p.Primitive["material"] is JsonNode material) primitive["material"] = material.GetValue<int>();
            (vertices, triangles) = (vertices + count, triangles + corners / 3);
            meshes.Add(new JsonObject { ["primitives"] = new JsonArray(primitive) });
            int same = pieces.TakeWhile(x => x != p).Count(x => x.Name == p.Name);
            nodes.Add(new JsonObject { ["name"] = same == 0 ? p.Name : $"{p.Name}_{same}", ["mesh"] = meshes.Count - 1, ["skin"] = 0 });
            roots.Add(nodes.Count - 1);
        }

        var json = new JsonObject { ["asset"] = new JsonObject { ["version"] = "2.0", ["generator"] = "Vice City Studio character converter" }, ["scene"] = 0 };
        foreach (var key in new[] { "materials", "textures", "images", "samplers" })
            if (doc.Json[key] is JsonNode list) json[key] = list.DeepClone();
        foreach (var image in (json["images"] as JsonArray ?? new()).Select((x, i) => (Image: x!.AsObject(), i)))
            if (doc.ImageBytes(image.i) is { } picture)
            {
                image.Image.Remove("uri");
                image.Image["bufferView"] = View(picture);
                image.Image["mimeType"] ??= picture is [0x89, 0x50, ..] ? "image/png" : "image/jpeg";
            }
        // what the materials and pictures use; of a VRM's own nothing is left
        foreach (var key in new[] { "extensionsUsed", "extensionsRequired" })
            if (doc.Json[key] is JsonArray list && list.Select(x => x!.GetValue<string>()).Where(x => x.StartsWith("KHR_materials_") || x.Contains("texture")).ToArray() is { Length: > 0 } kept)
                json[key] = new JsonArray(kept.Select(x => (JsonNode)x).ToArray());
        json["skins"] = new JsonArray(new JsonObject { ["joints"] = new JsonArray(Enumerable.Range(0, bones.Count).Select(i => (JsonNode)i).ToArray()), ["inverseBindMatrices"] = Accessor(FloatBytes(inverse), 5126, "MAT4", bones.Count) });
        (json["bufferViews"], json["accessors"], json["meshes"], json["nodes"]) = (views, accessors, meshes, nodes);
        json["scenes"] = new JsonArray(new JsonObject { ["nodes"] = roots });
        json["buffers"] = new JsonArray(new JsonObject { ["byteLength"] = bin.Length });
        return (new GltfDocument(json, new() { bin.ToArray() }, null, ""), vertices, triangles);
    }

    private static float[] Values(Matrix4x4 m) => new[] { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };

    /// <summary>
    /// What a joint's name alone doesn't tell but where it hangs does. Arms and legs whose joints only have numbers (arm_joint_L__4_, __3_, __2_), which
    /// don't always count from the body, are taken in the order they hang on each other.
    /// </summary>
    private static void ApplyChains(GltfDocument doc, int[] joints, int[] parents, Dictionary<int, string?> target)
    {
        if (IsGtaV(joints.Select(doc.NodeName)))
            foreach (var j in joints) target[j] = FromGtaV(doc.NodeName(j)) ?? target[j];

        foreach (var (word, bones) in new[] { ("arm", new[] { "UpperArm", "Forearm", "Hand" }), ("leg", new[] { "Thigh", "Calf", "Foot" }) })
            foreach (var side in new[] { "L", "R" })
            {
                if (bones.All(b => target.ContainsValue($"SKEL_{side}_{b}"))) continue;
                var chain = joints.Where(j => Regex.Match(doc.NodeName(j), $"(^|[^A-Za-z]){word}([^A-Za-z]|$)", RegexOptions.IgnoreCase).Success &&
                    Regex.IsMatch(doc.NodeName(j), $"(^|[^A-Za-z]){side}([^A-Za-z]|$)")).OrderBy(j => Depth(j, parents)).ToList();
                if (chain.Count < 3 || chain.Zip(chain.Skip(1)).Any(p => parents[p.Second] != p.First)) continue;
                for (int i = 0; i < 3; i++) target[chain[i]] = $"SKEL_{side}_{bones[i]}";
            }

        int One(string bone) => joints.Where(j => target[j] == bone).OrderBy(j => Depth(j, parents)).DefaultIfEmpty(-1).First();
        List<int> Above(int node)
        {
            var line = new List<int>();
            for (int at = parents[node]; at >= 0; at = parents[at]) line.Add(at);
            return line;
        }
        foreach (var side in new[] { "L", "R" })
        {
            // "leg" and "knee" are both a lower leg by name, "shoulder" and "elbow" leave no upper arm
            var calves = joints.Where(j => target[j] == $"SKEL_{side}_Calf").OrderBy(j => Depth(j, parents)).ToList();
            if (calves.Count > 1 && One($"SKEL_{side}_Thigh") < 0 && Above(calves[1]).Contains(calves[0])) target[calves[0]] = $"SKEL_{side}_Thigh";
            if (One($"SKEL_{side}_UpperArm") < 0 && One($"SKEL_{side}_Clavicle") is >= 0 and var shoulder) target[shoulder] = $"SKEL_{side}_UpperArm";
        }
        // a neck that is only called the second
        if (One("SKEL_Neck0") < 0 && One("SKEL_Neck1") is >= 0 and var second) target[second] = "SKEL_Neck0";
        // hips by another name: the joint that both legs hang on
        if (One("SKEL_Pelvis") < 0 && One("SKEL_L_Thigh") is >= 0 and var l && One("SKEL_R_Thigh") is >= 0 and var r)
        {
            var right = Above(r);
            if (Above(l).FirstOrDefault(n => right.Contains(n), -1) is >= 0 and var hips && target.ContainsKey(hips)) target[hips] = "SKEL_Pelvis";
        }
        // a head by another name: the end of the neck
        if (One("SKEL_Head") < 0)
        {
            var neck = joints.Where(j => target[j]?.StartsWith("SKEL_Neck") == true || Regex.IsMatch(doc.NodeName(j), "neck", RegexOptions.IgnoreCase)).OrderBy(j => Depth(j, parents)).ToList();
            if (neck.Count > 1)
            {
                target[neck[^1]] = "SKEL_Head";
                target[neck[0]] = "SKEL_Neck0";
            }
        }
    }

    private static void ApplyVrm(GltfDocument doc, Dictionary<int, string?> target)
    {
        var ext = doc.Json["extensions"] as JsonObject;
        if (ext?["VRMC_vrm"]?["humanoid"]?["humanBones"] is JsonObject bones1)
        {
            foreach (var kv in bones1)
                if (kv.Value?["node"] is JsonNode n && target.ContainsKey(n.GetValue<int>()))
                    target[n.GetValue<int>()] = Gta6Bone(Canonical(kv.Key)) ?? target[n.GetValue<int>()];
        }
        if (ext?["VRM"]?["humanoid"]?["humanBones"] is JsonArray bones0)
        {
            foreach (var b in bones0)
                if (b?["node"] is JsonNode n && b["bone"] is JsonNode bone && target.ContainsKey(n.GetValue<int>()))
                    // VRM 0 calls the thumb's joints as the other fingers'
                    target[n.GetValue<int>()] = Gta6Bone(Canonical(bone.GetValue<string>().Replace("ThumbProximal", "ThumbMetacarpal").Replace("ThumbIntermediate", "ThumbProximal"))) ?? target[n.GetValue<int>()];
        }
    }

    private static int Depth(int node, int[] parents)
    {
        int d = 0;
        while (parents[node] >= 0) { node = parents[node]; d++; }
        return d;
    }

    private static byte[] FloatBytes(float[] values)
    {
        var bytes = new byte[values.Length * 4];
        Buffer.BlockCopy(values, 0, bytes, 0, bytes.Length);
        return bytes;
    }

    private static JsonArray MinMax(float[] vec3, bool min)
    {
        float x = min ? float.MaxValue : float.MinValue, y = x, z = x;
        for (int i = 0; i + 2 < vec3.Length; i += 3)
        {
            if (min) { x = Math.Min(x, vec3[i]); y = Math.Min(y, vec3[i + 1]); z = Math.Min(z, vec3[i + 2]); }
            else { x = Math.Max(x, vec3[i]); y = Math.Max(y, vec3[i + 1]); z = Math.Max(z, vec3[i + 2]); }
        }
        if (vec3.Length == 0) x = y = z = 0;
        return new JsonArray(x, y, z);
    }

    /// <summary>Reads a bone map: a JSON object of source joint names to canonical or SKEL_ names.</summary>
    public static Dictionary<string, string> LoadBoneMap(string path)
    {
        var node = JsonNode.Parse(File.ReadAllText(path)) as JsonObject
                   ?? throw new InvalidDataException("A bone map is a JSON object: source joint name → target name.");
        return node.ToDictionary(kv => kv.Key, kv => kv.Value?.GetValue<string>() ?? "");
    }
}
