using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>Paints a beach street in a look's light: a guide to what the settings do, not what the game will show.</summary>
public static class LightPicture
{
    private const int Sky = 0, Sea = 1, Solid = 2, Glass = 3, Lamp = 4;

    /// <summary>What is on each point of the picture, whatever the light.</summary>
    private sealed class Scene
    {
        public int W, H;
        public byte[] Kind = null!;
        public Vector3[] Albedo = null!;
        public float[] Facing = null!, Far = null!, Up = null!, Noise = null!, Cloud = null!, Wisp = null!, Star = null!;
    }

    private static readonly Dictionary<(int, int), Scene> Scenes = new();
    private const float Horizon = 0.60f;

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

    private static float Value(float x, float y)
    {
        int ix = (int)MathF.Floor(x), iy = (int)MathF.Floor(y);
        float fx = Smooth(0, 1, x - ix), fy = Smooth(0, 1, y - iy);
        return float.Lerp(float.Lerp(Hash(ix, iy), Hash(ix + 1, iy), fx), float.Lerp(Hash(ix, iy + 1), Hash(ix + 1, iy + 1), fx), fy);
    }

    private static float Fractal(float x, float y, int octaves)
    {
        float sum = 0, size = 0.5f;
        for (int i = 0; i < octaves; i++) { sum += Value(x, y) * size; x = x * 2.03f + 17; y = y * 2.03f + 9; size *= 0.5f; }
        return sum;
    }

    private static Scene SceneOf(int w, int h)
    {
        lock (Scenes)
        {
            if (Scenes.TryGetValue((w, h), out var have)) return have;
            int n = w * h;
            var s = new Scene { W = w, H = h, Kind = new byte[n], Albedo = new Vector3[n], Facing = new float[n], Far = new float[n], Up = new float[n], Noise = new float[n], Cloud = new float[n], Wisp = new float[n], Star = new float[n] };
            Parallel.For(0, h, py =>
            {
                for (int px = 0; px < w; px++) Point(s, px, py);
            });
            return Scenes[(w, h)] = s;
        }
    }

    private static void Point(Scene s, int px, int py)
    {
        int i = py * s.W + px;
        // the same picture at every size: 16 wide, 9 high
        float x = (px + 0.5f) / s.W * 16, y = (py + 0.5f) / s.H * 9, hy = Horizon * 9;
        s.Noise[i] = Hash(px, py + 7919);
        void Put(int kind, Vector3 albedo, float facing, float far, float up) { s.Kind[i] = (byte)kind; s.Albedo[i] = albedo; s.Facing[i] = facing; s.Far[i] = far; s.Up[i] = up; }

        if (y < hy)
        {
            float v = (hy - y) / hy;
            Put(Sky, default, 0, 20000, v);
            float depth = 1 / (v + 0.12f);
            s.Cloud[i] = Fractal(x * 0.16f * depth + 3, depth * 1.7f, 6);
            s.Wisp[i] = Fractal(x * 0.30f * MathF.Sqrt(depth) + 40, depth * 2.6f + x * 0.12f, 5);
            int gx = (int)(x * 22), gy = (int)(y * 22);
            float star = Hash(gx, gy + 4001);
            if (star > 0.93f)
            {
                float dx = x * 22 - gx - 0.2f - 0.6f * Hash(gx, gy + 11), dy = y * 22 - gy - 0.2f - 0.6f * Hash(gx + 5, gy);
                s.Star[i] = MathF.Max(0, 1 - (dx * dx + dy * dy) * 60) * (star - 0.93f) / 0.07f;
            }
        }
        else
        {
            float d = 9 / (y - hy + 0.02f);
            if (y < hy + 0.42f) Put(Sea, new(0.02f, 0.10f, 0.12f), 0.9f, MathF.Min(d * 14, 6000), 0);
            else if (y < hy + 1.25f + 0.12f * MathF.Sin(x * 0.7f)) Put(Solid, new Vector3(0.62f, 0.52f, 0.36f) * (0.88f + 0.24f * Fractal(x * 5, y * 16, 3)), 0.8f, d * 6, 0);
            else if (y < hy + 1.5f) Put(Solid, new(0.42f, 0.40f, 0.37f), 0.8f, d * 4, 0);
            else
            {
                float at = (x - 8) * d * 0.22f;
                bool line = MathF.Abs(at - 0.4f) < 0.045f && (d * 1.3f) % 2 < 1.1f;
                Put(Solid, line ? new Vector3(0.75f, 0.62f, 0.22f) : new Vector3(0.085f) * (0.9f + 0.2f * s.Noise[i]), 0.8f, d * 3, 0);
            }
        }

        // the city along the water
        int tower = (int)MathF.Floor(x * 2.6f);
        float tall = 0.25f + 1.7f * MathF.Pow(Hash(tower, 5), 2) * (0.35f + 0.65f * Smooth(2, 9, x) * (1 - Smooth(12, 16, x)));
        if (y < hy + 0.03f && y > hy - tall)
        {
            bool window = Hash((int)(x * 34), (int)(y * 30)) > 0.45f && (x * 34) % 1 > 0.35f && (y * 30) % 1 > 0.35f;
            float tone = 0.30f + 0.28f * Hash(tower, 9);
            Put(window ? Glass : Solid, new Vector3(tone, tone * 0.97f, tone * 0.95f), 0.35f + 0.4f * Hash(tower, 3), 2600, hy - y);
        }

        // a hotel on the left, a smaller house on the right
        void House(float x0, float x1, float side, float top, float ground, Vector3 paint, Vector3 trim, float far, int columns, int floors)
        {
            float slope = x > x1 ? (x - x1) / (side - x1) : x < x0 ? (x0 - x) / (x0 - side) : 0;
            bool onSide = side > x1 ? x > x1 && x < side : x < x0 && x > side;
            if (!(x >= x0 && x <= x1) && !onSide) return;
            float t = top + (onSide ? slope * (hy - top) * 0.28f : 0), g = ground - (onSide ? slope * (ground - hy) * 0.5f : 0);
            if (y < t || y > g) return;
            float v = (y - t) / (g - t), u = onSide ? slope : (x - x0) / (x1 - x0);
            bool band = (v * floors) % 1 < 0.12f;
            bool pane = !band && (v * floors) % 1 is > 0.30f and < 0.80f && (u * (onSide ? columns / 2 : columns)) % 1 is > 0.2f and < 0.85f && v < 1 - 1f / floors;
            bool lit = Hash((int)(u * columns) + (onSide ? 50 : 0), (int)(v * floors) + columns) > 0.4f;
            Put(pane ? (lit ? Glass : Solid) : Solid, pane ? (lit ? new Vector3(0.10f, 0.13f, 0.15f) : new Vector3(0.06f, 0.08f, 0.09f)) : band ? trim : paint, onSide ? 0.95f : 0.45f, far, g - y);
        }
        House(0.3f, 3.9f, 5.0f, 1.6f, hy + 1.6f, new(0.78f, 0.47f, 0.50f), new(0.85f, 0.83f, 0.78f), 45, 8, 8);
        House(13.6f, 16.2f, 12.7f, 3.5f, hy + 1.55f, new(0.36f, 0.66f, 0.62f), new(0.88f, 0.86f, 0.80f), 50, 5, 4);

        // palms
        foreach (var (root, foot, high) in new[] { (6.3f, hy + 1.35f, 3.3f), (9.1f, hy + 0.95f, 2.1f), (11.6f, hy + 1.5f, 3.8f) })
        {
            float v = (foot - y) / high;
            float cx = root + 0.22f * v * v * high * 0.4f, crownX = root + 0.088f * high, crownY = foot - high;
            if (v is > 0 and < 1 && MathF.Abs(x - cx) < 0.055f * high / 3 * (1.3f - 0.5f * v)) Put(Solid, new Vector3(0.28f, 0.22f, 0.16f) * (0.8f + 0.3f * ((v * 40) % 1)), 0.6f, 40, foot - y);
            float dx = x - crownX, dy = y - crownY, r = MathF.Sqrt(dx * dx + dy * dy) / (high * 0.36f);
            if (r < 1)
                for (int f = 0; f < 11; f++)
                {
                    // fronds bend down under their weight
                    float a = f * 0.571f + root, fx = MathF.Cos(a), fy = MathF.Sin(a) * 0.55f;
                    float mx = fx * r * high * 0.36f, my = (fy * r + 0.75f * r * r - 0.15f) * high * 0.36f;
                    if (MathF.Abs(dx - mx) < 0.14f * high / 3 && MathF.Abs(dy - my) < (0.085f * (1 - r) + 0.018f) * high / 2.4f) { Put(Solid, new Vector3(0.10f, 0.22f, 0.06f) * (0.7f + 0.6f * Hash(f, 3)), 0.55f, 40, foot - y); break; }
                }
        }

        // street lamps
        foreach (var lx in new[] { 5.55f, 10.4f, 12.3f })
        {
            float foot = hy + 1.5f, top = foot - 1.5f;
            if (MathF.Abs(x - lx) < 0.018f && y > top && y < foot) Put(Solid, new(0.12f, 0.13f, 0.14f), 0.5f, 42, foot - y);
            if ((x - lx) * (x - lx) + (y - top) * (y - top) < 0.0042f) Put(Lamp, new(0.8f, 0.8f, 0.75f), 0.5f, 42, 1.5f);
        }
    }

    private sealed record Light(Vector3 Zenith, Vector3 Rim, Vector3 Sun, Vector2 SunAt, Vector3 Ambient, float Exposure, float City);

    private static Light LightOf(DayPart part) => part switch
    {
        DayPart.Night => new(new(0.004f, 0.007f, 0.018f), new(0.020f, 0.022f, 0.035f), new(0.030f, 0.038f, 0.055f), new(11.2f, 1.3f), new(0.010f, 0.013f, 0.022f), 5.0f, 1),
        DayPart.Sunrise => new(new(0.13f, 0.22f, 0.44f), new(1.00f, 0.58f, 0.34f), new(1.9f, 1.15f, 0.62f), new(7.6f, 5.1f), new(0.26f, 0.26f, 0.32f), 0.85f, 0.25f),
        DayPart.Day => new(new(0.10f, 0.26f, 0.66f), new(0.52f, 0.72f, 0.95f), new(2.5f, 2.35f, 2.1f), new(12.4f, 0.9f), new(0.38f, 0.45f, 0.55f), 0.62f, 0.02f),
        _ => new(new(0.13f, 0.14f, 0.36f), new(1.05f, 0.42f, 0.20f), new(1.8f, 0.82f, 0.40f), new(10.0f, 5.0f), new(0.24f, 0.20f, 0.28f), 0.95f, 0.45f)
    };

    private static Vector3 Linear(float[]? c, float[] stock)
    {
        if (c == null) return Vector3.One;
        static float L(float v) => MathF.Pow(v, 2.2f);
        return new(L(c[0]) / L(stock[0]), L(c[1]) / L(stock[1]), L(c[2]) / L(stock[2]));
    }

    /// <summary>The picture as BGRA. <paramref name="piece"/> gives the weather's clouds, air and rain by their tags.</summary>
    public static byte[] Paint(int w, int h, DayPart part, Look look, Func<string, string> piece)
    {
        var s = SceneOf(w, h);
        var l = LightOf(part);
        float Num(string key) => look.At(key, part) is { } v ? v[0] : (float)LightingMod.Setting(key).Stock;
        Vector3 Col(string key) => Linear(look.At(key, part), LightingMod.Setting(key).StockColor);
        Vector3 Tint(string key)
        {
            if (look.At(key, part) is not { } c) return Vector3.One;
            float mean = MathF.Max(0.05f, (c[0] + c[1] + c[2]) / 3);
            return new(c[0] / mean, c[1] / mean, c[2] / mean);
        }

        bool night = part == DayPart.Night;
        var clouds = piece("DataName");
        float cover = clouds switch
        {
            "CLOUDSCAPE_CLOUDLESS" => 0, "CLOUDSCAPE_CLEAR" => 0.36f, "CLOUDSCAPE_SCATTERED_CLOUDS" => 0.47f, "CLOUDSCAPE_MIXED" => 0.54f, "CLOUDSCAPE_MIXED_HEAVY" => 0.63f,
            "CLOUDSCAPE_THINLAYER" => 0.72f, "CLOUDSCAPE_THICKLAYER" => 0.85f, "CLOUDSCAPE_TROPICAL_STORM" => 0.95f, "CLOUDSCAPE_HURRICANE" => 1f, _ => 0.36f
        };
        float gloom = Smooth(0.6f, 1.0f, cover), shine = 1 - 0.9f * Smooth(0.5f, 0.85f, cover);
        float air = piece("ModAtmosphere") switch { "W_MOD_atmos_Hazy" => 8, "W_MOD_atmos_VHazy" => 16, "W_MOD_atmos_dust" => 14, "W_MOD_atmos_Smoggy" => 16, "W_MOD_atmos_PatchyMist" => 16, "W_MOD_atmos_Misty" => 20, "W_MOD_atmos_SeaFog" => 26, "W_MOD_atmos_foggy" => 28, "W_MOD_atmos_Vfoggy" => 38, _ => 0 };
        var rain = piece("ModPrecipitation");
        float wet = rain.EndsWith("_0") || rain.Length == 0 ? 0 : rain.Contains("Heavy") ? 1 : rain.Contains("rain") ? 0.6f : 0.3f;

        float fog = MathF.Max(Num("fog"), air), thick = 0.2f * MathF.Pow(fog / 100, 3), reach = MathF.Max(1, Num("fogHeight"));
        float haze = Num("haze"), glow = Num("glow"), stars = Num("stars"), windows = Num("windows"), wisps = Num("wisps"), veil = Num("veil"), shinyClouds = Num("clouds");
        float bright = night ? MathF.Pow(Num("nightSky") / 0.3f, 0.5f) : 1;
        Vector3 lit = Col("sunColor"), skyTint = Col("skyTint"), airTint = Col("air"), cloudTint = Col("cloudTint");
        Vector3 glowing = Col("glowColor") * glow * (night ? 0.022f : part == DayPart.Day ? 0.0f : 0.006f);
        var streets = Col("streetColor") * Num("streets") / 32 * l.City * new Vector3(0.012f, 0.008f, 0.004f);
        var sun = l.Sun * lit * (night ? Num("moon") * (0.4f + 0.6f * bright) : Num("sun")) * shine;
        // brighter skies at night show the day's blue
        var zenith = (night ? l.Zenith + new Vector3(0.004f, 0.009f, 0.022f) * (bright - 1) : l.Zenith) * skyTint * airTint;
        var rim = (night ? l.Rim + new Vector3(0.012f, 0.018f, 0.030f) * (bright - 1) : l.Rim) * skyTint * Vector3.Lerp(Vector3.One, airTint, 0.5f);
        var grey = new Vector3(Vector3.Dot(rim + zenith, new(0.17f, 0.17f, 0.17f)));
        zenith = Vector3.Lerp(zenith, grey * 0.8f, gloom * 0.9f);
        rim = Vector3.Lerp(rim, grey, gloom * 0.8f);
        var ambient = (l.Ambient + (night ? new Vector3(0.010f, 0.014f, 0.022f) * (bright - 1) : default)) * Vector3.Lerp(Vector3.One, skyTint * airTint, 0.5f) * (1 - 0.35f * gloom) + glowing * 0.6f + streets;
        var veilColor = (rim * 0.7f + sun * 0.12f) * cloudTint;
        var fogColor = rim * 0.55f + ambient * 0.6f + sun * 0.10f + new Vector3(0.10f, 0.065f, 0.03f) * l.City * 0.5f;

        var hdr = new Vector3[w * h];
        Vector3 SkyAt(float x, float y, float v, int i)
        {
            var c = Vector3.Lerp(rim, zenith, MathF.Pow(v, 0.55f));
            c = Vector3.Lerp(c, rim, Math.Clamp((haze - 1) * 0.16f * (1 - v), -0.3f, 0.85f));
            float away = Vector2.Distance(new(x, y), l.SunAt);
            c += sun * (0.10f * MathF.Exp(-away * 1.1f) + 0.18f * MathF.Exp(-away * 5)) * (night ? 0.6f : 1);
            if (away < (night ? 0.20f : 0.26f)) c += night ? new Vector3(0.5f, 0.52f, 0.55f) * shine : sun * 6;
            if (night && i >= 0 && s.Star[i] > 0) c += new Vector3(0.9f, 0.95f, 1) * s.Star[i] * 0.05f * MathF.Pow(MathF.Max(0, stars), 0.45f);
            c += glowing * (0.35f + 0.9f * MathF.Exp(-v * 3));
            c += new Vector3(0.055f, 0.032f, 0.016f) * l.City * MathF.Exp(-v * 6);
            if (i < 0) return c;
            float thin = Smooth(0.50f, 0.85f, s.Wisp[i]) * MathF.Min(1, wisps * 1.2f);
            c = Vector3.Lerp(c, veilColor, MathF.Max(thin * 0.75f, veil > 0.2f ? (veil - 0.2f) * 0.8f : 0));
            float body = cover <= 0 ? 0 : Smooth(1 - cover - 0.02f, 1 - cover + 0.17f, s.Cloud[i] + 0.06f);
            if (body > 0)
            {
                float inside = Smooth(1 - cover, 1 - cover + 0.38f, s.Cloud[i]);
                var bulk = ambient * 0.75f + (l.Sun * (night ? bright * 0.7f : 1)) * cloudTint * shinyClouds * (0.34f - 0.24f * inside) * (1 - 0.8f * gloom) + glowing * 0.5f + new Vector3(0.05f, 0.03f, 0.015f) * l.City * 0.4f;
                c = Vector3.Lerp(c, bulk, body * Smooth(0.0f, 0.10f, v) * 0.95f);
            }
            return c;
        }

        Parallel.For(0, h, py =>
        {
            for (int px = 0; px < w; px++)
            {
                int i = py * w + px;
                float x = (px + 0.5f) / w * 16, y = (py + 0.5f) / h * 9, hy = Horizon * 9;
                Vector3 c;
                float far = s.Far[i];
                if (s.Kind[i] == Sky)
                {
                    c = SkyAt(x, y, s.Up[i], i);
                    float f = 1 - MathF.Exp(-thick * 900 * MathF.Min(1, reach / 60) * MathF.Exp(-s.Up[i] * 260 / reach));
                    c = Vector3.Lerp(c, fogColor, f);
                }
                else
                {
                    var a = s.Albedo[i];
                    if (wet > 0 && s.Up[i] == 0 && s.Kind[i] == Solid) a *= 1 - 0.45f * wet;
                    c = a * (sun * s.Facing[i] + ambient);
                    if (s.Kind[i] == Sea || wet > 0 && s.Up[i] == 0)
                    {
                        // the sky, upside down
                        float v = Math.Clamp((y - hy) / hy * 1.6f, 0.01f, 1), shake = (s.Noise[i] - 0.5f) * 0.5f;
                        c += SkyAt(x + shake, hy - v * hy, v, -1) * (s.Kind[i] == Sea ? 0.55f : 0.22f * wet);
                        float path = MathF.Exp(-MathF.Abs(x - l.SunAt.X + shake) * 1.6f);
                        if (s.Kind[i] == Sea) c += sun * path * 0.30f * s.Noise[i];
                    }
                    if (s.Kind[i] == Glass) c += new Vector3(1.0f, 0.70f, 0.36f) * l.City * (0.16f + 0.02f * MathF.Min(windows - 1, 300)) * (windows <= 0 ? 0 : 1) * (0.4f + 0.6f * s.Noise[(int)(i / 3) * 3 % s.Noise.Length]) + SkyAt(x, 2, 0.5f, -1) * 0.12f;
                    if (s.Kind[i] == Lamp) c += new Vector3(1.0f, 0.78f, 0.5f) * l.City * 2.2f;
                    if (l.City > 0.2f && s.Far[i] < 200)
                    {
                        // pools of light under the lamps
                        float pool = 0;
                        foreach (var lx in new[] { 5.55f, 10.4f, 12.3f }) { float dx = x - lx, dy = (y - hy - 1.5f) * 2.2f; pool += MathF.Exp(-(dx * dx + dy * dy) * 0.9f); }
                        c += a * new Vector3(0.55f, 0.36f, 0.18f) * pool * l.City;
                    }
                    float tall = s.Up[i] * (far > 1000 ? 70 : 3);
                    c = Vector3.Lerp(c, rim * 0.8f + fogColor * 0.2f, Math.Clamp(1 - MathF.Exp(-far * haze * 0.00009f), 0, 1));
                    c = Vector3.Lerp(c, fogColor, 1 - MathF.Exp(-thick * far * 1.4f * MathF.Exp(-tall / reach)));
                }
                if (wet > 0)
                {
                    float streak = Hash((int)(px + py * 0.18f), (int)(py / (h * 0.05f)) + 31 * (px % 7));
                    if (streak > 1 - 0.07f * wet) c += (ambient + rim * 0.3f) * 0.35f;
                }
                hdr[i] = c;
            }
        });

        // the glow around what is bright
        float bloom = MathF.Max(0, Num("bloom")), open = l.Exposure * MathF.Pow(2, Num("exposure"));
        int bw = Math.Max(1, w / 8), bh = Math.Max(1, h / 8);
        var soft = new Vector3[bw * bh];
        for (int by = 0; by < bh; by++)
            for (int bx = 0; bx < bw; bx++)
            {
                Vector3 sum = default;
                for (int dy = 0; dy < 8; dy += 2) for (int dx = 0; dx < 8; dx += 2) sum += Vector3.Min(hdr[Math.Min(h - 1, by * 8 + dy) * w + Math.Min(w - 1, bx * 8 + dx)], new(6 / l.Exposure));
                soft[by * bw + bx] = sum / 16;
            }
        int wide = Math.Max(1, bw / 22);
        for (int pass = 0; pass < 3; pass++) soft = Blur(Blur(soft, bw, bh, wide, 1, 0), bw, bh, wide, 0, 1);

        float contrast = Num("contrast"), gamma = Num("gamma"), saturation = Num("saturation"), blue = Num("blueNight") / 100, edge = Num("vignette"), size = Num("vignetteSize"), grain = Num("grain");
        Vector3 tint = Tint("tint"), dark = Tint("shadows"), high = Tint("highlights"), top = Col("top"), middle = Col("middle"), bottom = Col("bottom");
        var o = new byte[w * h * 4];
        var weight = new Vector3(0.2126f, 0.7152f, 0.0722f);
        Parallel.For(0, h, py =>
        {
            float v = (py + 0.5f) / h;
            var filter = v < 0.5f ? Vector3.Lerp(top, middle, v * 2) : Vector3.Lerp(middle, bottom, v * 2 - 1);
            for (int px = 0; px < w; px++)
            {
                int i = py * w + px;
                float u = (px + 0.5f) / w;
                // the blurred picture between its points
                float sx = Math.Clamp(u * bw - 0.5f, 0, bw - 1.001f), sy = Math.Clamp(v * bh - 0.5f, 0, bh - 1.001f);
                int ix = (int)sx, iy = (int)sy, jx = Math.Min(bw - 1, ix + 1), jy = Math.Min(bh - 1, iy + 1);
                var b = Vector3.Lerp(Vector3.Lerp(soft[iy * bw + ix], soft[iy * bw + jx], sx - ix), Vector3.Lerp(soft[jy * bw + ix], soft[jy * bw + jx], sx - ix), sy - iy);
                var c = Vector3.Lerp(hdr[i], b, bloom * 0.85f) * open;
                float lum = Vector3.Dot(c, weight);
                if (blue > 0) c = Vector3.Lerp(c, new Vector3(0.22f, 0.42f, 1.25f) * lum * 1.3f, blue * (1 - 0.75f * Smooth(0.02f, 1.2f, lum)));
                c = Vector3.Lerp(new Vector3(Vector3.Dot(c, weight)), c, saturation);
                c = Vector3.Max(c, default) * tint * Vector3.Lerp(dark, Vector3.One, Smooth(0.02f, 0.35f, lum)) * Vector3.Lerp(Vector3.One, high, Smooth(0.3f, 1.2f, lum)) * filter;
                float far = Vector2.Distance(new(u * 2 - 1, v * 2 - 1), default);
                c *= 1 - edge * Smooth(0.2f, size, far);
                float n = grain > 0 ? (s.Noise[i] - 0.5f) * grain * 0.5f : 0;
                static float Tone(float a, float contrast, float gamma)
                {
                    a = MathF.Max(0, a);
                    if (contrast != 1) a = 0.18f * MathF.Pow(a / 0.18f, contrast);
                    if (gamma != 1) a = MathF.Pow(a, 1 / gamma);
                    // a film-like shoulder
                    return MathF.Pow(Math.Clamp(a * (2.51f * a + 0.03f) / (a * (2.43f * a + 0.59f) + 0.14f), 0, 1), 1 / 2.2f);
                }
                byte B(float a) => (byte)Math.Clamp((Tone(a, contrast * 1.18f, gamma) + n) * 255 + 0.5f, 0, 255);
                (o[i * 4], o[i * 4 + 1], o[i * 4 + 2], o[i * 4 + 3]) = (B(c.Z), B(c.Y), B(c.X), 255);
            }
        });
        return o;
    }

    private static Vector3[] Blur(Vector3[] from, int w, int h, int r, int ax, int ay)
    {
        var to = new Vector3[from.Length];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                Vector3 sum = default;
                for (int d = -r; d <= r; d++) sum += from[Math.Clamp(y + d * ay, 0, h - 1) * w + Math.Clamp(x + d * ax, 0, w - 1)];
                to[y * w + x] = sum / (2 * r + 1);
            }
        return to;
    }
}
