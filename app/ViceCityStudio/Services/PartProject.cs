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
    /// <summary>Not a piece but the place the lamp <see cref="Bone"/> shines from: it can be moved and turned.</summary>
    public bool Light { get; init; }
    /// <summary>What is changed of a lamp's light, or null.</summary>
    public LampTune? Tune { get; init; }
    /// <summary>A lamp as the converted car brought it, which is what it goes back to; null: as the game has it.</summary>
    public LampHome? Home { get; init; }
    /// <summary>The lamp an added part lights up with, or null: lamp glass with the one it hangs on, anything else with none.</summary>
    public PartGlow? Glow { get; init; }
    /// <summary>Lamp glass that shines all over, not only where its bulbs are.</summary>
    public bool FullLens { get; init; }
    /// <summary>On the vehicle's first place for a license plate: what is changed of its plates, or null.</summary>
    public PlateLook? Plate { get; init; }
    /// <summary>Not on the car but in this model of a tuning option (<see cref="OptionModel.Name"/>), or kept beside the car (<see cref="Spare"/>).
    /// A stock one is the game's own model, and <see cref="Bone"/> is its name too.</summary>
    public string? Option { get; init; }
    /// <summary>Of a converted car: the kind of part it belongs to, which goes as a whole when an upgrade takes its place.</summary>
    public string? Unit { get; init; }
    /// <summary>An upgrade that was made the car's own: no version of the car in the game comes with another part in its place.</summary>
    public bool Always { get; init; }
    /// <summary>The bone it has when it is on the car.</summary>
    public string? Seat { get; init; }
    /// <summary>The upgrade it came as, or the part it is of.</summary>
    public string? Set { get; init; }
    /// <summary>In an option: the kinds of parts of a converted car that go for it. Null: it hides what the option does in the game.</summary>
    public IReadOnlyList<string>? Takes { get; init; }
    /// <summary>Of an option's own model: the bones chosen by hand that it hides, or null.</summary>
    public IReadOnlyList<string>? Hides { get; init; }
    /// <summary>The stock pieces hidden for it: they come back when it is taken off.</summary>
    public IReadOnlyList<string> Replaces { get; init; } = Array.Empty<string>();

    /// <summary>What <see cref="Option"/> of an upgrade that is in none of the game's starts with.</summary>
    public const string Spare = "+";

    [JsonIgnore] public bool IsStock => Source == null;
    /// <summary>An added part that is made lamp glass.</summary>
    [JsonIgnore] public bool IsLampGlass => !IsStock && OnCar && Finish?.StartsWith("lamp:", StringComparison.Ordinal) == true;
    /// <summary>A part of the car as it stands: not a lamp, nor a tuning option's.</summary>
    [JsonIgnore] public bool OnCar => !Light && Option == null;
    [JsonIgnore] public bool IsSpare => Option?.StartsWith(Spare) == true;
    [JsonIgnore] public bool IsChanged => IsPut || Plate != null;
    private bool IsPut => !IsStock || Hidden || !Pose.IsNone || Tune != null || Hides != null;
    /// <summary>Changed by hand: what a converted car brought is its own.</summary>
    [JsonIgnore] public bool IsEdited => Home == null ? IsPut : Hidden != Home.Hidden || Pose != Home.Pose || Tune != Home.Tune;

    /// <summary>Back to how it was before it was changed by hand.</summary>
    public PartState AsItWas() => this with { Glow = null, FullLens = false, Pose = Home?.Pose ?? PartPose.None, Hidden = Home?.Hidden ?? (!IsStock && Hidden), Tune = Home?.Tune };
}

/// <summary>A part that lights up with one of the vehicle's lamps.</summary>
/// <param name="Circuit">the lamp's bone</param>
/// <param name="Colour">what it shines in (RRGGBB); null for lamp glass, which has the lamp's</param>
/// <param name="Power">times what the lamp has</param>
public sealed record PartGlow(string Circuit, string? Colour = null, double Power = 1)
{
    public const double Most = 8;

    /// <summary>The colour a lamp of this kind has on most cars.</summary>
    public static string ColourFor(string circuit) => VehicleLamps.KindOf(circuit).Id switch
    {
        "taillight" => "FF0803", "brakelight" => "FF0401", "indicator" => "FF4A02", "reversinglight" => "F4FAFF", "foglight" => "FFEEC1", "marker" => "FF6A08", _ => "D7EBFF"
    };
}

/// <summary>A lamp of a converted car before anything was changed on it.</summary>
public sealed record LampHome(PartPose Pose, bool Hidden, LampTune? Tune);

/// <summary>The edits made to one vehicle: its parts, with undo, and what is saved of them.</summary>
public sealed class PartProject
{
    private readonly Stack<(PartState[] Parts, string Key)> _undo = new();
    private readonly Stack<PartState[]> _redo = new();
    private int _nextId = 1;

    public string Vehicle { get; }
    public IReadOnlyList<string> Entries { get; }
    public PartState[] Parts { get; private set; }

    public PartProject(string vehicle, IReadOnlyList<string> entries, IEnumerable<string> pieces, IEnumerable<SceneLight>? lights = null, IEnumerable<CarOption>? options = null)
    {
        Vehicle = vehicle;
        Entries = entries;
        Parts = pieces.Select(p => new PartState { Id = _nextId++, Bone = p, Label = PartNames.Friendly(p) })
            .Concat((lights ?? Array.Empty<SceneLight>()).Select(l => new PartState
            {
                Id = _nextId++, Bone = l.Bone, Label = l.Bone == "engine" ? "Engine sound" : PartNames.Friendly(l.Bone), Light = true, Fit = Matrix4x4.CreateTranslation(l.At[0], l.At[1], l.At[2])
            })).Concat((options ?? Array.Empty<CarOption>()).SelectMany(o => o.Models.Select(m => (o.Label, Model: m))).DistinctBy(m => m.Model.Name).Select(m => new PartState
            {
                Id = _nextId++, Bone = m.Model.Name, Option = m.Model.Name, Label = m.Label, Fit = m.Model.Place
            })).ToArray();
    }

    public bool CanUndo => _undo.Count > 0;
    public bool CanRedo => _redo.Count > 0;
    public bool IsChanged => Parts.Any(p => p.IsChanged);
    /// <summary>Whether anything of the vehicle differs from the game's: its parts, its paint or its cabin.</summary>
    public bool HasChanges => IsChanged || Colour != null || Coat != null || Cabin != null;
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
            Replaces = old.Where(p => p.IsStock && p.OnCar).Select(p => p.Bone).Concat(old.SelectMany(p => p.Replaces)).Distinct().ToArray()
        };
        Set(Parts.Where(p => p.IsStock || !instead.Contains(p.Id)).Select(p => p.IsStock && p.OnCar && part.Replaces.Contains(p.Bone) ? p with { Hidden = true } : p).Append(part).ToArray(), "");
        return part.Id;
    }

    /// <summary>Puts a whole body on in place of the vehicle's own, of which only the pieces <paramref name="keep"/> stay.
    /// <paramref name="lights"/>: what becomes of each lamp, by its bone; the others stay as they are. The tuning options are empty but for
    /// the parts of <paramref name="body"/> that go into them, as the game would put its own where its own body had them.</summary>
    public void PutCar(IEnumerable<PartState> body, Func<PartState, bool> keep, IReadOnlyDictionary<string, LampHome> lights) =>
        Set(Parts.Where(p => p.IsStock).Select(p => p.Option != null ? Emptied(p) : p.Light ? (lights.TryGetValue(p.Bone, out var l) ? p with { Home = l } : p with { Home = null }).AsItWas() : keep(p) ? p : p with { Hidden = true }).Concat(body.Select(p => p with { Id = _nextId++ })).ToArray(), "");

    /// <summary>Takes parts off: stock pieces are hidden, added ones go and bring back what they replaced.</summary>
    public void Remove(IReadOnlyCollection<int> ids) => Set(Without(Parts, ids), "");

    /// <summary>Cuts parts in two, in one step: what is left of each, and what was taken off it as a part of its own. Neither: it is taken off whole.</summary>
    /// <returns>the new parts</returns>
    public List<int> Cut(IReadOnlyDictionary<int, (PartState? Left, PartState? Taken)> cuts)
    {
        var made = new List<int>();
        var now = Parts.SelectMany(p =>
        {
            if (!cuts.TryGetValue(p.Id, out var c)) return new[] { p };
            if (c.Taken == null) return new[] { c.Left ?? p };
            made.Add(_nextId);
            return new[] { c.Left!, c.Taken with { Id = _nextId++ } };
        }).ToArray();
        Set(Without(now, cuts.Where(c => c.Value.Left == null).Select(c => c.Key).ToList()), "");
        return made;
    }

    private static PartState[] Without(PartState[] parts, IReadOnlyCollection<int> ids)
    {
        var gone = parts.Where(p => !p.IsStock && ids.Contains(p.Id)).ToList();
        // an upgrade a converted car brought is kept: taken out of its option, it is beside the car
        var leaves = gone.Where(p => p.Option != null && !p.IsSpare).GroupBy(p => p.Option).SelectMany(g => g.Select(p => (p.Id, To: Leaving(g)(p)))).Where(x => x.To != null).ToDictionary(x => x.Id, x => x.To!);
        var left = parts.Where(p => !gone.Contains(p) || leaves.ContainsKey(p.Id)).Select(p => leaves.GetValueOrDefault(p.Id) ?? p).ToList();
        var back = gone.SelectMany(p => p.Replaces).Except(left.SelectMany(p => p.Replaces)).ToHashSet();
        return left.Select(p => !p.IsStock || p.Light ? p : ids.Contains(p.Id) ? p with { Hidden = true } : p.OnCar && back.Contains(p.Bone) ? p with { Hidden = false } : p).ToArray();
    }

    /// <summary>Every part as the game has it.</summary>
    public void ResetAll()
    {
        if (IsChanged) Set(Parts.Where(p => p.IsStock).Select(p => p with { Hidden = false, Pose = PartPose.None, Tune = null, Home = null, Hides = null, Plate = null }).ToArray(), "");
    }

    // ---------- tuning options ----------

    /// <summary>What leaves an option: one of a converted car's upgrades goes beside the car, what was added by hand is gone.</summary>
    private static Func<PartState, PartState?> Leaving(IEnumerable<PartState> all)
    {
        var set = all.FirstOrDefault(p => p.Set != null)?.Set;
        return p => p.Set == null || p.Takes == null ? null : p with { Option = PartState.Spare + set, Bone = PartState.Spare + set };
    }

    /// <summary>The parts with those of an option changed: the game's own by <paramref name="stock"/>, the others taken out.</summary>
    private IEnumerable<PartState> Without(CarOption option, Func<PartState, PartState> stock)
    {
        var leave = Leaving(Parts.Where(p => !p.IsStock && option.Has(p.Option)));
        return Parts.Select(p => !option.Has(p.Option) ? p : p.IsStock ? stock(p) : leave(p)).OfType<PartState>();
    }

    private static PartState Emptied(PartState p) => p with { Hidden = true, Pose = PartPose.None, Hides = null };

    /// <summary>Puts parts into an option in one step: the new ones are there before the old ones go.</summary>
    /// <param name="beside">what is in it stays</param>
    /// <returns>the new parts</returns>
    public List<int> Fill(CarOption option, IEnumerable<PartState> parts, bool beside = false)
    {
        var add = parts.Select(p => p with { Id = _nextId++, Option = option.Key, Bone = option.Key }).ToList();
        Set((beside ? Parts : Without(option, p => p with { Hidden = true, Pose = PartPose.None })).Concat(add).ToArray(), "");
        return add.Select(p => p.Id).ToList();
    }

    /// <summary>The option as the game has it.</summary>
    public void Restock(CarOption option) => Set(Without(option, p => p with { Hidden = false, Pose = PartPose.None, Hides = null }).ToArray(), "");

    /// <summary>The kinds of parts on the car that go for what is in an option: none for a part that only adds to it, null when that isn't known.</summary>
    public IReadOnlyList<string>? TakesOf(string option) => Parts.FirstOrDefault(p => !p.IsStock && !p.Hidden && p.Option == option && p.Takes != null)?.Takes;

    /// <summary>The kinds of the parts that were made the car's own.</summary>
    public IReadOnlySet<string> AlwaysOn() => Parts.Where(p => p.Always && p.OnCar && !p.Hidden && p.Unit != null).Select(p => p.Unit!).ToHashSet();

    /// <summary>What is in an option goes on the car, and what it stands for there goes into the option.</summary>
    public void Swap(string option, string body)
    {
        var takes = TakesOf(option) ?? Array.Empty<string>();
        Set(Parts.Select(p => p.IsStock ? p
            : p.Option == option ? p with { Option = null, Bone = p.Seat ?? body, Takes = null, Always = true }
            : p.OnCar && p.Unit != null && takes.Contains(p.Unit) ? p with { Option = option, Seat = p.Bone, Bone = option, Takes = takes, Always = false } : p).ToArray(), "");
    }

    /// <summary>The bodywork no car drives without.</summary>
    private static readonly string[] Bodywork = { "bonnet", "bumper_f", "bumper_r" };

    /// <summary>
    /// The bodywork Forza's car has and a mod of it only among its upgrades, each with the one that suits the car best: what the mod made, else
    /// Forza's own. A mod can take the hood or a bumper away, but also build its own into another file: the car has to be looked at
    /// (<see cref="Silhouette"/>). One that is there and hidden was hidden here.
    /// </summary>
    public IReadOnlyList<(string Kind, string Option)> Lacks()
    {
        var all = Upgrades.ToDictionary(u => u.N.ToString());
        int Rank(PartState p) => p.Set != null && all.TryGetValue(p.Set, out var u) ? u.Modified ? 0 : u.Original ? 1 : 2 : 3;
        return !IsConverted || Parts.Any(p => p.OnCar && p.Unit == "kit") ? Array.Empty<(string, string)>()
            : Bodywork.Where(k => Upgrades.Any(u => u.Original && u.Kind == k) && !Parts.Any(p => p.OnCar && p.Unit == k))
                .Select(k => (k, Parts.Where(p => !p.IsStock && !p.Light && !p.Hidden && p.Option != null && p.Unit == k).OrderBy(Rank).FirstOrDefault()?.Option))
                .Where(l => l.Item2 != null).Select(l => (l.k, l.Item2!)).ToList();
    }

    /// <summary>The hood, trunk and front doors of the vehicle that nothing of a converted car goes with, as the game names them: they don't open.</summary>
    public IReadOnlyList<string> Shut() => !IsConverted ? Array.Empty<string>()
        : new[] { "bonnet", "boot", "door_dside_f", "door_pside_f" }.Where(lid => Parts.Any(p => p.IsStock && (p.Bone == lid || p.Bone == lid + "_mesh"))
            && !Parts.Any(p => (!p.IsStock || !p.Hidden) && p.OnCar && !p.Light && p.Bone.StartsWith(lid, StringComparison.Ordinal))).ToList();

    /// <summary>The lamps a driver needs that were on when the car was converted and have been switched off since.</summary>
    public IReadOnlyList<PartState> SwitchedOff() => Parts.Where(p => p is { Light: true, Hidden: true, Home.Hidden: false }
        && VehicleLamps.KindOf(p.Bone).Id is "headlight" or "indicator" or "taillight" or "brakelight").ToList();

    /// <summary>Puts one of a converted car's upgrades that is beside it into an option; one that was in there comes out.</summary>
    public void Fit(string spare, CarOption option) =>
        Set(Without(option, Emptied).Select(p => p.Option == spare ? p with { Option = option.Key, Bone = option.Key } : p).ToArray(), "");

    /// <summary>Whether a part is one of a GTA V car's extras (roof racks, bars, spoilers), which that game puts on some of the cars only.</summary>
    public static bool IsExtra(PartState p) => p.OnCar && p.Unit?.StartsWith("extra_", StringComparison.Ordinal) == true;

    /// <summary>Takes an extra off the car and puts it into an option, where it adds to the car and takes nothing off; what was in there comes out.</summary>
    public void FitExtra(string unit, CarOption option) =>
        Set(Without(option, Emptied).Select(p => IsExtra(p) && p.Unit == unit ? p with { Option = option.Key, Seat = p.Bone, Bone = option.Key, Takes = Array.Empty<string>(), Always = false } : p).ToArray(), "");

    /// <summary>The bones that have nothing on them but the converted car's parts of these kinds: hidden, those parts are gone.</summary>
    public IReadOnlyList<string> BonesOf(IReadOnlyCollection<string> kinds) => Parts.Where(p => p.OnCar && !p.Hidden).GroupBy(p => p.Bone)
        .Where(b => b.All(p => p.Unit != null && kinds.Contains(p.Unit))).Select(b => b.Key).ToList();

    /// <summary>The bones that are hidden while an option is fitted, or null for those the game hides for it.</summary>
    public IReadOnlyList<string>? HidesOf(CarOption option)
    {
        if (Parts.FirstOrDefault(p => p.IsStock && p.Option == option.Key)?.Hides is { } own) return own;
        // nothing is in it to take a part's place
        if (Parts.All(p => p.Hidden || !option.Has(p.Option))) return Array.Empty<string>();
        if (TakesOf(option.Key) is { } kinds) return BonesOf(kinds);
        return IsConverted && CarOptions.SlotOf(option.Slot).Kind is { } kind && Parts.Any(p => p.OnCar && p.Unit == kind) ? BonesOf(new[] { kind }) : null;
    }

    /// <summary>Every option as the game has it.</summary>
    public void ResetOptions() => Set(Parts.Where(p => p.IsStock || p.Option == null || p.IsSpare).Select(p => p.IsStock && p.Option != null ? p with { Hidden = false, Pose = PartPose.None, Hides = null } : p).ToArray(), "");

    /// <summary>A car was converted onto this vehicle.</summary>
    [JsonIgnore]
    public bool IsConverted => Parts.Any(p => p.Whole && p.OnCar && !p.Hidden);

    /// <summary>Every lamp as the game, or the converted car, has it.</summary>
    public void ResetLights() => Change(Parts.Where(p => p.Light ? p.IsEdited : p.Glow != null || p.FullLens).Select(p => p.Id).ToList(), p => p.Light ? p.AsItWas() : p with { Glow = null, FullLens = false });

    /// <summary>Whether this is the place of a plate that is made a long one.</summary>
    private bool IsLong(PartState p) => Plate?.Long == true && p.Option == null && p.Bone.StartsWith("plate_", StringComparison.OrdinalIgnoreCase);

    /// <summary>What is changed of the vehicle's license plates, or null.</summary>
    [JsonIgnore] public PlateLook? Plate => Parts.Select(p => p.Plate).FirstOrDefault(p => p != null);

    /// <summary>The bone of the lamp that a piece belongs to: its glass and what shines behind it.</summary>
    public static string LampBoneOf(PartState p) => p.Bone.EndsWith("_glass", StringComparison.OrdinalIgnoreCase) ? p.Bone[..^6] : p.Bone.Replace("_glass_", "_", StringComparison.OrdinalIgnoreCase);

    /// <summary>A lamp that is there and on, by its bone.</summary>
    public PartState? LampOn(string bone) => Parts.FirstOrDefault(p => p is { Light: true, Hidden: false } && p.Bone.Equals(bone, StringComparison.OrdinalIgnoreCase));

    /// <summary>The bone of the lamp a part lights up with: the one chosen for it, or the one it hangs on. Orange glass on a red or white lamp is
    /// the indicator beside it, and clear glass on a tail light the reversing light, where the vehicle has those
    /// on both sides (one on a single side lies in the middle of some cars) and, of clear glass, where the lamp has other glass too.</summary>
    public string CircuitOf(PartState p)
    {
        if (p.Glow is { } glow) return glow.Circuit;
        var on = LampBoneOf(p);
        if (!p.IsLampGlass) return on;
        var end = on.EndsWith("_l", StringComparison.OrdinalIgnoreCase) ? "l" : on.EndsWith("_r", StringComparison.OrdinalIgnoreCase) ? "r" : null;
        var beside = (p.Finish, VehicleLamps.KindOf(on).Id) switch
        {
            _ when end == null => null,
            ("lamp:amber", "headlight" or "drlight") => $"indicator_{end}f",
            ("lamp:amber", "taillight" or "brakelight") => $"indicator_{end}r",
            ("lamp:clear", "taillight" or "brakelight") => $"reversinglight_{end}",
            _ => null
        };
        if (beside == null || LampOn(beside) == null || LampOn(beside.Replace($"_{end}", end == "l" ? "_r" : "_l")) == null) return on;
        return p.Finish != "lamp:clear" || Parts.Any(o => o.IsLampGlass && !o.Hidden && o.Finish != "lamp:clear" && LampBoneOf(o).Equals(on, StringComparison.OrdinalIgnoreCase)) ? beside : on;
    }

    /// <summary>The parts other than glass that light up, each with its lamp. One whose lamp is off or gone stays dark.</summary>
    private IEnumerable<(PartState Part, PartGlow Glow, PartState Lamp)> Glowing() =>
        Parts.Where(p => p is { IsStock: false, OnCar: true, Hidden: false, IsLampGlass: false, Glow: not null }).Select(p => (p, p.Glow!, LampOn(p.Glow!.Circuit))).Where(x => x.Item3 != null).Select(x => (x.p, x.Item2, x.Item3!));

    /// <summary>The parts that light up with a lamp that is off or gone.</summary>
    public IEnumerable<PartState> Dark() => Parts.Where(p => p is { IsStock: false, OnCar: true, Hidden: false, Glow: { } g } && LampOn(g.Circuit) == null);

    private static float[] LightOf(PartGlow g) => LampTune.Parts(g.Colour ?? PartGlow.ColourFor(g.Circuit)).Select(c => c * (float)g.Power).ToArray();

    /// <summary>The lamps' changed lights, by bone. A lamp has one light for all that lights up with it: the brightest of each colour of its parts,
    /// of which each part then takes its share (<see cref="Share"/>).</summary>
    public Dictionary<string, LampTune> Tunes()
    {
        var tunes = Parts.Where(p => p is { Light: true, Hidden: false, Tune: not null }).ToDictionary(p => p.Bone, p => p.Tune!, StringComparer.OrdinalIgnoreCase);
        foreach (var lamp in Glowing().GroupBy(x => x.Lamp.Bone))
        {
            var most = Most(lamp.Key);
            double power = most.Max();
            var tune = lamp.First().Lamp.Tune ?? LampTune.Stock;
            tunes[lamp.Key] = tune with { Colour = power > 0 ? LampTune.Hex(most[0] / power, most[1] / power, most[2] / power) : tune.Colour, Power = tune.Power * power };
        }
        return tunes;
    }

    private float[] Most(string circuit)
    {
        var lights = Glowing().Where(x => x.Lamp.Bone.Equals(circuit, StringComparison.OrdinalIgnoreCase)).Select(x => LightOf(x.Glow)).ToList();
        // the lamp's own glass shines beside them as it did
        if (lights.Count > 0 && Parts.Any(p => p.IsLampGlass && !p.Hidden && CircuitOf(p).Equals(circuit, StringComparison.OrdinalIgnoreCase))) lights.Add(LightOf(Own(circuit)));
        return lights.Aggregate(new float[3], (a, b) => a.Zip(b, MathF.Max).ToArray());
    }

    /// <summary>What a lamp shines in by itself.</summary>
    private PartGlow Own(string circuit) => new(circuit, LampOn(circuit)?.Tune?.Colour);

    /// <summary>How much of its lamp's light the glass of a lamp shines in (<see cref="Share"/>), or null when it is the lamp's only part.</summary>
    public int[]? GlassShare(string circuit) => Glowing().Any(x => x.Lamp.Bone.Equals(circuit, StringComparison.OrdinalIgnoreCase)) ? Share(Own(circuit)) : null;

    /// <summary>How much of its lamp's light a part shines in, 255 for all of it.</summary>
    public int[] Share(PartGlow glow) => LightOf(glow).Zip(Most(glow.Circuit), (v, most) => most <= 0 ? 0 : Math.Clamp((int)MathF.Round(255 * v / most), 0, 255)).ToArray();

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
    /// <param name="addOns">All of the vehicle's add-on models: a whole new body goes without those that are none of the
    /// <paramref name="options"/> too, as the game would put them where its own body had them.</param>
    public JsonObject Plan(Func<PartState, Vector3> pivot, IEnumerable<string> addOns, IReadOnlyList<CarOption> options)
    {
        var edits = new Dictionary<string, JsonObject>();
        JsonObject Edit(string bone) => edits.TryGetValue(bone, out var e) ? e : edits[bone] = new JsonObject { ["bones"] = new JsonArray(bone) };
        // what only goes is one edit; a piece with parts in its place has its own
        var gone = Parts.Where(p => p.IsStock && p.OnCar && p.Hidden && Parts.All(x => x.IsStock || x.Hidden || x.Bone != p.Bone)).ToList();
        if (gone.Count > 0) edits["\n"] = new JsonObject { ["bones"] = new JsonArray(gone.Select(p => (JsonNode)p.Bone).ToArray()), ["remove"] = true };
        foreach (var p in Parts.Where(p => p.IsStock && p.OnCar && p.IsChanged).Except(gone))
        {
            var e = Edit(p.Bone);
            if (p.Hidden) e["remove"] = true;
            else e["matrix"] = Flat(p.Pose.Matrix(pivot(p)));
        }
        JsonObject New(PartState p, Matrix4x4 place, string? finish)
        {
            var add = new JsonObject
            {
                ["from"] = p.Source!.From,
                ["fromBones"] = new JsonArray(p.Source.Pieces.Select(x => (JsonNode)x).ToArray()),
                ["matrix"] = Flat(place)
            };
            if (finish != null) add["look"] = finish;
            else if (p.Source.FromGame) add["ownLook"] = true;
            return add;
        }
        foreach (var p in Parts.Where(p => !p.IsStock && !p.Hidden && p.OnCar))
        {
            var add = New(p, p.Fit * p.Pose.Matrix(pivot(p)), p.Finish == null ? null : PartFinishes.Of(p.Finish)?.Value ?? p.Finish);
            add["bone"] = p.Bone;
            if (p.Whole) add["whole"] = true;
            if (p.IsLampGlass)
            {
                if (CircuitOf(p) is var circuit && circuit != LampBoneOf(p) && LampOn(circuit) != null) add["emitterBone"] = circuit;
                if (p.FullLens) add["fullLens"] = true;
            }
            else if (p.Glow is { } glow && LampOn(glow.Circuit) != null)
                add["faceLights"] = new JsonArray(new JsonObject { ["circuit"] = glow.Circuit, ["tint"] = new JsonArray(Share(glow).Select(v => (JsonNode)v).ToArray()) });
            var e = Edit(p.Bone);
            if (e["add"] is JsonArray list) list.Add(add);
            else e["add"] = new JsonArray(add);
        }

        // the options: models of their own, each in the space of the bone it hangs on
        var entries = options.SelectMany(o => o.Models).GroupBy(m => m.Name).ToDictionary(g => g.Key, g => g.First().Entry);
        var models = new List<JsonNode>();
        var empty = IsConverted ? addOns.Where(e => !entries.ContainsValue(e)).ToList() : new List<string>();
        foreach (var own in Parts.Where(p => p.IsStock && p.Option != null && entries.ContainsKey(p.Option)))
        {
            Matrix4x4.Invert(own.Fit, out var back);
            var add = Parts.Where(p => !p.IsStock && !p.Hidden && p.Option == own.Option).Select(p => (JsonNode)New(p, p.Fit * p.Pose.Matrix(pivot(p)) * back, OptionFinish(p))).ToArray();
            if (add.Length == 0 && own.Hidden) { empty.Add(entries[own.Option!]); continue; }
            if (add.Length == 0 && own.Pose.IsNone) continue;
            var e = new JsonObject { ["bones"] = new JsonArray(), ["add"] = new JsonArray(add) };
            if (own.Hidden) e["remove"] = true;
            else if (!own.Pose.IsNone) e["matrix"] = Flat(own.Fit * own.Pose.Matrix(pivot(own)) * back);
            models.Add(new JsonObject { ["entries"] = new JsonArray(entries[own.Option!]), ["details"] = true, ["edits"] = new JsonArray(e) });
        }
        return new JsonObject
        {
            ["models"] = new JsonArray(models.Prepend(new JsonObject
            {
                ["entries"] = new JsonArray(Entries.Select(x => (JsonNode)x).ToArray()),
                ["edits"] = new JsonArray(edits.Values.ToArray<JsonNode?>()),
                ["tints"] = new JsonObject(Glowing().Select(x => x.Lamp.Bone).Distinct().Select(b => KeyValuePair.Create(b.ToLowerInvariant(), (JsonNode?)new JsonArray(GlassShare(b)!.Select(v => (JsonNode)v).ToArray())))),
                ["lights"] = new JsonArray(Parts.Where(p => p.Light && (p.Hidden || !p.Pose.IsNone || IsLong(p))).Select(p =>
                {
                    var l = new JsonObject { ["bone"] = p.Bone };
                    if (p.Hidden) l["off"] = true;
                    else if (!p.Pose.IsNone) l["matrix"] = Flat(p.Pose.Matrix(pivot(p)));
                    // a plate lies in x and z of its bone
                    if (!p.Hidden && IsLong(p)) l["size"] = new JsonArray(Plates.LongWidth / Plates.Width, 1f, Plates.LongHeight / Plates.Height);
                    return (JsonNode)l;
                }).ToArray())
            }).ToArray()),
            ["empty"] = new JsonArray(empty.Select(x => (JsonNode)x).ToArray()),
            ["clean"] = Clean,
            ["seats"] = SeatsDown,
            ["ahead"] = DriverAhead
        };
    }

    /// <summary>A finish for an option's model. That has no glass or lamps of its own, nor the livery's picture.</summary>
    private static string? OptionFinish(PartState p)
    {
        if (p.Finish == null) return p.Source!.FromGame ? null : PartFinishes.Named("paint").Value;
        if (PartFinishes.Of(p.Finish) is { } known) return known.Value;
        return p.Finish == "lamp:clear" ? PartFinishes.Named("chrome").Value
            : p.Finish.StartsWith("lamp:") || PartNames.Group(p.Finish) == "Glass" ? "#55"
            : p.Finish.StartsWith('#') ? p.Finish : PartFinishes.Named("paint").Value;
    }

    public static Matrix4x4 Matrix(float[] f) => new(f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], f[11], f[12], f[13], f[14], f[15]);

    public static float[] Values(Matrix4x4 m) => new[]
        { m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44 };

    private static JsonArray Flat(Matrix4x4 m) => new(Values(m).Select(v => (JsonNode)v).ToArray());

    // ---------- saved beside the mod, to go on with later ----------

    public const string FileName = "vcs-parts.json";
    /// <summary>The files of the mod the Part Editor wrote: the rest are other editors', and stay when it saves again.</summary>
    private static string OwnFilesOf(string folder) => Path.Combine(folder, "vcs-sources", "parts-files.json");

    private static IEnumerable<string> FilesIn(string folder) =>
        Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories).Select(f => Path.GetRelativePath(folder, f).Replace('\\', '/'))
            .Where(f => f is not (FileName or "vicerpf-mod.json") && (!f.StartsWith("vcs-sources/", StringComparison.OrdinalIgnoreCase) || StickerProject.Owns(f)));

    /// <summary>Writes down that the files in <paramref name="folder"/> are the Part Editor's.</summary>
    public static void OwnFiles(string folder, bool onlyNew = false)
    {
        var file = OwnFilesOf(folder);
        if (onlyNew && File.Exists(file)) return;
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        File.WriteAllText(file, JsonSerializer.Serialize(FilesIn(folder).ToList()));
    }

    /// <summary>Copies what other editors put into the mod <paramref name="from"/> (a livery, a tune, sounds) into its new
    /// build <paramref name="to"/>. A mod saved before this was written down has nothing to tell them by: its files stay behind.</summary>
    public static int KeepOthers(string from, string to)
    {
        bool told = File.Exists(OwnFilesOf(from));
        // without a car of the Part Editor in it, all of it is the other editors'
        if (!told && File.Exists(Path.Combine(from, FileName))) return 0;
        var own = new HashSet<string>(told ? JsonSerializer.Deserialize<List<string>>(File.ReadAllText(OwnFilesOf(from))) ?? new() : new(), StringComparer.OrdinalIgnoreCase);
        int kept = 0;
        foreach (var f in FilesIn(from).Where(f => !own.Contains(f)).ToList())
        {
            var target = Path.Combine(to, f.Replace('/', Path.DirectorySeparatorChar));
            if (File.Exists(target)) continue;
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.Copy(Path.Combine(from, f.Replace('/', Path.DirectorySeparatorChar)), target);
            kept++;
        }
        return kept;
    }
    private static readonly JsonSerializerOptions Options = new() { IncludeFields = true, WriteIndented = true };

    /// <summary><c>AddOn</c>: the model name of the new car the mod makes of the vehicle (it then stays as it is), or null.</summary>
    /// <param name="Forza">what the Forza car it was converted from had changed, and the upgrades it came with (backend/src/forza_parts.rs)</param>
    /// <param name="Clean">the new parts' paint takes no wear and is of one colour (<see cref="Clean"/>)</param>
    private sealed record Saved(string Vehicle, string? Paint, PartState[] Parts, string? AddOn = null, JsonNode? Forza = null, bool Clean = false, string? Title = null, float SeatsDown = 0, string? Colour = null, string? Shine = null, string? Coat = null, string? Cabin = null, float DriverAhead = 0);

    /// <summary>The new parts' paint stays clean and of one colour: no rust, dirt or mud where the game car has them, and no
    /// panel (bonnet, door, bumper) that the game paints another colour. Mods saved before it was there have it off.</summary>
    public bool Clean { get; set; }

    /// <summary>How far a converted car's seats are below the game car's, metres, for the people in them to fit under its roof.</summary>
    public float SeatsDown { get; set; }

    /// <summary>How far a converted car's driver sits ahead of where the game car's does, metres, with the front seats, the steering wheel and the pedals.</summary>
    public float DriverAhead { get; set; }

    /// <summary>A saved mod's <see cref="SeatsDown"/> and <see cref="DriverAhead"/>.</summary>
    public static (float Down, float Ahead) SeatsOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")) is var s ? (s.SeatsDown, s.DriverAhead) : default;

    /// <summary>The colour the game paints every one of the vehicle in (RRGGBB as on the screen, <see cref="VehiclePaint"/>), or null for its own.</summary>
    public string? Colour { get; set; }

    /// <summary>What that paint shines in (RRGGBB), or null for the shine of the game's nearest paint.</summary>
    public string? Shine { get; set; }

    /// <summary>What the paint is like (<see cref="PaintCoat"/>), or null for what each of the vehicle's versions has.</summary>
    public string? Coat { get; set; }

    /// <summary>The colour of what is made of the "cabin" finish (RRGGBB), as a converted FiveM car has it; null: the vehicle's own trim.</summary>
    public string? Cabin { get; set; }

    /// <summary>A saved mod's <see cref="Cabin"/>.</summary>
    public static string? CabinOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")).Cabin is { Length: 6 } c && c.All(char.IsAsciiHexDigit) ? c : null;

    /// <summary>A saved mod's <see cref="Colour"/>, <see cref="Shine"/> and <see cref="Coat"/>.</summary>
    public static (string? Colour, string? Shine, string? Coat) ColourOf(string path)
    {
        static string? Of(string? c) => c is { Length: 6 } && c.All(char.IsAsciiHexDigit) ? c : null;
        var saved = JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.");
        return (Of(saved.Colour), Of(saved.Shine), PaintCoat.Of(saved.Coat)?.Id);
    }

    /// <summary>The new car's name in the game, or null for the vehicle's.</summary>
    public string? Title { get; set; }

    /// <summary>A saved mod's <see cref="Title"/>.</summary>
    public static string? TitleOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")).Title;

    /// <summary>Whether a saved mod's paint is <see cref="Clean"/>.</summary>
    public static bool CleanOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")).Clean;

    /// <summary>The converter's report of a Forza car; saved with the option each upgrade is in.</summary>
    public JsonNode? Forza
    {
        get => _forza;
        set => (_forza, Upgrades) = (value, Vehicles.UpgradesOf(value));
    }
    private JsonNode? _forza;

    /// <summary>The upgrades the Forza car came with.</summary>
    public IReadOnlyList<ForzaUpgrade> Upgrades { get; private set; } = Array.Empty<ForzaUpgrade>();

    // Split GLBs are normally in the disposable converter cache. Keep the exact
    // inputs beside the project so converting a second car cannot change this one.
    /// <param name="replaces">the mod's folder that the saved one takes the place of, or null. The open parts still name the files in it,
    /// so each keeps its name, and what undo can bring back stays too (until the mod is opened and saved again).</param>
    public void Save(string path, string? paint, string? addOn = null, string? replaces = null)
    {
        static bool IsKept(PartState p) => p is { Source.FromGame: false } && (p.Whole || LoosePieces.IsOwn(p.Source.From));
        var kept = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var old = replaces == null ? null : Path.GetFullPath(Path.Combine(replaces, "vcs-sources"));
        var stay = Parts.Concat(_undo.SelectMany(u => u.Parts)).Concat(_redo.SelectMany(r => r)).Where(IsKept).Select(p => p.Source!.From)
            .Where(f => old != null && old.Equals(Path.GetDirectoryName(Path.GetFullPath(f)), StringComparison.OrdinalIgnoreCase)).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
        var names = stay.Select(f => Path.GetFileName(f)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        int next = 0;
        string KeepFile(string from, string? name = null)
        {
            while (name == null)
                if (names.Add($"{next++:D4}.glb")) name = $"{next - 1:D4}.glb";
            var to = Path.Combine(Path.GetDirectoryName(path)!, "vcs-sources", name);
            Directory.CreateDirectory(Path.GetDirectoryName(to)!);
            File.Copy(from, to);
            return kept[from] = $"vcs-sources/{name}";
        }
        // one that only undo has may be gone already: that is no reason not to save
        foreach (var f in stay.Where(File.Exists)) KeepFile(f, Path.GetFileName(f));
        PartState Keep(PartState part) => !IsKept(part) ? part
            : part with { Source = part.Source! with { From = kept.GetValueOrDefault(part.Source.From) ?? KeepFile(part.Source.From) } };
        var forza = Forza?.DeepClone();
        foreach (var u in forza?["upgrades"]?.AsArray() ?? new())
            if (u?["n"]?.ToString() is { } n) u["fitted"] = Parts.FirstOrDefault(p => p.Set == n) is { } p ? p.IsSpare ? null : p.Option ?? "on the car" : null;
        var saved = new Saved(Vehicle, paint, Parts.Where(p => p.IsChanged).Select(Keep).ToArray(), addOn, forza, Clean, Title, SeatsDown, Colour, Colour == null ? null : Shine, Coat, Cabin, DriverAhead);
        File.WriteAllText(path, JsonSerializer.Serialize(saved, Options));
    }

    public static (string Vehicle, string? Paint, PartState[] Parts, JsonNode? Forza) Read(string path)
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
        // until 0.6.9 a wing or a lip that is only put on top was saved as if the trunk or the bumper went for it
        var onTop = (s.Forza?["upgrades"]?.AsArray() ?? new()).Where(u => u?["takes"]?.AsArray().Count == 0 && u["original"]?.GetValue<bool>() != true).Select(u => u!["n"]?.ToString()).OfType<string>().ToHashSet();
        for (int i = 0; i < s.Parts.Length; i++)
            if (s.Parts[i] is { Set: { } set, Takes.Count: > 0 } part && onTop.Contains(set)) s.Parts[i] = part with { Takes = Array.Empty<string>() };
        return (s.Vehicle, s.Paint, s.Parts, s.Forza);
    }

    /// <summary>The model name of the new car a saved mod makes, or null when it changes the vehicle itself.</summary>
    public static string? AddOnOf(string path) =>
        (JsonSerializer.Deserialize<Saved>(File.ReadAllText(path), Options) ?? throw new InvalidDataException("It is empty.")).AddOn;

    /// <summary>The vehicle a mod's folder is a parts mod of and the new car it makes of it; "" when it is none.</summary>
    public static (string Vehicle, string? AddOn) CarOf(string folder)
    {
        var file = Path.Combine(folder, FileName);
        if (!File.Exists(file)) return ("", null);
        try { return JsonSerializer.Deserialize<Saved>(File.ReadAllText(file), Options) is { } s ? (s.Vehicle, s.AddOn) : ("", null); }
        catch (JsonException ex) { App.Log($"{file}: {ex.Message}"); return ("", null); }
    }

    /// <summary>Puts saved edits on this freshly opened vehicle. Returns how many stock pieces weren't found.</summary>
    public int Restore(PartState[] saved)
    {
        int missing = 0;
        var parts = Parts.ToList();
        foreach (var s in saved)
        {
            if (!s.IsStock) parts.Add(s with { Id = _nextId++ });
            else if (parts.FindIndex(p => p.IsStock && p.Light == s.Light && p.Option == s.Option && p.Bone == s.Bone) is var i and >= 0) parts[i] = parts[i] with { Hidden = s.Hidden, Pose = s.Pose, Tune = s.Tune, Home = s.Home, Hides = s.Hides, Plate = s.Plate };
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
    /// <summary>Names in a sentence: "a", "a and b", "a, b and c".</summary>
    public static string List(IReadOnlyList<string> names) => names.Count < 2 ? string.Concat(names) : $"{string.Join(", ", names.SkipLast(1))} and {names[^1]}";

    private static readonly Dictionary<string, string> Words = new()
    {
        ["spolier"] = "spoiler", ["lf"] = "front left", ["rf"] = "front right", ["lr"] = "rear left", ["rr"] = "rear right",
        ["l"] = "left", ["r"] = "right", ["f"] = "front", ["m"] = "middle", ["lwr"] = "lower", ["upr"] = "upper",
        ["dside"] = "driver side", ["pside"] = "passenger side", ["int"] = "interior", ["ext"] = "exterior", ["mesh"] = "mesh", ["midsec"] = "middle section",
        ["reversinglight"] = "reversing light", ["platelight"] = "plate light", ["taillight"] = "tail light", ["brakelight"] = "brake light", ["bootlight"] = "trunk light", ["bonnet"] = "hood", ["bumf"] = "front bumper", ["bumr"] = "rear bumper", ["boot"] = "trunk",
        ["plate"] = "license plate", ["overheat"] = "engine smoke",
        ["doorlight"] = "door light", ["interiorlight"] = "interior light", ["drlight"] = "daytime light", ["headlightcase"] = "headlight case", ["hi"] = "high beam",
        ["lm"] = "left middle", ["rm"] = "right middle", ["mirrorbase"] = "mirror base", ["mirrorglass"] = "mirror glass", ["doorcard"] = "door panel", ["bodyshell"] = "body shell",
        ["steeringwheel"] = "steering wheel", ["steeringcolumn"] = "steering column", ["sunvisor"] = "sun visor", ["archliner"] = "arch liner", ["quarter"] = "quarter window"
    };

    public static string Friendly(string bone)
    {
        if (bone == "body") return "Body";
        // at the back the game's bones say "r", which is the right side elsewhere
        if (bone is "plate_r" or "plate_f") return bone == "plate_r" ? "Rear license plate" : "Front license plate";
        var words = bone.Split('_', StringSplitOptions.RemoveEmptyEntries).ToList();
        // "lr" is rear left on a wheel or a door; on an exhaust it is left and right
        bool both = bone.StartsWith("exhaust");
        var text = string.Join(' ', words.Select(w =>
        {
            if (both && w == "lr") return "";
            if (w == "r" && (words[0] is "bumper" or "windscreen" or "diffuser" || words.Contains("dside") || words.Contains("pside"))) return "rear";
            var stem = w.TrimEnd('0', '1', '2', '3', '4', '5', '6', '7', '8', '9');
            return stem.Length == 0 || stem == w ? Words.GetValueOrDefault(w, w) : $"{Words.GetValueOrDefault(stem, stem)} {w[stem.Length..].TrimStart('0')}";
        })).Trim();
        return text.Length == 0 ? bone : char.ToUpperInvariant(text[0]) + text[1..];
    }

    /// <summary>The same lamp or part on the other side of the vehicle, or null for one in the middle.</summary>
    public static string? OtherSide(string bone)
    {
        var words = bone.Split('_');
        for (int i = 1; i < words.Length; i++)
            if (words[i] switch { "l" => "r", "r" => "l", "lf" => "rf", "rf" => "lf", "lr" => "rr", "rr" => "lr", "lm" => "rm", "rm" => "lm", _ => null } is { } other)
            {
                words[i] = other;
                return string.Join('_', words);
            }
        return null;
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
