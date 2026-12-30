using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using V = SharpDX.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>
/// A VCS flag on the workshop's front wall that the fan's wind stirs.
/// </summary>
public sealed partial class DynoRoom
{
    private sealed record FlagCloth(MeshGeometryModel3D Model, V Corner, float Long, float High);

    private const int ClothAlong = 28, ClothDown = 16;
    private FlagCloth? _flag;
    private float _wind = 0.1f, _windNow = 0.1f, _waveTime;

    /// <summary>The app's logo, the picture on the flag; null when it can't be read.</summary>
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
        return m;
    }

    /// <summary>Hangs the flag from a rod on the front wall, beside the shutter; the fan's wind stirs its cloth.</summary>
    private void Hang(float wall)
    {
        const float flagLong = 1.75f, flagHigh = flagLong * (LogoV1 - LogoV0) / (LogoU1 - LogoU0);
        var corner = new V((Bounds.Minimum.X + Bounds.Maximum.X) / 2 - 2.75f - flagLong, _floor + 3.0f, wall + 0.14f);
        var rod = new MeshBuilder();
        rod.AddCylinder(corner + new V(-0.1f, 0.03f, 0), corner + new V(flagLong + 0.1f, 0.03f, 0), 0.02, 12, true, true);
        foreach (float x in new[] { -0.1f, flagLong + 0.1f })
        {
            rod.AddSphere(corner + new V(x, 0.03f, 0), 0.035, 12, 8);
            rod.AddBox(corner + new V(x, 0.03f, -0.07f), 0.03, 0.03, 0.14);
        }
        Add(Model(rod, Studio.Material(C(0.75f, 0.76f, 0.78f), 0.25f, 1f)));
        var cloth = new MeshGeometryModel3D { Material = LogoMaterial(), CullMode = SDX.Direct3D11.CullMode.None };
        _flag = new FlagCloth(cloth, corner, flagLong, flagHigh);
        cloth.Geometry = ClothMesh(_flag, 0, _wind);
        Add(cloth);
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
