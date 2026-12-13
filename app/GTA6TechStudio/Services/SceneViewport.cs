using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Services;

/// <summary>The 3D view the pages share: camera, lights and grid. An <see cref="OrbitCamera"/> above it takes the mouse.</summary>
public static class SceneViewport
{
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
        viewport.RenderExceptionOccurred += (_, e) => App.Log($"viewport render error: {e.Exception}");
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(-1, -1, -1), Color = Microsoft.UI.Colors.White });
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(1, -0.5f, 1), Color = Color.FromArgb(255, 170, 170, 170) });
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(0, 1, 1), Color = Color.FromArgb(255, 110, 110, 110) });
        viewport.Items.Add(new AmbientLight3D { Color = Color.FromArgb(255, 130, 130, 130) });
        gridLines = new LineGeometryModel3D
        {
            Geometry = BuildGrid(10, 0.5f), Color = Color.FromArgb(255, 84, 88, 94), Thickness = 1, IsHitTestVisible = false,
            Visibility = grid ? Microsoft.UI.Xaml.Visibility.Visible : Microsoft.UI.Xaml.Visibility.Collapsed
        };
        viewport.Items.Add(gridLines);
        return viewport;
    }

    /// <summary>Takes the viewport down with its graphics device; the models only leave it.</summary>
    public static void Release(Viewport3DX viewport)
    {
        try
        {
            viewport.Items.Clear();   // first, or Dispose takes the models' objects with it
            var effects = viewport.EffectsManager as IDisposable;
            viewport.Dispose();
            effects?.Dispose();
        }
        catch (Exception ex)
        {
            App.Log($"viewer: releasing the viewport: {ex.Message}");
        }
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
