using System.Text.Json;
using V = System.Numerics.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>A picture of the game's flame (<c>backfire-flame</c>): RGBA, 8 bits.</summary>
public sealed record FlamePicture(int Width, int Height, byte[] Rgba);

/// <summary>What the game draws a backfire with: its pictures (<c>side</c>: four tongues; <c>top</c>: four puffs; <c>linger</c>: 32 frames of a wisp), the ramps that colour them, and the recipe.</summary>
public sealed record FlamePictures(FlamePicture Side, FlamePicture Top, FlamePicture Linger, FlamePicture Ramp, FlamePicture White, FlameRecipe Recipe);

/// <summary>
/// The numbers of the game's effect <c>veh_exhaust_backfire</c>, as gta6ts-core <c>backfire-info</c> lists them: each a curve over a particle's life
/// (0 to 1) of four values.
/// </summary>
public sealed class FlameRecipe
{
    /// <summary>A value over a particle's life: the keys, with straight lines between them.</summary>
    public sealed class Curve(float[] times, float[][] values)
    {
        public float At(float t, int channel = 0)
        {
            if (t <= times[0]) return values[0][channel];
            for (int i = 1; i < times.Length; i++)
                if (t <= times[i])
                    return values[i - 1][channel] + (values[i][channel] - values[i - 1][channel]) * (t - times[i - 1]) / Math.Max(1e-6f, times[i] - times[i - 1]);
            return values[^1][channel];
        }

        /// <summary>For an emitter's range: a value between its first two, at random.</summary>
        public float Pick(Random random) => values[0][0] + (values[0][1] - values[0][0]) * (float)random.NextDouble();
    }

    /// <summary>One of the effect's particles: its curves by name, and those of what sends it out.</summary>
    public sealed class Layer(Dictionary<string, Curve> particle, Dictionary<string, Curve> emitter)
    {
        public readonly Curve Life = Of(emitter, "m_particleLifeKFP", 0.1f, 0.1f), Speed = Of(emitter, "m_speedScalarKFP", 0, 0), Scale = Of(emitter, "m_sizeScalarKFP", 100, 100),
            Rate = Of(emitter, "m_spawnRateOverTimeKFP", 1, 1), DragScale = Of(emitter, "m_dampeningScalarKFP", 100, 100);
        public readonly Curve SizeMin = particle.GetValueOrDefault("m_whdMinKFP") ?? Of(particle, "m_whdMaxKFP", 0, 0), SizeMax = Of(particle, "m_whdMaxKFP", 0, 0), Edges = Of(particle, "m_tblrScalarKFP", 1, 1, 1, 1),
            Colour = Of(particle, "e7851995", 1, 1, 1, 1), Emissive = Of(particle, "m_emissiveIntensityKFP", 1, 1), PushMin = Of(particle, "m_xyzMinKFP", 0, 0, 0), PushMax = Of(particle, "m_xyzMaxKFP", 0, 0, 0),
            Drag = Of(particle, "ptxu_Dampening:m_xyzMinKFP", 0, 0), Light = Of(particle, "m_rgbMinKFP", 0, 0, 0), LightPower = Of(particle, "m_intensityKFP", 0, 0), LightRange = Of(particle, "m_rangeKFP", 0, 0);

        private static Curve Of(Dictionary<string, Curve> curves, string name, params float[] otherwise) =>
            curves.GetValueOrDefault(name) ?? new Curve(new[] { 0f }, new[] { otherwise.Concat(new float[4]).Take(4).ToArray() });

        /// <summary>Its size in metres at a point of its life, for one that is <paramref name="big"/> (0 to 1) between the smallest and the largest.</summary>
        public float Size(float t, float big) => (SizeMin.At(t) + (SizeMax.At(t) - SizeMin.At(t)) * big) * Scale.At(0) / 100;
    }

    public required Layer Side { get; init; }
    public required Layer Blue { get; init; }
    public required Layer Top { get; init; }
    public required Layer Linger { get; init; }
    public required Layer Sparks { get; init; }
    /// <summary>The whole effect's size in percent, from and to (80 to 100).</summary>
    public required Curve Zoom { get; init; }

    public static FlameRecipe Read(string json)
    {
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        // a property without keys has its default; one that is there twice counts the first time
        static void Take(Dictionary<string, Curve> to, JsonElement props)
        {
            foreach (var p in props.EnumerateArray())
            {
                var keys = p.GetProperty("keys").EnumerateArray().Select(k => (T: k[0].GetSingle(), V: k[1].EnumerateArray().Select(v => v.GetSingle()).ToArray())).ToList();
                if (keys.Count == 0) continue;
                var name = (p.TryGetProperty("name", out var n) ? n.GetString() : null) ?? p.GetProperty("id").GetString()!;
                var curve = new Curve(keys.Select(k => k.T).ToArray(), keys.Select(k => k.V).ToArray());
                to.TryAdd(name, curve);
                // the class before the colon matters only for the drag, whose members are called as the push's are
                if (!name.StartsWith("ptxu_Dampening") && name.IndexOf(':') is > 0 and var at) to.TryAdd(name[(at + 1)..], curve);
            }
        }
        JsonElement Named(string list, string name) => root.GetProperty(list).EnumerateArray().First(e => e.GetProperty("name").GetString() == "veh_exhaust_backfire" + name);
        Layer Make(string particle, string emitter)
        {
            Dictionary<string, Curve> p = new(), e = new();
            foreach (var b in Named("particles", particle).GetProperty("behaviours").EnumerateArray()) Take(p, b.GetProperty("props"));
            Take(e, Named("emitters", emitter).GetProperty("props"));
            return new Layer(p, e);
        }
        var effect = new Dictionary<string, Curve>();
        Take(effect, Named("effects", "").GetProperty("props"));
        return new FlameRecipe
        {
            Side = Make("_side", "_side"), Blue = Make("_side_blue", "_side"), Top = Make("_top", "_top"), Linger = Make("_linger_flame", "_linger_flame"), Sparks = Make("_sparks_gpu", "_sparks_gpu"),
            Zoom = effect.GetValueOrDefault("m_zoomScalarKFP") ?? new Curve(new[] { 0f }, new[] { new float[] { 100, 100, 0, 0 } }),
        };
    }
}

/// <summary>
/// One backfire at one exhaust, from the game's recipe: an orange and a blue tongue that turn about the pipe's axis to face whoever looks, a puff, a wisp
/// or a few that drift up behind, sparks, and a light. A tenth of a second in all. In metres from the pipe's mouth, y up, blowing towards +z. Compared
/// with frames of the game's own at a tenth of its speed: a quad is half as large as its size says, and a flame fades by burning away from its edges.
/// </summary>
public sealed class BackfireFlame
{
    private sealed record Wisp(float Big, float Roll, float Turn, float Life, V Way, float Lift);
    public sealed record Spark(V Way, float Life, float Fall);

    private readonly FlamePictures _with;
    private readonly float _size, _life, _zoom, _bigSide, _bigTop, _roll;
    private readonly int _side, _blue, _top;
    private readonly bool _flipSide, _flipBlue;
    private readonly List<Wisp> _wisps = new();
    public readonly List<Spark> Sparks = new();

    /// <summary>Seconds since it began (less than 0: to come).</summary>
    public float Age;
    /// <summary>Where the light's brightness lies in the recipe's range, 0 to 1.</summary>
    private readonly float _power;

    public BackfireFlame(FlamePictures with, float size, float life, float delay, Random random)
    {
        (_with, _size, _life, Age) = (with, size, life, -delay);
        var r = with.Recipe;
        float next() => (float)random.NextDouble();
        float either() => next() * 2 - 1;
        _zoom = r.Zoom.Pick(random) / 100;
        (_bigSide, _bigTop, _roll, _power) = (next(), next(), either() * MathF.PI, next());
        (_side, _blue, _top) = (random.Next(4), random.Next(4), random.Next(4));
        (_flipSide, _flipBlue) = (random.Next(2) == 0, random.Next(2) == 0);
        // how wide they spread isn't read from the recipe: by eye, from the game's frames
        for (int n = (int)MathF.Round(r.Linger.Rate.Pick(random)); n > 0; n--)
            _wisps.Add(new Wisp(next(), either() * MathF.PI, either() * 2 * MathF.PI, r.Linger.Life.Pick(random) * life, new V(either() * 0.18f, either() * 0.18f, 1) * r.Linger.Speed.Pick(random), next()));
        // about a third of the recipe's sparks are seen in the frames
        for (int n = (int)MathF.Round(r.Sparks.Rate.Pick(random) / 3); n > 0; n--)
            Sparks.Add(new Spark(new V(either() * 0.22f, either() * 0.18f - 0.06f, 1) * r.Sparks.Speed.Pick(random), r.Sparks.Life.Pick(random), 5 + 4.8f * next()));
    }

    private float Life => _with.Recipe.Side.Life.At(0) * _life;
    public bool Over => Age > Math.Max(Life, _wisps.Count == 0 ? 0 : _wisps.Max(w => w.Life));

    /// <summary>How far something thrown at a speed of 1 has come after <paramref name="t"/> seconds of this drag.</summary>
    private static float Gone(float drag, float t) => drag < 0.01f ? t : (1 - MathF.Exp(-drag * t)) / drag;

    /// <summary>The light it throws now: how bright (0 to 1), and how far in metres.</summary>
    public (float Power, float Range) Light()
    {
        var top = _with.Recipe.Top;
        float t = Age / Life;
        if (t is < 0 or > 1) return (0, 0);
        return (top.LightPower.At(t, 0) + (top.LightPower.At(t, 1) - top.LightPower.At(t, 0)) * _power, (top.LightRange.At(t, 0) + top.LightRange.At(t, 1)) / 2);
    }

    /// <summary>The picture's middle, in metres from the pipe's mouth, and half its width (along the flame) and height.</summary>
    public (float Middle, float Half, float High) Frame => (0.17f + 0.25f * _size, 0.30f + 0.38f * _size, 0.17f + 0.30f * _size);

    /// <summary>How hot the masks go into the ramp, how bright its fire, its blue and the glow are drawn, and how far it burns away as it fades: set beside the game's frames until sizes and colours agreed.</summary>
    private const float Heat = 0.62f, Bright = 1.7f, BlueBright = 0.28f, Glow = 0.30f, Burn = 0.75f;

    /// <summary>
    /// Paints it as seen along <paramref name="towards"/> (from the flame to the eye), on a plane facing the eye through the picture's middle: <paramref name="along"/>
    /// is where +z goes on it. Colours from 0 to 1 with how much of what is behind they cover, for a picture <paramref name="w"/> by <paramref name="h"/>.
    /// </summary>
    /// <param name="sky">Which way is up: the wisps rise.</param>
    /// <param name="tint">The colour picked in place of the game's orange, its strongest channel 1. In the game such a flame is nearly white, and its glow has the colour.</param>
    /// <param name="floor">How high the floor is: the flame thins out as it comes to it.</param>
    public SharpDX.Color4[] Paint(int w, int h, V towards, V along, V sky, float[]? tint, float floor)
    {
        var rec = _with.Recipe;
        var ramp = Ramp(tint == null ? _with.Ramp : _with.White);
        // the game's picture turns the ramp's yellow to orange and gives its red some blue: as its frames have them
        if (tint == null)
            for (int i = 0; i < ramp.Length; i++)
            {
                float green = Math.Max(ramp[i].Y * (0.42f + 0.58f * ramp[i].Z), 0.07f * ramp[i].X);
                ramp[i] = new V(ramp[i].X, green, Math.Max(ramp[i].Z, 0.01f * ramp[i].X + 0.28f * green));
            }
        // a tinted one has its colour where it is thin, and burns white where it is thick
        V? own = tint == null ? null : new V(Linear(tint[0]), Linear(tint[1]), Linear(tint[2]));
        if (own is { } thin) for (int i = 0; i < ramp.Length; i++) ramp[i] = V.Lerp(thin, V.One, 0.85f * MathF.Sqrt(ramp[i].X)) * ramp[i].X;
        var up = V.Cross(towards, along);
        var (middle, half, high) = Frame;
        var light = new V[w * h];
        // where a place lies on the picture, in metres from its middle
        (float X, float Y) Place(V p) { p.Z -= middle; return (V.Dot(p, along), V.Dot(p, up)); }
        float px = 2 * half / w, py = 2 * high / h, foreshortened = Math.Abs(V.Dot(V.UnitZ, along));

        // adds a mask's cell (u0, v0, uw, vh): its middle on the picture and its two half axes, u across and v from its top, in metres
        void Quad(FlamePicture mask, float u0, float v0, float uw, float vh, float cx, float cy, float ux, float uy, float vx, float vy, float alpha, V colour, float strength, float heat = Heat, float burn = Burn)
        {
            float det = ux * vy - uy * vx;
            if (Math.Abs(det) < 1e-9f || alpha <= 0) return;
            float rx = Math.Abs(ux) + Math.Abs(vx), ry = Math.Abs(uy) + Math.Abs(vy);
            int x0 = Math.Max(0, (int)((cx - rx + half) / px)), x1 = Math.Min(w - 1, (int)((cx + rx + half) / px)), y0 = Math.Max(0, (int)((high - cy - ry) / py)), y1 = Math.Min(h - 1, (int)((high - cy + ry) / py));
            for (int y = y0; y <= y1; y++)
                for (int x = x0; x <= x1; x++)
                {
                    float dx = -half + (x + 0.5f) * px - cx, dy = high - (y + 0.5f) * py - cy;
                    float u = (dx * vy - dy * vx) / det, v = (dy * ux - dx * uy) / det;
                    if (u is <= -1 or >= 1 || v is <= -1 or >= 1) continue;
                    // it burns away from the thin edges in; the blue one less, so it is seen around the orange as they die
                    float m = Sample(mask, u0 + uw * (u + 1) / 2, v0 + vh * (v + 1) / 2, u0, v0, uw, vh) - (1 - alpha) * burn;
                    if (m <= 0) continue;
                    light[y * w + x] += ramp[Math.Min(255, (int)(m * 255 * heat))] * colour * strength;
                }
        }
        V Colour(FlameRecipe.Curve c, float t, float white = 1)
        {
            var v = new V(c.At(t, 0), c.At(t, 1), c.At(t, 2));
            return own is { } o ? V.Lerp(o, V.One, white) * Linear(Math.Max(v.X, Math.Max(v.Y, v.Z))) : new V(Linear(v.X), Linear(v.Y), Linear(v.Z));
        }

        float age = Age / Life;
        if (age is >= 0 and <= 1)
        {
            void Tongue(FlameRecipe.Layer layer, int cell, bool flip, float big, float strength, float heat, float burn, float white)
            {
                // it grows from the pipe, and is as long as it is seen to be from here
                float s = layer.Size(age, big) * _zoom * _size / 2, wide = s * layer.Edges.At(age, 2), reach = s * layer.Edges.At(age, 0) * Math.Max(0.06f, foreshortened) / 2;
                var (ox, oy) = Place(V.Zero);
                Quad(_with.Side, cell / 4f, 0, 0.25f, 1, ox + reach, oy, 0, flip ? -wide : wide, -reach, 0, layer.Colour.At(age, 3), Colour(layer.Colour, age, white), strength, heat, burn);
            }
            var top = rec.Top;
            float ts = top.Size(age, _bigTop) * _zoom * _size / 2, c = MathF.Cos(_roll), sn = MathF.Sin(_roll);
            var (tx, ty) = Place(new V(0, 0, top.Speed.At(0) * Gone(top.Drag.At(0) * top.DragScale.At(0) / 100, Age)));
            Quad(_with.Top, _top % 2 / 2f, _top / 2 / 2f, 0.5f, 0.5f, tx, ty, c * ts, sn * ts, sn * ts, -c * ts, top.Colour.At(age, 3), Colour(top.Colour, age), Bright);
            Tongue(rec.Side, _side, _flipSide, _bigSide, Bright, Heat, Burn, 1);
            Tongue(rec.Blue, _blue, _flipBlue, 0, BlueBright * rec.Blue.Emissive.At(age) * MathF.Sqrt(rec.Blue.Colour.At(age, 3)), 1, 0.3f, 0.25f);
        }
        foreach (var o in _wisps)
        {
            float t = Age / o.Life;
            if (t is < 0 or > 1) continue;
            var l = rec.Linger;
            float s = l.Size(t, o.Big) * _zoom * _size / 2, roll = o.Roll + o.Turn * Age, c = MathF.Cos(roll), sn = MathF.Sin(roll);
            var (x, y) = Place(o.Way * Gone(l.Drag.At(0), Age) + sky * ((l.PushMin.At(t, 2) + (l.PushMax.At(t, 2) - l.PushMin.At(t, 2)) * o.Lift) * Age * Age / 2));
            int frame = Math.Min(31, (int)(t * 32));
            Quad(_with.Linger, frame % 8 / 8f, frame / 8 / 4f, 1 / 8f, 1 / 4f, x, y, c * s, sn * s, sn * s, -c * s, l.Colour.At(t, 3), Colour(l.Colour, t), Bright);
        }
        // how high the picture's rows and columns lie, from the pipe's mouth
        float Height(int x, int y) => sky.Z * middle + V.Dot(along, sky) * (-half + (x + 0.5f) * px) + V.Dot(up, sky) * (high - (y + 0.5f) * py);
        return Develop(light, w, h, px, own, (x, y) => Math.Clamp((Height(x, y) - floor) / (0.08f + 0.08f * _size), 0, 1));
    }

    private static float Linear(float v) => MathF.Pow(Math.Clamp(v, 0, 1), 2.2f);

    private static V[] Ramp(FlamePicture picture)
    {
        var ramp = new V[256];
        for (int i = 0; i < 256; i++)
        {
            int at = (Math.Min(1, picture.Height - 1) * picture.Width + i * picture.Width / 256) * 4;
            ramp[i] = new V(Linear(picture.Rgba[at] / 255f), Linear(picture.Rgba[at + 1] / 255f), Linear(picture.Rgba[at + 2] / 255f));
        }
        return ramp;
    }

    /// <summary>The mask (its red channel) between its pixels, kept inside its own cell of the picture.</summary>
    private static float Sample(FlamePicture p, float u, float v, float u0, float v0, float uw, float vh)
    {
        float x = Math.Clamp(u * p.Width - 0.5f, u0 * p.Width, (u0 + uw) * p.Width - 1.001f), y = Math.Clamp(v * p.Height - 0.5f, v0 * p.Height, (v0 + vh) * p.Height - 1.001f);
        int x0 = (int)x, y0 = (int)y, x1 = Math.Min(x0 + 1, p.Width - 1), y1 = Math.Min(y0 + 1, p.Height - 1);
        float fx = x - x0, fy = y - y0;
        float At(int a, int b) => p.Rgba[(b * p.Width + a) * 4];
        return ((At(x0, y0) * (1 - fx) + At(x1, y0) * fx) * (1 - fy) + (At(x0, y1) * (1 - fx) + At(x1, y1) * fx) * fy) / 255f;
    }

    /// <summary>The light as a camera has it: a glow around what is bright, and the brightest places run to white.</summary>
    private static SharpDX.Color4[] Develop(V[] light, int w, int h, float px, V? own, Func<int, int, float> left)
    {
        // the glow: the picture an eighth as large, softened three times
        const int k = 8;
        int gw = w / k, gh = h / k, r = Math.Max(1, (int)MathF.Round(0.03f / (px * k)));
        var glow = new V[gw * gh];
        for (int y = 0; y < gh * k; y++)
            for (int x = 0; x < gw * k; x++) glow[y / k * gw + x / k] += light[y * w + x] / (k * k);
        for (int n = 0; n < 3; n++)
        {
            glow = Soften(glow, gw, gh, r, 1);
            glow = Soften(glow, gh, gw, r, gw);
        }
        // a tinted flame glows in its colour, and more
        if (own is { } o)
            for (int i = 0; i < glow.Length; i++) glow[i] = o * Math.Max(glow[i].X, Math.Max(glow[i].Y, glow[i].Z)) * 2.5f;
        var to = new SharpDX.Color4[w * h];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                float gx = Math.Clamp((x + 0.5f) / k - 0.5f, 0, gw - 1.001f), gy = Math.Clamp((y + 0.5f) / k - 0.5f, 0, gh - 1.001f), fx = gx - (int)gx, fy = gy - (int)gy;
                int at = (int)gy * gw + (int)gx;
                var g = V.Lerp(V.Lerp(glow[at], glow[at + 1], fx), V.Lerp(glow[at + gw], glow[at + gw + 1], fx), fy);
                // nothing at the picture's rim, so it has no edge
                float rim = Math.Min(1, 6 * Math.Min(Math.Min(x + 0.5f, w - x - 0.5f) / w, Math.Min(y + 0.5f, h - y - 0.5f) / h));
                float low = left(x, y);
                rim *= low * low;
                var c = (light[y * w + x] + g * Glow) * rim;
                float Out(float v) => MathF.Pow(1 - MathF.Exp(-v), 1 / 2.2f);
                float red = Out(c.X), green = Out(c.Y), blue = Out(c.Z), most = Math.Max(red, Math.Max(green, blue));
                to[y * w + x] = most < 0.004f ? default : new SharpDX.Color4(red / most, green / most, blue / most, most);
            }
        return to;
    }

    /// <summary>Each of <paramref name="lines"/> lines of <paramref name="n"/> pixels softened over <paramref name="r"/> either side; they are columns when <paramref name="step"/> isn't 1.</summary>
    private static V[] Soften(V[] from, int n, int lines, int r, int step)
    {
        var to = new V[from.Length];
        int next = step == 1 ? n : 1;
        for (int l = 0; l < lines; l++)
            for (int i = 0; i < n; i++)
            {
                var sum = V.Zero;
                for (int j = Math.Max(0, i - r); j <= Math.Min(n - 1, i + r); j++) sum += from[l * next + j * step];
                to[l * next + i * step] = sum / (2 * r + 1);
            }
        return to;
    }
}
