using System.Diagnostics;
using System.Numerics;

namespace GTA6TechStudio.Services.World;

/// <summary>A ray-traced picture that gets better while it is looked at: a thread of its own draws the scene and view it was last given.</summary>
public sealed class TraceRunner : IDisposable
{
    private sealed record Order(TraceScene Scene, TraceView View, int Width, int Height, int Turns);

    /// <summary>A picture: rows of blue, green, red and 255 from the top, its size, and how many samples it has. Raised on the drawing thread.</summary>
    public event Action<byte[], int, int, int>? Shown;
    /// <summary>The graphics card can't, or stopped. Raised on the drawing thread.</summary>
    public event Action<string>? Failed;

    /// <summary>How many samples a picture gets before it rests.</summary>
    public int Enough { get; set; } = 512;
    /// <summary>In stops, over what the view's own brightness asks for.</summary>
    public float Brighter { get; set; }
    /// <summary>A plain backdrop, as in a studio.</summary>
    public bool Plain { get; init; }

    private readonly AutoResetEvent _wake = new(false);
    private readonly Thread _thread;
    private volatile Order? _order;
    private volatile bool _gone;
    private (int X, int Y, TaskCompletionSource<(int Tag, int Material)?> Done)? _ask;
    private readonly object _asking = new();
    private CancellationTokenSource _off = new();

    public TraceRunner()
    {
        _thread = new Thread(Run) { IsBackground = true, Name = "ray tracer" };
        _thread.Start();
    }

    /// <summary>Draws this from now on.</summary>
    public void Show(TraceScene scene, TraceView view, int width, int height, int turns = 8)
    {
        if (_gone || width < 8 || height < 8) return;
        _order = new(scene, view, width, height, turns);
        CallOff();
        _wake.Set();
    }

    private void CallOff()
    {
        // the thread may be putting a new one in its place just now
        try { Volatile.Read(ref _off).Cancel(); } catch (ObjectDisposedException) { }
    }

    /// <summary>What is seen at a pixel of the last picture: the thing's tag and the material's place in its model.</summary>
    public Task<(int Tag, int Material)?> AtAsync(int x, int y)
    {
        var done = new TaskCompletionSource<(int, int)?>(TaskCreationOptions.RunContinuationsAsynchronously);
        lock (_asking)
        {
            _ask?.Done.TrySetResult(null);
            if (_gone) done.TrySetResult(null);
            else _ask = (x, y, done);
        }
        _wake.Set();
        return done.Task;
    }

    private void Answer(WorldTracer tracer)
    {
        (int X, int Y, TaskCompletionSource<(int Tag, int Material)?> Done)? ask;
        lock (_asking) (ask, _ask) = (_ask, null);
        if (ask is { } a) a.Done.TrySetResult(tracer.At(a.X, a.Y));
    }

    private void Run()
    {
        WorldTracer? tracer = null;
        try
        {
            tracer = new WorldTracer(Path.Combine(App.Settings.WorkFolder, "world", "tracer")) { Plain = Plain };
            Order? done = null;
            TraceScene? loaded = null;
            while (!_gone)
            {
                if (_order is not { } order || ReferenceEquals(order, done))
                {
                    if (done != null) Answer(tracer);
                    _wake.WaitOne();
                    continue;
                }
                var off = new CancellationTokenSource();
                Interlocked.Exchange(ref _off, off).Dispose();
                if (!ReferenceEquals(_order, order)) continue;
                if (!ReferenceEquals(loaded, order.Scene))
                {
                    var clock = Stopwatch.StartNew();
                    tracer.Load(loaded = order.Scene);
                    if (clock.ElapsedMilliseconds > 500) App.Log($"ray tracer: {order.Scene.Things.Count} things read in {clock.ElapsedMilliseconds} ms, left out {tracer.LeftOut}:{tracer.Times.TrimEnd(',')}");
                }
                tracer.Look(order.View, order.Width, order.Height, order.Turns);
                tracer.Stops = Brighter;
                var since = Stopwatch.StartNew();
                var whole = Stopwatch.StartNew();
                int n = 0;
                while (n < Enough && !_gone)
                {
                    // the first sample is always finished: while the view is turned there would be no picture otherwise
                    if (!tracer.Step(n == 0 ? default : off.Token, 30)) break;
                    n++;
                    if (n is 1 or 2 or 4 or 8 || since.ElapsedMilliseconds > 250 || n == Enough)
                    {
                        Shown?.Invoke(tracer.Picture(), order.Width, order.Height, n);
                        since.Restart();
                    }
                    Answer(tracer);
                    if (!ReferenceEquals(_order, order)) break;
                }
                if (!Plain) App.Log($"ray tracer: {n} samples of {order.Width} x {order.Height} in {whole.ElapsedMilliseconds} ms");
                if (ReferenceEquals(_order, order)) done = order;
            }
        }
        catch (Exception ex) when (ex is SharpDX.SharpDXException or ToolException or InvalidOperationException or OutOfMemoryException)
        {
            App.Log($"ray tracer: {ex}");
            if (!_gone) Failed?.Invoke(ex is ToolException ? ex.Message : "The graphics card can't draw this view.");
        }
        finally
        {
            _gone = true;
            lock (_asking) { _ask?.Done.TrySetResult(null); _ask = null; }
            tracer?.Dispose();
        }
    }

    public void Dispose()
    {
        _gone = true;
        CallOff();
        _wake.Set();
    }
}
