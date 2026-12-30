using System.Numerics;
using HelixToolkit.SharpDX.Core;
using V = SharpDX.Vector3;

namespace GTA6TechStudio.Services.Render;

/// <summary>A hole in the workshop's floor, along x and z.</summary>
public readonly record struct Pit(Vector2 Lo, Vector2 Hi);

/// <summary>
/// The workshop a car is rendered in: a polished floor, honeycomb tubes on the ceiling, a ribbed wall with the app's sign over a lit bench, wheels on
/// the walls, and windows onto the coast after sunset. All of it is made here; the floor is at 0 and the car stands in the middle, its front to -z.
/// </summary>
internal static class Workshop
{
    private const float U0 = 0.09f, U1 = 0.91f, V0 = 0.2f, V1 = 0.8f;   // of the logo: inside its round corners

    private static readonly Lazy<TextureModel?> Logo = new(() =>
    {
        try { return new TextureModel(new MemoryStream(File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Assets", "logo.png"))), false); }
        catch (Exception ex) { App.Log($"workshop: the logo: {ex.Message}"); return null; }
    });
    private static readonly Lazy<TextureModel> Coast = new(() => Paint(1024, 340, CoastAt, 4));
    private static readonly Lazy<TextureModel> Screen = new(() => Paint(256, 144, ScreenAt));

    private static Look Solid(float r, float g, float b, float rough, float metal = 0, float coat = 0) => new(new Vector4(r, g, b, 1), rough, metal, coat);
    private static Look Light(float r, float g, float b) => new(Vector4.One, Glow: new Vector3(r, g, b), Flags: LookFlags.Tube);

    /// <summary>The bench's screen, for others.</summary>
    public static TextureModel Curves => Screen.Value;

    /// <summary>A car's size to half a metre: a room for each centimetre would be a new one for each change.</summary>
    public static Vector3 Stepped(Vector3 car) => new(MathF.Ceiling(car.X * 2) / 2, MathF.Ceiling(car.Y * 2) / 2, MathF.Ceiling(car.Z * 2) / 2);

    /// <summary>From the middle to the walls, and how high the room is, for a car of that size.</summary>
    public static Vector3 Half(Vector3 car) => new(MathF.Max(6.4f, car.X / 2 + 4.6f), MathF.Max(4.5f, car.Y + 2.2f), MathF.Max(7.6f, car.Z / 2 + 4.6f));

    /// <param name="car">how wide, high and long the car is</param>
    /// <param name="edge">whether a line of light runs around it in the floor</param>
    public static RoomPlan Make(Vector3 car, IReadOnlyList<Pit>? pits = null, bool edge = true)
    {
        var half = Half(car);
        var (hx, top, hz) = (half.X, half.Y, half.Z);
        var things = new List<Placed>();
        MeshBuilder New() => new(true, true);
        void Put(MeshBuilder m, Look look) { if (m.Positions.Count > 0) things.Add(new Placed(m.ToMesh(), Matrix4x4.Identity, look)); }
        static V P(float x, float y, float z) => new(x, y, z);
        static void Box(MeshBuilder m, float x0, float x1, float y0, float y1, float z0, float z1) => m.AddBox(P((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2), x1 - x0, y1 - y0, z1 - z0);
        static void Quad(MeshBuilder m, V a, V b, V c, V d) => m.AddQuad(a, b, c, d, new(0, 1), new(1, 1), new(1, 0), new(0, 0));

        // ---- the floor, but for its pits, and the ceiling ----
        var floor = New();
        var xs = new SortedSet<float> { -hx, hx };
        var zs = new SortedSet<float> { -hz, hz };
        foreach (var p in pits ?? Array.Empty<Pit>()) { xs.Add(p.Lo.X); xs.Add(p.Hi.X); zs.Add(p.Lo.Y); zs.Add(p.Hi.Y); }
        foreach (var (x0, x1) in xs.Zip(xs.Skip(1)))
            foreach (var (z0, z1) in zs.Zip(zs.Skip(1)))
                if (pits?.Any(p => x0 >= p.Lo.X && x1 <= p.Hi.X && z0 >= p.Lo.Y && z1 <= p.Hi.Y) != true)
                    Quad(floor, P(x0, 0, z1), P(x1, 0, z1), P(x1, 0, z0), P(x0, 0, z0));
        Put(floor, new Look(new Vector4(0.020f, 0.021f, 0.024f, 1), 0.16f, Flags: LookFlags.Floor));
        var ceiling = New();
        Quad(ceiling, P(-hx, top, -hz), P(hx, top, -hz), P(hx, top, hz), P(-hx, top, hz));
        var beams = New();
        for (float z = -hz + 1.1f; z < hz; z += 2.2f) Box(beams, -hx, hx, top - 0.2f, top, z - 0.07f, z + 0.07f);
        Put(ceiling, Solid(0.012f, 0.012f, 0.014f, 0.8f));
        Put(beams, Solid(0.02f, 0.02f, 0.023f, 0.5f, 0.5f));
        var ducts = New();
        foreach (int side in new[] { -1, 1 }) ducts.AddCylinder(P(side * (hx - 0.9f), top - 0.45f, -hz), P(side * (hx - 0.9f), top - 0.45f, hz), 0.46, 28);
        Put(ducts, Solid(0.30f, 0.31f, 0.33f, 0.42f, 1));

        // ---- the honeycomb of tubes ----
        float tx = MathF.Max(2.5f, car.X / 2 + 1.5f), tz = MathF.Max(3.7f, car.Z / 2 + 1.3f), ty = top - 0.55f;
        const float cell = 0.66f;
        var bars = New();
        var had = new HashSet<(int, int)>();
        for (int i = -12; i <= 12; i++)
            for (int j = -24; j <= 24; j++)
            {
                float cx = 1.5f * cell * i, cz = MathF.Sqrt(3) * cell * (j + (i & 1) * 0.5f);
                if (MathF.Abs(cx) > tx || MathF.Abs(cz) > tz) continue;
                for (int k = 0; k < 6; k++)
                {
                    V At(int n) => P(cx + cell * MathF.Cos(n * MathF.PI / 3), ty, cz + cell * MathF.Sin(n * MathF.PI / 3));
                    V a = At(k), b = At(k + 1), m = (a + b) / 2, along = V.Normalize(b - a);
                    if (had.Add(((int)MathF.Round(m.X * 50), (int)MathF.Round(m.Z * 50)))) bars.AddBox(m, along, V.Cross(V.UnitY, along), cell * 0.95, 0.075, 0.035);
                }
            }
        Put(bars, Light(13, 12.8f, 12.4f));

        // ---- the walls: ribbed behind the car, a shutter before it, windows to the left ----
        var wall = New();
        Quad(wall, P(hx, 0, hz), P(-hx, 0, hz), P(-hx, top, hz), P(hx, top, hz));
        Quad(wall, P(-hx, 0, -hz), P(hx, 0, -hz), P(hx, top, -hz), P(-hx, top, -hz));
        Quad(wall, P(hx, 0, -hz), P(hx, 0, hz), P(hx, top, hz), P(hx, top, -hz));
        const float sill = 0.75f;
        float lintel = top - 0.8f, end = hz - 1.1f;
        void Left(float y0, float y1, float z0, float z1) => Quad(wall, P(-hx, y0, z1), P(-hx, y0, z0), P(-hx, y1, z0), P(-hx, y1, z1));
        Left(0, sill, -hz, hz); Left(lintel, top, -hz, hz); Left(sill, lintel, -hz, -end); Left(sill, lintel, end, hz);
        Put(wall, Solid(0.016f, 0.017f, 0.020f, 0.6f));

        var ribs = New();
        const float step = 0.15f, ribTop = 3.55f;
        for (float x = -hx + step / 2; x < hx; x += step)
        {
            Box(ribs, x - 0.042f, x + 0.042f, 0, ribTop, hz - 0.05f, hz);
            if (MathF.Abs(x) > 2.55f) Box(ribs, x - 0.042f, x + 0.042f, 0, ribTop, -hz, -hz + 0.05f);
        }
        for (float z = -hz + step / 2; z < hz; z += step) Box(ribs, hx - 0.05f, hx, 0, ribTop, z - 0.042f, z + 0.042f);
        Put(ribs, Solid(0.035f, 0.036f, 0.041f, 0.38f, 0.4f));
        var shutter = New();
        for (float y = 0; y < 3.15f; y += 0.12f) Box(shutter, -2.3f, 2.3f, y + 0.008f, y + 0.112f, -hz, -hz + 0.04f);
        Put(shutter, Solid(0.09f, 0.093f, 0.10f, 0.35f, 0.8f));

        var frame = New();
        Box(frame, -hx - 0.02f, -hx + 0.08f, sill - 0.05f, sill, -end, end);
        Box(frame, -hx - 0.02f, -hx + 0.08f, lintel, lintel + 0.05f, -end, end);
        int panes = (int)MathF.Round(end * 2 / 1.9f);
        for (int i = 0; i <= panes; i++) { float z = -end + 2 * end * i / panes; Box(frame, -hx - 0.02f, -hx + 0.08f, sill, lintel, z - 0.03f, z + 0.03f); }
        Put(frame, Solid(0.02f, 0.02f, 0.022f, 0.35f, 0.8f));
        var coast = New();
        // it is far away: what is seen of it moves with the eye less than the wall does
        Quad(coast, P(-hx - 5, -1.6f, hz + 8), P(-hx - 5, -1.6f, -hz - 8), P(-hx - 5, 6.6f, -hz - 8), P(-hx - 5, 6.6f, hz + 8));
        Put(coast, new Look(Vector4.One, Glow: new Vector3(0.75f), Flags: LookFlags.Unlit, Picture: Coast.Value));

        // ---- lines of light: about the shutter, along the walls, in the floor ----
        var orange = New();
        var pink = New();
        Box(orange, -2.42f, -2.38f, 0, 3.26f, -hz, -hz + 0.06f); Box(orange, 2.38f, 2.42f, 0, 3.26f, -hz, -hz + 0.06f); Box(orange, -2.42f, 2.42f, 3.22f, 3.26f, -hz, -hz + 0.06f);
        Box(orange, hx - 0.07f, hx, ribTop, ribTop + 0.035f, -hz, hz);
        Box(pink, -hx, hx, ribTop, ribTop + 0.035f, hz - 0.07f, hz);
        if (edge)
        {
            float ex = car.X / 2 + 0.85f, ez = car.Z / 2 + 0.85f;
            foreach (int side in new[] { -1, 1 }) Box(side < 0 ? pink : orange, side * ex - 0.014f, side * ex + 0.014f, -0.01f, 0.003f, -ez, ez);
            Box(orange, -ex, ex, -0.01f, 0.003f, -ez - 0.014f, -ez + 0.014f);
            Box(pink, -ex, ex, -0.01f, 0.003f, ez - 0.014f, ez + 0.014f);
        }
        // tall tubes at the corners, which run along the sides of the car
        var tall = New();
        foreach (float z in new[] { -1f, 1f })
        {
            Box(tall, hx - 0.12f, hx - 0.06f, 0.35f, 3.1f, z * (hz - 1.7f) - 0.03f, z * (hz - 1.7f) + 0.03f);
            Box(tall, -hx + 0.02f, -hx + 0.08f, 0.35f, lintel, z * (end + 0.35f) - 0.03f, z * (end + 0.35f) + 0.03f);
        }
        Put(tall, Light(9, 8.8f, 8.6f));
        Put(orange, Light(5.5f, 1.55f, 0.18f));
        Put(pink, Light(5.0f, 0.42f, 1.5f));

        // ---- the sign, light around it from behind ----
        const float sy = 2.62f, sw = 2.3f, sh = sw * (V1 - V0) / (U1 - U0);
        var halo = New();
        Box(halo, -sw / 2 - 0.05f, sw / 2 + 0.05f, sy - sh / 2 - 0.05f, sy + sh / 2 + 0.05f, hz - 0.10f, hz - 0.06f);
        Put(halo, Light(4.2f, 0.45f, 1.5f));
        var board = New();
        Box(board, -sw / 2 - 0.02f, sw / 2 + 0.02f, sy - sh / 2 - 0.02f, sy + sh / 2 + 0.02f, hz - 0.15f, hz - 0.10f);
        Put(board, Solid(0.01f, 0.01f, 0.012f, 0.3f));
        var sign = New();
        sign.AddQuad(P(sw / 2, sy - sh / 2, hz - 0.153f), P(-sw / 2, sy - sh / 2, hz - 0.153f), P(-sw / 2, sy + sh / 2, hz - 0.153f), P(sw / 2, sy + sh / 2, hz - 0.153f), new(U0, V1), new(U1, V1), new(U1, V0), new(U0, V0));
        if (Logo.Value is { } logo) Put(sign, new Look(Vector4.One, Glow: new Vector3(1.1f), Flags: LookFlags.Unlit, Picture: logo));

        // ---- the bench along that wall ----
        MeshBuilder doors = New(), dark = New(), steel = New(), warm = New(), shelf = New(), red = New();
        float bx = hx - 0.7f;
        Box(dark, -bx, bx, 0.02f, 0.86f, hz - 0.58f, hz - 0.05f);
        int count = (int)(2 * bx / 0.82f);
        for (int i = 0; i < count; i++)
        {
            float x0 = -bx + 2 * bx * i / count + 0.008f, x1 = -bx + 2 * bx * (i + 1) / count - 0.008f, zf = hz - 0.61f;
            if (i % 3 == 1)
                for (int k = 0; k < 4; k++) { float y = 0.1f + k * 0.19f; Box(red, x0, x1, y + 0.006f, y + 0.184f, zf, zf + 0.04f); Box(steel, x0 + 0.08f, x1 - 0.08f, y + 0.142f, y + 0.158f, zf - 0.022f, zf); }
            else { Box(doors, x0, x1, 0.1f, 0.855f, zf, zf + 0.04f); Box(steel, x1 - 0.07f, x1 - 0.055f, 0.45f, 0.75f, zf - 0.025f, zf); }
        }
        Box(steel, -bx, bx, 0.86f, 0.9f, hz - 0.65f, hz - 0.05f);
        foreach (int side in new[] { -1, 1 })
        {
            float a = side < 0 ? -bx : 1.55f, b = side < 0 ? -1.55f : bx;
            Box(shelf, a, b, 1.52f, 1.555f, hz - 0.36f, hz - 0.05f);
            Box(warm, a + 0.05f, b - 0.05f, 1.505f, 1.52f, hz - 0.30f, hz - 0.27f);
        }
        Put(dark, Solid(0.012f, 0.012f, 0.013f, 0.6f));
        Put(doors, Solid(0.045f, 0.047f, 0.053f, 0.32f, 0.3f, 0.5f));
        Put(red, Solid(0.50f, 0.095f, 0.012f, 0.35f, 0.1f, 0.7f));
        Put(steel, Solid(0.56f, 0.57f, 0.60f, 0.28f, 1));
        Put(shelf, Solid(0.06f, 0.062f, 0.07f, 0.4f, 0.6f));
        Put(warm, Light(9, 7.4f, 5.4f));
        // what stands on it
        var random = new Random(6);
        var cans = Enumerable.Range(0, 4).Select(_ => New()).ToArray();
        foreach (float y in new[] { 0.9f, 1.555f })
            for (float x = -bx + 0.3f; x < bx - 0.2f; x += 0.2f + (float)random.NextDouble() * 0.8f)
            {
                if (y > 1 && MathF.Abs(x) < 1.65f || MathF.Abs(x - 3.1f) < 0.5f && y < 1) continue;
                var to = cans[random.Next(4)];
                float h = 0.12f + (float)random.NextDouble() * 0.16f, r = 0.035f + (float)random.NextDouble() * 0.03f, z = hz - 0.2f - (y > 1 ? 0 : (float)random.NextDouble() * 0.16f);
                if (random.Next(3) == 0) Box(to, x - r * 2.4f, x + r * 2.4f, y, y + h, z - r * 1.4f, z + r * 1.4f);
                else to.AddCylinder(P(x, y, z), P(x, y + h, z), r * 2, 18, true, true);
            }
        Put(cans[0], Solid(0.34f, 0.34f, 0.35f, 0.3f, 0, 0.5f)); Put(cans[1], Solid(0.42f, 0.08f, 0.015f, 0.3f, 0, 0.6f)); Put(cans[2], Solid(0.03f, 0.032f, 0.036f, 0.3f, 0, 0.6f)); Put(cans[3], Solid(0.5f, 0.52f, 0.55f, 0.25f, 1));
        var monitor = New();
        Box(monitor, 2.76f, 3.44f, 1.0f, 1.42f, hz - 0.38f, hz - 0.35f); Box(monitor, 3.06f, 3.14f, 0.9f, 1.1f, hz - 0.35f, hz - 0.32f); Box(monitor, 2.95f, 3.25f, 0.9f, 0.912f, hz - 0.44f, hz - 0.24f);
        Put(monitor, Solid(0.012f, 0.012f, 0.013f, 0.3f));
        var screen = New();
        Quad(screen, P(3.43f, 1.01f, hz - 0.383f), P(2.77f, 1.01f, hz - 0.383f), P(2.77f, 1.41f, hz - 0.383f), P(3.43f, 1.41f, hz - 0.383f));
        Put(screen, new Look(Vector4.One, Glow: new Vector3(1.6f), Flags: LookFlags.Unlit, Picture: Screen.Value));

        // ---- wheels on the walls ----
        MeshBuilder tyres = New(), rims = New(), rims2 = New();
        for (int i = 0; i < 3; i++)
            foreach (int side in new[] { -1, 1 }) Wheel(tyres, i % 2 == 0 ? rims : rims2, P(side * (1.95f + i * 0.86f), 2.62f, hz - 0.18f), new Vector3(0, 0, -1), i + (side + 1));
        for (int i = 0; i < 6; i++)
            for (int k = 0; k < 2; k++) Wheel(tyres, (i + k) % 2 == 0 ? rims : rims2, P(hx - 0.18f, 1.45f + k * 0.95f, -3.2f + i * 0.95f), new Vector3(-1, 0, 0), i + k);
        Put(tyres, Solid(0.018f, 0.018f, 0.019f, 0.75f));
        Put(rims, Solid(0.62f, 0.63f, 0.66f, 0.22f, 1));
        Put(rims2, Solid(0.55f, 0.27f, 0.10f, 0.24f, 1));

        // ---- two chests on wheels by the right wall, under them ----
        MeshBuilder chest = New(), lines = New();
        foreach (float z in new[] { -2.6f, 0.9f })
        {
            Box(chest, hx - 0.62f, hx - 0.1f, 0.12f, 0.92f, z - 0.55f, z + 0.55f);
            Box(lines, hx - 0.66f, hx - 0.08f, 0.92f, 0.95f, z - 0.58f, z + 0.58f);
            for (int k = 0; k < 5; k++) Box(lines, hx - 0.645f, hx - 0.62f, 0.235f + k * 0.15f, 0.25f + k * 0.15f, z - 0.48f, z + 0.48f);
            foreach (float dz in new[] { -0.42f, 0.42f }) foreach (float dx in new[] { 0.18f, 0.54f }) lines.AddCylinder(P(hx - dx, 0.06f, z + dz - 0.02f), P(hx - dx, 0.06f, z + dz + 0.02f), 0.12, 16, true, true);
        }
        Put(chest, Solid(0.42f, 0.07f, 0.01f, 0.35f, 0.1f, 0.8f));
        Put(lines, Solid(0.4f, 0.41f, 0.43f, 0.3f, 1));

        var glints = new List<Glint>
        {
            new(P2(0, sy, hz - 0.9f), 5, new Vector3(0.9f, 0.12f, 0.34f)),
            new(P2(-3.4f, 1.35f, hz - 0.5f), 3.2f, new Vector3(0.75f, 0.58f, 0.40f)), new(P2(3.4f, 1.35f, hz - 0.5f), 3.2f, new Vector3(0.75f, 0.58f, 0.40f)),
            new(P2(0, 2.6f, -hz + 0.7f), 5, new Vector3(0.9f, 0.30f, 0.05f)), new(P2(hx - 0.7f, 3.0f, 0), 6, new Vector3(1.0f, 0.42f, 0.12f)),
            new(P2(-hx + 0.8f, 2.2f, 0), 7, new Vector3(0.75f, 0.28f, 0.55f)),
        };
        return new RoomPlan(things, new Vector3(-hx, 0, -hz), new Vector3(hx, top, hz), new Vector3(tx, ty, tz), glints);
    }

    private static Vector3 P2(float x, float y, float z) => new(x, y, z);

    /// <summary>A wheel that shows its face towards <paramref name="face"/>.</summary>
    private static void Wheel(MeshBuilder tyre, MeshBuilder rim, V at, Vector3 face, int kind)
    {
        var f = new V(face.X, face.Y, face.Z);
        var side = V.Cross(V.UnitY, f);
        const int n = 40;
        // round about the axle, from the inner edge of the tyre's face to its tread
        void Turn(MeshBuilder m, params (float R, float Out)[] line)
        {
            var points = new List<V>();
            var normals = new List<V>();
            var uv = new List<SharpDX.Vector2>();
            for (int s = 0; s + 1 < line.Length; s++)
                for (int i = 0; i < n; i++)
                {
                    V At(int k, (float R, float Out) p) { var (sin, cos) = MathF.SinCos(k * 2 * MathF.PI / n); return at + (side * cos + V.UnitY * sin) * p.R + f * p.Out; }
                    m.AddQuad(At(i, line[s]), At(i, line[s + 1]), At(i + 1, line[s + 1]), At(i + 1, line[s]));
                }
        }
        Turn(tyre, (0.235f, 0.085f), (0.262f, 0.115f), (0.315f, 0.11f), (0.334f, 0.085f), (0.334f, -0.1f));
        Turn(rim, (0.205f, 0.02f), (0.222f, 0.088f), (0.238f, 0.095f), (0.243f, 0.08f));
        Turn(tyre, (0.001f, -0.02f), (0.215f, -0.02f));
        int spokes = 5 + kind % 3 * 2;
        for (int i = 0; i < spokes; i++)
        {
            var (sin, cos) = MathF.SinCos(i * 2 * MathF.PI / spokes + 0.3f);
            var way = V.Normalize((side * cos + V.UnitY * sin) * 0.2f + f * 0.018f);
            foreach (float off in kind % 2 == 0 ? new[] { 0f } : new[] { -0.02f, 0.02f })
                rim.AddBox(at + (side * cos + V.UnitY * sin) * 0.125f + f * 0.05f + V.Cross(f, way) * off, way, V.Normalize(V.Cross(f, way)), 0.2, kind % 2 == 0 ? 0.045 : 0.02, 0.03);
        }
        rim.AddCylinder(at, at + f * 0.075f, 0.085, 24, true, true);
    }

    // ---------- the painted pictures ----------

    /// <param name="blur">how far out of focus it is, in pixels</param>
    private static TextureModel Paint(int width, int height, Func<float, float, Vector3> at, int blur = 0)
    {
        var pixels = new byte[width * height * 4];
        Parallel.For(0, height, y =>
        {
            for (int x = 0; x < width; x++)
            {
                // four points a pixel: edges are smooth
                var c = Vector3.Zero;
                for (int k = 0; k < 4; k++) c += at((x + 0.25f + (k & 1) * 0.5f) / width, (y + 0.25f + (k >> 1) * 0.5f) / height);
                c = Vector3.Clamp(c / 4, Vector3.Zero, Vector3.One) * 255;
                int i = (y * width + x) * 4;
                (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]) = ((byte)c.Z, (byte)c.Y, (byte)c.X, 255);
            }
        });
        // two rounds of means along each side are near enough a lens's blur
        for (int round = 0; round < (blur > 0 ? 4 : 0); round++)
        {
            var from = (byte[])pixels.Clone();
            bool across = round % 2 == 0;
            Parallel.For(0, height, y =>
            {
                for (int x = 0; x < width; x++)
                    for (int k = 0; k < 3; k++)
                    {
                        int sum = 0;
                        for (int s = -blur; s <= blur; s++) sum += from[((across ? y : Math.Clamp(y + s, 0, height - 1)) * width + (across ? Math.Clamp(x + s, 0, width - 1) : x)) * 4 + k];
                        pixels[(y * width + x) * 4 + k] = (byte)(sum / (2 * blur + 1));
                    }
            });
        }
        return new TextureModel(pixels, SharpDX.DXGI.Format.B8G8R8A8_UNorm, width, height);
    }

    private static float Hash(int a, int b = 0) { unchecked { uint h = (uint)(a * 374761393 + b * 668265263); h = (h ^ (h >> 13)) * 1274126177; return ((h ^ (h >> 16)) & 0xFFFFFF) / 16777216f; } }

    /// <summary>The coast after sunset, in screen colours: towers with lit windows over the water, palms before them.</summary>
    private static Vector3 CoastAt(float u, float v)
    {
        const float sea = 0.66f;
        float x = u * 3;
        static Vector3 Sky(float t)
        {
            // from the water up
            (float At, Vector3 C)[] c = { (0, new(1.0f, 0.56f, 0.24f)), (0.16f, new(0.93f, 0.33f, 0.32f)), (0.38f, new(0.62f, 0.18f, 0.44f)), (0.66f, new(0.25f, 0.11f, 0.36f)), (1, new(0.06f, 0.05f, 0.17f)) };
            int i = 0;
            while (i < c.Length - 2 && t > c[i + 1].At) i++;
            float k = Math.Clamp((t - c[i].At) / (c[i + 1].At - c[i].At), 0, 1);
            return Vector3.Lerp(c[i].C, c[i + 1].C, k * k * (3 - 2 * k));
        }
        // the towers: how high one is at x, in two rows, and its windows
        static bool Tower(float x, float up, int row, out Vector3 colour)
        {
            float wide = row == 0 ? 0.075f : 0.115f;
            int n = (int)MathF.Floor(x / wide + row * 0.37f);
            float inside = x / wide + row * 0.37f - n, h = Hash(n, row), high = (row == 0 ? 0.12f : 0.05f) + h * h * (row == 0 ? 0.34f : 0.20f), gap = 0.05f + 0.18f * Hash(n, row + 7);
            colour = default;
            if (Hash(n, row + 3) < 0.18f || inside < gap * 0.5f || inside > 1 - gap * 0.5f || up > high) return false;
            colour = row == 0 ? new Vector3(0.20f, 0.09f, 0.25f) : new Vector3(0.09f, 0.05f, 0.14f);
            int wx = (int)(inside * (row == 0 ? 7 : 9)), wy = (int)(up * 95);
            float fx = inside * (row == 0 ? 7 : 9) - wx, fy = up * 95 - wy;
            if (fx is > 0.25f and < 0.8f && fy is > 0.25f and < 0.7f && Hash(wx + n * 31, wy + row * 97) > 0.72f)
                colour = Hash(wx * 7 + n, wy * 3) switch { > 0.85f => new(0.95f, 0.35f, 0.65f), > 0.3f => new(1f, 0.76f, 0.42f), _ => new(0.55f, 0.75f, 0.95f) };
            return true;
        }
        Vector3 Far(float up)
        {
            var c = Sky(up / sea);
            // the sun, half down
            float dx = (x - 1.72f) * 0.98f, dy = up * 1.0f - 0.015f, d = MathF.Sqrt(dx * dx + dy * dy);
            c = Vector3.Lerp(c, new Vector3(1, 0.62f, 0.28f), 0.7f * MathF.Exp(-d * 5));
            if (d < 0.085f) c = new Vector3(1, 0.86f, 0.5f);
            if (Tower(x, up, 0, out var t0)) c = Vector3.Lerp(t0, c, 0.22f);
            if (Tower(x + 5, up, 1, out var t1)) c = t1;
            return c;
        }
        Vector3 colour;
        if (v < sea) colour = Far(sea - v);
        else
        {
            // the water has it upside down, drawn out and darker
            float down = v - sea, wave = MathF.Sin(down * 900 + MathF.Sin(x * 60) * 2) * 0.004f + MathF.Sin(x * 160 + down * 300) * 0.002f;
            colour = Far(MathF.Max(0.001f, down * 1.5f + wave * (1 + down * 14))) * (0.62f - down * 0.9f);
        }
        // the palms
        for (int i = 0; i < 9; i++)
        {
            float px = 0.12f + i * 0.345f + Hash(i, 51) * 0.16f, high = 0.34f + Hash(i, 52) * 0.2f, lean = (Hash(i, 53) - 0.5f) * 0.12f, foot = 0.98f, up = (foot - v) / high;
            if (up is < 0 or > 1.35f || MathF.Abs(x - px) > 0.3f) continue;
            float trunk = px + lean * up * up;
            if (up <= 1 && MathF.Abs(x - trunk) < 0.0075f - 0.003f * up) return new Vector3(0.028f, 0.016f, 0.045f);
            float qx = x - px - lean, qy = (foot - high) - v;
            for (int k = 0; k < 11; k++)
            {
                float a = -0.5f + k * (MathF.PI + 1) / 10 + (Hash(i, k + 60) - 0.5f) * 0.25f, reach = 0.095f + 0.035f * Hash(i, k + 80);
                float along = qx * MathF.Cos(a) + qy * MathF.Sin(a);
                if (along < 0 || along > reach) continue;
                float t = along / reach, sag = -0.055f * t * t, ax = MathF.Cos(a) * along, ay = MathF.Sin(a) * along + sag;
                float thick = 0.017f * MathF.Sin(MathF.Min(t * 1.15f + 0.06f, 1) * MathF.PI) * (0.55f + 0.45f * MathF.Abs(MathF.Sin(along * 420)));
                if (MathF.Abs(qx - ax) + MathF.Abs(qy - ay) < thick) return new Vector3(0.028f, 0.016f, 0.045f);
            }
        }
        return colour;
    }

    /// <summary>The bench's screen: a power and a torque curve.</summary>
    private static Vector3 ScreenAt(float u, float v)
    {
        var c = new Vector3(0.03f, 0.04f, 0.06f);
        if (u is > 0.08f and < 0.95f && v is > 0.1f and < 0.88f)
        {
            float gx = (u - 0.08f) / 0.87f * 8, gy = (v - 0.1f) / 0.78f * 5;
            if (gx - MathF.Floor(gx) < 0.03f || gy - MathF.Floor(gy) < 0.04f) c = new Vector3(0.10f, 0.13f, 0.17f);
            float x = gx / 8, torque = 0.55f + 0.32f * MathF.Sin(x * 2.5f + 0.25f), power = 0.12f + 0.8f * MathF.Sin(MathF.Min(x * 1.75f, 1.75f));
            float y = 1 - gy / 5;
            if (MathF.Abs(y - torque) < 0.013f) c = new Vector3(1f, 0.5f, 0.12f);
            if (MathF.Abs(y - power) < 0.013f) c = new Vector3(0.35f, 0.75f, 1f);
        }
        return c;
    }
}
