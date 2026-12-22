using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using V = SharpDX.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>
/// What else is in the dyno cell: a VCS flag on the front wall that the fan's wind stirs, a VCS banner on the back wall, a stack of tyres, a tool chest,
/// oil drums, cones, a fire extinguisher, and walkway lines on the floor.
/// </summary>
public sealed partial class DynoRoom
{
    private sealed record FlagCloth(MeshGeometryModel3D Model, V Corner, float Long, float High);

    private const int ClothAlong = 28, ClothDown = 16;
    private FlagCloth? _flag;
    private float _wind = 0.1f, _windNow = 0.1f, _waveTime;

    /// <summary>The app's logo, the picture on the flag and the banner; null when it can't be read.</summary>
    private static readonly Lazy<TextureModel?> Logo = new(() =>
    {
        var file = Path.Combine(AppContext.BaseDirectory, "Assets", "logo.png");
        try { return File.Exists(file) ? TextureModel.Create(new MemoryStream(File.ReadAllBytes(file))) : null; }
        catch (Exception ex) { App.Log($"dyno logo: {ex.Message}"); return null; }
    });

    /// <summary>The part of the logo that is shown: inside its round corners, about the letters.</summary>
    private const float LogoU0 = 0.09f, LogoU1 = 0.91f, LogoV0 = 0.2f, LogoV1 = 0.8f;

    private static PBRMaterial LogoMaterial()
    {
        var m = Studio.Material(new SDX.Color4(1, 1, 1, 1), 0.85f);
        if (Logo.Value is { } logo) { m.AlbedoMap = logo; m.RenderAlbedoMap = true; }
        else m.AlbedoColor = new SDX.Color4(1f, 0.3f, 0.45f, 1);
        m.EmissiveColor = new SDX.Color4(0.2f, 0.2f, 0.2f, 1);
        return m;
    }

    private void Props(float floor, float halfX, float front, float back, float high, V min, V max)
    {
        V P(float x, float y, float z) => new(x, floor + y, z);
        float width = max.X - min.X;

        // ---- the banner on the back wall, in a dark frame ----
        float bw = 1.9f, bh = bw * (LogoV1 - LogoV0) / (LogoU1 - LogoU0);
        var frame = new MeshBuilder();
        const float bx = -0.9f, by = 2.0f;
        frame.AddBox(P(bx, by, back - 0.03f), bw + 0.12, bh + 0.12, 0.04);
        var banner = new MeshBuilder(true, true);
        float bz = back - 0.055f;
        banner.AddQuad(P(bx + bw / 2, by - bh / 2, bz), P(bx - bw / 2, by - bh / 2, bz), P(bx - bw / 2, by + bh / 2, bz), P(bx + bw / 2, by + bh / 2, bz),
            new SDX.Vector2(LogoU0, LogoV1), new SDX.Vector2(LogoU1, LogoV1), new SDX.Vector2(LogoU1, LogoV0), new SDX.Vector2(LogoU0, LogoV0));
        Add(Model(frame, Studio.Material(C(0.03f, 0.03f, 0.035f), 0.5f, 0.6f)));
        Add(new MeshGeometryModel3D { Geometry = banner.ToMesh(), Material = LogoMaterial(), CullMode = SDX.Direct3D11.CullMode.None });

        // ---- the flag: hung from a rod on the front wall, beside the fan, its cloth stirred by the fan's wind ----
        float flagLong = 1.75f, flagHigh = flagLong * (LogoV1 - LogoV0) / (LogoU1 - LogoU0);
        var corner = new V(-1.0f - flagLong, floor + 3.0f, front + 0.06f);
        var rod = new MeshBuilder();
        rod.AddCylinder(corner + new V(-0.1f, 0.03f, 0), corner + new V(flagLong + 0.1f, 0.03f, 0), 0.02, 12, true, true);
        foreach (float x in new[] { -0.1f, flagLong + 0.1f })
        {
            rod.AddSphere(corner + new V(x, 0.03f, 0), 0.035, 12, 8);
            rod.AddBox(corner + new V(x, 0.03f, -0.03f), 0.03, 0.03, 0.06);
        }
        Add(Model(rod, Studio.Material(C(0.75f, 0.76f, 0.78f), 0.25f, 1f)));
        var cloth = new MeshGeometryModel3D { Material = LogoMaterial(), CullMode = SDX.Direct3D11.CullMode.None };
        _flag = new FlagCloth(cloth, corner, flagLong, flagHigh);
        cloth.Geometry = ClothMesh(_flag, 0, _wind);
        Add(cloth);

        // ---- a stack of tyres in the back left corner ----
        var rubber = new MeshBuilder();
        var rims = new MeshBuilder();
        var stack = new V(-halfX + 0.65f, floor, back - 0.75f);
        for (int i = 0; i < 4; i++)
        {
            var at = stack + new V(i % 2 * 0.03f, 0.005f + i * 0.235f, -(i % 2) * 0.03f);
            rubber.AddCylinder(at, at + new V(0, 0.225f, 0), 0.34, 32, true, true);
            rims.AddCylinder(at + new V(0, -0.001f, 0), at + new V(0, 0.227f, 0), 0.2, 24, true, true);
        }
        var lone = new V(-halfX + 1.45f, floor + 0.34f, back - 0.45f);
        rubber.AddCylinder(lone - new V(0.115f, 0, 0), lone + new V(0.115f, 0, 0), 0.34, 32, true, true);
        rims.AddCylinder(lone - new V(0.117f, 0, 0), lone + new V(0.117f, 0, 0), 0.2, 24, true, true);
        Add(Model(rubber, Studio.Material(C(0.025f, 0.025f, 0.027f), 0.85f)));
        Add(Model(rims, Studio.Material(C(0.55f, 0.56f, 0.6f), 0.3f, 1f)));

        // ---- a tool chest against the right wall: red, its drawers, chrome handles ----
        var chest = new MeshBuilder();
        var lines = new MeshBuilder();
        var handles = new MeshBuilder();
        var cz = back - 1.5f;
        chest.AddBox(new V(halfX - 0.3f, floor + 0.55f, cz), 0.55, 0.95, 1.2);
        chest.AddBox(new V(halfX - 0.3f, floor + 1.06f, cz), 0.6, 0.06, 1.26);
        for (int i = 0; i < 5; i++)
        {
            float y = floor + 0.2f + i * 0.17f;
            lines.AddBox(new V(halfX - 0.575f, y + 0.08f, cz), 0.01, 0.012, 1.16);
            handles.AddBox(new V(halfX - 0.59f, y, cz), 0.025, 0.02, 0.7);
        }
        foreach (float dz in new[] { -0.5f, 0.5f })
            handles.AddCylinder(new V(halfX - 0.3f, floor + 0.04f, cz + dz), new V(halfX - 0.3f, floor + 0.09f, cz + dz), 0.05, 12, true, true);
        Add(Model(chest, Studio.Material(C(0.55f, 0.02f, 0.03f), 0.35f, 0.3f, 0.7f)));
        Add(Model(lines, Studio.Material(C(0.02f, 0.02f, 0.02f), 0.8f)));
        Add(Model(handles, Studio.Material(C(0.8f, 0.8f, 0.82f), 0.2f, 1f)));

        // ---- oil drums by the chest ----
        foreach (var (dz, colour) in new[] { (-2.6f, C(0.04f, 0.22f, 0.55f)), (-3.3f, C(0.85f, 0.1f, 0.38f)) })
        {
            var drum = new MeshBuilder();
            var bands = new MeshBuilder();
            var at = new V(halfX - 0.42f, floor, back + dz);
            drum.AddCylinder(at, at + new V(0, 0.88f, 0), 0.29, 32, true, true);
            foreach (float y in new[] { 0.02f, 0.3f, 0.58f, 0.86f }) bands.AddCylinder(at + new V(0, y, 0), at + new V(0, y + 0.025f, 0), 0.297, 32, false, false);
            Add(Model(drum, Studio.Material(colour, 0.4f, 0.5f, 0.4f)));
            Add(Model(bands, Studio.Material(C(0.12f, 0.12f, 0.13f), 0.5f, 0.8f)));
        }

        // ---- cones at the front corners of the car ----
        var cone = new MeshBuilder();
        var stripe = new MeshBuilder();
        foreach (int side in new[] { -1, 1 })
        {
            var at = new V(side * (width / 2 + 0.75f), floor, min.Z - 0.4f);
            cone.AddBox(at + new V(0, 0.015f, 0), 0.36, 0.03, 0.36);
            cone.AddCone(at + new V(0, 0.03f, 0), V.UnitY, 0.15, 0.03, 0.62, true, true, 24);
            stripe.AddCone(at + new V(0, 0.33f, 0), V.UnitY, 0.087, 0.07, 0.12, false, false, 24);
        }
        Add(Model(cone, Studio.Material(C(0.95f, 0.28f, 0.02f), 0.55f)));
        Add(Model(stripe, Studio.Material(C(0.9f, 0.9f, 0.9f), 0.3f, 0, 0.5f)));

        // ---- a fire extinguisher on the left wall, under its sign ----
        var ext = new MeshBuilder();
        var black = new MeshBuilder();
        var sign = new MeshBuilder();
        var e = new V(-halfX + 0.14f, floor + 0.35f, front + 1.4f);
        ext.AddCylinder(e, e + new V(0, 0.48f, 0), 0.085, 20, true, true);
        ext.AddSphere(e + new V(0, 0.48f, 0), 0.085, 16, 8);
        black.AddCylinder(e + new V(0, 0.55f, 0), e + new V(0, 0.62f, 0), 0.025, 10, true, true);
        black.AddBox(e + new V(0.04f, 0.63f, 0), 0.12, 0.02, 0.04);
        black.AddBox(new V(-halfX + 0.02f, floor + 0.62f, e.Z), 0.03, 0.16, 0.12);
        sign.AddBox(new V(-halfX + 0.015f, floor + 1.25f, e.Z), 0.01, 0.3, 0.3);
        Add(Model(ext, Studio.Material(C(0.7f, 0.02f, 0.02f), 0.25f, 0.2f, 0.8f)));
        Add(Model(black, Studio.Material(C(0.02f, 0.02f, 0.02f), 0.6f)));
        Add(Model(sign, Studio.Glow(C(0.6f, 0.02f, 0.02f))));

        // ---- walkway lines along the floor on either side ----
        var walk = new MeshBuilder();
        foreach (int side in new[] { -1, 1 })
            walk.AddBox(new V(side * (width / 2 + 1.25f), floor + 0.003f, (front + back) / 2), 0.05, 0.006, back - front - 0.6f);
        Add(Model(walk, Studio.Material(C(0.32f, 0.26f, 0.03f), 0.7f)));
    }

    /// <summary>The flag's cloth at <paramref name="time"/>, its top along the rod, in a wind of 0 (still) to 1 (the fan at speed) that lifts its lower part off the wall.</summary>
    private static MeshGeometry3D ClothMesh(FlagCloth flag, float time, float wind)
    {
        var points = new Vector3Collection((ClothAlong + 1) * (ClothDown + 1));
        var uv = new Vector2Collection(points.Capacity);
        var triangles = new IntCollection(ClothAlong * ClothDown * 6);
        for (int j = 0; j <= ClothDown; j++)
            for (int i = 0; i <= ClothAlong; i++)
            {
                float a = (float)i / ClothAlong, d = (float)j / ClothDown;
                // folds that hang from the rod, and a ripple that runs through them, more the lower and the windier
                float folds = 0.025f * MathF.Sin(a * 9.4f) * (0.3f + d);
                float ripple = d * (0.02f + 0.13f * wind) * (0.6f + 0.4f * MathF.Sin(a * 6.5f - time * (1.5f + 6 * wind) + d * 2.2f));
                points.Add(flag.Corner + new V(flag.Long * a, -d * flag.High * (1 - 0.04f * wind * d), folds + ripple));
                uv.Add(new SDX.Vector2(LogoU0 + (LogoU1 - LogoU0) * a, LogoV0 + (LogoV1 - LogoV0) * d));
            }
        for (int j = 0; j < ClothDown; j++)
            for (int i = 0; i < ClothAlong; i++)
            {
                int k = j * (ClothAlong + 1) + i;
                triangles.Add(k); triangles.Add(k + ClothAlong + 1); triangles.Add(k + 1);
                triangles.Add(k + 1); triangles.Add(k + ClothAlong + 1); triangles.Add(k + ClothAlong + 2);
            }
        var mesh = new MeshGeometry3D { Positions = points, TextureCoordinates = uv, TriangleIndices = triangles };
        mesh.Normals = mesh.CalculateNormals();
        return mesh;
    }

    /// <summary>The flag waves on, in the wind of the fan.</summary>
    private void Wave(float dt)
    {
        if (_flag == null || dt <= 0) return;
        _waveTime += dt;
        _windNow += (_wind - _windNow) * Math.Min(1, dt * 1.5f);
        _flag.Model.Geometry = ClothMesh(_flag, _waveTime, _windNow);
    }
}
