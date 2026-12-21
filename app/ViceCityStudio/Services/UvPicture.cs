using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>A picture's pixels (BGRA), with smaller copies of it for when it is seen small.</summary>
public sealed class UvTexture
{
    public int Width { get; }
    public int Height { get; }
    public byte[] Pixels => _levels[0].Px;
    private readonly List<(int W, int H, byte[] Px)> _levels = new();

    public UvTexture(int width, int height, byte[] px)
    {
        (Width, Height) = (width, height);
        _levels.Add((width, height, px));
        while (_levels[^1] is { W: > 8, H: > 8 } l)
        {
            int w = l.W / 2, h = l.H / 2;
            var small = new byte[w * h * 4];
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    for (int c = 0; c < 4; c++)
                    {
                        int at = (y * 2 * l.W + x * 2) * 4 + c;
                        small[(y * w + x) * 4 + c] = (byte)((l.Px[at] + l.Px[at + 4] + l.Px[at + l.W * 4] + l.Px[at + l.W * 4 + 4] + 2) / 4);
                    }
            _levels.Add((w, h, small));
        }
    }

    /// <summary>The copy to use where one pixel of the screen is <paramref name="perPixel"/> of the texture's width.</summary>
    public (int W, int H, byte[] Px) Level(float perPixel) => _levels[Math.Clamp((int)MathF.Floor(MathF.Log2(Math.Max(perPixel * Width, 1)) + 0.4f), 0, _levels.Count - 1)];

    /// <summary>Squares in two greys with a coloured corner each, so that stretching, turning and mirroring show.</summary>
    public static UvTexture Checker()
    {
        const int size = 512, cell = 32;
        var px = new byte[size * size * 4];
        for (int y = 0; y < size; y++)
            for (int x = 0; x < size; x++)
            {
                int cx = x / cell, cy = y / cell, at = (y * size + x) * 4;
                bool light = (cx + cy) % 2 == 0;
                byte b = (byte)(light ? 205 : 120), g = b, r = b;
                int ix = x % cell, iy = y % cell;
                if (light && ix > 3 && iy > 3 && ix + iy < cell - 6)
                {
                    // blue to the right, orange downwards
                    r = (byte)(80 + 150 * cy * cell / size);
                    g = 110;
                    b = (byte)(80 + 150 * cx * cell / size);
                }
                (px[at], px[at + 1], px[at + 2], px[at + 3]) = (b, g, r, 255);
            }
        return new UvTexture(size, size, px);
    }
}

/// <summary>What part of the texture is seen: the place at the middle of the picture, and how many pixels one texture's height takes.</summary>
public readonly record struct UvView(Vector2 Middle, float Scale, float Aspect)
{
    public Vector2 ToScreen(Vector2 uv, float w, float h) => new(w / 2 + (uv.X - Middle.X) * Scale * Aspect, h / 2 + (uv.Y - Middle.Y) * Scale);
    public Vector2 ToUv(Vector2 p, float w, float h) => new(Middle.X + (p.X - w / 2) / (Scale * Aspect), Middle.Y + (p.Y - h / 2) / Scale);
}

/// <summary>Draws a UV layout over its texture, into BGRA pixels. Off the UI thread.</summary>
public static class UvPicture
{
    private static readonly (byte B, byte G, byte R) Line = (255, 214, 150), Picked = (40, 160, 255);

    public static byte[] Paint(int w, int h, UvView view, UvTexture texture, Vector2[] uv, (int A, int B)[] edges, bool[] picked, bool points)
    {
        var px = new byte[w * h * 4];
        float perPixel = 1 / (view.Scale * view.Aspect);
        var (tw, th, tex) = texture.Level(perPixel);
        Parallel.For(0, h, y =>
        {
            float v = view.Middle.Y + (y + 0.5f - h / 2f) / view.Scale;
            int ty = (int)((v - MathF.Floor(v)) * th) % th;
            bool row = v is >= 0 and < 1;
            for (int x = 0; x < w; x++)
            {
                float u = view.Middle.X + (x + 0.5f - w / 2f) * perPixel;
                int at = (y * w + x) * 4, t = (ty * tw + (int)((u - MathF.Floor(u)) * tw) % tw) * 4;
                // the texture itself bright, its repeats around it dark; where it is clear, a dark ground
                int dim = row && u is >= 0 and < 1 ? 190 : 60, a = 64 + tex[t + 3] * 3 / 4;
                px[at] = (byte)((tex[t] * a + 34 * (255 - a)) / 255 * dim / 255);
                px[at + 1] = (byte)((tex[t + 1] * a + 30 * (255 - a)) / 255 * dim / 255);
                px[at + 2] = (byte)((tex[t + 2] * a + 28 * (255 - a)) / 255 * dim / 255);
                px[at + 3] = 255;
            }
        });
        Vector2 At(Vector2 p) => view.ToScreen(p, w, h);
        Frame(px, w, h, At(Vector2.Zero), At(Vector2.One));

        var on = new Vector2[uv.Length];
        for (int i = 0; i < uv.Length; i++) on[i] = At(uv[i]);
        // thousands of lines in a small place would be one blot
        float strength = Math.Clamp(view.Scale / 900f, 0.35f, 0.85f);
        foreach (var (a, b) in edges)
            if (!(picked[a] && picked[b])) Draw(px, w, h, on[a], on[b], Line, strength);
        foreach (var (a, b) in edges)
            if (picked[a] && picked[b]) Draw(px, w, h, on[a], on[b], Picked, Math.Min(1, strength + 0.3f));
        if (points && view.Scale > 250)
            for (int i = 0; i < on.Length; i++) Dot(px, w, h, on[i], picked[i] ? Picked : Line, picked[i] ? 2 : 1);
        return px;
    }

    /// <summary>The layout alone, white on clear, to paint a texture over.</summary>
    public static byte[] Layout(int w, int h, Vector2[] uv, (int A, int B)[] edges)
    {
        var px = new byte[w * h * 4];
        var size = new Vector2(w, h);
        foreach (var (a, b) in edges)
        {
            // where it lies on the texture, which repeats
            var middle = (uv[a] + uv[b]) / 2;
            var off = new Vector2(MathF.Floor(middle.X), MathF.Floor(middle.Y));
            Draw(px, w, h, (uv[a] - off) * size, (uv[b] - off) * size, (255, 255, 255), 1, true);
        }
        return px;
    }

    private static void Frame(byte[] px, int w, int h, Vector2 a, Vector2 b)
    {
        Vector2 c = new(b.X, a.Y), d = new(a.X, b.Y);
        foreach (var (from, to) in new[] { (a, c), (c, b), (b, d), (d, a) }) Draw(px, w, h, from, to, (255, 255, 255), 0.7f);
    }

    private static void Dot(byte[] px, int w, int h, Vector2 p, (byte B, byte G, byte R) c, int r)
    {
        int x = (int)p.X, y = (int)p.Y;
        for (int j = -r; j <= r; j++)
            for (int i = -r; i <= r; i++) Mix(px, w, h, x + i, y + j, c, 1, false);
    }

    private static void Mix(byte[] px, int w, int h, int x, int y, (byte B, byte G, byte R) c, float a, bool clear)
    {
        if ((uint)x >= (uint)w || (uint)y >= (uint)h) return;
        int at = (y * w + x) * 4;
        if (clear)
        {
            // straight alpha: the colour is the same all over
            px[at] = c.B; px[at + 1] = c.G; px[at + 2] = c.R;
            px[at + 3] = (byte)Math.Max(px[at + 3], a * 255);
            return;
        }
        px[at] = (byte)(px[at] + (c.B - px[at]) * a);
        px[at + 1] = (byte)(px[at + 1] + (c.G - px[at + 1]) * a);
        px[at + 2] = (byte)(px[at + 2] + (c.R - px[at + 2]) * a);
    }

    /// <summary>A smooth line (after Wu): two pixels a step share it.</summary>
    private static void Draw(byte[] px, int w, int h, Vector2 a, Vector2 b, (byte B, byte G, byte R) c, float strength, bool clear = false)
    {
        if (!Cut(ref a, ref b, w, h)) return;
        var d = b - a;
        bool steep = MathF.Abs(d.Y) > MathF.Abs(d.X);
        if (steep) { a = new(a.Y, a.X); b = new(b.Y, b.X); }
        if (a.X > b.X) (a, b) = (b, a);
        float slope = b.X - a.X < 1e-3f ? 0 : (b.Y - a.Y) / (b.X - a.X);
        int from = (int)MathF.Floor(a.X), to = (int)MathF.Floor(b.X);
        for (int x = from; x <= to; x++)
        {
            float y = a.Y + slope * (Math.Clamp(x + 0.5f, a.X, b.X) - a.X) - 0.5f;
            int iy = (int)MathF.Floor(y);
            float part = y - iy;
            if (steep) { Mix(px, w, h, iy, x, c, (1 - part) * strength, clear); Mix(px, w, h, iy + 1, x, c, part * strength, clear); }
            else { Mix(px, w, h, x, iy, c, (1 - part) * strength, clear); Mix(px, w, h, x, iy + 1, c, part * strength, clear); }
        }
    }

    /// <summary>Cuts a line to the picture (Liang and Barsky); false when none of it is in there.</summary>
    private static bool Cut(ref Vector2 a, ref Vector2 b, float w, float h)
    {
        float from = 0, to = 1;
        var d = b - a;
        bool Side(float p, float q)
        {
            if (p == 0) return q >= 0;
            float r = q / p;
            if (p < 0) { if (r > to) return false; from = MathF.Max(from, r); }
            else { if (r < from) return false; to = MathF.Min(to, r); }
            return true;
        }
        if (!float.IsFinite(d.X + d.Y) || !Side(-d.X, a.X + 1) || !Side(d.X, w + 1 - a.X) || !Side(-d.Y, a.Y + 1) || !Side(d.Y, h + 1 - a.Y)) return false;
        (a, b) = (a + d * from, a + d * to);
        return true;
    }
}
