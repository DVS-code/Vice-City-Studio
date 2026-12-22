using System.Buffers.Binary;
using System.Numerics;
using System.Threading.Tasks;

namespace GTA6TechStudio.Services;

/// <summary>A picture the game shines through a lamp: the pattern of its beam (red, green and blue, 0 to 1).</summary>
public sealed record BeamPicture(int Size, Vector3[] Pixels)
{
    /// <summary>The colour at <paramref name="u"/>, <paramref name="v"/> (0 to 1 from the upper left), between its pixels.</summary>
    public Vector3 At(float u, float v)
    {
        float x = u * Size - 0.5f, y = v * Size - 0.5f;
        if (!(x > -0.5f && y > -0.5f && x < Size - 0.5f && y < Size - 0.5f)) return Vector3.Zero;
        int x0 = Math.Max((int)MathF.Floor(x), 0), y0 = Math.Max((int)MathF.Floor(y), 0), x1 = Math.Min(x0 + 1, Size - 1), y1 = Math.Min(y0 + 1, Size - 1);
        float fx = Math.Clamp(x - x0, 0, 1), fy = Math.Clamp(y - y0, 0, 1);
        return Vector3.Lerp(Vector3.Lerp(Pixels[y0 * Size + x0], Pixels[y0 * Size + x1], fx), Vector3.Lerp(Pixels[y1 * Size + x0], Pixels[y1 * Size + x1], fx), fy);
    }
}

/// <summary>A lamp that is on: where it is, which way it shines and how it stands (unit vectors), and its light. <paramref name="Outer"/>: the angle its beam ends at, as the game keeps it.</summary>
public sealed record NightLamp(Vector3 At, Vector3 Way, Vector3 Right, Vector3 Up, Vector3 Colour, float Power, float Reach, float Outer, BeamPicture? Picture);

/// <summary>
/// What a car's lamps light at night, reckoned as the game does it: a lamp shines its picture, in its colour and power, within a cone, fading with the square
/// of the distance until its reach. Fitted to the game (2026-12-22, the low beams of a futo and a comet7 on a car park, looked down on; KNOWLEDGE.md "The
/// lamps' light"): it explains 0.88 and 0.79 of what their lamps add to the picture. The brightness is the least sure: these beams graze the road, the
/// two cars ask for 52 and 17, and what lies between is taken.
/// </summary>
public static class NightLights
{
    /// <summary>What a power of 1 at a metre adds to the picture on the game's tarmac, as the game showed that night (1: white).</summary>
    private const float OnTarmac = 30f / 11000;
    /// <summary>The view is this much lighter than the game was among street lamps: eyes, and the game's camera, get used to a dark road.</summary>
    public const float Exposure = 6;
    /// <summary>What a power of 1 at a metre does to a car's paint in the view: more than to the tarmac, which is dark.</summary>
    public const float OnPaint = OnTarmac * Exposure / 0.09f;
    /// <summary>What the game's tarmac leaves of a light's colour.</summary>
    private static readonly Vector3 Tarmac = new(1, 1, 0.96f);
    /// <summary>A beam begins to end at this share of the outer angle the game keeps, and has ended at that; its picture reaches this many times as far out as the angle.</summary>
    private const float EdgeFrom = 0.48f, EdgeTo = 0.68f, PictureTo = 1.2f;

    /// <summary>The ground's picture: metres either side, ahead (the car's front is at -z) and behind, and its pixels to a metre.</summary>
    public const float Side = 16, Ahead = 36, Behind = 16, PerMetre = 24;
    public static int Width => (int)(2 * Side * PerMetre);
    public static int Height => (int)((Ahead + Behind) * PerMetre);

    private static readonly Dictionary<string, BeamPicture?> Pictures = new();

    /// <summary>The game's beam pictures by their names (16 hex digits), read once into the work folder.</summary>
    public static async Task<IReadOnlyDictionary<string, BeamPicture?>> PicturesAsync(IEnumerable<string> names)
    {
        var want = names.Distinct().Where(n => !Pictures.ContainsKey(n)).ToList();
        if (want.Count == 0) return Pictures;
        var folder = Path.Combine(App.Settings.WorkFolder, "vehicles", "beams");
        string FileOf(string n) => Path.Combine(folder, n + ".beam");
        var missing = want.Where(n => !File.Exists(FileOf(n))).ToList();
        if (missing.Count > 0)
            ToolRunner.ParseJson(await ToolRunner.RunAsync(Vehicles.Core, new[] { "light-pictures", "--game", App.Settings.GameFolder, "--pictures", string.Join(",", missing), "--out", folder }), "Reading the beams' pictures");
        foreach (var n in want) Pictures[n] = File.Exists(FileOf(n)) ? await Task.Run(() => Read(File.ReadAllBytes(FileOf(n)))) : null;
        return Pictures;
    }

    private static BeamPicture? Read(byte[] d)
    {
        if (d.Length < 8) return null;
        int w = BinaryPrimitives.ReadInt32LittleEndian(d), h = BinaryPrimitives.ReadInt32LittleEndian(d.AsSpan(4));
        if (w <= 0 || w != h || d.Length < 8 + w * h * 12) return null;
        var pixels = new Vector3[w * h];
        System.Runtime.InteropServices.MemoryMarshal.Cast<byte, Vector3>(d.AsSpan(8, w * h * 12)).CopyTo(pixels);
        return new BeamPicture(w, Soft(pixels, w, Math.Max(1, w / 128)));
    }

    /// <summary>A picture made a little softer (twice an average along rows and columns): the faint foot of a beam is kept in steps, which showed as a torn edge.</summary>
    private static Vector3[] Soft(Vector3[] from, int w, int by)
    {
        for (int pass = 0; pass < 4; pass++)
        {
            var (to, source, along) = (new Vector3[from.Length], from, pass % 2 == 0);
            Parallel.For(0, w, line =>
            {
                var sum = Vector3.Zero;
                int At(int i) => along ? line * w + Math.Clamp(i, 0, w - 1) : Math.Clamp(i, 0, w - 1) * w + line;
                for (int i = -by; i <= by; i++) sum += source[At(i)];
                for (int i = 0; i < w; i++)
                {
                    to[At(i)] = sum / (2 * by + 1);
                    sum += source[At(i + by + 1)] - source[At(i - by)];
                }
            });
            from = to;
        }
        return from;
    }

    /// <summary>The light a lamp throws on a spot that faces <paramref name="normal"/>, for a power of 1 at a metre being 1.</summary>
    public static Vector3 On(NightLamp lamp, Vector3 spot, Vector3 normal)
    {
        var d = spot - lamp.At;
        float far2 = d.LengthSquared();
        if (far2 >= lamp.Reach * lamp.Reach) return Vector3.Zero;
        float ahead = Vector3.Dot(d, lamp.Way);
        if (ahead <= 1e-4f) return Vector3.Zero;
        float far = MathF.Sqrt(far2), facing = -Vector3.Dot(d, normal) / far;
        if (facing <= 0) return Vector3.Zero;
        float to = MathF.Cos(lamp.Outer * EdgeTo * MathF.PI / 180), from = MathF.Cos(lamp.Outer * EdgeFrom * MathF.PI / 180);
        float cone = Math.Clamp((ahead / far - to) / (from - to), 0, 1);
        if (cone <= 0) return Vector3.Zero;
        Vector3 shape = new(cone * cone * (3 - 2 * cone));
        if (lamp.Picture is { } picture)
        {
            float across = 0.5f / (ahead * MathF.Tan(MathF.Min(lamp.Outer * PictureTo, 80) * MathF.PI / 180));
            shape *= picture.At(0.5f + Vector3.Dot(d, lamp.Right) * across, 0.5f - Vector3.Dot(d, lamp.Up) * across);
        }
        float fade = 1 - far2 / (lamp.Reach * lamp.Reach);
        return shape * lamp.Colour * (lamp.Power * fade * fade * facing / (far2 + 0.0025f));
    }

    /// <summary>A light as the screen shows it: bright ones run into white instead of being cut off.</summary>
    public static byte Screen(float v) => (byte)Math.Clamp(255 * MathF.Pow(1 - MathF.Exp(-MathF.Max(v, 0)), 1 / 2.2f) + 0.5f, 0, 255);

    /// <summary>The ground at the height <paramref name="y"/> in the lamps' light: BGRA, the front of the car up.</summary>
    public static byte[] Ground(IReadOnlyList<NightLamp> lamps, float y)
    {
        int w = Width, h = Height;
        var pixels = new byte[w * h * 4];
        Parallel.For(0, h, row =>
        {
            float z = -Ahead + (row + 0.5f) / PerMetre;
            for (int col = 0; col < w; col++)
            {
                var spot = new Vector3(-Side + (col + 0.5f) / PerMetre, y, z);
                var light = Vector3.Zero;
                foreach (var lamp in lamps) light += On(lamp, spot, Vector3.UnitY);
                // tarmac: coarse stones and older patches
                float grain = 0.78f + 0.30f * Noise(col, row) + 0.16f * (Smooth(spot.X * 1.7f, spot.Z * 1.7f) - 0.5f) + 0.22f * (Smooth(spot.X * 0.35f + 40, spot.Z * 0.35f) - 0.5f);
                // the ground ends in the dark, not at an edge
                float edge = Math.Clamp(MathF.Min(MathF.Min(Side - MathF.Abs(spot.X), Behind - spot.Z), Ahead + spot.Z) / 9f, 0, 1);
                var all = (light * OnTarmac * Exposure * Tarmac + new Vector3(0.0052f, 0.0056f, 0.0068f)) * grain;
                int at = (row * w + col) * 4;
                (pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]) = (Screen(all.Z), Screen(all.Y), Screen(all.X), (byte)(255 * edge * edge * (3 - 2 * edge)));
            }
        });
        return pixels;
    }

    private static float Noise(int x, int y)
    {
        uint h = (uint)(x * 374761393 + y * 668265263);
        h = (h ^ (h >> 13)) * 1274126177;
        return ((h ^ (h >> 16)) & 0xFFFF) / 65535f;
    }

    private static float Smooth(float x, float y)
    {
        int x0 = (int)MathF.Floor(x), y0 = (int)MathF.Floor(y);
        float fx = x - x0, fy = y - y0;
        (fx, fy) = (fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy));
        return float.Lerp(float.Lerp(Noise(x0, y0), Noise(x0 + 1, y0), fx), float.Lerp(Noise(x0, y0 + 1), Noise(x0 + 1, y0 + 1), fx), fy);
    }

    /// <summary>How brightly the lamp itself shines to the eye: a tail light red, a headlight white in the middle.</summary>
    public static Vector3 Face(Vector3 colour, float power)
    {
        var x = colour * (1.3f + 1.3f * MathF.Log10(1 + MathF.Max(power, 0)));
        // what is too bright for its colour goes to white
        float over = MathF.Max(0, x.X + x.Y + x.Z - 5) * 0.12f;
        return new Vector3(1 - MathF.Exp(-x.X - over), 1 - MathF.Exp(-x.Y - over), 1 - MathF.Exp(-x.Z - over));
    }

    /// <summary>The glow round a lamp that is on, in metres across.</summary>
    public static float Halo(float power) => 0.14f + 0.075f * MathF.Log10(1 + MathF.Max(power, 0));
}
