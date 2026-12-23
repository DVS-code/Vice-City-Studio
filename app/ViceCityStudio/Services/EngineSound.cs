using System.Runtime.InteropServices;

namespace GTA6TechStudio.Services;

/// <summary>What an engine sounds like: its cylinders and what feeds them.</summary>
/// <param name="Banks">two banks that don't fire evenly into their pipes, as a V6's</param>
public sealed record EngineVoice(int Cylinders, bool Turbo, bool Diesel, bool Sharp, bool Banks = false)
{
    /// <summary>A guess from the torque curve, as the game's handling doesn't say what the engine is: slow ones are diesels, a flat top is a turbo's,
    /// more torque is more cylinders.</summary>
    public static EngineVoice Of(IReadOnlyList<TorquePoint> curve, float peak)
    {
        float redline = DynoCurves.Range(curve).To;
        bool diesel = redline < 4000;
        var top = curve.Where(p => p.Fraction >= 0.985f).Select(p => p.Rpm).ToList();
        bool turbo = diesel || (top.Count > 1 && top.Min() < 2700 && top.Max() - top.Min() > redline * 0.2f);
        int cylinders = diesel ? 6 : peak < (turbo ? 340 : 210) ? 4 : peak < (turbo ? 480 : 360) ? 6 : redline >= 8400 ? 10 : 8;
        return new(cylinders, turbo, diesel, redline >= 6800);
    }
}

/// <summary>
/// An engine's sound made from its turning: a pressure pulse down the exhaust each time a cylinder fires, the pipe's echo of it, the intake, the
/// turbo, and the rollers. Nothing is recorded, so it follows any speed and load.
/// </summary>
public sealed class EngineSynth : EngineSource
{
    public const int Rate = 44100;
    private readonly EngineVoice _voice;
    private readonly float[] _strength;
    private readonly Random _random = new(11);
    /// <summary>The engine's turning in cycles (two turns: every cylinder fires once), and where in it the next one fires.</summary>
    private double _cycle, _due;
    private double _whine, _roll;
    private int _next;
    private float _rpm, _throttle, _load, _speed, _volume;
    private float _pulse, _pulseFall, _gas;
    private readonly float[] _pipe = new float[4096], _pipe2 = new float[4096];
    private int _at;
    private Filter _body, _bark, _intake, _hiss, _rumble, _block;
    private float _spool, _blow, _pop, _dc, _lastThrottle;
    private readonly float[][] _echo = { new float[1931], new float[2473], new float[3251] };
    private readonly int[] _echoAt = new int[3];

    public EngineSynth(EngineVoice voice)
    {
        _voice = voice;
        int n = Math.Max(1, voice.Cylinders);
        _strength = new float[n];
        for (int i = 0; i < n; i++)
        {
            // no two cylinders are quite alike; a V8's banks fire unevenly into their pipes
            _strength[i] = 1 + ((float)_random.NextDouble() - 0.5f) * 0.22f;
            if (voice.Banks) _strength[i] *= i % 2 == 0 ? 1.16f : 0.82f;
            if (n == 8) _strength[i] *= (i % 8) is 1 or 2 or 4 or 7 ? 1.2f : 0.72f;
        }
    }

    /// <summary>A two-pole band or low pass.</summary>
    private struct Filter
    {
        private float _low, _band;
        public float Low(float x, float hz, float q)
        {
            float f = 2 * MathF.Sin(MathF.PI * Math.Min(hz, Rate / 7f) / Rate);
            _low += f * _band;
            float high = x - _low - _band / q;
            _band += f * high;
            return _low;
        }
        public float Band(float x, float hz, float q) { Low(x, hz, q); return _band / q; }
    }

    private float Noise() => (float)_random.NextDouble() * 2 - 1;

    public override void Fill(Span<float> to)
    {
        float glide = 1 - MathF.Exp(-1f / (Rate * 0.012f));
        float big = _voice.Cylinders >= 8 ? 1.15f : 1f;
        for (int i = 0; i < to.Length; i++)
        {
            _rpm += (Rpm - _rpm) * glide;
            _throttle += (Throttle - _throttle) * glide;
            _load += (Load - _load) * glide;
            _speed += (Speed - _speed) * glide;
            _volume += (Volume - _volume) * glide * 0.3f;
            float revs = Math.Clamp(_rpm / Math.Max(Redline, 1), 0.05f, 1.1f), work = Math.Clamp(_load, 0, 1);

            // the cylinders, in turn
            _cycle += _rpm / 120.0 / Rate;
            if (_cycle >= _due)
            {
                float push = _strength[_next] * (0.28f + 0.72f * work) * (1 + Noise() * (_voice.Diesel ? 0.10f : 0.04f) * (1.4f - revs));
                _pulse += push;
                _gas = Math.Max(_gas, push);
                float gap = 120f / Math.Max(_rpm, 200) / _voice.Cylinders;
                _pulseFall = MathF.Exp(-1 / (Rate * Math.Clamp(gap * 0.30f, 0.0006f, 0.007f)));
                _next = (_next + 1) % _strength.Length;
                _due += 1.0 / _strength.Length;
                if (_next == 0) { _cycle -= 1; _due -= 1; }
            }
            _pulse *= _pulseFall;
            _gas *= 0.9965f;

            // overrun: closed throttle at speed spits now and then
            if (_lastThrottle > 0.6f && _throttle < 0.5f) { _blow = _voice.Turbo && !_voice.Diesel ? _spool : 0; }
            if (Math.Abs(_lastThrottle - _throttle) > 0.0005f) _lastThrottle = _throttle;
            if (_voice.Sharp && _throttle < 0.06f && revs > 0.42f && _random.NextDouble() < 9.0 / Rate) _pop = 0.9f + 0.5f * (float)_random.NextDouble();
            _pop *= 0.9975f;

            // down the pipes: each echoes the pulse back, turned over
            float x = _pulse + Noise() * (_gas * 0.16f * (0.4f + work) + _pop * 0.8f);
            int a = (_at - (_voice.Cylinders >= 8 ? 233 : 181)) & 4095, b = (_at - (_voice.Diesel ? 611 : 397)) & 4095;
            float one = x - 0.46f * _pipe[a], two = x - 0.34f * _pipe2[b];
            _pipe[_at] = one;
            _pipe2[_at] = two;
            _at = (_at + 1) & 4095;
            float exhaust = one * 0.6f + two * 0.5f;
            _dc += (exhaust - _dc) * 0.0025f;
            exhaust -= _dc;

            // open and loud it is bright; shut it is dull
            float low = _body.Low(exhaust, 170 + 420 * revs + 260 * work, 0.9f) * 1.25f;
            float bark = _bark.Band(exhaust, 620 + 1500 * revs * (0.5f + 0.5f * work), 1.1f) * (0.35f + 0.95f * work) * (_voice.Sharp ? 1.2f : 0.85f);
            float thud = _block.Low(exhaust, 95, 1.3f) * 0.9f * big;
            float intake = _intake.Band(_pulse * 0.5f + Noise() * 0.5f * _throttle, 260 + 900 * revs, 2.2f) * 0.5f * _throttle * (0.4f + revs);
            float tick = _voice.Diesel ? _hiss.Band(Noise() * _pulse, 2300, 1.5f) * 0.6f : _hiss.Band(Noise() * (0.02f + _pulse * 0.05f), 3600, 1.2f) * (0.3f + revs) * 0.6f;

            float turbo = 0;
            if (_voice.Turbo)
            {
                _spool += (Math.Clamp(work * (0.25f + revs * 1.1f), 0, 1) - _spool) / (Rate * (work > 0.3f ? 0.45f : 0.7f));
                _whine += (2600 + 6800 * _spool) / Rate;
                if (_whine >= 1) _whine -= 1;
                turbo = MathF.Sin((float)_whine * 2 * MathF.PI) * _spool * _spool * 0.022f + Noise() * (_spool * 0.018f + _blow * 0.16f);
                _blow *= 0.99985f;
            }

            // the rollers: rumble and a hum that rises with speed
            float roll = Math.Clamp(_speed / 60, 0, 1.2f);
            _roll += _speed * 3.1 / Rate;
            if (_roll >= 1) _roll -= 1;
            float rollers = _rumble.Low(Noise(), 160 + 500 * roll, 0.8f) * roll * 0.30f + MathF.Sin((float)_roll * 2 * MathF.PI) * roll * 0.035f;

            float dry = MathF.Tanh((low + bark + thud + intake) * (0.85f + 0.75f * work)) * 0.80f * (0.42f + 0.40f * work + 0.25f * revs) + tick * 0.35f + turbo + rollers;

            // the walls
            float wet = 0;
            for (int e = 0; e < 3; e++)
            {
                var line = _echo[e];
                float back = line[_echoAt[e]];
                line[_echoAt[e]] = dry * 0.5f + back * 0.52f;
                if (++_echoAt[e] == line.Length) _echoAt[e] = 0;
                wet += back;
            }
            to[i] = Math.Clamp((dry + wet * 0.13f) * _volume, -1, 1);
        }
    }
}

/// <summary>Plays an <see cref="EngineSource"/> on the PC's speakers until disposed. In the app's own tests it writes a .wav instead: nothing is heard.</summary>
public sealed class EnginePlayer : IDisposable
{
    private const int Block = 1024, Blocks = 4;
    private readonly EngineSource _synth;
    private readonly Thread _thread;
    private readonly string? _name;
    private volatile bool _stop;

    /// <param name="name">In the app's own tests, the .wav is called after it (beside the engine's).</param>
    public EnginePlayer(EngineSource synth, string? name = null)
    {
        _synth = synth;
        _name = name;
        _thread = new Thread(Run) { IsBackground = true, Name = "Engine sound", Priority = ThreadPriority.AboveNormal };
        _thread.Start();
    }

    public void Dispose()
    {
        _synth.Volume = 0;
        _stop = true;
    }

    private void Run()
    {
        try
        {
#if DEBUG
            if (Environment.GetEnvironmentVariable("VCS_TEST") is { Length: > 0 } test) { Record(Path.ChangeExtension(test, _name == null ? ".wav" : $".{_name}.wav")); return; }
#endif
            Play();
        }
        catch (Exception ex) { App.Log($"engine sound: {ex}"); }
    }

#if DEBUG
    private void Record(string file)
    {
        using var w = new BinaryWriter(File.Create(file));
        var clock = System.Diagnostics.Stopwatch.StartNew();
        w.Write(new byte[44]);
        var block = new float[Block];
        long done = 0;
        while (!_stop)
        {
            if (done > clock.Elapsed.TotalSeconds * EngineSynth.Rate) { Thread.Sleep(5); continue; }
            _synth.Fill(block);
            foreach (float v in block) w.Write((short)(v * 32000));
            done += Block;
        }
        int bytes = (int)done * 2;
        w.Seek(0, SeekOrigin.Begin);
        w.Write("RIFF"u8); w.Write(36 + bytes); w.Write("WAVEfmt "u8); w.Write(16); w.Write((short)1); w.Write((short)1);
        w.Write(EngineSynth.Rate); w.Write(EngineSynth.Rate * 2); w.Write((short)2); w.Write((short)16); w.Write("data"u8); w.Write(bytes);
    }
#endif

    private void Play()
    {
        var format = new WaveFormat { Tag = 1, Channels = 1, Rate = EngineSynth.Rate, Bytes = EngineSynth.Rate * 2, Align = 2, Bits = 16 };
        int error = waveOutOpen(out var device, -1, ref format, 0, 0, 0);
        if (error != 0) { App.Log($"engine sound: no sound device (error {error})"); return; }
        int size = Marshal.SizeOf<WaveHeader>();
        var headers = new nint[Blocks];
        var data = new nint[Blocks];
        var block = new float[Block];
        var pcm = new short[Block];
        try
        {
            for (int i = 0; i < Blocks; i++)
            {
                data[i] = Marshal.AllocHGlobal(Block * 2);
                headers[i] = Marshal.AllocHGlobal(size);
                Marshal.StructureToPtr(new WaveHeader { Data = data[i], Length = Block * 2 }, headers[i], false);
                waveOutPrepareHeader(device, headers[i], size);
            }
            var queued = new bool[Blocks];
            int fade = 12;
            for (int i = 0; !_stop || fade > 0; i = (i + 1) % Blocks)
            {
                // the blocks go round: this one is the oldest
                while (queued[i] && (Marshal.PtrToStructure<WaveHeader>(headers[i]).Flags & 1) == 0) Thread.Sleep(3);
                if (_stop) fade--;
                _synth.Fill(block);
                for (int s = 0; s < Block; s++) pcm[s] = (short)(block[s] * 32000);
                Marshal.Copy(pcm, 0, data[i], Block);
                if (waveOutWrite(device, headers[i], size) != 0) break;
                queued[i] = true;
            }
        }
        finally
        {
            waveOutReset(device);
            for (int i = 0; i < Blocks; i++)
            {
                if (headers[i] != 0) { waveOutUnprepareHeader(device, headers[i], size); Marshal.FreeHGlobal(headers[i]); }
                if (data[i] != 0) Marshal.FreeHGlobal(data[i]);
            }
            waveOutClose(device);
        }
    }

    [StructLayout(LayoutKind.Sequential, Pack = 2)]
    private struct WaveFormat { public short Tag, Channels; public int Rate, Bytes; public short Align, Bits, Extra; }

    [StructLayout(LayoutKind.Sequential)]
    private struct WaveHeader { public nint Data; public int Length, Recorded; public nint User; public int Flags, Loops; public nint Next, Reserved; }

    [DllImport("winmm.dll")] private static extern int waveOutOpen(out nint device, int id, ref WaveFormat format, nint callback, nint instance, int flags);
    [DllImport("winmm.dll")] private static extern int waveOutPrepareHeader(nint device, nint header, int size);
    [DllImport("winmm.dll")] private static extern int waveOutUnprepareHeader(nint device, nint header, int size);
    [DllImport("winmm.dll")] private static extern int waveOutWrite(nint device, nint header, int size);
    [DllImport("winmm.dll")] private static extern int waveOutReset(nint device);
    [DllImport("winmm.dll")] private static extern int waveOutClose(nint device);
}
