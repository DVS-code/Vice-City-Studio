using System.Numerics;
using System.Runtime.InteropServices;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using SharpDX.Mathematics.Interop;
using Buffer = SharpDX.Direct3D11.Buffer;
using Device = SharpDX.Direct3D11.Device;

namespace GTA6TechStudio.Services.World;

/// <summary>From the light that was drawn to what the screen shows (<see cref="WorldShaders.Finish"/>).</summary>
public sealed unsafe partial class WorldRenderer
{
    /// <summary>Something that is drawn into and read.</summary>
    internal sealed class Sheet : IDisposable
    {
        public readonly Texture2D Texture;
        public readonly RenderTargetView Into;
        public readonly ShaderResourceView? View;
        public readonly int Width, Height;

        public Sheet(Device device, int width, int height, Format format, int samples = 1, bool read = true)
        {
            (Width, Height) = (Math.Max(1, width), Math.Max(1, height));
            Texture = new Texture2D(device, new Texture2DDescription
            {
                Width = Width, Height = Height, MipLevels = 1, ArraySize = 1, Format = format, SampleDescription = new(samples, 0), Usage = ResourceUsage.Default,
                BindFlags = BindFlags.RenderTarget | (read ? BindFlags.ShaderResource : 0)
            });
            Into = new RenderTargetView(device, Texture);
            if (read) View = new ShaderResourceView(device, Texture);
        }

        public void Dispose()
        {
            View?.Dispose();
            Into.Dispose();
            Texture.Dispose();
        }
    }

    /// <summary>All that a view of one size is drawn into.</summary>
    internal sealed class Stage : IDisposable
    {
        private const Format Bright = Format.R11G11B10_Float;

        public readonly int Width, Height, Samples;
        public readonly Sheet Light, More, Moved;
        /// <summary>Only of the view itself: the picture of a resting camera, the corners at half the size, the bright light, and the tools.</summary>
        public readonly Sheet? Still, Mean, Away, Faced, Corners, Between, OverDrawn, Over;
        public readonly Sheet[] Down = Array.Empty<Sheet>();
        private readonly Texture2D _deep;
        public readonly DepthStencilView Depth;
        public readonly ShaderResourceView Deep;

        public Stage(Device device, int width, int height, int samples, bool whole)
        {
            (Width, Height, Samples) = (width, height, samples);
            Light = new(device, width, height, Bright, samples);
            More = new(device, width, height, Format.R8G8B8A8_UNorm, samples);
            Moved = new(device, width, height, Format.R16G16B16A16_Float);
            _deep = new Texture2D(device, new Texture2DDescription
            {
                Width = width, Height = height, MipLevels = 1, ArraySize = 1, Format = Format.R32_Typeless, SampleDescription = new(samples, 0), Usage = ResourceUsage.Default,
                BindFlags = BindFlags.DepthStencil | BindFlags.ShaderResource
            });
            Depth = new DepthStencilView(device, _deep, new DepthStencilViewDescription { Format = Format.D32_Float, Dimension = DepthStencilViewDimension.Texture2DMultisampled });
            Deep = new ShaderResourceView(device, _deep, new ShaderResourceViewDescription { Format = Format.R32_Float, Dimension = ShaderResourceViewDimension.Texture2DMultisampled });
            if (!whole) return;
            Still = new(device, width, height, Format.R16G16B16A16_Float);
            Mean = new(device, width, height, Format.R16G16B16A16_Float);
            int w = (width + 1) / 2, h = (height + 1) / 2;
            Away = new(device, w, h, Format.R32_Float);
            Faced = new(device, w, h, Format.R8G8B8A8_UNorm);
            Corners = new(device, w, h, Format.R8_UNorm);
            Between = new(device, w, h, Format.R8_UNorm);
            Down = Enumerable.Range(1, 5).Select(k => new Sheet(device, width >> k, height >> k, Bright)).ToArray();
            OverDrawn = new(device, width, height, Format.B8G8R8A8_UNorm_SRgb, samples, false);
            Over = new(device, width, height, Format.B8G8R8A8_UNorm_SRgb);
        }

        public void Start(DeviceContext gpu)
        {
            for (int k = 0; k < 14; k++) gpu.PixelShader.SetShaderResource(k, null);
            gpu.OutputMerger.SetTargets(Depth, Light.Into, More.Into);
            gpu.Rasterizer.SetViewport(0, 0, Width, Height);
            gpu.ClearRenderTargetView(Light.Into, new RawColor4(0, 0, 0, 0));
            gpu.ClearRenderTargetView(More.Into, new RawColor4(0.5f, 0.5f, 0, 0));
            gpu.ClearDepthStencilView(Depth, DepthStencilClearFlags.Depth, 0, 0);
        }

        public void StartOver(DeviceContext gpu)
        {
            for (int k = 0; k < 10; k++) gpu.PixelShader.SetShaderResource(k, null);
            gpu.OutputMerger.SetTargets(Depth, OverDrawn!.Into);
            gpu.Rasterizer.SetViewport(0, 0, Width, Height);
            gpu.ClearRenderTargetView(OverDrawn.Into, new RawColor4(0, 0, 0, 0));
        }

        public void JoinOver(DeviceContext gpu)
        {
            gpu.OutputMerger.ResetTargets();
            gpu.ResolveSubresource(OverDrawn!.Texture, 0, Over!.Texture, 0, Format.B8G8R8A8_UNorm_SRgb);
        }

        public void Dispose()
        {
            foreach (var x in new IDisposable?[] { Light, More, Moved, Still, Mean, Away, Faced, Corners, Between, OverDrawn, Over, Depth, Deep, _deep }.Concat(Down)) x?.Dispose();
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct StepData { public Vector2 Texel; public float Amount, Mix; public Vector4 Plain; }

    private Buffer _step = null!;
    private SamplerState _edge = null!;
    private BlendState _mean = null!;
    private Sheet[] _meters = Array.Empty<Sheet>();
    private int _meter;
    private bool _metIndoors, _met;

    private void MakeFinish()
    {
        using (var code = Compile(WorldShaders.Finish, "WholeV", "vs_5_0")) _vs["WholeV"] = new VertexShader(Device, code);
        foreach (var name in new[] { "HalfP", "CornerP", "SoftP", "DownP", "UpP", "MeterP", "ShowP", "CopyP" }) Pixel(WorldShaders.Finish, name);
        _step = new Buffer(Device, Marshal.SizeOf<StepData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        _edge = new SamplerState(Device, new SamplerStateDescription
        {
            Filter = Filter.MinMagMipLinear, AddressU = TextureAddressMode.Clamp, AddressV = TextureAddressMode.Clamp, AddressW = TextureAddressMode.Clamp, ComparisonFunction = Comparison.Never, MaximumLod = float.MaxValue
        });
        var d = new BlendStateDescription();
        d.RenderTarget[0] = new RenderTargetBlendDescription(true, BlendOption.BlendFactor, BlendOption.InverseBlendFactor, BlendOperation.Add, BlendOption.BlendFactor, BlendOption.InverseBlendFactor, BlendOperation.Add, ColorWriteMaskFlags.All);
        _mean = new BlendState(Device, d);
        _meters = new[] { new Sheet(Device, 1, 1, Format.R32_Float), new Sheet(Device, 1, 1, Format.R32_Float) };
        foreach (var m in _meters) _gpu.ClearRenderTargetView(m.Into, new RawColor4(0, 0, 0, 0));
        MakeClock();
    }

    private void DropFinish()
    {
        foreach (var x in new IDisposable?[] { _step, _edge, _mean }.Concat(_meters).Concat(_clocks.SelectMany(c => new IDisposable[] { c.Whole, c.From, c.To }))) x?.Dispose();
    }

    /// <summary>One step over a whole sheet: <paramref name="read"/> are what it reads and where.</summary>
    /// <param name="part">how much of it comes over what is there; 1: all</param>
    private void Whole(PixelShader shader, RenderTargetView[] into, int width, int height, StepData step, (int At, ShaderResourceView? View)[] read, float part = 1)
    {
        for (int k = 0; k < 11; k++) _gpu.PixelShader.SetShaderResource(k, null);
        _gpu.OutputMerger.SetTargets(null, into);
        _gpu.Rasterizer.SetViewport(0, 0, width, height);
        _gpu.UpdateSubresource(ref step, _step);
        _gpu.PixelShader.SetConstantBuffer(0, _frame);
        _gpu.PixelShader.SetConstantBuffer(1, _step);
        _gpu.PixelShader.SetSampler(2, _edge);
        foreach (var (at, view) in read) _gpu.PixelShader.SetShaderResource(at, view);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
        Use("WholeV", shader);
        States(part < 1 ? _mean : _off, _none, _solid);
        if (part < 1) _gpu.OutputMerger.SetBlendState(_mean, new RawColor4(part, part, part, part));
        _gpu.Draw(3, 0);
    }

    private void Whole(string shader, Sheet into, StepData step, params (int, ShaderResourceView?)[] read) => Whole(_ps[shader], new[] { into.Into }, into.Width, into.Height, step, read);

    /// <summary>Makes one picture of the samples, with its corners darkened; at rest it joins those before it.</summary>
    private void Gather(bool rests)
    {
        var s = _stage!;
        bool corners = Shadows && (Level == 0 || rests);
        var half = new Vector2(1f / s.Away!.Width, 1f / s.Away.Height);
        Whole(_ps["HalfP"], new[] { s.Away.Into, s.Faced!.Into }, s.Away.Width, s.Away.Height, default, new[] { (1, s.More.View), (2, (ShaderResourceView?)s.Deep) });
        if (corners)
        {
            Whole("CornerP", s.Corners!, new() { Texel = half }, (3, s.Away.View), (4, s.Faced.View));
            Whole("SoftP", s.Between!, new() { Texel = half with { Y = 0 } }, (3, s.Away.View), (5, s.Corners!.View));
            Whole("SoftP", s.Corners!, new() { Texel = half with { X = 0 } }, (3, s.Away.View), (5, s.Between!.View));
        }
        // the sky itself is asked at rest: close corners are left to this
        var into = rests ? s.Still! : s.Moved;
        Whole(Pixel(WorldShaders.Finish, "JoinP", s.Samples), new[] { into.Into }, s.Width, s.Height, new() { Texel = half, Amount = corners ? 1 : 0 },
            new[] { (0, s.Light.View), (1, s.More.View), (2, (ShaderResourceView?)s.Deep), (3, s.Away.View), (5, s.Corners!.View) });
        if (rests) Whole(_ps["CopyP"], new[] { s.Mean!.Into }, s.Width, s.Height, default, new[] { (6, s.Still!.View) }, 1f / _samples);
    }

    /// <summary>How much of the resting camera's picture is shown over the moving one's: it comes in softly.</summary>
    private float Rested { get { float t = Math.Clamp((_samples - 3) / (Enough * 0.35f), 0, 1); return t * t * (3 - 2 * t); } }

    private void Show(string? onto)
    {
        var s = _stage!;
        // the first of the resting ones are too few to show
        float rested = Rested;
        bool spills = Level == 0 || _samples > 0;
        if (spills)
        {
            Whole("DownP", s.Down[0], new() { Texel = new(0.5f / s.Down[0].Width, 0.5f / s.Down[0].Height), Amount = 1, Mix = 1 - rested }, (6, s.Moved.View), (7, s.Mean!.View));
            for (int k = 1; k < s.Down.Length; k++) Whole("DownP", s.Down[k], new() { Texel = new(1f / s.Down[k - 1].Width, 1f / s.Down[k - 1].Height) }, (6, s.Down[k - 1].View));
        }
        // the eye gets used to a room at once when it comes in, then slowly
        float quick = !_met || _metIndoors != Indoors || !Indoors ? 1 : _same > 0 ? 0.2f : 0.08f;
        (_met, _metIndoors) = (true, Indoors);
        var (had, now) = (_meters[_meter], _meters[_meter ^= 1]);
        Whole("MeterP", now, new() { Amount = quick }, (6, spills ? s.Down[^1].View : s.Moved.View), (10, had.View));
        if (spills)
            for (int k = s.Down.Length - 2; k >= 0; k--)
                Whole(_ps["UpP"], new[] { s.Down[k].Into }, s.Down[k].Width, s.Down[k].Height, new() { Texel = new(1f / s.Down[k + 1].Width, 1f / s.Down[k + 1].Height) }, new[] { (6, s.Down[k + 1].View) }, 0.55f);

        using var back = _chain!.GetBackBuffer<Texture2D>(0);
        using (var into = new RenderTargetView(Device, back))
            Whole(_ps["ShowP"], new[] { into }, s.Width, s.Height, new() { Amount = spills ? 0.045f : 0, Mix = rested },
                new[] { (6, s.Moved.View), (7, s.Mean!.View), (8, s.Down[0].View), (9, _overUsed ? s.Over!.View : _plain[4]), (10, now.View) });
        _gpu.OutputMerger.ResetTargets();
        if (onto != null) Save(back, onto);
        _chain.Present(0, PresentFlags.None);
    }

    // ---------- how long the card takes ----------

    private sealed class Clock { public Query Whole = null!, From = null!, To = null!; public bool Asked, Moving, Rests; }

    private Clock[] _clocks = Array.Empty<Clock>();
    private int _clockAt;

    /// <summary>Milliseconds the graphics card takes for a frame while the camera moves, and for one at rest.</summary>
    public float Took { get; private set; }
    public float TookResting { get; private set; }
    /// <summary>1: the card is slow, and what is dearest is left out while the camera moves.</summary>
    public int Level { get; private set; }
    private bool _kept;
    /// <summary>For tests: the level from now on.</summary>
    public void Keep(int level) => (Level, _kept) = (level, true);
    private int _slow, _fast;

    private void MakeClock() => _clocks = Enumerable.Range(0, 6).Select(_ => new Clock
    {
        Whole = new Query(Device, new QueryDescription { Type = QueryType.TimestampDisjoint }), From = new Query(Device, new QueryDescription { Type = QueryType.Timestamp }), To = new Query(Device, new QueryDescription { Type = QueryType.Timestamp })
    }).ToArray();

    private void Begin()
    {
        var c = _clocks[_clockAt];
        if (c.Asked)
        {
            c.Asked = false;
            if (_gpu.GetData(c.Whole, AsynchronousFlags.DoNotFlush, out QueryDataTimestampDisjoint whole) && !whole.Disjoint && _gpu.GetData(c.From, AsynchronousFlags.DoNotFlush, out long from) && _gpu.GetData(c.To, AsynchronousFlags.DoNotFlush, out long to))
            {
                float ms = (to - from) * 1000f / whole.Frequency;
                if (c.Moving) Judge(Took = Took == 0 ? ms : Took * 0.8f + ms * 0.2f);
                else if (c.Rests) TookResting = TookResting == 0 ? ms : TookResting * 0.8f + ms * 0.2f;
            }
        }
        _gpu.Begin(c.Whole);
        _gpu.End(c.From);
    }

    private void End(bool moving)
    {
        var c = _clocks[_clockAt];
        _gpu.End(c.To);
        _gpu.End(c.Whole);
        // drawing shadows anew, as while things are loaded, says nothing about how it flies
        (c.Asked, c.Moving) = (true, moving && !_casted);
        c.Rests = !moving;
        _clockAt = (_clockAt + 1) % _clocks.Length;
    }

    private void Judge(float ms)
    {
        if (_kept) return;
        _slow = ms > 18 ? _slow + 1 : 0;
        _fast = ms < 7 ? _fast + 1 : 0;
        if (_slow > 30 && Level == 0) (Level, _slow) = (1, 0);
        else if (_fast > 240 && Level == 1) (Level, _fast) = (0, 0);
    }
}
