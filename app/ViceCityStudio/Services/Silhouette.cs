using System.Numerics;

namespace GTA6TechStudio.Services;

/// <summary>
/// How far out models come, seen from one side of a car (in the view's axes: its front is -z, up is y). Tells whether something of the car is
/// where a hood or a bumper goes: a mod can build its own into another file, so the names of the parts don't say.
/// </summary>
internal static class Silhouette
{
    /// <summary>The squares it is looked at in, in metres.</summary>
    private const float Cell = 0.04f;

    /// <summary>From which side a kind of bodywork is looked at, how far behind it the car's own may lie, and the share of it that has to be there.</summary>
    /// <remarks>Over 57 modded Forza cars (2026-12-20) hoods that were gone had 0 to 0.43 of them covered and others 0.89 to 1; bumpers 0 to 0.38, and 0.53 to 0.98.</remarks>
    private static readonly Dictionary<string, (Func<Vector3, Vector3> Look, float Behind, float Share)> Sides = new()
    {
        ["bonnet"] = (p => new(p.X, p.Z, p.Y), 0.04f, 0.6f),
        ["bumper_f"] = (p => new(p.X, p.Y, -p.Z), 0.06f, 0.45f),
        ["bumper_r"] = (p => new(p.X, p.Y, p.Z), 0.06f, 0.45f)
    };

    /// <summary>Whether something of the car is where a part of it goes. Both are the corners of triangles, three each, in the view's space.</summary>
    public static bool Covered(string kind, IEnumerable<Vector3[]> part, IEnumerable<Vector3[]> car)
    {
        if (!Sides.TryGetValue(kind, out var side)) return true;
        var mine = Map(part, side.Look);
        if (mine.Count == 0) return true;
        var theirs = Map(car, side.Look);
        return mine.Count(c => theirs.TryGetValue(c.Key, out float at) && at >= c.Value - side.Behind) >= mine.Count * side.Share;
    }

    /// <summary>The outermost point in each square.</summary>
    private static Dictionary<(int, int), float> Map(IEnumerable<Vector3[]> models, Func<Vector3, Vector3> look)
    {
        var map = new Dictionary<(int, int), float>();
        void Put(int x, int y, float z)
        {
            if (!map.TryGetValue((x, y), out float was) || was < z) map[(x, y)] = z;
        }
        foreach (var corners in models)
            for (int i = 0; i + 2 < corners.Length; i += 3)
            {
                var (a, b, c) = (look(corners[i]), look(corners[i + 1]), look(corners[i + 2]));
                var (ax, ay, bx, by, cx, cy) = (a.X / Cell, a.Y / Cell, b.X / Cell, b.Y / Cell, c.X / Cell, c.Y / Cell);
                var (x0, x1) = ((int)MathF.Floor(MathF.Min(ax, MathF.Min(bx, cx))), (int)MathF.Floor(MathF.Max(ax, MathF.Max(bx, cx))));
                var (y0, y1) = ((int)MathF.Floor(MathF.Min(ay, MathF.Min(by, cy))), (int)MathF.Floor(MathF.Max(ay, MathF.Max(by, cy))));
                if (x1 - x0 > 400 || y1 - y0 > 400) continue;   // no car is 16 metres across
                float most = MathF.Max(a.Z, MathF.Max(b.Z, c.Z));
                if (x0 == x1 && y0 == y1) { Put(x0, y0, most); continue; }
                float d = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay);
                for (int x = x0; x <= x1; x++)
                    for (int y = y0; y <= y1; y++)
                    {
                        if (MathF.Abs(d) < 1e-9f) { Put(x, y, most); continue; }
                        var (px, py) = (x + 0.5f - ax, y + 0.5f - ay);
                        float s = (px * (cy - ay) - (cx - ax) * py) / d, t = ((bx - ax) * py - px * (by - ay)) / d;
                        if (s >= -0.02f && t >= -0.02f && s + t <= 1.02f) Put(x, y, a.Z + s * (b.Z - a.Z) + t * (c.Z - a.Z));
                    }
            }
        return map;
    }
}
