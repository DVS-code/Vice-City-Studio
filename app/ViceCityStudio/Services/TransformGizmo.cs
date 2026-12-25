// Drawn after ForzaTech Studio's ViewportTransformGizmo (MIT, packaging/licenses/ForzaTechStudio.txt). Which handle is under the
// pointer and what a drag does are worked out here from the camera's ray, not by the viewport.
using System.Numerics;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using Microsoft.UI.Xaml;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Services;

public enum GizmoMode { None, Move, Turn, Size }

public enum GizmoHandle { None, X, Y, Z, XY, XZ, YZ, All }

/// <summary>A ray into the scene, from the camera through a point of the viewport.</summary>
public readonly record struct ViewRay(Vector3 Origin, Vector3 Direction);

/// <summary>The camera as the gizmo and the picking need it.</summary>
public interface IViewCamera
{
    ViewRay Ray(Vector2 pixel);
    Vector2? Project(Vector3 point);
    Vector3 Position { get; }
    Vector3 Forward { get; }
    /// <summary>How much less it sees than the usual 45 degrees: 1 for those.</summary>
    float Narrowness => 1;
}

public sealed class TransformGizmo
{
    private static readonly Color Red = Color.FromArgb(255, 238, 74, 74), Green = Color.FromArgb(255, 82, 214, 105),
        Blue = Color.FromArgb(255, 80, 137, 255), White = Color.FromArgb(255, 230, 230, 230), Yellow = Color.FromArgb(255, 255, 214, 64);

    private const float Reach = 0.74f, RingRadius = 0.7f, PlaneAt = 0.22f, PlaneHalf = 0.08f;
    private const float GrabPixels = 11;

    private GizmoMode _mode;
    private GizmoHandle _hot;
    private Vector3 _pivot;
    private float _scale = 1;
    private bool _built;

    // the drag under way
    private GizmoHandle _drag;
    private Vector3 _startPoint;
    private Vector2 _startPixel;
    private float _startAngle;
    private PartPose _startPose = PartPose.None;

    public GroupModel3D Root { get; } = new() { Visibility = Visibility.Collapsed };

    /// <summary>Where it is drawn instead of <see cref="Root"/>: the map has a renderer of its own.</summary>
    public World.GizmoPaint? Paint { get; init; }

    public bool Dragging => _drag != GizmoHandle.None;

    public GizmoMode Mode
    {
        get => _mode;
        set { if (_mode != value) { _mode = value; _hot = GizmoHandle.None; _built = false; } }
    }

    /// <summary>Puts the gizmo at <paramref name="pivot"/>, always about as large on the screen; null hides it.</summary>
    public void Update(Vector3? pivot, IViewCamera camera)
    {
        bool show = pivot != null && _mode != GizmoMode.None;
        Root.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show) { Paint?.Clear(); _built = false; return; }
        float scale = MathF.Max(0.001f, Vector3.Distance(camera.Position, pivot!.Value) * 0.24f * camera.Narrowness);
        if (_built && Vector3.DistanceSquared(pivot.Value, _pivot) < 1e-10f && MathF.Abs(scale / _scale - 1) < 1e-3f) return;
        _pivot = pivot.Value;
        _scale = scale;
        Build();
    }

    // ---------- pointer ----------

    private static Vector3 Axis(GizmoHandle h) => h switch { GizmoHandle.X => Vector3.UnitX, GizmoHandle.Y => Vector3.UnitY, GizmoHandle.Z => Vector3.UnitZ, _ => Vector3.Zero };

    private static Vector3 Normal(GizmoHandle h) => h switch { GizmoHandle.XY => Vector3.UnitZ, GizmoHandle.XZ => Vector3.UnitY, GizmoHandle.YZ => Vector3.UnitX, _ => Axis(h) };

    /// <summary>The handle under a point of the viewport.</summary>
    public GizmoHandle HandleAt(Vector2 pixel, IViewCamera camera)
    {
        if (Root.Visibility != Visibility.Visible || _mode == GizmoMode.None) return GizmoHandle.None;
        if (_mode == GizmoMode.Size && camera.Project(_pivot) is { } centre && Vector2.Distance(centre, pixel) < GrabPixels) return GizmoHandle.All;
        if (_mode == GizmoMode.Move)
            foreach (var (h, a, b) in new[] { (GizmoHandle.XY, Vector3.UnitX, Vector3.UnitY), (GizmoHandle.XZ, Vector3.UnitX, Vector3.UnitZ), (GizmoHandle.YZ, Vector3.UnitY, Vector3.UnitZ) })
                if (OnPlane(camera.Ray(pixel), _pivot, Vector3.Cross(a, b)) is { } hit)
                {
                    float u = Vector3.Dot(hit - _pivot, a) / _scale, v = Vector3.Dot(hit - _pivot, b) / _scale;
                    if (MathF.Abs(u - PlaneAt) < PlaneHalf && MathF.Abs(v - PlaneAt) < PlaneHalf) return h;
                }
        var best = GizmoHandle.None;
        float near = GrabPixels;
        foreach (var h in new[] { GizmoHandle.X, GizmoHandle.Y, GizmoHandle.Z })
        {
            foreach (var (a, b) in _mode == GizmoMode.Turn ? Ring(Axis(h)) : new[] { (_pivot + Axis(h) * _scale * 0.12f, _pivot + Axis(h) * _scale * (Reach + 0.03f)) })
                if (camera.Project(a) is { } p && camera.Project(b) is { } q && ToSegment(pixel, p, q) is var d && d < near)
                {
                    near = d;
                    best = h;
                }
        }
        return best;
    }

    /// <summary>Lights the handle under the pointer. True when it changed.</summary>
    public void Hover(Vector2 pixel, IViewCamera camera)
    {
        var h = HandleAt(pixel, camera);
        if (h == _hot) return;
        _hot = h;
        if (_built) Build();
    }

    public bool Begin(Vector2 pixel, IViewCamera camera, PartPose pose)
    {
        var h = HandleAt(pixel, camera);
        if (h == GizmoHandle.None) return false;
        _drag = _hot = h;
        _startPose = pose;
        _startPixel = pixel;
        _startPoint = PointFor(h, camera.Ray(pixel), camera) ?? _pivot;
        _startAngle = AngleAt(h, pixel, camera);
        return true;
    }

    public void End() => _drag = GizmoHandle.None;

    /// <summary>The pose for the pointer's place now. <paramref name="snap"/>: whole centimetres, 5 degrees, 5 %.</summary>
    public PartPose Drag(Vector2 pixel, IViewCamera camera, bool snap)
    {
        var start = _startPose;
        switch (_mode)
        {
            case GizmoMode.Move when PointFor(_drag, camera.Ray(pixel), camera) is { } now:
            {
                var move = start.Move + (now - _startPoint);
                if (snap) move = new Vector3(Round(move.X, 0.01f), Round(move.Y, 0.01f), Round(move.Z, 0.01f));
                return start with { Move = move };
            }
            case GizmoMode.Turn:
            {
                float angle = AngleAt(_drag, pixel, camera) - _startAngle;
                angle = MathF.IEEERemainder(angle, 2 * MathF.PI);
                if (snap) angle = Round(angle, MathF.PI / 36);
                return start with { Turn = Quaternion.Normalize(Quaternion.Concatenate(start.Turn, Quaternion.CreateFromAxisAngle(Axis(_drag), angle))) };
            }
            case GizmoMode.Size:
            {
                float k;
                if (_drag == GizmoHandle.All) k = MathF.Exp(((pixel.X - _startPixel.X) - (pixel.Y - _startPixel.Y)) / 150f);
                else if (PointFor(_drag, camera.Ray(pixel), camera) is { } now)
                    k = Vector3.Dot(now - _pivot, Axis(_drag)) / NotZero(Vector3.Dot(_startPoint - _pivot, Axis(_drag)));
                else return start;
                k = Math.Clamp(k, 0.02f, 50f);
                if (snap) k = MathF.Max(0.05f, Round(k, 0.05f));
                if (_drag == GizmoHandle.All) return start with { Size = start.Size * k };
                // the part's own axis that lies most along the handle
                var local = Vector3.Abs(Vector3.Transform(Axis(_drag), Quaternion.Inverse(start.Turn)));
                var size = start.Size;
                if (local.X >= local.Y && local.X >= local.Z) size.X *= k;
                else if (local.Y >= local.Z) size.Y *= k;
                else size.Z *= k;
                return start with { Size = size };
            }
            default:
                return start;
        }
    }

    private static float Round(float v, float step) => MathF.Round(v / step) * step;
    private static float NotZero(float v) => MathF.Abs(v) < 1e-5f ? 1e-5f : v;

    /// <summary>The point of the dragged axis or plane under the pointer.</summary>
    private Vector3? PointFor(GizmoHandle h, ViewRay ray, IViewCamera camera)
    {
        if (h is GizmoHandle.XY or GizmoHandle.XZ or GizmoHandle.YZ) return OnPlane(ray, _pivot, Normal(h));
        var axis = Axis(h);
        if (axis == Vector3.Zero) return null;
        // the plane through the axis that faces the camera most
        var side = Vector3.Cross(axis, Vector3.Normalize(_pivot - camera.Position));
        if (side.LengthSquared() < 1e-6f) return null;
        return OnPlane(ray, _pivot, Vector3.Normalize(Vector3.Cross(axis, side))) is { } hit ? _pivot + axis * Vector3.Dot(hit - _pivot, axis) : null;
    }

    private static Vector3? OnPlane(ViewRay ray, Vector3 at, Vector3 normal)
    {
        float down = Vector3.Dot(ray.Direction, normal);
        if (MathF.Abs(down) < 1e-4f) return null;
        float t = Vector3.Dot(at - ray.Origin, normal) / down;
        return t > 0 ? ray.Origin + ray.Direction * t : null;
    }

    /// <summary>The pointer's angle about the turned axis: on its plane, or by the screen when that is seen edge-on.</summary>
    private float AngleAt(GizmoHandle h, Vector2 pixel, IViewCamera camera)
    {
        var axis = Axis(h);
        if (axis == Vector3.Zero) return 0;
        var view = Vector3.Normalize(_pivot - camera.Position);
        if (MathF.Abs(Vector3.Dot(axis, view)) > 0.2f && OnPlane(camera.Ray(pixel), _pivot, axis) is { } hit)
        {
            Basis(axis, out var u, out var v);
            return MathF.Atan2(Vector3.Dot(hit - _pivot, v), Vector3.Dot(hit - _pivot, u));
        }
        // edge-on: across the axis on the screen, half a turn over the ring's width
        if (camera.Project(_pivot) is not { } c || camera.Project(_pivot + axis * _scale * 0.5f) is not { } a) return 0;
        var along = a - c;
        if (along.LengthSquared() < 1) return 0;
        along = Vector2.Normalize(along);
        var across = new Vector2(along.Y, -along.X);
        float width = MathF.Max(40, Vector2.Distance(c, a) * 2);
        return Vector2.Dot(pixel - c, across) / width * MathF.PI * (Vector3.Dot(Vector3.Cross(axis, view), camera.Ray(c + across * 10).Direction - camera.Ray(c).Direction) > 0 ? -1 : 1);
    }

    private static float ToSegment(Vector2 p, Vector2 a, Vector2 b)
    {
        var ab = b - a;
        float t = ab.LengthSquared() < 1e-6f ? 0 : Math.Clamp(Vector2.Dot(p - a, ab) / ab.LengthSquared(), 0, 1);
        return Vector2.Distance(p, a + ab * t);
    }

    private (Vector3, Vector3)[] Ring(Vector3 axis)
    {
        Basis(axis, out var u, out var v);
        const int n = 64;
        var at = Enumerable.Range(0, n + 1).Select(i => _pivot + (u * MathF.Cos(i * 2 * MathF.PI / n) + v * MathF.Sin(i * 2 * MathF.PI / n)) * _scale * RingRadius).ToArray();
        return Enumerable.Range(0, n).Select(i => (at[i], at[i + 1])).ToArray();
    }

    private static void Basis(Vector3 n, out Vector3 u, out Vector3 v)
    {
        u = Vector3.Normalize(Vector3.Cross(MathF.Abs(n.Y) > 0.95f ? Vector3.UnitX : Vector3.UnitY, n));
        v = Vector3.Cross(n, u);
    }

    // ---------- drawing ----------

    private Color Tint(GizmoHandle h, Color c) => h == _hot ? Yellow : c;

    private void Build()
    {
        _built = true;
        Root.Children.Clear();
        Paint?.Clear();
        foreach (var (h, colour) in new[] { (GizmoHandle.X, Red), (GizmoHandle.Y, Green), (GizmoHandle.Z, Blue) })
        {
            var axis = Axis(h);
            var tint = Tint(h, colour);
            if (_mode == GizmoMode.Turn)
            {
                Lines(Ring(axis), tint, h == _hot ? 3 : 2);
                continue;
            }
            var end = _pivot + axis * _scale * Reach;
            Lines(new[] { (_pivot, end) }, tint, h == _hot ? 3.2 : 2.2);
            if (_mode == GizmoMode.Move) Cone(end - axis * _scale * 0.1f, end + axis * _scale * 0.03f, _scale * 0.034f, tint);
            else Cube(end, _scale * 0.036f, tint);
        }
        if (_mode == GizmoMode.Move)
        {
            Quad(Vector3.UnitX, Vector3.UnitY, Tint(GizmoHandle.XY, Blue));
            Quad(Vector3.UnitX, Vector3.UnitZ, Tint(GizmoHandle.XZ, Green));
            Quad(Vector3.UnitY, Vector3.UnitZ, Tint(GizmoHandle.YZ, Red));
        }
        if (_mode == GizmoMode.Size) Cube(_pivot, _scale * 0.05f, Tint(GizmoHandle.All, White));
    }

    private static SDX.Vector3 V(Vector3 v) => new(v.X, v.Y, v.Z);

    private void Lines(IEnumerable<(Vector3 A, Vector3 B)> lines, Color colour, double thickness)
    {
        if (Paint != null)
        {
            foreach (var (a, b) in lines) Paint.Line(a, b, colour, thickness);
            return;
        }
        var builder = new LineBuilder();
        foreach (var (a, b) in lines) builder.AddLine(V(a), V(b));
        Root.Children.Add(new LineGeometryModel3D
        {
            Geometry = builder.ToLineGeometry3D(), Color = colour, Thickness = thickness,
            DepthBias = -100000, RenderOrder = 10000, IsThrowingShadow = false, EnableViewFrustumCheck = false, IsHitTestVisible = false
        });
    }

    private void Cone(Vector3 from, Vector3 tip, float radius, Color colour)
    {
        Basis(Vector3.Normalize(tip - from), out var u, out var v);
        var points = new Vector3Collection { V(tip), V(from) };
        var index = new IntCollection();
        const int n = 18;
        for (int i = 0; i < n; i++)
        {
            points.Add(V(from + (u * MathF.Cos(i * 2 * MathF.PI / n) + v * MathF.Sin(i * 2 * MathF.PI / n)) * radius));
            foreach (int k in new[] { 0, 2 + i, 2 + (i + 1) % n, 1, 2 + (i + 1) % n, 2 + i }) index.Add(k);
        }
        Solid(points, index, colour);
    }

    private void Cube(Vector3 at, float half, Color colour)
    {
        var points = new Vector3Collection();
        foreach (int i in Enumerable.Range(0, 8)) points.Add(V(at + new Vector3((i & 1) * 2 - 1, (i >> 1 & 1) * 2 - 1, (i >> 2 & 1) * 2 - 1) * half));
        var index = new IntCollection();
        foreach (int i in new[] { 0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5 }) index.Add(i);
        Solid(points, index, colour);
    }

    private void Quad(Vector3 a, Vector3 b, Color colour)
    {
        var c = _pivot + (a + b) * _scale * PlaneAt;
        float h = _scale * PlaneHalf;
        Solid(new Vector3Collection { V(c - a * h - b * h), V(c + a * h - b * h), V(c + a * h + b * h), V(c - a * h + b * h) },
            new IntCollection { 0, 1, 2, 0, 2, 3 }, Color.FromArgb(120, colour.R, colour.G, colour.B));
    }

    private void Solid(Vector3Collection points, IntCollection index, Color colour)
    {
        if (Paint != null)
        {
            Vector3 P(int i) => new(points[index[i]].X, points[index[i]].Y, points[index[i]].Z);
            for (int i = 0; i + 2 < index.Count; i += 3) Paint.Triangle(P(i), P(i + 1), P(i + 2), colour);
            return;
        }
        var c = new SDX.Color4(colour.R / 255f, colour.G / 255f, colour.B / 255f, colour.A / 255f);
        var geometry = new MeshGeometry3D { Positions = points, TriangleIndices = index };
        geometry.Normals = geometry.CalculateNormals();
        geometry.UpdateBounds();
        Root.Children.Add(new MeshGeometryModel3D
        {
            Geometry = geometry,
            Material = new PhongMaterial { DiffuseColor = new SDX.Color4(0, 0, 0, c.Alpha), AmbientColor = new SDX.Color4(0, 0, 0, 1), EmissiveColor = c, SpecularColor = new SDX.Color4(0, 0, 0, 1) },
            IsTransparent = colour.A < 255, CullMode = SDX.Direct3D11.CullMode.None,
            DepthBias = -100000, RenderOrder = 10000, IsThrowingShadow = false, EnableViewFrustumCheck = false, IsHitTestVisible = false
        });
    }
}

/// <summary>Which of a set of meshes a ray meets first.</summary>
public static class Picking
{
    /// <summary>The distance along <paramref name="ray"/> to the first triangle met, or null. Both sides of triangles count.</summary>
    public static float? Hit(ViewRay ray, MeshGeometry3D mesh, Matrix4x4 place) => Hit(ray, mesh, place, out _);

    /// <param name="triangle">the number of that triangle</param>
    /// <param name="all">takes every triangle met and how far it is, in no order</param>
    public static float? Hit(ViewRay ray, MeshGeometry3D mesh, Matrix4x4 place, out int triangle, List<(int Triangle, float Far)>? all = null)
    {
        triangle = -1;
        if (!Matrix4x4.Invert(place, out var back)) return null;
        var o = Vector3.Transform(ray.Origin, back);
        var d = Vector3.TransformNormal(ray.Direction, back);   // not made a unit again: distances stay the scene's
        var box = mesh.Bound;
        float enter = 0, exit = float.MaxValue;
        for (int i = 0; i < 3; i++)
        {
            float oi = i == 0 ? o.X : i == 1 ? o.Y : o.Z, di = i == 0 ? d.X : i == 1 ? d.Y : d.Z, lo = box.Minimum[i] - 1e-4f, hi = box.Maximum[i] + 1e-4f;
            if (MathF.Abs(di) < 1e-9f)
            {
                if (oi < lo || oi > hi) return null;
                continue;
            }
            float a = (lo - oi) / di, b = (hi - oi) / di;
            enter = MathF.Max(enter, MathF.Min(a, b));
            exit = MathF.Min(exit, MathF.Max(a, b));
        }
        if (enter > exit) return null;
        var p = mesh.Positions;
        var idx = mesh.TriangleIndices;
        float best = float.MaxValue;
        Vector3 At(int i) { var v = p[i]; return new Vector3(v.X, v.Y, v.Z); }
        for (int i = 0; i + 2 < idx.Count; i += 3)
        {
            var a = At(idx[i]);
            Vector3 e1 = At(idx[i + 1]) - a, e2 = At(idx[i + 2]) - a;
            var h = Vector3.Cross(d, e2);
            float det = Vector3.Dot(e1, h);
            if (MathF.Abs(det) < 1e-12f) continue;
            float f = 1 / det;
            var s = o - a;
            float u = f * Vector3.Dot(s, h);
            if (u < 0 || u > 1) continue;
            var q = Vector3.Cross(s, e1);
            float v = f * Vector3.Dot(d, q);
            if (v < 0 || u + v > 1) continue;
            float t = f * Vector3.Dot(e2, q);
            if (t > 1e-4f) all?.Add((i / 3, t));
            if (t > 1e-4f && t < best) { best = t; triangle = i / 3; }
        }
        return best < float.MaxValue ? best : null;
    }
}
