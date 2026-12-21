using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using V = SharpDX.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>
/// The dyno cell in 3D: a car with its tyres between pairs of rollers let into the floor, strapped down, a fan before it. The wheels, the rollers,
/// the fan and the car's body move with a <see cref="DynoRun"/>. The models are in the viewer's space (y up, a car's front towards -z).
/// </summary>
public sealed class DynoRoom
{
    private sealed record Wheel(V Centre, float Radius, GroupModel3D Model);
    private sealed record Drum(V Centre, GroupModel3D Model);

    private readonly Viewport3DX _viewport;
    private readonly Studio.Rig _rig;
    private readonly List<Element3D> _own = new();
    private readonly List<Wheel> _wheels = new();
    private readonly List<Drum> _drums = new();
    private GroupModel3D? _body, _blades;
    private V _fan, _rear;
    private float _drum = 0.16f, _blade, _lean, _shake;

    public SDX.BoundingBox Bounds { get; private set; }
    /// <summary>The tyres' radius on the model, in metres; null when it has no wheels.</summary>
    public float? Tyre { get; private set; }

    public DynoRoom(Viewport3DX viewport)
    {
        _viewport = viewport;
        _rig = Studio.Light(viewport, 5);
    }

    public void Clear()
    {
        foreach (var item in _own) _viewport.Items.Remove(item);
        _own.Clear();
        _wheels.Clear();
        _drums.Clear();
        _body = _blades = null;
        Tyre = null;
    }

    private static SDX.Color4 C(float r, float g, float b) => new(r, g, b, 1);

    private static MeshGeometryModel3D Model(MeshBuilder m, Material material) => new() { Geometry = m.ToMesh(), Material = material, CullMode = SDX.Direct3D11.CullMode.Back };

    private void Add(Element3D item) { _own.Add(item); _viewport.Items.Add(item); }

    /// <summary>Pieces that aren't painted though their shader has the paint's colour: the inside, the running gear.</summary>
    private static readonly string[] Trim =
    {
        "interior", "seat", "doorcard", "dial", "steering", "engine", "exhaust", "strut", "shock", "suspension", "radiator", "archliner", "wiper", "aerial", "brake", "gas",
        "handbrake", "shifter", "driveshaft", "chassis", "axle", "clutch",
    };

    /// <summary>How a car's piece shines, by what it is called and how it is drawn. On a converted car (<paramref name="converted"/>)
    /// the arch liners' bones carry painted kit.</summary>
    public static PBRMaterial CarMaterial(ViewMesh mesh, ViewMaterial m, SDX.Color4? paint, bool converted = false)
    {
        string piece = mesh.Piece.ToLowerInvariant();
        if (mesh.Transparent)
        {
            var glass = Studio.Material(m, 0.05f);
            glass.ReflectanceFactor = 0.9;
            return glass;
        }
        if (piece.StartsWith("wheel "))
            return m.Factor.Red > 0.15f ? Studio.Material(m, 0.28f, 0.85f) : Studio.Material(m, 0.82f);
        if (piece.Contains("light") || piece.Contains("indicator"))
        {
            // the lenses, in the lamp's colour, and the reflectors behind them
            if (!piece.Contains("glass")) return Studio.Material(C(0.30f, 0.31f, 0.33f), 0.3f, 0.6f);
            var lens = piece.Contains("brake") || piece.Contains("tail") || piece.Contains("bootlight") ? C(0.30f, 0.010f, 0.010f)
                : piece.Contains("indicator") ? C(0.42f, 0.15f, 0.02f) : C(0.30f, 0.32f, 0.35f);
            return Studio.Material(lens, 0.06f, 0, 1f);
        }
        // the paint's shaders have the car's colour and no picture
        if (m.BaseColorImage == null && paint == m.Factor)
            return Trim.Any(t => piece.Contains(t) && !(converted && t == "archliner")) ? Studio.Material(C(0.022f, 0.023f, 0.025f), 0.6f) : Studio.Material(m, 0.26f, 0.25f, 1f);
        // a plain white piece has lost its picture
        return m.BaseColorImage == null && m.Factor.Red > 0.8f && m.Factor.Green > 0.8f ? Studio.Material(C(0.35f, 0.36f, 0.38f), 0.3f, 0.5f) : Studio.Material(m, 0.5f, 0.05f);
    }

    /// <summary>Puts a car on the rollers.</summary>
    public void Show(ViewScene car, bool converted = false)
    {
        Clear();
        var wheelMeshes = car.Meshes.Where(m => m.Piece.StartsWith("wheel ", StringComparison.OrdinalIgnoreCase) && m.Geometry.Positions?.Count > 0).ToList();
        // the colour most of the body's surface has
        var paint = car.Meshes.Where(m => !wheelMeshes.Contains(m) && car.Materials[m.MaterialIndex].BaseColorImage == null)
            .GroupBy(m => car.Materials[m.MaterialIndex].Factor).OrderByDescending(g => g.Sum(m => m.Triangles)).Select(g => (SDX.Color4?)g.Key).FirstOrDefault();

        MeshGeometryModel3D Piece(ViewMesh mesh) => new()
        {
            Geometry = mesh.Geometry, Material = CarMaterial(mesh, car.Materials[mesh.MaterialIndex], paint, converted), IsTransparent = mesh.Transparent, IsThrowingShadow = !mesh.Transparent,
            CullMode = car.Materials[mesh.MaterialIndex].DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back,
        };

        // rims and tyres at one place are one wheel
        foreach (var mesh in wheelMeshes.OrderByDescending(m => m.Geometry.Bound.Maximum.Y - m.Geometry.Bound.Minimum.Y))
        {
            var box = mesh.Geometry.Bound;
            var centre = (box.Minimum + box.Maximum) / 2;
            var at = _wheels.FirstOrDefault(w => Math.Abs(w.Centre.Z - centre.Z) < 0.2f && Math.Abs(w.Centre.X - centre.X) < 0.45f);
            if (at == null) _wheels.Add(at = new(centre, (box.Maximum.Y - box.Minimum.Y) / 2, new GroupModel3D()));
            at.Model.Children.Add(Piece(mesh));
        }
        _body = new GroupModel3D();
        foreach (var mesh in car.Meshes.Except(wheelMeshes)) _body.Children.Add(Piece(mesh));

        var (min, max) = (car.Bounds.Minimum, car.Bounds.Maximum);
        float floor = min.Y, width = max.X - min.X;
        var axles = _wheels.GroupBy(w => MathF.Round(w.Centre.Z / 0.3f)).Select(g => (Z: g.Average(w => w.Centre.Z), Y: g.Average(w => w.Centre.Y), R: g.Max(w => w.Radius))).OrderBy(a => a.Z).ToList();
        if (axles.Count > 0)
        {
            Tyre = _wheels.Max(w => w.Radius);
            _rear = new V(0, axles[^1].Y, axles[^1].Z);
        }
        float r = Tyre ?? 0.33f;
        _drum = 0.5f * r;
        float apart = 0.74f * r;                                                       // from the axle to each of its two rollers
        float below = MathF.Sqrt((r + _drum) * (r + _drum) - apart * apart);           // the rollers' middle under the axle
        if (axles.Count > 0) floor = axles.Average(a => a.Y) - below + _drum - 0.01f;

        // ---- the floor, with a pit across under each axle ----
        const float halfX = 4.6f;
        float front = min.Z - 3.2f, back = max.Z + 2.6f, inner = _wheels.Count > 0 ? _wheels.Min(w => Math.Abs(w.Centre.X)) - 0.28f : 0.4f, outer = width / 2 + 0.28f;
        var concrete = new MeshBuilder();
        var steel = new MeshBuilder();
        var dark = new MeshBuilder();
        var yellow = new MeshBuilder();
        float from = front, hole = apart + _drum + 0.05f;
        void Slab(MeshBuilder to, float x0, float x1, float z0, float z1, float top, float thick)
        {
            if (x1 - x0 > 0.01f && z1 - z0 > 0.01f) to.AddBox(new V((x0 + x1) / 2, top - thick / 2, (z0 + z1) / 2), x1 - x0, thick, z1 - z0);
        }
        foreach (var a in axles)
        {
            Slab(concrete, -halfX, halfX, from, a.Z - hole, floor, 0.1f);
            Slab(concrete, -halfX, -outer, Math.Max(from, a.Z - hole), a.Z + hole, floor, 0.1f);
            Slab(concrete, outer, halfX, Math.Max(from, a.Z - hole), a.Z + hole, floor, 0.1f);
            // the brake between the rollers, under a plate
            Slab(steel, -inner, inner, a.Z - hole, a.Z + hole, floor + 0.012f, 0.05f);
            Slab(dark, -halfX, halfX, a.Z - hole, a.Z + hole, floor - 0.62f, 0.05f);
            Slab(dark, -outer, outer, a.Z - hole - 0.02f, a.Z - hole, floor - 0.02f, 0.6f);
            Slab(dark, -outer, outer, a.Z + hole, a.Z + hole + 0.02f, floor - 0.02f, 0.6f);
            foreach (int side in new[] { -1, 1 })
            {
                // a warning edge about each pit
                float x0 = side < 0 ? -outer : inner, x1 = side < 0 ? -inner : outer;
                Slab(yellow, x0 - 0.05f, x1 + 0.05f, a.Z - hole - 0.06f, a.Z - hole, floor + 0.006f, 0.02f);
                Slab(yellow, x0 - 0.05f, x1 + 0.05f, a.Z + hole, a.Z + hole + 0.06f, floor + 0.006f, 0.02f);
                foreach (int way in new[] { -1, 1 })
                {
                    var centre = new V((x0 + x1) / 2, a.Y - below, a.Z + way * apart);
                    _drums.Add(new(centre, Roller(centre, x1 - x0 - 0.04f, _drum)));
                }
            }
            from = a.Z + hole;
        }
        Slab(concrete, -halfX, halfX, from, back, floor, 0.1f);

        // ---- the walls, seen from inside only ----
        const float high = 3.3f;
        var wall = new MeshBuilder();
        void Panel(V a, V b, V c, V d) => wall.AddQuad(a, b, c, d);
        V P(float x, float y, float z) => new(x, floor + y, z);
        Panel(P(-halfX, 0, back), P(-halfX, 0, front), P(-halfX, high, front), P(-halfX, high, back));
        Panel(P(halfX, 0, front), P(halfX, 0, back), P(halfX, high, back), P(halfX, high, front));
        Panel(P(-halfX, 0, front), P(halfX, 0, front), P(halfX, high, front), P(-halfX, high, front));
        Panel(P(halfX, 0, back), P(-halfX, 0, back), P(-halfX, high, back), P(halfX, high, back));
        void Strip(MeshBuilder to, int side, float y0, float y1, float z0, float z1, float off)
        {
            float x = side * (halfX - off);
            if (side < 0) to.AddQuad(P(x, y0, z1), P(x, y0, z0), P(x, y1, z0), P(x, y1, z1));
            else to.AddQuad(P(x, y0, z0), P(x, y0, z1), P(x, y1, z1), P(x, y1, z0));
        }
        var ribs = new MeshBuilder();
        for (float z = front + 0.6f; z < back; z += 1.2f)
            foreach (int side in new[] { -1, 1 }) Strip(ribs, side, 0, high, z - 0.03f, z + 0.03f, 0.02f);
        // lit strips along the walls, in the app's colours; these too are seen from inside only
        MeshBuilder pink = new(), blue = new();
        Strip(pink, -1, 2.48f, 2.53f, front + 0.2f, back - 0.2f, 0.05f);
        Strip(blue, 1, 2.48f, 2.53f, front + 0.2f, back - 0.2f, 0.05f);

        // ---- the fan ----
        float big = 0.62f;
        _fan = new V(0, floor + 0.95f, min.Z - 1.7f);
        var cage = new MeshBuilder();
        foreach (float ring in new[] { 1f, 0.72f, 0.44f })
            foreach (float z in new[] { -0.17f, 0.17f }) Ring(cage, _fan + new V(0, 0, z), big * ring, ring == 1 ? 0.022f : 0.007f);
        for (int i = 0; i < 12; i++)
        {
            float a = i * MathF.PI / 6;
            var edge = new V(MathF.Cos(a), MathF.Sin(a), 0) * big;
            cage.AddCylinder(_fan + edge + new V(0, 0, 0.17f), _fan + edge * 0.16f + new V(0, 0, 0.2f), 0.012, 6);
            cage.AddCylinder(_fan + edge + new V(0, 0, -0.17f), _fan + edge + new V(0, 0, 0.17f), 0.016, 6);
        }
        foreach (int side in new[] { -1, 1 })
        {
            cage.AddCylinder(new V(side * big, _fan.Y, _fan.Z), new V(side * (big + 0.06f), floor + 0.03f, _fan.Z), 0.05, 10);
            cage.AddBox(new V(side * (big + 0.06f), floor + 0.04f, _fan.Z), 0.1, 0.08, 0.8);
        }
        var blades = new MeshBuilder();
        for (int i = 0; i < 6; i++)
        {
            float a = i * MathF.PI / 3;
            V Out(float t, float by, float z) => new(MathF.Cos(a + t) * by, MathF.Sin(a + t) * by, z);
            V p = Out(0, 0.1f, 0.05f), q = Out(0.62f, 0.1f, -0.05f), s = Out(0.5f, big * 0.93f, -0.07f), u = Out(0, big * 0.93f, 0.06f);
            blades.AddQuad(p, q, s, u);
            blades.AddQuad(u, s, q, p);
        }
        blades.AddCylinder(new V(0, 0, -0.1f), new V(0, 0, 0.12f), 0.22, 20, true, true);
        _blades = new GroupModel3D();
        _blades.Children.Add(Model(blades, Studio.Material(C(0.10f, 0.105f, 0.115f), 0.45f, 0.3f)));

        // ---- straps from the car's ends to the floor, and the operator's desk ----
        var straps = new MeshBuilder();
        var hooks = new MeshBuilder();
        foreach (int end in new[] { -1, 1 })
            foreach (int side in new[] { -1, 1 })
            {
                var on = new V(side * width * 0.24f, floor + 0.3f, end < 0 ? min.Z + 0.45f : max.Z - 0.45f);
                var to = new V(side * (width * 0.5f + 0.25f), floor + 0.03f, end < 0 ? min.Z - 0.95f : max.Z + 0.95f);
                Strap(straps, on, to, 0.045f);
                hooks.AddBox(to, 0.16, 0.05, 0.16);
                hooks.AddBox(V.Lerp(on, to, 0.72f) + new V(0, 0.015f, 0), 0.08, 0.05, 0.12);
            }
        var desk = new MeshBuilder();
        float deskZ = min.Z - 0.9f, deskX = -halfX + 1.0f;
        desk.AddBox(new V(deskX, floor + 0.5f, deskZ), 0.65, 1.0, 1.1);
        desk.AddBox(new V(deskX - 0.12f, floor + 1.4f, deskZ), 0.06, 0.55, 0.95);
        var screen = new MeshBuilder();
        screen.AddBox(new V(deskX - 0.085f, floor + 1.4f, deskZ), 0.01, 0.48, 0.87);

        Add(Model(concrete, Studio.Material(C(0.115f, 0.118f, 0.125f), 0.42f)));
        Add(Model(steel, Studio.Material(C(0.12f, 0.125f, 0.135f), 0.5f, 0.6f)));
        Add(Model(dark, Studio.Material(C(0.02f, 0.02f, 0.022f), 0.9f)));
        Add(Model(yellow, Studio.Material(C(0.80f, 0.45f, 0.02f), 0.55f)));
        var walls = Model(wall, Studio.Material(C(0.055f, 0.06f, 0.07f), 0.7f));
        walls.IsThrowingShadow = false;
        Add(walls);
        Add(Model(ribs, Studio.Material(C(0.04f, 0.043f, 0.05f), 0.5f, 0.4f)));
        Add(Model(pink, Studio.Glow(C(1.0f, 0.16f, 0.42f))));
        Add(Model(blue, Studio.Glow(C(0.10f, 0.55f, 1.0f))));
        Add(Model(cage, Studio.Material(C(0.75f, 0.33f, 0.02f), 0.4f, 0.1f)));
        Add(_blades);
        Add(Model(straps, Studio.Material(C(0.85f, 0.20f, 0.03f), 0.7f)));
        Add(Model(hooks, Studio.Material(C(0.4f, 0.41f, 0.43f), 0.35f, 0.9f)));
        Add(Model(desk, Studio.Material(C(0.10f, 0.012f, 0.014f), 0.35f, 0.2f, 0.6f)));
        Add(Model(screen, Studio.Glow(C(0.10f, 0.30f, 0.42f))));
        foreach (var d in _drums) Add(d.Model);
        foreach (var w in _wheels) Add(w.Model);
        Add(_body);

        Bounds = new SDX.BoundingBox(new V(min.X, floor, min.Z), max);
        Studio.Aim(_rig, (Bounds.Minimum + Bounds.Maximum) / 2, Math.Max(max.Z - min.Z, 4) * 0.8f);
        Move(0, 0, 0, 0, 0, 1);
    }

    /// <summary>A roller of knurled steel: ribs along it, so its turning shows.</summary>
    private static GroupModel3D Roller(V centre, float length, float radius)
    {
        var drum = new MeshBuilder();
        var ribs = new MeshBuilder();
        var half = new V(length / 2, 0, 0);
        drum.AddCylinder(centre - half, centre + half, radius * 0.975, 40, true, true);
        drum.AddCylinder(centre - half * 1.12f, centre + half * 1.12f, radius * 0.3, 16, true, true);
        const int n = 16;
        for (int i = 0; i < n; i++)
        {
            float a = i * 2 * MathF.PI / n;
            var out1 = new V(0, MathF.Cos(a), MathF.Sin(a));
            var along = new V(0, -MathF.Sin(a), MathF.Cos(a)) * radius * 0.07f;
            V p = centre + out1 * radius * 1.003f;
            ribs.AddQuad(p - half - along, p - half + along, p + half + along, p + half - along);
            ribs.AddQuad(p + half - along, p + half + along, p - half + along, p - half - along);
        }
        var g = new GroupModel3D();
        g.Children.Add(Model(drum, Studio.Material(C(0.13f, 0.135f, 0.145f), 0.42f, 0.75f)));
        g.Children.Add(Model(ribs, Studio.Material(C(0.05f, 0.05f, 0.055f), 0.6f, 0.4f)));
        return g;
    }

    private static void Ring(MeshBuilder to, V centre, float radius, float thick)
    {
        const int n = 36;
        V At(int i) => centre + new V(MathF.Cos(i * 2 * MathF.PI / n), MathF.Sin(i * 2 * MathF.PI / n), 0) * radius;
        for (int i = 0; i < n; i++) to.AddCylinder(At(i), At(i + 1), thick, 6);
    }

    private static void Strap(MeshBuilder to, V a, V b, float wide)
    {
        var along = b - a;
        along.Normalize();
        var side = V.Cross(along, V.UnitY);
        side.Normalize();
        var up = V.Cross(side, along) * 0.004f;
        side *= wide / 2;
        to.AddQuad(a - side + up, a + side + up, b + side + up, b - side + up);
        to.AddQuad(b - side - up, b + side - up, a + side - up, a - side - up);
    }

    private static SDX.Matrix Spin(V about, float angle) => SDX.Matrix.Translation(-about) * SDX.Matrix.RotationX(angle) * SDX.Matrix.Translation(about);

    /// <summary>
    /// The moment of a run: how far the rollers have gone (metres), the engine's speed and how hard it pulls (0 to 1, less than 0 when it holds back),
    /// the rollers' speed in m/s, and the seconds since the last moment.
    /// </summary>
    public void Move(double distance, float rpm, float pull, float speed, float dt, float idle)
    {
        foreach (var w in _wheels) w.Model.HxTransform3D = Spin(w.Centre, (float)(-distance / w.Radius % (2 * Math.PI)));
        foreach (var d in _drums) d.Model.HxTransform3D = Spin(d.Centre, (float)(distance / _drum % (2 * Math.PI)));
        _blade += dt * (rpm > 0 ? 9 + Math.Min(speed, 60) * 0.35f : 0);
        if (_blades != null) _blades.HxTransform3D = SDX.Matrix.RotationZ(_blade % (2 * MathF.PI)) * SDX.Matrix.Translation(_fan);
        if (_body == null) return;
        // the body sits back on its springs under load, and shakes with the engine, most at idle and when it pulls from low
        _lean += (Math.Clamp(pull, -0.4f, 1) * 0.011f - _lean) * Math.Min(1, dt * 5);
        _shake += dt * Math.Clamp(rpm / 60, 0, 16) * 2 * MathF.PI;
        float strength = rpm <= 0 ? 0 : 0.0006f * (idle / Math.Max(rpm, idle)) + 0.0011f * Math.Max(pull, 0);
        _body.HxTransform3D = SDX.Matrix.Translation(-_rear) * SDX.Matrix.RotationX(_lean) * SDX.Matrix.RotationZ(MathF.Sin(_shake) * strength) * SDX.Matrix.Translation(_rear)
            * SDX.Matrix.Translation(0, MathF.Sin(_shake * 1.7f) * strength * 0.7f, 0);
    }
}
