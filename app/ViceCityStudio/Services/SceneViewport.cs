using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Services;

/// <summary>The 3D view the pages share: camera, lights and grid. An <see cref="OrbitCamera"/> above it takes the mouse.</summary>
public static class SceneViewport
{
    /// <summary>The corner cube's faces. Helix has the front at +z; that of cars and people here is at -z, so B and F are the other way round.</summary>
    private static readonly Lazy<TextureModel?> Cube = new(() =>
    {
        try { return TextureModel.Create(new MemoryStream(File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Assets", "viewcube.png")))); }
        catch (Exception ex) { App.Log($"viewer: the corner cube: {ex.Message}"); return null; }
    });

    /// <summary>What marks the grid and a flame's sparks for the rendered view, which shows them in other ways.</summary>
    public const string GridTag = "grid", SparkTag = "sparks";

    public static Viewport3DX Create(bool grid, out LineGeometryModel3D gridLines)
    {
        var viewport = new Viewport3DX
        {
            BackgroundColor = Color.FromArgb(255, 46, 49, 54),
            ShowCoordinateSystem = true,
            ShowViewCube = true,
            IsHitTestVisible = false,
            EffectsManager = new DefaultEffectsManager(),
            IsTabStop = false,
            Camera = new PerspectiveCamera
            {
                Position = new SDX.Vector3(2.5f, 1.6f, 2.5f),
                LookDirection = new SDX.Vector3(-2.5f, -0.6f, -2.5f),
                UpDirection = new SDX.Vector3(0, 1, 0),
                NearPlaneDistance = 0.01,
                FarPlaneDistance = 5000,
                FieldOfView = 45
            }
        };
        if (Cube.Value is { } cube) viewport.ViewCubeTexture = cube;
        viewport.RenderExceptionOccurred += (_, e) => App.Log($"viewport render error: {e.Exception}");
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(-1, -1, -1), Color = Microsoft.UI.Colors.White });
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(1, -0.5f, 1), Color = Color.FromArgb(255, 170, 170, 170) });
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(0, 1, 1), Color = Color.FromArgb(255, 110, 110, 110) });
        viewport.Items.Add(new AmbientLight3D { Color = Color.FromArgb(255, 130, 130, 130) });
        gridLines = new LineGeometryModel3D
        {
            Geometry = BuildGrid(10, 0.5f), Color = Color.FromArgb(255, 84, 88, 94), Thickness = 1, IsHitTestVisible = false, Tag = GridTag,
            Visibility = grid ? Microsoft.UI.Xaml.Visibility.Visible : Microsoft.UI.Xaml.Visibility.Collapsed
        };
        viewport.Items.Add(gridLines);
        return viewport;
    }

    /// <summary>The ground under a vehicle's wheels: as slanted as a car stands that is higher at one end.</summary>
    public static SDX.Matrix Under(IEnumerable<SDX.BoundingBox> wheels)
    {
        var all = wheels.Select(b => (Z: (b.Minimum.Z + b.Maximum.Z) / 2, Y: b.Minimum.Y)).ToList();
        float middle = (all.Min(w => w.Z) + all.Max(w => w.Z)) / 2;
        var (front, rear) = (all.Where(w => w.Z <= middle).MinBy(w => w.Y), all.Where(w => w.Z > middle).DefaultIfEmpty(all[0]).MinBy(w => w.Y));
        if (rear.Z - front.Z < 0.5f) return SDX.Matrix.Translation(0, all.Min(w => w.Y), 0);
        float slope = (rear.Y - front.Y) / (rear.Z - front.Z);
        return SDX.Matrix.RotationX(-MathF.Atan(slope)) * SDX.Matrix.Translation(0, front.Y - slope * front.Z, 0);
    }

    /// <summary>Takes the viewport down with its graphics device; the models only leave it.</summary>
    public static void Release(Viewport3DX viewport)
    {
        var effects = viewport.EffectsManager as IDisposable;
        try
        {
            viewport.Items.Clear();   // first, or Dispose takes the models' objects with it
            viewport.Dispose();
        }
        // one that was never shown has nothing to let go of, and trips over that
        catch (NullReferenceException) { }
        catch (Exception ex) { App.Log($"viewer: releasing the viewport: {ex.Message}"); }
        // the device goes in any case: it holds the graphics memory
        try { effects?.Dispose(); }
        catch (Exception ex) { App.Log($"viewer: releasing the graphics device: {ex.Message}"); }
    }

    private static LineGeometry3D BuildGrid(int halfCount, float step)
    {
        var builder = new LineBuilder();
        float extent = halfCount * step;
        for (int i = -halfCount; i <= halfCount; i++)
        {
            builder.AddLine(new SDX.Vector3(i * step, 0, -extent), new SDX.Vector3(i * step, 0, extent));
            builder.AddLine(new SDX.Vector3(-extent, 0, i * step), new SDX.Vector3(extent, 0, i * step));
        }
        return builder.ToLineGeometry3D();
    }
}
