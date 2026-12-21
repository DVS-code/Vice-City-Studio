using System.Numerics;
using GTA6TechStudio.Services;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;

namespace GTA6TechStudio.Views;

/// <summary>The model with its UVs as they are now.</summary>
public sealed partial class UvEditorPage
{
    private readonly OrbitCamera _orbit;
    private Viewport3DX? _viewport;
    private GroupModel3D? _group;
    /// <summary>What is selected, lit up.</summary>
    private MeshGeometryModel3D? _glow;
    private readonly Dictionary<ViewMesh, MeshGeometryModel3D> _meshes = new();
    /// <summary>The picture each mesh wears in place of its own look; null for its own.</summary>
    private readonly Dictionary<ViewMesh, byte[]?> _worn = new();

    private void EnsureViewport()
    {
        if (_viewport != null) return;
        _viewport = SceneViewport.Create(false, out _);
        _viewport.ShowCoordinateSystem = false;
        ViewportHost.Children.Insert(0, _viewport);
        if (_group != null)
        {
            PaintPieces(true);
            _viewport.Items.Add(_group);
        }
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
        _orbit.Attach(null);
        ViewportHost.Children.Remove(viewport);
        SceneViewport.Release(viewport);
    }

    private void ShowModel()
    {
        if (_group != null) _viewport?.Items.Remove(_group);
        _group = null;
        _glow = null;
        _meshes.Clear();
        _worn.Clear();
        if (_model == null) return;
        _group = new GroupModel3D();
        foreach (var mesh in _model.Scene.Meshes)
        {
            var source = _model.Scene.Materials[mesh.MaterialIndex];
            _meshes[mesh] = new MeshGeometryModel3D
            {
                Geometry = mesh.Geometry, CullMode = source.DoubleSided ? SDX.Direct3D11.CullMode.None : SDX.Direct3D11.CullMode.Back, IsTransparent = mesh.Transparent
            };
            _group.Children.Add(_meshes[mesh]);
        }
        foreach (var p in _model.Pieces) ShowUvs(p);
        PaintPieces(true);
        _viewport?.Items.Add(_group);
        _orbit.Frame(_model.Scene.Bounds);
    }

    /// <summary>Every piece in its own look; one at work without a texture in what its layout shows.</summary>
    private void PaintPieces(bool all = false)
    {
        if (_model == null) return;
        var pieces = _model.Pieces.ToDictionary(p => p.Mesh);
        foreach (var (mesh, view) in _meshes)
        {
            pieces.TryGetValue(mesh, out var piece);
            var file = piece == null ? null : _shown.TryGetValue(piece, out var s) ? s.File : piece == _piece && piece.Material.BaseColorImage == null ? _checkerFile : null;
            if (!all && _worn.TryGetValue(mesh, out var had) && had == file) continue;
            _worn[mesh] = file;
            var own = _model.Scene.Materials[mesh.MaterialIndex];
            view.Material = SceneBuilder.CreateMaterial(file == null ? own : new ViewMaterial { Name = own.Name, BaseColor = new(1, 1, 1, 1), BaseColorImage = file },
                true, reused: true, coloured: file == null && mesh.Coloured);
        }
    }

    /// <summary>Puts a piece's UVs on the model, and on the pieces that share them.</summary>
    private void ShowUvs(UvPiece piece)
    {
        foreach (var p in _model!.Pieces.Where(p => p.Accessor == piece.Accessor))
            p.Mesh.Geometry.TextureCoordinates = new Vector2Collection(p.Uv.Select(uv => new SDX.Vector2(uv.X, uv.Y)));
    }

    /// <summary>Lights up on the model what is selected on the layout.</summary>
    private void Highlight()
    {
        if (_group == null) return;
        if (_glow != null) _group.Children.Remove(_glow);
        _glow = null;
        if (_piece is not { } piece || !_picked.Any(p => p)) return;
        var triangles = new IntCollection();
        for (int i = 0; i + 2 < piece.Triangles.Length; i += 3)
            if (_picked[piece.Triangles[i]] && _picked[piece.Triangles[i + 1]] && _picked[piece.Triangles[i + 2]])
                for (int k = 0; k < 3; k++) triangles.Add(piece.Triangles[i + k]);
        if (triangles.Count == 0) return;
        var geometry = new MeshGeometry3D { Positions = piece.Mesh.Geometry.Positions, Normals = piece.Mesh.Geometry.Normals, TriangleIndices = triangles };
        geometry.UpdateBounds();
        _glow = new MeshGeometryModel3D
        {
            Geometry = geometry, IsTransparent = true, DepthBias = -200, CullMode = SDX.Direct3D11.CullMode.None, IsHitTestVisible = false,
            Material = new PhongMaterial { DiffuseColor = new(0, 0, 0, 0.35f), AmbientColor = new(0, 0, 0, 1), SpecularColor = new(0, 0, 0, 1), EmissiveColor = new(1f, 0.55f, 0.05f, 1) }
        };
        _group.Children.Add(_glow);
    }

    /// <summary>A double click: to what is selected, or back to the whole model.</summary>
    private void FramePiece()
    {
        if (_model == null) return;
        if (_glow?.Geometry is not MeshGeometry3D g) { _orbit.Frame(_model.Scene.Bounds); return; }
        SDX.Vector3 min = new(float.MaxValue), max = new(float.MinValue);
        foreach (int i in g.TriangleIndices!) { min = SDX.Vector3.Min(min, g.Positions![i]); max = SDX.Vector3.Max(max, g.Positions[i]); }
        _orbit.GoTo(new SDX.BoundingBox(min, max));
    }

    /// <summary>A click on the model selects the island it hits, in whichever piece that is.</summary>
    private async void PickOnModel(Vector2 at, bool more)
    {
        if (_model == null || _opening || _drag != Drag.None) return;
        var ray = _orbit.Ray(at);
        float near = float.MaxValue;
        (UvPiece Piece, int Triangle)? hit = null;
        var pieces = _model.Pieces.ToDictionary(p => p.Mesh);
        foreach (var mesh in _model.Scene.Meshes)
        {
            if (Picking.Hit(ray, mesh.Geometry, Matrix4x4.Identity, out int triangle) is not { } far || far >= near) continue;
            near = far;
            hit = pieces.TryGetValue(mesh, out var piece) ? (piece, triangle) : null;
        }
        if (hit is not { } h) { if (!more) Clear(); return; }
        if (h.Piece != _piece)
        {
            await ShowPieceAsync(h.Piece);
            ShowWhole();
            more = false;
        }
        var points = OfIslands(new HashSet<int> { h.Piece.Island[h.Piece.Triangles[h.Triangle * 3]] }).ToList();
        Pick(points, !more || !points.All(i => _picked[i]), !more);
    }
}
