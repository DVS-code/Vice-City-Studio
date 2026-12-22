using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;

namespace GTA6TechStudio.Services;

/// <summary>
/// How the Character and the Outfit Editor show a person: studio light (<see cref="Studio"/>), a floor that takes the shadow, and each part's own
/// colours, pictures, roughness and metal.
/// </summary>
public sealed class PersonView
{
    private readonly Viewport3DX _viewport;
    private readonly Studio.Rig _rig;
    private readonly MeshGeometryModel3D _floor;
    private readonly LineGeometryModel3D? _grid;
    private GroupModel3D? _model;

    public SDX.BoundingBox Bounds { get; private set; }
    public bool Shown => _model != null;
    /// <summary>What is shown of each mesh of the model: itself, or its parts by colour.</summary>
    public IReadOnlyList<(ViewMesh Mesh, MeshGeometry3D Shown)> Parts => _parts;
    private List<(ViewMesh Mesh, MeshGeometry3D Shown)> _parts = new();

    /// <summary>Lights a view of <see cref="SceneViewport.Create"/> for people.</summary>
    public PersonView(Viewport3DX viewport, LineGeometryModel3D? grid)
    {
        _viewport = viewport;
        _grid = grid;
        _rig = Studio.LightPeople(viewport, 1.3f, new SDX.Vector3(0, 0.95f, 0));
        var disc = new MeshBuilder();
        disc.AddCylinder(new SDX.Vector3(0, -0.03f, 0), new SDX.Vector3(0, -0.003f, 0), 1.6, 64, true, true);
        _floor = new MeshGeometryModel3D { Geometry = disc.ToMesh(), Material = Studio.ForPeople(new SDX.Color4(0.17f, 0.18f, 0.2f, 1), 0.95f), IsHitTestVisible = false };
        viewport.Items.Add(_floor);
    }

    /// <summary>Puts a model in place of the one shown.</summary>
    public void Show(ViewScene scene)
    {
        var group = new GroupModel3D();
        var made = new Dictionary<(int, bool), Material>();
        var parts = new List<(ViewMesh, MeshGeometry3D)>();
        foreach (var mesh in scene.Meshes)
        {
            var source = scene.Materials[mesh.MaterialIndex];
            void Add(MeshGeometry3D geometry, Material material, bool? clear = null)
            {
                bool transparent = clear ?? mesh.Transparent;
                group.Children.Add(new MeshGeometryModel3D
                {
                    Geometry = geometry, Material = material, IsTransparent = transparent, IsThrowingShadow = !transparent,
                    CullMode = source.DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back,
                });
                parts.Add((mesh, geometry));
            }
            if (mesh.Coloured && source.BaseColorImage != null)
            {
                // this renderer shows a mesh's colours in place of its picture; garments have a few colours, so each gets a surface
                foreach (var (colour, part) in ByColour(mesh.Geometry))
                    Add(part, Studio.Own(source, false, colour));
                continue;
            }
            if (source.Name.EndsWith("/hair") || source.Name.EndsWith("/scalp"))
            {
                var hair = Studio.Hair(Tone(mesh, source), mesh.Coloured);
                if (mesh.Transparent && Solid(mesh.Geometry) is { } split)
                {
                    // see-through things are drawn when each pixel has one depth, a strand's where one crosses it: the skin showed beside it.
                    // So the cap is solid where nothing is to be seen through it
                    Add(split.Solid, hair, false);
                    Add(split.Clear, hair, true);
                    continue;
                }
                Add(mesh.Geometry, hair);
                continue;
            }
            if (!made.TryGetValue((mesh.MaterialIndex, mesh.Coloured), out var material))
                made[(mesh.MaterialIndex, mesh.Coloured)] = material = Studio.Own(source, mesh.Coloured);
            Add(mesh.Geometry, material);
        }
        Clear();
        _viewport.Items.Add(_model = group);
        _parts = parts;
        Bounds = scene.Bounds;
        var (middle, size) = ((Bounds.Minimum + Bounds.Maximum) / 2, Bounds.Maximum - Bounds.Minimum);
        // they have their middle at zero: the ground goes under the feet
        _floor.HxTransform3D = SDX.Matrix.Translation(middle.X, Bounds.Minimum.Y, middle.Z);
        if (_grid != null) _grid.HxTransform3D = SDX.Matrix.Translation(0, Bounds.Minimum.Y - 0.002f, 0);
        // a head or an animal is far smaller than a person
        Studio.Aim(_rig, middle, Math.Clamp(Math.Max(size.Y, Math.Max(size.X, size.Z)) * 0.72f, 0.15f, 4));
    }

    private static SDX.Color4 Tone(ViewMesh mesh, ViewMaterial material)
    {
        if (!mesh.Coloured) return new(SceneBuilder.LinearToScreen(material.Factor.Red), SceneBuilder.LinearToScreen(material.Factor.Green), SceneBuilder.LinearToScreen(material.Factor.Blue), 1);
        var all = mesh.Geometry.Colors!;
        return new(all.Average(c => c.Red), all.Average(c => c.Green), all.Average(c => c.Blue), 1);
    }

    /// <summary>A mesh taken apart into what is not see-through at all and the rest; null when all of it is one of them.</summary>
    private static (MeshGeometry3D Solid, MeshGeometry3D Clear)? Solid(MeshGeometry3D g)
    {
        if (g.Colors == null || g.TriangleIndices == null) return null;
        var (solid, clear) = (new IntCollection(), new IntCollection());
        for (int i = 0; i + 2 < g.TriangleIndices.Count; i += 3)
        {
            var to = Enumerable.Range(i, 3).All(k => g.Colors[g.TriangleIndices[k]].Alpha > 0.8f) ? solid : clear;
            for (int k = 0; k < 3; k++) to.Add(g.TriangleIndices[i + k]);
        }
        return solid.Count == 0 || clear.Count == 0 ? null : (With(g, solid), With(g, clear));
    }

    private static MeshGeometry3D With(MeshGeometry3D g, IntCollection indices) => new()
    {
        Positions = g.Positions, Normals = g.Normals, Colors = g.Colors, TextureCoordinates = g.TextureCoordinates, TriangleIndices = indices
    };

    /// <summary>A mesh taken apart by the colour of its triangles.</summary>
    private static IEnumerable<(SDX.Color4 Colour, MeshGeometry3D Part)> ByColour(MeshGeometry3D g)
    {
        var sets = new Dictionary<(int, int, int), (SDX.Color4 Colour, IntCollection Indices)>();
        for (int i = 0; i + 2 < g.TriangleIndices!.Count; i += 3)
        {
            var c = g.Colors![g.TriangleIndices[i]];
            var key = ((int)(c.Red * 64), (int)(c.Green * 64), (int)(c.Blue * 64));
            if (!sets.TryGetValue(key, out var set)) sets[key] = set = (c, new IntCollection());
            for (int k = 0; k < 3; k++) set.Indices.Add(g.TriangleIndices[i + k]);
        }
        foreach (var (colour, indices) in sets.Values)
            yield return (colour, new MeshGeometry3D
            {
                Positions = g.Positions, Normals = g.Normals, TextureCoordinates = g.TextureCoordinates, Tangents = g.Tangents, BiTangents = g.BiTangents, TriangleIndices = indices
            });
    }

    public void Clear()
    {
        if (_model != null) _viewport.Items.Remove(_model);
        _model = null;
        _parts = new();
    }
}
