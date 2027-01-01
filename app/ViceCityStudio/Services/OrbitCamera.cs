using HelixToolkit.WinUI;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.System;
using Vector3 = SharpDX.Vector3;

namespace GTA6TechStudio.Services;

/// <summary>
/// The viewer's own camera control: the camera always circles a target point, so it can't end up stuck or looking away
/// from the model. It listens on a transparent element above the viewport, since Helix's handlers pan on the left
/// button, and only snap (never rotate) when the view cube is grabbed.
///   left or right drag: rotate · middle drag or Shift+drag: pan · wheel: zoom · double-click: frame the model ·
///   click on the view cube: look from that side.
/// </summary>
public sealed class OrbitCamera : IViewCamera
{
    private enum Drag { None, Rotate, Pan, Taken }

    private const double ClickSlop = 4;          // px the pointer may move and still count as a click
    private const double CubeHalfSize = 16;      // px, the view cube as Helix draws it at ViewCubeSize 1
    private const float MaxPitch = 1.5533f;      // 89 degrees: straight up has no defined heading

    private readonly UIElement _surface;
    private readonly DispatcherTimer _animation;
    private Viewport3DX? _viewport;
    private bool _alone;

    private Vector3 _target = Vector3.Zero;
    private float _yaw = 0.69f, _pitch = 0.28f, _distance = 4f;
    private float _sceneRadius = 2f;

    private Drag _drag;
    private uint _pointer;
    private Point _start, _last;
    private bool _moved;
    private DateTime _lastClick;

    private float _toYaw, _toPitch, _fromYaw, _fromPitch;
    private DateTime _animationStart;

    /// <summary>Raised on a double-click: the page frames the selected model.</summary>
    public event Action? FrameRequested;

    /// <summary>Asked first for every press of the left button: true takes the drag, which then goes to <see cref="Dragged"/> and <see cref="Dropped"/>.</summary>
    public Func<System.Numerics.Vector2, bool>? Grab;
    public Action<System.Numerics.Vector2, bool>? Dragged;
    public Action? Dropped;

    /// <summary>The pointer moving with no button down, and a click that moved nothing (with whether Ctrl is down).</summary>
    public event Action<System.Numerics.Vector2>? Hovered;
    public event Action<System.Numerics.Vector2, bool>? Clicked;

    /// <summary>The camera was moved.</summary>
    public event Action? Changed;

    private static readonly System.Runtime.CompilerServices.ConditionalWeakTable<UIElement, OrbitCamera> Cameras = new();

    /// <summary>The camera that an element's mouse drives, if any.</summary>
    public static OrbitCamera? Of(UIElement surface) => Cameras.TryGetValue(surface, out var c) ? c : null;

    public OrbitCamera(UIElement surface)
    {
        _surface = surface;
        Cameras.AddOrUpdate(surface, this);
        surface.PointerPressed += OnPressed;
        surface.PointerMoved += OnMoved;
        surface.PointerReleased += OnReleased;
        surface.PointerCaptureLost += (_, e) => { if (e.Pointer.PointerId == _pointer) Stop(); };
        surface.PointerCanceled += (_, e) => { if (e.Pointer.PointerId == _pointer) Stop(); };
        surface.PointerWheelChanged += OnWheel;
        _animation = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(15) };
        _animation.Tick += (_, _) => StepAnimation();
    }

    /// <summary>The viewport to drive; a new one takes over the camera where the last one left it.</summary>
    public void Attach(Viewport3DX? viewport)
    {
        _animation.Stop();
        _drag = Drag.None;
        (_viewport, _alone) = (viewport, false);
        Apply();
    }

    /// <summary>Takes the mouse without a viewport: what draws the scene asks where the camera is.</summary>
    public void Attach()
    {
        Attach(null);
        _alone = true;
        Apply();
    }

    /// <summary>Puts the whole of a box in view, from a little to the side: the side towards +z, or the one towards -z, which is a vehicle's front.</summary>
    public void Frame(SharpDX.BoundingBox bounds, bool front = false, float room = 1.15f)
    {
        _sceneRadius = Math.Max((bounds.Maximum - bounds.Minimum).Length() / 2f, 0.05f);
        _yaw = front ? (float)Math.PI - 0.69f : 0.69f;
        _pitch = 0.28f;
        GoTo(bounds, room);
    }

    /// <summary>Goes to a part of the scene, looking the same way as now.</summary>
    public void GoTo(SharpDX.BoundingBox bounds, float room = 1.6f)
    {
        _animation.Stop();
        _target = (bounds.Minimum + bounds.Maximum) / 2f;
        _distance = Math.Max((bounds.Maximum - bounds.Minimum).Length() / 2f, 0.05f) / Spread * room
            * Math.Clamp(Height / Math.Max(Width, 1f), 1f, 3f);   // a view taller than wide sees less to the sides
        Apply();
    }

    /// <summary>Goes along with something that moves.</summary>
    public void Follow(System.Numerics.Vector3 by)
    {
        _target += new Vector3(by.X, by.Y, by.Z);
        Apply();
    }

    /// <summary>Looks at a part of the scene from a side (radians around y, 0 from +z) and a height.</summary>
    public void LookFrom(SharpDX.BoundingBox bounds, float yaw, float pitch, float room)
    {
        (_yaw, _pitch) = (yaw, pitch);
        GoTo(bounds, room);
    }

#if DEBUG
    /// <summary>Tests: looks at a box from a given side (radians around y, 0 towards +z) and nearly level.</summary>
    internal void TestLook(SharpDX.BoundingBox bounds, float yaw, float room, float pitch = 0.05f)
    {
        _yaw = yaw;
        _pitch = pitch;
        GoTo(bounds, room);
    }
#endif

    /// <summary>What the camera sees from top to bottom, in degrees. A wide view from near by stretches a face: people are looked at with
    /// <see cref="Portrait"/>.</summary>
    public float Lens { get; set; } = 45;
    public const float Portrait = 20;
    private float Spread => (float)Math.Tan(Lens * Math.PI / 360);
    public float Narrowness => Spread / (float)Math.Tan(Math.PI / 8);

    // ---------- for picking ----------

    private static System.Numerics.Vector3 N(Vector3 v) => new(v.X, v.Y, v.Z);
    private float PerPixel => 2f * Spread / Math.Max(Height, 1f);

    public System.Numerics.Vector3 Position => N(_target + Outward * _distance);
    public System.Numerics.Vector3 Forward => N(-Outward);

    public ViewRay Ray(System.Numerics.Vector2 pixel)
    {
        float x = (pixel.X - Width / 2) * PerPixel, y = (Height / 2 - pixel.Y) * PerPixel;
        return new ViewRay(Position, System.Numerics.Vector3.Normalize(N(-Outward + Right * x + Up * y)));
    }

    public System.Numerics.Vector2? Project(System.Numerics.Vector3 point)
    {
        var d = point - Position;
        float depth = System.Numerics.Vector3.Dot(d, Forward);
        if (depth < 1e-4f) return null;
        return new System.Numerics.Vector2(Width / 2 + System.Numerics.Vector3.Dot(d, N(Right)) / depth / PerPixel,
            Height / 2 - System.Numerics.Vector3.Dot(d, N(Up)) / depth / PerPixel);
    }

    /// <summary>From the target to the camera.</summary>
    private Vector3 Outward => new(
        (float)(Math.Cos(_pitch) * Math.Sin(_yaw)),
        (float)Math.Sin(_pitch),
        (float)(Math.Cos(_pitch) * Math.Cos(_yaw)));

    private Vector3 Right => new((float)Math.Cos(_yaw), 0, (float)-Math.Sin(_yaw));
    private Vector3 Up => Vector3.Cross(Outward, Right);

    /// <summary>Turns around what is looked at, by degrees, and goes nearer (over 1) or further.</summary>
    public void Turn(float right, float up, float nearer)
    {
        _animation.Stop();
        _yaw += right * MathF.PI / 180;
        _pitch = Math.Clamp(_pitch + up * MathF.PI / 180, -MaxPitch, MaxPitch);
        _distance /= Math.Clamp(nearer, 0.1f, 10f);
        Apply();
    }

    /// <summary>A click at a place of the view, as with the mouse.</summary>
    public void ClickAt(System.Numerics.Vector2 at) => Clicked?.Invoke(at, false);

#if DEBUG
    internal void TestTurn(float by) { _yaw += by * MathF.PI / 180; Apply(); }

    /// <summary>Looks at a point from a side (degrees) and a distance, for test pictures.</summary>
    public void Look(float yaw, float pitch, float distance, Vector3 at)
    {
        (_yaw, _pitch, _distance, _target) = (yaw * MathF.PI / 180, pitch * MathF.PI / 180, distance, at);
        Apply();
    }
#endif

    public void Apply()
    {
        if (_alone) Changed?.Invoke();
        if (_viewport?.Camera is not PerspectiveCamera camera) return;
        var outward = Outward;
        camera.FieldOfView = Lens;
        camera.Position = _target + outward * _distance;
        camera.LookDirection = outward * -_distance;
        camera.UpDirection = new Vector3(0, 1, 0);
        camera.NearPlaneDistance = Math.Max(_distance / 1000f, 0.0005f);
        camera.FarPlaneDistance = _distance * 10f + _sceneRadius * 100f;
        Changed?.Invoke();
    }

    // ---------- pointer ----------

    private void OnPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_viewport == null && !_alone || _drag != Drag.None) return;
        var point = e.GetCurrentPoint(_surface);
        bool shift = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift);
        _drag = point.Properties.IsMiddleButtonPressed || shift ? Drag.Pan
            : point.Properties.IsLeftButtonPressed && Grab?.Invoke(P(point.Position)) == true ? Drag.Taken : Drag.Rotate;
        _pointer = e.Pointer.PointerId;
        _start = _last = point.Position;
        _moved = false;
        _animation.Stop();
        _surface.CapturePointer(e.Pointer);
        e.Handled = true;
    }

    private void OnMoved(object sender, PointerRoutedEventArgs e)
    {
        if (_drag == Drag.None) Hovered?.Invoke(P(e.GetCurrentPoint(_surface).Position));
        if (_drag == Drag.None || e.Pointer.PointerId != _pointer) return;
        var point = e.GetCurrentPoint(_surface);
        var p = point.Properties;
        if (e.Pointer.PointerDeviceType == PointerDeviceType.Mouse &&
            !p.IsLeftButtonPressed && !p.IsRightButtonPressed && !p.IsMiddleButtonPressed)
        {
            End(e);   // the release went elsewhere
            return;
        }
        var now = point.Position;
        if (!_moved && Math.Abs(now.X - _start.X) < ClickSlop && Math.Abs(now.Y - _start.Y) < ClickSlop) return;
        _moved = true;
        float dx = (float)(now.X - _last.X), dy = (float)(now.Y - _last.Y);
        _last = now;
        if (_drag == Drag.Taken)
        {
            Dragged?.Invoke(P(now), e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control));
            e.Handled = true;
            return;
        }
        if (_drag == Drag.Rotate)
        {
            _yaw -= dx * 0.008f;
            _pitch = Math.Clamp(_pitch + dy * 0.008f, -MaxPitch, MaxPitch);
        }
        else
        {
            // One pixel of drag moves the target by one pixel's worth of world at the target's depth.
            float perPixel = 2f * _distance * Spread / Math.Max(Height, 1f);
            _target += Right * (-dx * perPixel) + Up * (dy * perPixel);
        }
        Apply();
        e.Handled = true;
    }

    private void OnReleased(object sender, PointerRoutedEventArgs e)
    {
        if (_drag == Drag.None || e.Pointer.PointerId != _pointer) return;
        bool click = !_moved, taken = _drag == Drag.Taken;
        End(e);
        if (taken)
        {
            e.Handled = true;
            return;
        }
        if (click)
        {
            if (CubeFace(_start) is { } face) LookFrom(face);
            else if (DateTime.UtcNow - _lastClick < TimeSpan.FromMilliseconds(400))
            {
                _lastClick = default;
                FrameRequested?.Invoke();
            }
            else
            {
                _lastClick = DateTime.UtcNow;
                Clicked?.Invoke(P(_start), e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control));
            }
        }
        e.Handled = true;
    }

    private static System.Numerics.Vector2 P(Point p) => new((float)p.X, (float)p.Y);

    private void Stop()
    {
        bool taken = _drag == Drag.Taken;
        _drag = Drag.None;
        if (taken) Dropped?.Invoke();
    }

    private void End(PointerRoutedEventArgs e)
    {
        Stop();
        _surface.ReleasePointerCapture(e.Pointer);
    }

    private void OnWheel(object sender, PointerRoutedEventArgs e)
    {
        int delta = e.GetCurrentPoint(_surface).Properties.MouseWheelDelta;
        _distance = Math.Clamp(_distance * (float)Math.Pow(0.88, delta / 120.0), _sceneRadius * 0.02f, _sceneRadius * 60f);
        Apply();
        e.Handled = true;
    }

    private float Width => (float)(_surface as FrameworkElement)!.ActualWidth;
    private float Height => (float)(_surface as FrameworkElement)!.ActualHeight;

    // ---------- view cube ----------

    private Point CubeCentre => _viewport == null ? default : new Point(
        (1 + _viewport.ViewCubeHorizontalPosition) / 2 * Width,
        (1 - _viewport.ViewCubeVerticalPosition) / 2 * Height);

    /// <summary>The outward direction of the view cube's face under a point, or null beside the cube.</summary>
    private Vector3? CubeFace(Point p)
    {
        if (_viewport is not { ShowViewCube: true, Visibility: Visibility.Visible }) return null;
        var centre = CubeCentre;
        float x = (float)((p.X - centre.X) / CubeHalfSize), y = (float)((centre.Y - p.Y) / CubeHalfSize);
        var direction = -Outward;
        var origin = Right * x + Up * y + Outward * 10f;
        // Ray against the box [-1, 1]: the axis entered last is the face that is seen.
        float enter = float.MinValue, exit = float.MaxValue;
        int axis = -1;
        for (int i = 0; i < 3; i++)
        {
            if (Math.Abs(direction[i]) < 1e-5f)
            {
                if (Math.Abs(origin[i]) > 1f) return null;
                continue;
            }
            float a = (-1f - origin[i]) / direction[i], b = (1f - origin[i]) / direction[i];
            if (a > b) (a, b) = (b, a);
            if (a > enter) { enter = a; axis = i; }
            exit = Math.Min(exit, b);
        }
        if (axis < 0 || enter > exit) return null;
        var face = Vector3.Zero;
        face[axis] = direction[axis] < 0 ? 1f : -1f;
        return face;
    }

    private void LookFrom(Vector3 direction)
    {
        _fromYaw = _yaw;
        _fromPitch = _pitch;
        if (Math.Abs(direction.Y) > 0.5f)
        {
            _toYaw = _yaw;
            _toPitch = Math.Sign(direction.Y) * MaxPitch;
        }
        else
        {
            _toPitch = 0;
            double wanted = Math.Atan2(direction.X, direction.Z);
            _toYaw = _yaw + (float)Math.IEEERemainder(wanted - _yaw, 2 * Math.PI);   // the short way round
        }
        _animationStart = DateTime.UtcNow;
        _animation.Start();
    }

    private void StepAnimation()
    {
        double t = Math.Min((DateTime.UtcNow - _animationStart).TotalMilliseconds / 300, 1);
        float k = (float)(1 - Math.Pow(1 - t, 3));
        _yaw = _fromYaw + (_toYaw - _fromYaw) * k;
        _pitch = _fromPitch + (_toPitch - _fromPitch) * k;
        Apply();
        if (t >= 1) _animation.Stop();
    }
}
