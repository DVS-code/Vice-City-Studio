using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>Where a part was moved from its own place, about its centre.</summary>
public sealed record PartPose
{
    public Vector3 Move { get; init; }
    public Quaternion Turn { get; init; } = Quaternion.Identity;
    public Vector3 Size { get; init; } = Vector3.One;

    public static readonly PartPose None = new();

    [JsonIgnore]
    public bool IsNone => Move.Length() < 1e-5f && (Size - Vector3.One).Length() < 1e-5f && MathF.Abs(Turn.W) > 0.9999999f;

    /// <summary>
    /// What this pose becomes when the part is moved along with another one: that one, with its centre at
    /// <paramref name="leaderPivot"/>, went from <paramref name="from"/> to <paramref name="to"/>.
    /// </summary>
    public PartPose Follow(PartPose from, PartPose to, Vector3 leaderPivot, Vector3 pivot)
    {
        var back = Quaternion.Inverse(from.Turn);
        var ratio = to.Size / from.Size;
        var arm = Vector3.Transform(pivot + Move - leaderPivot - from.Move, back) * ratio;
        // each side of this part is scaled as the leader's side it lies along
        float Along(Vector3 axis)
        {
            var a = Vector3.Abs(Vector3.Transform(Vector3.Transform(axis, Turn), back));
            return a.X >= a.Y && a.X >= a.Z ? ratio.X : a.Y >= a.Z ? ratio.Y : ratio.Z;
        }
        return new PartPose
        {
            Move = leaderPivot + to.Move + Vector3.Transform(arm, to.Turn) - pivot,
            Turn = Quaternion.Normalize(Quaternion.Concatenate(Turn, Quaternion.Concatenate(back, to.Turn))),
            Size = Size * new Vector3(Along(Vector3.UnitX), Along(Vector3.UnitY), Along(Vector3.UnitZ))
        };
    }

    public Matrix4x4 Matrix(Vector3 pivot) =>
        Matrix4x4.CreateTranslation(-pivot) * Matrix4x4.CreateScale(Size) * Matrix4x4.CreateFromQuaternion(Turn) * Matrix4x4.CreateTranslation(pivot + Move);

    /// <summary>Degrees about X, Y and Z; made of and made into <see cref="Turn"/>.</summary>
    [JsonIgnore]
    public Vector3 Degrees => ToDegrees(Turn);

    public static Quaternion FromDegrees(Vector3 d)
    {
        const float r = MathF.PI / 180;
        return Quaternion.CreateFromYawPitchRoll(d.Y * r, d.X * r, d.Z * r);
    }

    private static Vector3 ToDegrees(Quaternion q)
    {
        var m = Matrix4x4.CreateFromQuaternion(Quaternion.Normalize(q));   // row vectors: roll, then pitch, then yaw
        float pitch = MathF.Asin(Math.Clamp(-m.M32, -1, 1)), yaw, roll;
        if (MathF.Abs(m.M32) < 0.99999f)
        {
            yaw = MathF.Atan2(m.M31, m.M33);
            roll = MathF.Atan2(m.M12, m.M22);
        }
        else
        {
            yaw = MathF.Atan2(-m.M13, m.M11);
            roll = 0;
        }
        return new Vector3(pitch, yaw, roll) * (180 / MathF.PI);
    }
}

/// <summary>What a new part is made of: a model file, or a game model (some of its pieces).</summary>
public sealed record PartSource
{
    /// <summary>A file's path, or an entry's (levels.rpf/…).</summary>
    public string From { get; init; } = "";
    /// <summary>The pieces of the entry; none: all of it.</summary>
    public IReadOnlyList<string> Pieces { get; init; } = Array.Empty<string>();
    public string Label { get; init; } = "";
    /// <summary>A vehicle's piece keeps its own finish unless another is chosen.</summary>
    public bool FromGame { get; init; }
}

/// <summary>A part as it is now. Stock parts are the vehicle's own pieces, the others were added.</summary>
public sealed record PartState
{
    public int Id { get; init; }
    /// <summary>The bone: a stock piece's own, or the one an added part hangs on.</summary>
    public string Bone { get; init; } = "";
    public string Label { get; init; } = "";
    public bool Hidden { get; init; }
    public PartPose Pose { get; init; } = PartPose.None;
    /// <summary>Null: a stock piece.</summary>
    public PartSource? Source { get; init; }
    /// <summary>From the source's own place to where it was put first.</summary>
    public Matrix4x4 Fit { get; init; } = Matrix4x4.Identity;
    /// <summary>A surface (#00), a piece's name, or null: the finish of the piece on the same bone (or its own).</summary>
    public string? Finish { get; init; }
    /// <summary>Part of a whole new body: it stays in the far models as the vehicle does.</summary>
    public bool Whole { get; init; }
    /// <summary>The stock pieces hidden for it: they come back when it is taken off.</summary>
    public IReadOnlyList<string> Replaces { get; init; } = Array.Empty<string>();

    [JsonIgnore] public bool IsStock => Source == null;
    [JsonIgnore] public bool IsChanged => !IsStock || Hidden || !Pose.IsNone;
}

/// <summary>The edits made to one vehicle: its parts, with undo, and what is saved of them.</summary>
public sealed class PartProject
{
    private readonly Stack<(PartState[] Parts, string Key)> _undo = new();
    private readonly Stack<PartState[]> _redo = new();
    private int _nextId = 1;

    public string Vehicle { get; }
    public IReadOnlyList<string> Entries { get; }
    public PartState[] Parts { get; private set; }

    public PartProject(string vehicle, IReadOnlyList<string> entries, IEnumerable<string> pieces)
    {
        Vehicle = vehicle;
        Entries = entries;
        Parts = pieces.Select(p => new PartState { Id = _nextId++, Bone = p, Label = PartNames.Friendly(p) }).ToArray();
    }

    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public bool IsChanged => Parts.Any(p => p.IsChanged);
    public int ChangeCount => Parts.Count(p => p.IsChanged);
    public PartState? this[int id] => Parts.FirstOrDefault(p => p.Id == id);

    /// <summary>Puts new states in. Edits in a row with the same <paramref name="key"/> (a drag, a number typed) undo as one.</summary>
    private void Set(PartState[] parts, string key)
    {
        if (key.Length == 0 || _undo.Count == 0 || _undo.Peek().Key != key) _undo.Push((Parts, key));
        _redo.Clear();
        Parts = parts;
    }

    public void Change(IEnumerable<int> ids, Func<PartState, PartState> change, string key = "")
    {
        var which = ids.ToHashSet();
        bool any = false;
        var now = Parts.Select(p =>
        {
            if (!which.Contains(p.Id)) return p;
            var n = change(p);
            any |= n != p;
            return n;
        }).ToArray();
        if (any) Set(now, key);
    }

    /// <summary>Ends a run of edits that undo as one.</summary>
    public void Seal()
    {
        if (_undo.Count > 0 && _undo.Peek().Key.Length > 0)
        {
            var (parts, _) = _undo.Pop();
            _undo.Push((parts, ""));
        }
    }

    /// <summary>Adds a part. The parts <paramref name="instead"/> go for it: stock pieces are hidden, added ones taken out.</summary>
    public int Add(PartState part, IReadOnlyCollection<int> instead)
    {
        var old = Parts.Where(p => instead.Contains(p.Id)).ToList();
        part = part with
        {
            Id = _nextId++,
            Replaces = old.Where(p => p.IsStock).Select(p => p.Bone).Concat(old.SelectMany(p => p.Replaces)).Distinct().ToArray()
        };
        Set(Parts.Where(p => p.IsStock || !instead.Contains(p.Id)).Select(p => p.IsStock && part.Replaces.Contains(p.Bone) ? p with { Hidden = true } : p).Append(part).ToArray(), "");
        return part.Id;
    }

    /// <summary>Puts a whole body on in place of the vehicle's own, of which only the pieces <paramref name="keep"/> stay.</summary>
    public void PutCar(IEnumerable<PartState> body, Func<PartState, bool> keep) =>
        Set(Parts.Where(p => p.IsStock).Select(p => keep(p) ? p : p with { Hidden = true }).Concat(body.Select(p => p with { Id = _nextId++ })).ToArray(), "");

    /// <summary>Takes parts off: stock pieces are hidden, added ones go and bring back what they replaced.</summary>
    public void Remove(IReadOnlyCollection<int> ids)
    {
        var gone = Parts.Where(p => !p.IsStock && ids.Contains(p.Id)).ToList();
        var left = Parts.Where(p => !gone.Contains(p)).ToList();
        var back = gone.SelectMany(p => p.Replaces).Except(left.SelectMany(p => p.Replaces)).ToHashSet();
        var now = left.Select(p => !p.IsStock ? p : ids.Contains(p.Id) ? p with { Hidden = true } : back.Contains(p.Bone) ? p with { Hidden = false } : p).ToArray();
        Set(now, "");
    }

    /// <summary>Every part as the game has it.</summary>
    public void ResetAll()
    {
        if (IsChanged) Set(Parts.Where(p => p.IsStock).Select(p => p with { Hidden = false, Pose = PartPose.None }).ToArray(), "");
    }

    public void Undo()
    {
        if (_undo.Count == 0) return;
        _redo.Push(Parts);
        Parts = _undo.Pop().Parts;
    }

    public void Redo()
    {
        if (_redo.Count == 0) return;
        _undo.Push((Parts, ""));
        Parts = _redo.Pop();
    }

    // ---------- for the backend ----------

    /// <summary>The plan of gta6ts-core part-build (backend/src/parts.rs). <paramref name="pivot"/>: a part's centre at rest.</summary>
    /// <param name="addOns">The vehicle's add-on models (spoilers, skirts…): a whole new body goes without them,
    /// as the game would put them where its own body had them.</param>
    public JsonObject Plan(Func<PartState, Vector3> pivot, IEnumerable<string> addOns)
    {
        var edits = new Dictionary<string, JsonObject>();
        JsonObject Edit(string bone) => edits.TryGetValue(bone, out var e) ? e : edits[bone] = new JsonObject { ["bones"] = new JsonArray(bone) };
        // what only goes is one edit; a piece with parts in its place has its own
        var gone = Parts.Where(p => p.IsStock && p.Hidden && Parts.All(x => x.IsStock || x.Hidden || x.Bone != p.Bone)).ToList();
        if (gone.Count > 0) edits["\n"] = new JsonObject { ["bones"] = new JsonArray(gone.Select(p => (JsonNode)p.Bone).ToArray()), ["remove"] = true };
        foreach (var p in Parts.Where(p => p.IsStock && p.IsChanged).Except(gone))
        {
            var e = Edit(p.Bone);
            if (p.Hidden) e["remove"] = true;
            else e["matrix"] = Flat(p.Pose.Matrix(pivot(p)));
        }
        foreach (var p in Parts.Where(p => !p.IsStock && !p.Hidden))
        {
            var add = new JsonObject
            {
                ["from"] = p.Source!.From,
                ["fromBones"] = new JsonArray(p.Source.Pieces.Select(x => (JsonNode)x).ToArray()),
                ["matrix"] = Flat(p.Fit * p.Pose.Matrix(pivot(p))),
                ["bone"] = p.Bone
            };
            if (p.Whole) add["whole"] = true;
            if (p.Finish != null) add["look"] = p.Finish;
            else if (p.Source.FromGame) add["ownLook"] = true;
            var e = Edit(p.Bone);
            if (e["add"] is JsonArray list) list.Add(add);
            else e["add"] = new JsonArray(add);
        }
        return new JsonObject
        {
            ["models"] = new JsonArray(new JsonObject
            {
                ["entries"] = new JsonArray(Entries.Select(x => (JsonNode)x).ToArray()),
                ["edits"] = new JsonArray(edits.Values.ToArray<JsonNode?>())
            }),
            ["empty"] = new JsonArray(Parts.Any(p => p.Whole && !p.Hidden) ? addOns.Select(x => (JsonNode)x).ToArray() : Array.Empty<JsonNode>())
        };
    }

    public static float[] Values(Matrix4x4 m) => new[]
        { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };

    private static JsonArray Flat(Matrix4x4 m) => new(Values(m).Select(v => (JsonNode)v).ToArray());

    // ---------- saved beside the mod, to go on with later ----------

    public const string FileName = "vcs-parts.json";
    private static readonly JsonSerializerOptions Options = new() { IncludeFields = true, WriteIndented = true };

    /// <summary><c>AddOn</c>: the model name of the new car the mod makes of the vehicle (it then stays as it is), or null.</summary>
    private sealed record Saved(string Vehicle, string? Paint, PartState[] Parts, string? AddOn = null);

    // Split GLBs are normally in the disposable converter cache. Keep the exact
    // inputs beside the project so converting a second car cannot change this one.
    public void Save(string path, string? paint, string? addOn = null)
    {
        var kept = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        PartState Keep(PartState part)
        {
            if (part.Source is not { FromGame: false } source || !part.Whole) return part;
            if (!kept.TryGetValue(source.From, out var relative))
            {
                relative = $"vcs-sources/{kept.Count:D4}.glb";
                var to = Path.Combine(Path.GetDirectoryName(path)!, relative);
                Directory.CreateDirectory(Path.GetDirectoryName(to)!);
                File.Copy(source.From, to);
                kept.Add(source.From, relative);
            }
            return part with { Source = source with { From = relative } };
        }
        var saved = new Saved(Vehicle, paint, Parts.Where(p => p.IsChanged).Select(Keep).ToArray(), addOn);
        File.WriteAllText(path, JsonSerializer.Serialize(saved, Options));
    }

    public static (string Vehicle, string? Paint, PartState[] Parts) Read(string path)
    {
        var s = JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.");
        for (int i = 0; i < s.Parts.Length; i++)
        {
            var part = s.Parts[i];
            if (part.Source is not { FromGame: false } source || !source.From.StartsWith("vcs-sources/", StringComparison.Ordinal)) continue;
            string file = source.From["vcs-sources/".Length..];
            if (file != Path.GetFileName(file) || !file.EndsWith(".glb", StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException($"Invalid saved part path: {source.From}");
            s.Parts[i] = part with { Source = source with { From = Path.Combine(Path.GetDirectoryName(path)!, "vcs-sources", file) } };
        }
        return (s.Vehicle, s.Paint, s.Parts);
    }

    /// <summary>The model name of the new car a saved mod makes, or null when it changes the vehicle itself.</summary>
    public static string? AddOnOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")).AddOn;

    /// <summary>Puts saved edits on this freshly opened vehicle. Returns how many stock pieces weren't found.</summary>
    public int Restore(PartState[] saved)
    {
        int missing = 0;
        var parts = Parts.ToList();
        foreach (var s in saved)
        {
            if (!s.IsStock) parts.Add(s with { Id = _nextId++ });
            else if (parts.FindIndex(p => p.IsStock && p.Bone == s.Bone) is var i and >= 0) parts[i] = parts[i] with { Hidden = s.Hidden, Pose = s.Pose };
            else missing++;
        }
        Parts = parts.ToArray();
        _undo.Clear();
        _redo.Clear();
        return missing;
    }
}

/// <summary>Bones' names as words, and the groups the list can be narrowed to.</summary>
public static class PartNames
{
    private static readonly Dictionary<string, string> Words = new()
    {
        ["spolier"] = "spoiler", ["lf"] = "front left", ["rf"] = "front right", ["lr"] = "rear left", ["rr"] = "rear right",
        ["l"] = "left", ["r"] = "right", ["f"] = "front", ["m"] = "middle", ["lwr"] = "lower", ["upr"] = "upper",
        ["dside"] = "driver side", ["pside"] = "passenger side", ["int"] = "interior", ["ext"] = "exterior", ["mesh"] = "mesh", ["midsec"] = "middle section",
        ["reversinglight"] = "reversing light", ["platelight"] = "plate light", ["taillight"] = "tail light", ["brakelight"] = "brake light", ["bootlight"] = "boot light",
        ["doorlight"] = "door light", ["interiorlight"] = "interior light", ["drlight"] = "daytime light", ["headlightcase"] = "headlight case", ["hi"] = "high beam",
        ["lm"] = "left middle", ["rm"] = "right middle", ["mirrorbase"] = "mirror base", ["mirrorglass"] = "mirror glass", ["doorcard"] = "door panel", ["bodyshell"] = "body shell",
        ["steeringwheel"] = "steering wheel", ["steeringcolumn"] = "steering column", ["sunvisor"] = "sun visor", ["archliner"] = "arch liner", ["quarter"] = "quarter window"
    };

    public static string Friendly(string bone)
    {
        if (bone == "body") return "Body";
        var words = bone.Split('_', StringSplitOptions.RemoveEmptyEntries).ToList();
        // "lr" is rear left on a wheel or a door; on an exhaust it is left and right
        bool both = bone.StartsWith("exhaust");
        var text = string.Join(' ', words.Select(w =>
        {
            if (both && w == "lr") return "";
            if (w == "r" && (words[0] is "bumper" or "windscreen" or "diffuser")) return "rear";
            var stem = w.TrimEnd('0', '1', '2', '3', '4', '5', '6', '7', '8', '9');
            return stem.Length == 0 || stem == w ? Words.GetValueOrDefault(w, w) : $"{Words.GetValueOrDefault(stem, stem)} {w[stem.Length..].TrimStart('0')}";
        })).Trim();
        return text.Length == 0 ? bone : char.ToUpperInvariant(text[0]) + text[1..];
    }

    public const string Main = "Main parts", Changed = "Changed", Mechanical = "Suspension and joints", Everything = "All parts", AddOns = "Add-on parts";

    public static readonly string[] Groups = { Main, Changed, "Bodywork", "Exhaust and engine", "Lights", "Glass", "Interior", Mechanical, Everything };

    public static string Group(string bone)
    {
        var b = bone.ToLowerInvariant();
        bool Has(params string[] words) => words.Any(b.Contains);
        if (Has("deform_", "lookat", "_target", "spacer_", "suspension", "sus_", "hub_", "strut", "shock", "drive_shaft", "driveshaft", "axle", "caliper", "wheel_", "link_", "steer_", "pushrod", "archliner"))
            return Mechanical;
        if (Has("exhaust", "engine", "turbo", "manifold", "intake", "fuel")) return "Exhaust and engine";
        if (Has("light", "indicator", "lamp")) return "Lights";
        if (Has("window", "windscreen", "glass")) return "Glass";
        if (Has("seat", "steering", "dash", "pedal", "gear", "interior", "needle", "speedo", "belt", "visor", "radio", "vent", "knob", "button", "carpet", "mirror_mount", "doorcard", "dials") || b is "mirror" or "brake" or "gas" or "clutch")
            return "Interior";
        return "Bodywork";
    }
}

/// <summary>Where a new part goes at first.</summary>
public static class PartFit
{
    private static readonly float[] Units = { 1f, 0.01f, 0.001f, 0.0254f };   // metres, centimetres, millimetres, inches

    private static readonly Matrix4x4[] Turns = MakeTurns();

    private static Matrix4x4[] MakeTurns()
    {
        const float q = MathF.PI / 2;
        Matrix4x4 x = Matrix4x4.CreateRotationX(q), y = Matrix4x4.CreateRotationY(q), z = Matrix4x4.CreateRotationZ(q);
        return new[] { Matrix4x4.Identity, x, y, z, x * y, y * x };   // the six ways the three sides can lie
    }

    /// <summary>
    /// A file's model at the old part's place. Files don't say their unit: the one is taken that makes it about the old
    /// part's size, or it is scaled to that size. It is turned where its long and short sides lie otherwise.
    /// </summary>
    public static Matrix4x4 File(Vector3 min, Vector3 max, Vector3 toMin, Vector3 toMax)
    {
        Vector3 size = max - min, to = toMax - toMin;
        float longest = Longest(size), wanted = MathF.Max(Longest(to), 0.02f);
        if (longest <= 0) return Matrix4x4.Identity;
        float unit = Units.Select(u => (u, off: MathF.Abs(MathF.Log(longest * u / wanted)))).MinBy(u => u.off) is var best && best.off < MathF.Log(4) ? best.u : wanted / longest;
        var turn = Turns.Select((t, i) => (t, miss: Miss(Vector3.TransformNormal(size, t), to) + (i == 0 ? 0 : 0.15f))).MinBy(t => t.miss).t;
        return Matrix4x4.CreateTranslation(-(min + max) / 2) * Matrix4x4.CreateScale(unit) * turn * Matrix4x4.CreateTranslation((toMin + toMax) / 2);
    }

    /// <summary>A vehicle's piece keeps its size: only its centre goes to the old part's.</summary>
    public static Matrix4x4 Piece(Vector3 min, Vector3 max, Vector3 toMin, Vector3 toMax) =>
        Matrix4x4.CreateTranslation((toMin + toMax) / 2 - (min + max) / 2);

    /// <summary>The scale that makes a part as long as the old one, on top of how it is now.</summary>
    public static float ToLength(Vector3 min, Vector3 max, Vector3 toMin, Vector3 toMax) =>
        Longest(toMax - toMin) / MathF.Max(Longest(max - min), 1e-6f);

    private static float Longest(Vector3 v) => MathF.Max(MathF.Abs(v.X), MathF.Max(MathF.Abs(v.Y), MathF.Abs(v.Z)));

    private static float Miss(Vector3 a, Vector3 b)
    {
        a = Vector3.Abs(a) / MathF.Max(Longest(a), 1e-6f);
        b = Vector3.Abs(b) / MathF.Max(Longest(b), 1e-6f);
        return (a - b).Length();
    }
}
