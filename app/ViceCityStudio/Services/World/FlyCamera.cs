using System.Numerics;

namespace GTA6TechStudio.Services.World;

/// <summary>A camera that flies freely. The world is Y up here: the game's (x, y, z) is (x, z, -y).</summary>
public sealed class FlyCamera : IViewCamera
{
    public const float Fov = 65 * MathF.PI / 180;
    public static readonly float TanHalf = MathF.Tan(Fov / 2);
    private const float Near = 0.08f;

    private float _width = 1, _height = 1;

    public Vector3 Position { get; set; }
    /// <summary>0 looks north, a quarter turn east.</summary>
    public float Yaw { get; set; }
    public float Pitch { get; set; }

    public Vector3 Forward => new(MathF.Sin(Yaw) * MathF.Cos(Pitch), MathF.Sin(Pitch), -MathF.Cos(Yaw) * MathF.Cos(Pitch));
    public Vector3 Right => new(MathF.Cos(Yaw), 0, MathF.Sin(Yaw));
    public Vector3 Up => Vector3.Cross(Right, Forward);

    public void SetView(float width, float height) => (_width, _height) = (MathF.Max(1, width), MathF.Max(1, height));

    public void Turn(float right, float up)
    {
        Yaw = MathF.IEEERemainder(Yaw + right, MathF.Tau);
        Pitch = Math.Clamp(Pitch + up, -1.55f, 1.55f);
    }

    public void LookAt(Vector3 point, float from)
    {
        Position = point - Forward * from;
    }

    /// <summary>For what is already relative to the camera.</summary>
    public Matrix4x4 RelativeView
    {
        get
        {
            Vector3 r = Right, u = Up, b = -Forward;
            return new(r.X, u.X, b.X, 0, r.Y, u.Y, b.Y, 0, r.Z, u.Z, b.Z, 0, 0, 0, 0, 1);
        }
    }

    /// <summary>With no far end: the depth is 1 at the eye and goes to 0.</summary>
    public static Matrix4x4 Projection(float aspect) => new(1 / (TanHalf * aspect), 0, 0, 0, 0, 1 / TanHalf, 0, 0, 0, 0, 0, -1, 0, 0, Near, 0);

    public ViewRay Ray(Vector2 pixel)
    {
        float x = (pixel.X / _width * 2 - 1) * TanHalf * _width / _height, y = (1 - pixel.Y / _height * 2) * TanHalf;
        return new(Position, Vector3.Normalize(Forward + Right * x + Up * y));
    }

    public Vector2? Project(Vector3 point)
    {
        var rel = point - Position;
        float away = Vector3.Dot(rel, Forward);
        if (away < 0.02f) return null;
        float x = Vector3.Dot(rel, Right) / (away * TanHalf * _width / _height), y = Vector3.Dot(rel, Up) / (away * TanHalf);
        return new((x + 1) / 2 * _width, (1 - y) / 2 * _height);
    }

    /// <summary>Whether a ball may be seen.</summary>
    public bool Sees(Vector3 centre, float radius)
    {
        var rel = centre - Position;
        float away = Vector3.Dot(rel, Forward);
        if (away < -radius) return false;
        float tx = TanHalf * _width / _height;
        float x = MathF.Abs(Vector3.Dot(rel, Right)), y = MathF.Abs(Vector3.Dot(rel, Up));
        return x - away * tx <= radius * MathF.Sqrt(1 + tx * tx) && y - away * TanHalf <= radius * MathF.Sqrt(1 + TanHalf * TanHalf);
    }

    public static Vector3 ToGame(Vector3 v) => new(v.X, -v.Z, v.Y);
    public static Vector3 FromGame(Vector3 v) => new(v.X, v.Z, -v.Y);
}

/// <summary>The lines and triangles the tools draw over the world.</summary>
public sealed class GizmoPaint
{
    public List<ToolLine> Lines { get; } = new();
    public List<ToolCorner> Corners { get; } = new();

    public void Clear()
    {
        Lines.Clear();
        Corners.Clear();
    }

    public static uint Pack(Windows.UI.Color c) => (uint)(c.R | c.G << 8 | c.B << 16 | c.A << 24);

    public void Line(Vector3 a, Vector3 b, Windows.UI.Color colour, double width) => Lines.Add(new(a, (float)width, b, Pack(colour)));

    public void Triangle(Vector3 a, Vector3 b, Vector3 c, Windows.UI.Color colour)
    {
        foreach (var p in new[] { a, b, c }) Corners.Add(new(p, Pack(colour)));
    }

    /// <summary>A box in the space of <paramref name="place"/>.</summary>
    public void Box(Vector3 lo, Vector3 hi, Matrix4x4 place, Windows.UI.Color colour)
    {
        var at = Enumerable.Range(0, 8).Select(i => Vector3.Transform(new Vector3((i & 1) != 0 ? hi.X : lo.X, (i & 2) != 0 ? hi.Y : lo.Y, (i & 4) != 0 ? hi.Z : lo.Z), place)).ToArray();
        for (int i = 0; i < 8; i++)
            foreach (int bit in new[] { 1, 2, 4 })
                if ((i & bit) == 0) Line(at[i], at[i | bit], colour, 1.4);
    }
}
