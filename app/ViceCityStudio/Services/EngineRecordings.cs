using System.Buffers.Binary;

namespace GTA6TechStudio.Services;

/// <summary>An engine's sound that follows what the car does. <see cref="EnginePlayer"/> plays it.</summary>
public abstract class EngineSource
{
    /// <summary>What to play next; the sound glides there.</summary>
    public volatile float Rpm = 800, Throttle, Load, Speed, Volume = 0.7f, Redline = 6000;

    /// <summary>Fills a block at <see cref="EngineSynth.Rate"/>.</summary>
    public abstract void Fill(Span<float> to);
}

/// <summary>
/// The recordings a car's engine is heard with in the game: the engine and its exhaust, pulling, coasting and idling. Each has the places where
/// the engine's turns start (two rounds of the shaft), and how fast it goes there.
/// </summary>
public sealed class EngineRecordings
{
    /// <param name="Start">where each turn starts, in samples, and where the last one ends</param>
    /// <param name="Speed">turns a second, for each turn</param>
    /// <param name="Order">the turns from the slowest to the fastest</param>
    internal sealed record Part(string Role, float[] Samples, int[] Start, float[] Speed, int[] Order);

    internal List<Part> Parts { get; } = new();
    /// <summary>Whether the sound comes from the mod, and not from the game.</summary>
    public bool FromMod { get; private set; }

    /// <summary>A turbo's whistle at its full speed, going round and round; and its blow-off valve, for little boost to a lot. At the player's rate.</summary>
    internal float[]? Whistle { get; private set; }
    internal float[][][] Valves { get; private set; } = Array.Empty<float[][]>();
    /// <summary>How loud the game plays the whistle, in decibels (<see cref="SoundSetUp.Whistle"/>); null: as loud as in Forza.</summary>
    internal double? Boosted { get; private set; }
    internal float ValveGain { get; private set; } = 1;
    /// <summary>The user's flutter in the mod, when it is played as a valve and isn't in the recordings here.</summary>
    public string? Flutter { get; set; }

    /// <summary>Gives the engine a turbo's own sounds. <paramref name="game"/>: its whistle is heard as the game plays it, this loud.</summary>
    /// <param name="valve">how many times as loud as Forza's its valves are</param>
    public void Boost(string? whistle, IReadOnlyList<string[]> valves, double? game = null, float valve = 1)
    {
        ValveGain = valve;
        Whistle = whistle == null ? null : Read(whistle);
        Boosted = game;
        if (game != null && Whistle is { Length: > 0 } w) AsInMod(w);
        Valves = valves.Select(v => v.Select(Read).ToArray()).ToArray();
    }

    /// <summary>What the backend makes of a whistle for the game (sounds.rs, <c>whistle_sound</c>): one loudness for all, and the game cuts it
    /// above 3.8 kHz.</summary>
    private static void AsInMod(float[] x)
    {
        double has = Math.Sqrt(x.Average(v => (double)v * v));
        if (has < 1e-5) return;
        float by = (float)Math.Min(0.09 / has, 0.8 / x.Max(Math.Abs)), k = 1 - MathF.Exp(-2 * MathF.PI * 3800 / EngineSynth.Rate), a = 0, b = 0;
        for (int i = 0; i < x.Length; i++)
        {
            a += (x[i] * by - a) * k;
            x[i] = b += (a - b) * k;
        }
    }

    public EngineRecordings As(bool fromMod) { FromMod = fromMod; return this; }

    /// <summary>A plain WAV file, one channel, at the player's rate.</summary>
    private static float[] Read(string file)
    {
        var d = File.ReadAllBytes(file);
        int rate = EngineSynth.Rate, channels = 1;
        var x = Array.Empty<float>();
        for (int o = 12; o + 8 <= d.Length;)
        {
            int size = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(o + 4)), at = o + 8;
            if (size < 0 || at + size > d.Length) break;
            if (d.AsSpan(o, 4).SequenceEqual("fmt "u8)) (channels, rate) = (Math.Max((short)1, BinaryPrimitives.ReadInt16LittleEndian(d.AsSpan(at + 2))), BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(at + 4)));
            else if (d.AsSpan(o, 4).SequenceEqual("data"u8))
            {
                x = new float[size / 2 / channels];
                for (int i = 0; i < x.Length; i++)
                    for (int c = 0; c < channels; c++) x[i] += BinaryPrimitives.ReadInt16LittleEndian(d.AsSpan(at + 2 * (i * channels + c))) / 32768f / channels;
            }
            o = at + size + size % 2;
        }
        if (rate == EngineSynth.Rate || x.Length < 4) return x;
        var y = new float[(int)((long)x.Length * EngineSynth.Rate / rate)];
        for (int i = 0; i < y.Length; i++) y[i] = RecordedEngine.At(x, (double)i * rate / EngineSynth.Rate);
        return y;
    }

    /// <summary>Reads the files the backend wrote. A part whose turns are missing is left out; null: nothing can be played.</summary>
    /// <param name="idles">how fast the engine turns in each recording that has no turns marked, as it idles at one speed</param>
    public static EngineRecordings? Read(IEnumerable<(string Role, string File)> files, bool fromMod, IReadOnlyDictionary<string, double>? idles = null)
    {
        var all = new EngineRecordings { FromMod = fromMod };
        foreach (var (role, file) in files)
            if (Part1(role, File.ReadAllBytes(file), idles != null && idles.TryGetValue(role, out var rpm) ? (float)rpm : 0) is { } part) all.Parts.Add(part);
        return all.Parts.Any(p => p.Role.EndsWith("_accel")) ? all : null;
    }

    private static Part? Part1(string role, byte[] d, float idle = 0)
    {
        ReadOnlySpan<byte> sound = default, turns = default;
        int rate = 0;
        for (int o = 12; o + 8 <= d.Length;)
        {
            int size = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(o + 4)), at = o + 8;
            if (size < 0 || at + size > d.Length) break;
            var name = d.AsSpan(o, 4);
            if (name.SequenceEqual("fmt "u8)) rate = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(at + 4));
            else if (name.SequenceEqual("data"u8)) sound = d.AsSpan(at, size);
            else if (name.SequenceEqual("VCSt"u8)) turns = d.AsSpan(at, size);
            o = at + size + size % 2;
        }
        if (rate <= 0 || (turns.Length < 8 * 4 && idle <= 0)) return null;
        var x = new float[sound.Length / 2];
        for (int i = 0; i < x.Length; i++) x[i] = BinaryPrimitives.ReadInt16LittleEndian(sound[(2 * i)..]) / 32768f;
        var (start, speed) = (new List<int>(), new List<float>());
        for (int o = 0; o + 8 <= turns.Length; o += 8)
        {
            int at = BinaryPrimitives.ReadInt32LittleEndian(turns[o..]);
            float v = BinaryPrimitives.ReadSingleLittleEndian(turns[(o + 4)..]);
            if (!(v > 1 && v < 400) || at < 0 || at + rate / v > x.Length + rate / v * 0.5f || (start.Count > 0 && at <= start[^1])) continue;
            start.Add(at);
            speed.Add(v);
        }
        if (start.Count == 0 && idle > 0)
            for (double at = 0, turn = rate * 120.0 / idle; at + turn <= x.Length; at += turn)
            {
                start.Add((int)at);
                speed.Add(idle / 120);
            }
        if (start.Count < 4) return null;
        start.Add(Math.Min(x.Length, start[^1] + (int)(rate / speed[^1])));
        var order = Enumerable.Range(0, speed.Count).OrderBy(i => speed[i]).ToArray();
        return new(role, x, start.ToArray(), speed.ToArray(), order);
    }
}

/// <summary>
/// Plays an engine from its recordings as the game does: turn by turn, each time one recorded at about the speed the engine has now, stretched to
/// fit it. All parts turn together, so engine and exhaust stay in step.
/// </summary>
public sealed class RecordedEngine : EngineSource
{
    /// <summary>The part of a turn in which the one before it fades out.</summary>
    private const float Fade = 0.08f;

    private sealed class Voice(EngineRecordings.Part part)
    {
        public readonly EngineRecordings.Part Part = part;
        public readonly bool Idle = part.Role.EndsWith("_idle"), Accel = part.Role.EndsWith("_accel");
        public int Now = -1, Before = -1;
        public float Level;
    }

    private readonly List<Voice> _voices;
    private readonly Random _random = new(5);
    private readonly float _idle;
    private readonly bool _coasts;
    private double _turn = 1;
    private float _rpm, _load, _speed, _volume, _rumble;

    // The turbo, as loud against the engine as in the owner's videos of Forza (2026-12-23): the valve 12 dB under it to the ear, the whistle 19.
    private const float WhistleLevel = 0.18f, ValveLevel = 0.27f;
    private readonly float[]? _whistle;
    private readonly float[][][] _valves;
    private float[]? _blow;
    private int _blowAt;
    private float _spool, _blowLevel;
    /// <summary>How many times as loud as Forza's the valves are.</summary>
    public volatile float ValveGain;

    // The same as the game plays it, measured with tones in place of the whistle (2026-12-23): at 33 dB its loudness to the ear is 15 dB under the
    // engine's at full throttle, and 25 dB more made it 33.5 louder. It has one pitch at all speeds, and grows for a second once the boost is there.
    private const float GameLevel = 0.4f, GameSlope = 33.5f / 25, GamePitch = 0.975f;
    private float _boost;

    /// <summary>How loud the game plays the whistle, in decibels, as the mod sets it; null: as in Forza.</summary>
    public double? Whistle { get => _loud; set => (_loud, _gain) = (value, value is { } db ? GameLevel * (float)Math.Pow(10, (db - 33) * GameSlope / 20) : 0); }
    private double? _loud;
    private volatile float _gain;
    private double _round;
    private bool _open;

    public RecordedEngine(EngineRecordings from)
    {
        _voices = from.Parts.Select(p => new Voice(p)).ToList();
        var idle = _voices.Where(v => v.Idle).SelectMany(v => v.Part.Speed).Order().ToList();
        _idle = idle.Count == 0 ? 0 : idle[idle.Count / 2] * 120;
        _coasts = _voices.Any(v => !v.Idle && !v.Accel);
        (_whistle, _valves, Whistle, ValveGain) = (from.Whistle, from.Valves, from.Boosted, from.ValveGain);
    }

    /// <summary>A turn at about this speed: not the same one twice, which would buzz.</summary>
    private int Pick(Voice v, float speed)
    {
        var p = v.Part;
        int n = p.Order.Length;
        // an engine idling is recorded at one speed: it goes on as it was recorded
        if (v.Idle) return v.Now < 0 ? _random.Next(n) : (v.Now + 1) % n;
        // so does one that runs down, while it keeps pace: a blow-off valve is heard in its turns one after another
        if (!v.Accel && v.Now >= 0 && v.Now + 1 < n && Math.Abs(p.Speed[v.Now + 1] / speed - 1) < 0.06f) return v.Now + 1;
        int low = 0, high = n - 1;
        while (low < high)
        {
            int mid = (low + high) / 2;
            if (p.Speed[p.Order[mid]] < speed) low = mid + 1; else high = mid;
        }
        for (int i = 0; i < 4; i++)
        {
            int at = p.Order[Math.Clamp(low + _random.Next(-3, 4), 0, n - 1)];
            if (at != v.Now && at != v.Before) return at;
        }
        return p.Order[low];
    }

    internal static float At(float[] x, double place)
    {
        int i = (int)place;
        if (i < 1 || i + 2 >= x.Length) return i >= 0 && i < x.Length ? x[i] : 0;
        float t = (float)(place - i), a = x[i - 1], b = x[i], c = x[i + 1], d = x[i + 2];
        return b + 0.5f * t * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a)));
    }

    private static float Sound(Voice v, int turn, double part)
    {
        var p = v.Part;
        return At(p.Samples, p.Start[turn] + part * (p.Start[turn + 1] - p.Start[turn]));
    }

    /// <summary>The turbo: it spools up under load with the engine's speed, and lifting off opens its valve, once.</summary>
    private float Turbo()
    {
        float revs = Math.Clamp(_rpm / Math.Max(Redline, 1), 0, 1.1f), want = Math.Clamp(_load * (0.15f + revs * 1.05f), 0, 1);
        _spool += (want - _spool) / (EngineSynth.Rate * (want > _spool ? 0.45f : 0.55f));
        if (Throttle > 0.6f) _open = true;
        else if (_open && Throttle < 0.3f)
        {
            _open = false;
            if (_spool > 0.25f && _valves.Length > 0)
            {
                var size = _valves[Math.Min((int)(_spool * 1.15f * _valves.Length), _valves.Length - 1)];
                (_blow, _blowAt, _blowLevel) = (size[_random.Next(size.Length)], 0, ValveLevel * ValveGain);
            }
        }
        float y = 0;
        if (_blow is { } b)
        {
            y = b[_blowAt] * _blowLevel;
            if (++_blowAt >= b.Length) _blow = null;
        }
        bool game = _loud != null;
        _boost = Math.Clamp(_boost + (_load > 0.3f && revs > 0.35f ? 1f : -1.6f) / EngineSynth.Rate, 0, 1);
        if (_whistle is { Length: > 4096 } w && (game ? _boost > 0 : _spool > 0.02f))
        {
            // its last part goes over into its first
            int over = 2048, long_ = w.Length - over;
            _round = (_round + (game ? GamePitch : 0.42 + 0.45 * _spool)) % long_;
            float s = At(w, _round);
            if (_round < over) s = s * (float)(_round / over) + At(w, _round + long_) * (1 - (float)(_round / over));
            y += s * (game ? _boost * _boost * _gain : _spool * _spool * WhistleLevel);
        }
        return y;
    }

    public override void Fill(Span<float> to)
    {
        float glide = 1 - MathF.Exp(-1f / (EngineSynth.Rate * 0.012f)), slow = 1 - MathF.Exp(-1f / (EngineSynth.Rate * 0.06f));
        if (_rpm == 0) _rpm = Rpm;
        for (int i = 0; i < to.Length; i++)
        {
            _rpm += (Rpm - _rpm) * glide;
            _load += ((Throttle > 0.1f ? Math.Max(Load, 0.3f) : 0) - _load) * slow;
            _speed += (Speed - _speed) * glide;
            _volume += (Volume - _volume) * glide * 0.3f;
            float speed = Math.Clamp(_rpm / 120, 2, 200);
            _turn += speed / EngineSynth.Rate;
            bool next = _turn >= 1;
            if (next) _turn -= Math.Floor(_turn);

            float idling = _idle > 0 ? Math.Clamp((1.6f - _rpm / _idle) / 0.5f, 0, 1) * (1 - _load) : 0;
            float pull = _coasts ? MathF.Sqrt(_load) : 0.35f + 0.65f * _load, coast = MathF.Sqrt(1 - _load);
            float x = 0;
            foreach (var v in _voices)
            {
                float level = v.Idle ? MathF.Sqrt(idling) : MathF.Sqrt(1 - idling) * (v.Accel ? pull : coast);
                v.Level += (level - v.Level) * glide;
                if (next || v.Now < 0) (v.Now, v.Before) = (Pick(v, speed), v.Now);
                if (v.Level < 0.001f) continue;
                float y = Sound(v, v.Now, _turn);
                if (_turn < Fade && v.Before >= 0)
                {
                    float k = (float)_turn / Fade;
                    y = y * k + Sound(v, v.Before, 1 + _turn) * (1 - k);
                }
                x += y * v.Level;
            }
            // the rollers under the wheels
            _rumble += (((float)_random.NextDouble() * 2 - 1) - _rumble) * 0.04f;
            float rollers = _rumble * Math.Clamp(_speed / 60, 0, 1.2f) * 0.25f;
            to[i] = Math.Clamp((MathF.Tanh(x * 0.9f) * 0.85f + rollers + Turbo()) * _volume, -1, 1);
        }
    }
}
