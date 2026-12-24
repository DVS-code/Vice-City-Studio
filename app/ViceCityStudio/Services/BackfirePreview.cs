using System.Buffers.Binary;
using System.Collections.Concurrent;

namespace GTA6TechStudio.Services;

/// <summary>A pop as the game plays it: its sound, at the engine sound's rate.</summary>
public sealed record PopSound(string Id, bool Bang, float[] Samples);

/// <summary>
/// The backfire on the dyno of the Car Tuning Shop: the pops as the game will play them, made as a mod makes them (gta6ts-core
/// <c>backfire-try</c>: as loud, and fitted to the game's room), and which pops a car has in the game: bangs, crackles or none.
/// </summary>
public static class BackfirePreview
{
    private static readonly Dictionary<string, List<PopSound>> Sets = new();
    private static readonly Dictionary<string, string> Kinds = new();

    /// <summary>The 24 pops with Forza's backfire bank <paramref name="bank"/> in them, or the game's own (null).</summary>
    public static async Task<List<PopSound>> PopsAsync(string? bank)
    {
        if (Sets.TryGetValue(bank ?? "", out var have)) return have;
        return (await RunAsync(bank, null, null)).Pops;
    }

    /// <summary>The game's pictures of the flame and its recipe (gta6ts-core <c>backfire-flame</c>), read once into the work folder.</summary>
    public static async Task<FlamePictures> FlamePicturesAsync()
    {
        var folder = Path.Combine(App.Settings.WorkFolder, "backfire", "flame");
        string[] names = { "side.rgba", "top.rgba", "linger.rgba", "ramp.rgba", "white.rgba", "recipe.json" };
        if (!names.All(n => File.Exists(Path.Combine(folder, n))))
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "backfire-flame", "--game", App.Settings.GameFolder, "--out", folder }), "Reading the flame's pictures");
        return await Task.Run(() =>
        {
            FlamePicture Read(string name)
            {
                var d = File.ReadAllBytes(Path.Combine(folder, name + ".rgba"));
                int w = BinaryPrimitives.ReadInt32LittleEndian(d), h = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(4));
                if (w <= 0 || h <= 0 || d.Length < 8 + w * h * 4) throw new IOException($"{name}.rgba is cut short");
                return new FlamePicture(w, h, d[8..(8 + w * h * 4)]);
            }
            return new FlamePictures(Read("side"), Read("top"), Read("linger"), Read("ramp"), Read("white"), FlameRecipe.Read(File.ReadAllText(Path.Combine(folder, "recipe.json"))));
        });
    }

    /// <summary>Which pops a vehicle has in the game: <c>bangs</c>, <c>crackles</c> or <c>none</c>. The mod in <paramref name="folder"/> may have given it another car's engine.</summary>
    public static async Task<string> KindAsync(string vehicle, string? folder)
    {
        var sounds = folder == null ? null : Path.Combine(folder, "sounds.json");
        var key = $"{vehicle}|{folder}|{(sounds != null && File.Exists(sounds) ? File.GetLastWriteTimeUtc(sounds).Ticks : 0)}";
        if (Kinds.TryGetValue(key, out var kind)) return kind;
        return Kinds[key] = (await RunAsync(null, vehicle, folder)).Kind ?? "none";
    }

    private static async Task<(List<PopSound> Pops, string? Kind)> RunAsync(string? bank, string? vehicle, string? folder)
    {
        var output = Path.Combine(App.Settings.WorkFolder, "backfire", "try", Guid.NewGuid().ToString("N"));
        var args = new List<string> { "backfire-try", "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder, "--kind", "both", "--out", output };
        if (bank != null)
        {
            var files = await Backfire.SoundsAsync(bank);
            if (files.Count == 0) throw new ToolException($"Forza's {bank} backfire has no sounds.");
            args.AddRange(new[] { "--from", Path.GetDirectoryName(files[0])! });
        }
        if (vehicle != null) args.AddRange(new[] { "--car", vehicle });
        if (vehicle != null && folder != null) args.AddRange(new[] { "--mod", folder });
        try
        {
            var node = ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, args), "Making the backfire's pops");
            var pops = await Task.Run(() => node["pops"]!.AsArray().Select(p => Read(p!["id"]!.GetValue<string>(), p["kind"]!.GetValue<string>() == "bang", p["file"]!.GetValue<string>())).ToList());
            Sets[bank ?? ""] = pops;
            return (pops, node["car"]?.GetValue<string>());
        }
        finally
        {
            try { if (Directory.Exists(output)) Directory.Delete(output, true); }
            catch (IOException ex) { App.Log($"backfire try: {ex.Message}"); }
        }
    }

    /// <summary>A WAV file of 16-bit or float samples, as one channel at <see cref="EngineSynth.Rate"/>, with its loudness along the way.</summary>
    private static PopSound Read(string id, bool bang, string file)
    {
        var d = File.ReadAllBytes(file);
        int rate = 0, channels = 1, bits = 16, format = 1;
        ReadOnlySpan<byte> data = default;
        for (int o = 12; o + 8 <= d.Length;)
        {
            int size = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(o + 4)), at = o + 8;
            if (size < 0 || at + size > d.Length) break;
            var name = d.AsSpan(o, 4);
            if (name.SequenceEqual("fmt "u8))
            {
                format = BinaryPrimitives.ReadInt16LittleEndian(d.AsSpan(at));
                channels = Math.Max(1, (int)BinaryPrimitives.ReadInt16LittleEndian(d.AsSpan(at + 2)));
                rate = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(at + 4));
                bits = BinaryPrimitives.ReadInt16LittleEndian(d.AsSpan(at + 14));
            }
            else if (name.SequenceEqual("data"u8)) data = d.AsSpan(at, size);
            o = at + size + size % 2;
        }
        if (rate <= 0) throw new ToolException($"{Path.GetFileName(file)} isn't a sound file.");
        bool floats = format == 3 && bits == 32;
        int step = floats ? 4 : 2, frames = data.Length / step / channels;
        var mono = new float[frames];
        for (int f = 0; f < frames; f++)
        {
            float sum = 0;
            for (int c = 0; c < channels; c++)
            {
                var s = data[((f * channels + c) * step)..];
                sum += floats ? BinaryPrimitives.ReadSingleLittleEndian(s) : BinaryPrimitives.ReadInt16LittleEndian(s) / 32768f;
            }
            mono[f] = sum / channels;
        }
        // to the engine sound's rate
        int n = (int)((long)frames * EngineSynth.Rate / rate);
        var x = new float[n];
        for (int i = 0; i < n; i++)
        {
            double place = (double)i * rate / EngineSynth.Rate;
            int k = (int)place;
            float t = (float)(place - k);
            x[i] = k + 1 < frames ? mono[k] * (1 - t) + mono[k + 1] * t : k < frames ? mono[k] : 0;
        }
        return new PopSound(id, bang, x);
    }
}

/// <summary>
/// The backfire's pops, played as they come (<see cref="Pop"/>), as loud beside the engine's recordings as the game has them: recordings of the
/// game (2026-12-23) have them 4 dB quieter against the engine than the files are, 2 dB up or down by chance, and pitched down by about two
/// semitones, each otherwise.
/// </summary>
public sealed class PopSource : EngineSource
{
    private readonly ConcurrentQueue<float[]> _new = new();
    private readonly List<(float[] X, int At)> _playing = new();
    private readonly Random _random = new(11);

    /// <param name="louder">how much louder than the game's the mod has them, in decibels</param>
    public void Pop(float[] samples, double louder = 0)
    {
        double by = Math.Pow(10, (louder - 4 + 4 * _random.NextDouble() - 2) / 20);
        double pace = Math.Pow(2, (-2 + 2.5 * (_random.NextDouble() + _random.NextDouble() - 1)) / 12);
        var x = new float[(int)(samples.Length / pace)];
        for (int i = 0; i < x.Length; i++) x[i] = (float)(RecordedEngine.At(samples, i * pace) * by);
        _new.Enqueue(x);
    }

    /// <summary>Whether a pop is still playing or waiting to.</summary>
    public bool Busy => !_new.IsEmpty || _playing.Count > 0;

    public override void Fill(Span<float> to)
    {
        while (_new.TryDequeue(out var x)) _playing.Add((x, 0));
        to.Clear();
        for (int k = _playing.Count - 1; k >= 0; k--)
        {
            var (x, at) = _playing[k];
            int n = Math.Min(to.Length, x.Length - at);
            for (int i = 0; i < n; i++) to[i] += x[at + i];
            at += n;
            if (at >= x.Length) _playing.RemoveAt(k); else _playing[k] = (x, at);
        }
        float v = Volume;
        for (int i = 0; i < to.Length; i++) to[i] = Math.Clamp(to[i] * v, -1, 1);
    }
}
