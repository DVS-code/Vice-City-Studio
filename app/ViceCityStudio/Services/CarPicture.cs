using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>Paints a car from the front and one from behind at night, with their lamps as they are set: a guide to what the settings do.</summary>
public static class CarPicture
{
    // the picture is 16 wide and 9 high; the cars stand 7.5 m away
    private const float Horizon = 2.9f, Eye = 1.9f, Away = 7.5f, Focal = 12, Scale = Focal / Away, Ground = Horizon + Eye * Scale;
    private const float FrontX = 4.5f, RearX = 11.5f;

    /// <summary>A lamp of one of the cars: its glass in metres from the car's middle and the ground, and what it throws.</summary>
    private readonly record struct Lamp(string Kind, bool Rear, float U, float V, float Ru, float Rv, float Shine, float Beam = 0, float Pool = 0, float PoolSize = 1);

    private static readonly Lamp[] Lamps =
    {
        new("headlight", false, 0.68f, 0.67f, 0.16f, 0.065f, 9, 1), new("headlight", true, 0.68f, 0.67f, 0, 0, 0, 1),
        new("drl", false, 0.68f, 0.575f, 0.17f, 0.014f, 3),
        new("fog", false, 0.70f, 0.37f, 0.055f, 0.05f, 5, 0.35f), new("fog", true, 0.70f, 0.37f, 0, 0, 0, 0.35f),
        new("extra", false, 0.14f, 1.49f, 0.09f, 0.035f, 7, 0.5f), new("extra", false, 0.38f, 1.49f, 0.09f, 0.035f, 7, 0.5f), new("extra", true, 0.26f, 1.49f, 0, 0, 0, 0.8f),
        new("indicator", false, 0.865f, 0.60f, 0.03f, 0.05f, 4, 0, 0.35f, 1.1f), new("indicator", true, 0.80f, 0.60f, 0.075f, 0.022f, 4, 0, 0.35f, 1.1f),
        new("tail", true, 0.72f, 0.73f, 0.15f, 0.055f, 2.2f, 0, 0.12f, 1.3f),
        new("brake", true, 0.46f, 0.73f, 0.08f, 0.05f, 5, 0, 0.6f, 1.6f), new("brake", true, 0.0f, 1.36f, 0.16f, 0.014f, 5),
        new("reverse", true, 0.50f, 0.60f, 0.06f, 0.03f, 5, 0, 0.8f, 2.0f),
        new("marker", false, 0.90f, 0.46f, 0.015f, 0.03f, 4), new("marker", true, 0.90f, 0.46f, 0.015f, 0.03f, 4),
        new("neon", false, 0.5f, 0.13f, 0, 0, 0, 0, 2.2f, 0.95f), new("neon", true, 0.5f, 0.13f, 0, 0, 0, 0, 2.2f, 0.95f),
        new("wheel", false, 0.77f, 0.20f, 0.10f, 0.13f, 0.7f, 0, 0.6f, 0.5f), new("wheel", true, 0.77f, 0.20f, 0.10f, 0.13f, 0.7f, 0, 0.6f, 0.5f),
        new("siren", false, 0.30f, 1.49f, 0.24f, 0.045f, 9, 0, 1.2f, 3.2f), new("siren", true, 0.30f, 1.49f, 0.24f, 0.045f, 9, 0, 1.2f, 3.2f),
        new("search", false, 0.80f, 1.02f, 0.06f, 0.06f, 9, 0.8f), new("search", true, 0.80f, 1.02f, 0, 0, 0, 0.8f)
    };

    /// <summary>Lamps that are off in normal driving: they are lit while they are edited or changed.</summary>
    private static readonly HashSet<string> Seldom = new() { "fog", "extra", "reverse", "neon", "wheel", "siren", "search", "taxi", "cabin", "marker", "brake", "indicator" };

    private static float Hash(int x, int y)
    {
        uint h = (uint)(x * 374761393 + y * 668265263);
        h = (h ^ (h >> 13)) * 1274126177;
        return ((h ^ (h >> 16)) & 0xFFFFFF) / 16777215f;
    }

    private static float Smooth(float a, float b, float v)
    {
        v = Math.Clamp((v - a) / (b - a), 0, 1);
        return v * v * (3 - 2 * v);
    }

    private static float Box(float x, float y, float rx, float ry, float round)
    {
        float dx = MathF.Abs(x) - rx + round, dy = MathF.Abs(y) - ry + round;
        return MathF.Sqrt(MathF.Max(dx, 0) * MathF.Max(dx, 0) + MathF.Max(dy, 0) * MathF.Max(dy, 0)) + MathF.Min(MathF.Max(dx, dy), 0) - round;
    }

    /// <summary>The picture as BGRA. <paramref name="edited"/> is the kind of lamp that is open.</summary>
    public static byte[] Paint(int w, int h, string edited, Func<string, LampLook> lookOf)
    {
        static Vector3 Linear(float[] c) => new(MathF.Pow(c[0], 2.2f), MathF.Pow(c[1], 2.2f), MathF.Pow(c[2], 2.2f));
        var on = new Dictionary<string, (Vector3 Color, float Power, float Reach, float Width)>();
        foreach (var k in CarLights.Kinds)
        {
            var look = lookOf(k.Id);
            if (Seldom.Contains(k.Id) && k.Id != edited && look.IsStock) continue;
            on[k.Id] = (Linear(look.Color ?? k.Color), (float)look.Of("power"), (float)look.Of("reach"), (float)look.Of("width"));
        }
        var lamps = Lamps.Where(l => on.ContainsKey(l.Kind)).ToArray();
        var hdr = new Vector3[w * h];
        Parallel.For(0, h, py =>
        {
            float y = (py + 0.5f) / h * 9;
            for (int px = 0; px < w; px++)
            {
                float x = (px + 0.5f) / w * 16;
                hdr[py * w + px] = Point(x, y, px, py);
            }
        });

        Vector3 Point(float x, float y, int px, int py)
        {
            // ---- the street ----
            Vector3 c;
            if (y < Horizon)
            {
                float v = (Horizon - y) / Horizon;
                c = Vector3.Lerp(new(0.030f, 0.026f, 0.045f), new(0.004f, 0.006f, 0.016f), MathF.Sqrt(v));
                int tower = (int)(x * 1.9f);
                if (y > Horizon - 0.35f - 1.5f * MathF.Pow(Hash(tower, 5), 2))
                {
                    c = new(0.008f, 0.009f, 0.014f);
                    if (Hash((int)(x * 20), (int)(y * 16)) > 0.72f && x * 20 % 1 > 0.4f && y * 16 % 1 > 0.45f) c += new Vector3(0.10f, 0.065f, 0.03f);
                }
            }
            else
            {
                float z = Focal * Eye / (y - Horizon + 0.001f), grain = 0.85f + 0.3f * Hash(px, py);
                float road = (x - 8) / Focal * z;
                bool line = MathF.Abs(road) < 0.07f && z % 3 < 1.7f;
                var albedo = new Vector3(line ? 0.42f : 0.075f) * grain;
                var light = new Vector3(0.14f, 0.15f, 0.21f);
                foreach (var l in lamps)
                {
                    var (color, power, reach, width) = on[l.Kind];
                    float middle = ((l.Rear ? RearX : FrontX) - 8) / Focal * Away;
                    if (l.Beam > 0)
                    {
                        // away from us for the car seen from behind, towards us for the other
                        float ahead = l.Rear ? z - Away : Away - z;
                        if (ahead <= 0.05f) continue;
                        float far = 9 * reach, open = 0.30f * width * (l.Kind == "search" ? 0.5f : 1), sum = 0;
                        for (int side = -1; side <= 1; side += 2)
                        {
                            float off = MathF.Abs(road - middle - side * l.U) / (ahead + 0.8f);
                            sum += 1 - Smooth(open * 0.35f, open * 1.25f, off);
                        }
                        light += color * power * l.Beam * 2.6f * sum * Smooth(0, 1.6f, ahead) * MathF.Exp(-ahead / far * 1.2f);
                    }
                    if (l.Pool > 0)
                        for (int side = -1; side <= 1; side += 2)
                        {
                            float dx = road - middle - side * l.U, dz = z - Away + (l.Kind is "neon" or "wheel" ? 0 : 0.8f), size = l.PoolSize * reach;
                            light += SideColor(l, color, side) * power * l.Pool * MathF.Exp(-(dx * dx + dz * dz) / (size * size));
                        }
                }
                c = Vector3.Lerp(albedo * light, new(0.020f, 0.019f, 0.030f), Smooth(15, 90, z));
                // the road is a little wet: lamps show upside down in it
                foreach (var l in lamps)
                    if (l.Shine > 0)
                        for (int side = -1; side <= 1; side += 2)
                        {
                            float dx = (x - (l.Rear ? RearX : FrontX)) / Scale - side * l.U, dy = (y - Ground) / Scale - l.V;
                            c += SideColor(l, on[l.Kind].Color, side) * MathF.Sqrt(on[l.Kind].Power) * l.Shine * 0.012f * MathF.Exp(-dx * dx * 40 - dy * dy * 3);
                        }
            }

            Car(FrontX, false);
            Car(RearX, true);

            // the glow around the lamps
            foreach (var l in lamps)
                if (l.Shine > 0)
                    for (int side = -1; side <= 1; side += 2)
                    {
                        if (l.U == 0 && side > 0) break;
                        float dx = MathF.Max(0, MathF.Abs((x - (l.Rear ? RearX : FrontX)) / Scale - side * l.U) - l.Ru), dy = MathF.Max(0, MathF.Abs((Ground - y) / Scale - l.V) - l.Rv);
                        float d = MathF.Sqrt(dx * dx + dy * dy), p = on[l.Kind].Power;
                        c += SideColor(l, on[l.Kind].Color, side) * l.Shine * 0.013f * MathF.Pow(p, 0.8f) * (MathF.Exp(-d * 5.5f) + 0.35f * MathF.Exp(-d * 1.8f));
                    }
            return c;

            void Car(float middle, bool rear)
            {
                float u = (x - middle) / Scale, v = (Ground - y) / Scale, a = MathF.Abs(u);
                // its shadow
                if (v < 0.12f && v > -0.25f) c *= 1 - 0.75f * MathF.Exp(-MathF.Pow(a / 0.95f, 6)) * MathF.Exp(-MathF.Pow((v - 0.02f) / 0.10f, 2));
                float roof = 0.86f - 0.30f * Smooth(0.80f, 1.46f, v);
                bool body = Box(u, v - 0.55f, 0.92f, 0.36f, 0.16f) < 0, cabin = v is > 0.8f and < 1.44f && a < roof - 0.10f * Smooth(1.30f, 1.44f, v), tyre = a is > 0.60f and < 0.88f && v is > -0.01f and < 0.40f;
                if (tyre && !body) c = new(0.006f);
                if (body || cabin)
                {
                    var paint = rear ? new Vector3(0.12f, 0.018f, 0.022f) : new Vector3(0.05f, 0.07f, 0.11f);
                    float shade = 0.20f + 0.60f * Smooth(0.55f, 0.95f, v) * (body ? 1 : 0.8f) + 0.10f * a;
                    c = paint * shade;
                    if (body && v < 0.36f) c = new(0.008f);
                    if (!rear && body && a < 0.47f && v is > 0.42f and < 0.66f) c = new(v * 60 % 2 < 1 ? 0.012f : 0.004f);
                    if (body && MathF.Abs(v - 0.80f) < 0.008f) c *= 2.0f;
                    if (cabin && v is > 0.92f and < 1.33f && a < roof - 0.09f)
                    {
                        c = new Vector3(0.010f, 0.012f, 0.018f) + new Vector3(0.02f, 0.02f, 0.03f) * Smooth(0.95f, 1.3f, v + u * 0.3f);
                        if (on.TryGetValue("cabin", out var inside)) c += inside.Color * inside.Power * 0.30f * (0.35f + MathF.Exp(-(u * u * 4 + (v - 1.3f) * (v - 1.3f) * 14)));
                        if (!rear && on.TryGetValue("dash", out var dash)) c += dash.Color * dash.Power * (edited == "dash" ? 0.25f : 0.05f) * MathF.Exp(-MathF.Pow((v - 0.92f) / 0.10f, 2)) * MathF.Exp(-MathF.Pow((u - 0.32f) / 0.3f, 2));
                        // heads of the seats
                        if (MathF.Pow((a - 0.33f) / 0.12f, 2) + MathF.Pow((v - 1.06f) / 0.13f, 2) < 1) c *= 0.35f;
                    }
                    if (on.TryGetValue("neon", out var neon)) c += neon.Color * neon.Power * 0.10f * MathF.Exp(-MathF.Max(0, v - 0.17f) * 14);
                }
                if (body && a < 0.17f && v is > 0.44f and < 0.54f)
                {
                    c = new Vector3(0.10f, 0.10f, 0.09f);
                    bool letter = MathF.Abs(v - 0.49f) < 0.028f && (u * 24 + 40) % 1 < 0.62f;
                    if (rear && on.TryGetValue("plate", out var plate)) c = plate.Color * plate.Power * (letter ? 0.05f : 0.55f) * (0.5f + 6 * (v - 0.44f));
                    else if (letter) c *= 0.2f;
                }
                if (!rear && on.TryGetValue("taxi", out var taxi) && a < 0.26f && v is > 1.44f and < 1.60f)
                    c = taxi.Color * taxi.Power * (MathF.Abs(v - 1.52f) < 0.04f && (u * 9 + 20) % 1 < 0.6f ? 0.06f : 0.8f);
                foreach (var l in lamps)
                    if (l.Rear == rear && l.Shine > 0)
                        for (int side = -1; side <= 1; side += 2)
                        {
                            float d = Box(u - side * l.U, v - l.V, l.Ru, l.Rv, MathF.Min(l.Ru, l.Rv) * 0.6f);
                            if (d < 0) c = SideColor(l, on[l.Kind].Color, side) * l.Shine * 0.45f * MathF.Pow(on[l.Kind].Power, 0.7f) * (0.35f + 0.65f * Smooth(0, MathF.Min(l.Ru, l.Rv), -d)) + new Vector3(0.01f);
                        }
            }
        }

        // police lamps are red on one side, blue on the other
        static Vector3 SideColor(in Lamp l, Vector3 color, int side) => l.Kind != "siren" ? color : color * (side < 0 ? new Vector3(1, 0.04f, 0.04f) : new Vector3(0.04f, 0.10f, 1));

        var o = new byte[w * h * 4];
        Parallel.For(0, w * h, i =>
        {
            static byte B(float a)
            {
                a = MathF.Max(0, a) * 2.1f;
                return (byte)Math.Clamp(MathF.Pow(Math.Clamp(a * (2.51f * a + 0.03f) / (a * (2.43f * a + 0.59f) + 0.14f), 0, 1), 1 / 2.2f) * 255 + 0.5f, 0, 255);
            }
            var c = hdr[i];
            // what is very bright turns white
            float over = MathF.Max(0, MathF.Max(c.X, MathF.Max(c.Y, c.Z)) - 1.2f);
            c += new Vector3(MathF.Min(over * 0.04f, 0.16f));
            (o[i * 4], o[i * 4 + 1], o[i * 4 + 2], o[i * 4 + 3]) = (B(c.Z), B(c.Y), B(c.X), 255);
        });
        return o;
    }
}
