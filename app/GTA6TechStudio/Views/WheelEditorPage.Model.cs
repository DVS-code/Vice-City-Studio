using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml.Controls;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>The vehicle without its wheels, and the wheels as they are now.</summary>
public sealed partial class WheelEditorPage
{
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private LineGeometryModel3D? _ground;
    private GroupModel3D? _body, _wheels;
    private SDX.BoundingBox _bounds;
    private float _floor;

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(true, out _ground);
        _viewport.ShowCoordinateSystem = false;
        ViewportHost.Children.Insert(0, _viewport);
        if (_body != null) _viewport.Items.Add(_body);
        if (_wheels != null) _viewport.Items.Add(_wheels);
        PutGround();
        // Helix puts its own camera values in when it first loads; ours go back once it has a size.
        _viewport.SizeChanged += (_, _) => _orbit.Apply();
        _viewport.Loaded += (_, _) => _orbit.Apply();
        _orbit.Attach(_viewport);
    }

    private void ReleaseViewport()
    {
        if (_viewport == null) return;
        var viewport = _viewport;
        _viewport = null;
        _ground = null;
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

    /// <summary>The grid goes under the wheels.</summary>
    private void PutGround()
    {
        if (_ground != null) _ground.HxTransform3D = SDX.Matrix.Translation(0, _floor, 0);
    }

    private void FrameAll()
    {
        if (_body == null) return;
        _orbit.Frame(_bounds, front: true);
        _orbit.GoTo(_bounds, 0.85f);
    }

    private static GroupModel3D GroupOf(ViewScene scene, IEnumerable<(ViewMesh Mesh, ViewMaterial Look)> meshes)
    {
        var group = new GroupModel3D();
        foreach (var (mesh, look) in meshes)
            group.Children.Add(new MeshGeometryModel3D
            {
                Geometry = mesh.Geometry, Material = SceneBuilder.CreateMaterial(look, true, reused: true, coloured: mesh.Coloured),
                CullMode = scene.Materials[mesh.MaterialIndex].DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back, IsTransparent = mesh.Transparent
            });
        return group;
    }

    private void Swap(ref GroupModel3D? old, GroupModel3D? now)
    {
        if (old != null) _viewport?.Items.Remove(old);
        old = now;
        if (now != null) _viewport?.Items.Add(now);
    }

    private void ClearView()
    {
        Swap(ref _body, null);
        Swap(ref _wheels, null);
        _shownState = null;
    }

    /// <param name="frame">false: the camera stays where it is</param>
    private async Task ShowVehicleAsync(WheelVehicle v, bool frame = true)
    {
        ClearView();
        if (CarOf(v) is { } car)
        {
            var (body, bounds) = car.Make();
            Swap(ref _body, body);
            _bounds = bounds;
            _shownState = car.State;
            Busy(null);
            if (frame) FrameAll();
            ShowWheels();
            return;
        }
        Busy($"Opening {v.Info.Title}…");
        ViewScene? scene = null;
        HashSet<string> own = new();
        string? wrong = null;
        try
        {
            var vehicle = await Vehicles.SceneAsync(v.Info);
            own = vehicle.Pieces.Where(p => p.Wheel).Select(p => p.Name).ToHashSet();
            scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(vehicle.Glb)));
        }
        catch (Exception ex)
        {
            App.Log($"wheels, {v.Info.Name}: {ex}");
            wrong = ex.Message;
        }
        if (_at != v) return;
        Busy(null);
        if (wrong != null) Mod.Show(InfoBarSeverity.Error, "Can't show this vehicle", wrong);
        if (scene != null)
        {
            _bounds = scene.Bounds;
            Swap(ref _body, GroupOf(scene, scene.Meshes.Where(m => !own.Contains(m.Piece)).Select(m => (m, scene.Materials[m.MaterialIndex]))));
            FrameAll();
        }
        ShowWheels();
    }

    private bool _wheelsBusy;
    private int _wheelsRound;

    /// <summary>Has the wheels made anew. What changes meanwhile comes after.</summary>
    private async void ShowWheels()
    {
        _wheelsRound++;
        if (_wheelsBusy || _at == null) return;
        _wheelsBusy = true;
        WheelsBusy.IsActive = true;
        for (int done = -1; done != _wheelsRound && _at is { } v;)
        {
            done = _wheelsRound;
            try
            {
                var parts = _mod!.PartsOf(v.Info.Name);
                var (colors, layers) = (_mod.ColorsOf(v.Info.Name), _mod.LayersOf(v.Info.Name));
                var glb = await WheelMod.GlbAsync(v.Info, parts);
                var scene = await Task.Run(() => SceneBuilder.Build(GltfDocument.Load(glb)));
                if (_at != v) continue;
                var metal = new ViewMaterial { BaseColor = new SDX.Color4(0.62f, 0.63f, 0.65f, 1) };
                var rims = colors.Select(c => c is { } x ? new ViewMaterial { BaseColor = new SDX.Color4((x >> 16) / 255f, (x >> 8 & 255) / 255f, (x & 255) / 255f, 1) } : metal).ToArray();
                var tyre = new ViewMaterial { BaseColor = new SDX.Color4(0.16f, 0.16f, 0.165f, 1) };
                _floor = scene.Bounds.Minimum.Y;
                PutGround();
                // a rim and a tyre in turn; a rim's materials are named after the number of their piece
                ViewMaterial LookOf(ViewMesh m) => m.Mesh % 2 != 0 ? tyre
                    : int.TryParse(scene.Materials[m.MaterialIndex].Name.Split("shader")[^1], out int piece) && piece is >= 0 and < 256 && layers[piece] is var l and >= 0 ? rims[l] : metal;
                Swap(ref _wheels, GroupOf(scene, scene.Meshes.Select(m => (m, LookOf(m)))));
            }
            catch (Exception ex)
            {
                App.Log($"wheels of {v.Info.Name}: {ex}");
                if (_at == v && done == _wheelsRound) Mod.Show(InfoBarSeverity.Error, "Can't show these wheels", ex.Message);
            }
        }
        _wheelsBusy = false;
        WheelsBusy.IsActive = false;
    }
}
