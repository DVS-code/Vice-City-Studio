using System.Collections.Concurrent;
using System.Numerics;
using System.Runtime.InteropServices;
using GTA6TechStudio.Services.World;
using HelixToolkit.SharpDX.Core;
using Microsoft.UI.Xaml.Controls;
using SharpDX.D3DCompiler;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using SharpDX.Mathematics.Interop;
using WinRT;
using Buffer = SharpDX.Direct3D11.Buffer;
using Device = SharpDX.Direct3D11.Device;
using Sheet = GTA6TechStudio.Services.World.WorldRenderer.Sheet;
using Stage = GTA6TechStudio.Services.World.WorldRenderer.Stage;
using StepData = GTA6TechStudio.Services.World.WorldRenderer.StepData;

namespace GTA6TechStudio.Services.Render;

[Flags]
public enum LookFlags : uint { None = 0, Picture = 1, Bumped = 2, BothSides = 4, Glass = 8, Floor = 16, Tube = 32, Unlit = 64, Laid = 128, Cut = 256, Tinted = 512, Once = 1024 }

/// <summary>What a surface is made of. Colours are linear.</summary>
public readonly record struct Look(Vector4 Colour, float Rough = 0.5f, float Metal = 0, float Coat = 0, Vector3 Glow = default, LookFlags Flags = LookFlags.None, TextureModel? Picture = null, TextureModel? Bump = null);

/// <summary>A model where it stands, in the workshop's space.</summary>
public readonly record struct Placed(HelixToolkit.SharpDX.Core.MeshGeometry3D Mesh, Matrix4x4 At, Look Look);

/// <summary>A small light without a shadow.</summary>
public readonly record struct Glint(Vector3 At, float Reach, Vector3 Colour);

[StructLayout(LayoutKind.Sequential)]
public readonly record struct SparkLine(Vector3 A, float Width, Vector3 B, uint Colour);

/// <summary>The room a car is shown in.</summary>
/// <param name="Tubes">half of what the ceiling's tubes take up along x and z, and how high they are</param>
public sealed record RoomPlan(List<Placed> Things, Vector3 Min, Vector3 Max, Vector3 Tubes, List<Glint> Glints);

/// <summary>
/// Draws a car in a workshop as a renderer would: paint under a coat that mirrors the room, a polished floor that mirrors the car, soft shadows, and a
/// picture that gets finer while the camera rests. It has a graphics device of its own; the finishing is the map's.
/// </summary>
public sealed unsafe class CarRenderer : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct SceneData
    {
        public Matrix4x4 View; public Vector3 Eye; public float Turn; public Vector4 Keep, KeepX, KeepZ; public Vector3 RoomMin; public float Mirrored; public Vector3 RoomMax; public float Around;
        public Vector3 From; public float Tubes; public Vector2 Pixel; public float InMirror, Spare;
        public Vector4 Lamp0, Lamp1, Lamp2, Lamp3, LampColour; public Matrix4x4 LampView0, LampView1, LampView2, LampView3;
        public fixed float SpotAt[32]; public fixed float SpotColour[32];
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct ThingData { public Matrix4x4 Place; public Vector4 Colour; public Vector3 Glow; public float Rough, Metal, Coat, Bumps; public uint Flags; }
    [StructLayout(LayoutKind.Sequential)]
    private struct FaceData { public Vector3 Ahead; public float Rough; public Vector3 Right; public float Levels; public Vector3 Up; public float Size; }

    private sealed class Shape : IDisposable
    {
        public Buffer Corners = null!, Indices = null!;
        public int Count;
        public bool Tinted;
        public Vector3 Middle;
        public bool Used;
        public void Dispose() { Corners.Dispose(); Indices.Dispose(); }
    }
    private sealed class Pic : IDisposable
    {
        public ShaderResourceView? View;
        public bool Holes, Used, Asked;
        public void Dispose() => View?.Dispose();
    }

    private const int ShadeSize = 1536, CubeSize = 1024, CubeLevels = 8, Enough = 48, Corner = 36;
    private const float Near = 0.08f, Exposure = 1f;

    private readonly SwapChainPanel _panel;
    private readonly Device _device;
    private readonly DeviceContext _gpu;
    private SwapChain1? _chain;
    private Stage? _stage, _mirror;
    private Sheet? _below, _belowMore;
    private Texture2D? _belowMips, _belowMoreMips;
    private ShaderResourceView? _belowView, _belowMoreView;
    private int _width, _height;

    private readonly Dictionary<string, VertexShader> _vs = new();
    private readonly Dictionary<string, PixelShader> _ps = new();
    private readonly Dictionary<string, InputLayout> _layouts = new();
    private readonly Buffer _scene, _thing, _face, _frame, _step;
    private readonly SamplerState _smooth, _edge, _compare;
    private readonly RasterizerState _both, _back, _bothTurned, _backTurned, _pushed, _shade;
    private readonly DepthStencilState _writes, _reads, _none;
    private readonly BlendState _off, _over, _mean;
    private readonly ShaderResourceView _white, _flat, _clear;
    private readonly Texture2D _shades;
    private readonly DepthStencilView[] _shadeInto = new DepthStencilView[4];
    private readonly ShaderResourceView _shadeView;
    private readonly Sheet _meter;
    private Texture2D? _room, _fill;
    private ShaderResourceView? _roomView, _fillView;

    private readonly Dictionary<HelixToolkit.SharpDX.Core.MeshGeometry3D, Shape?> _shapes = new(ReferenceEqualityComparer.Instance);
    private readonly Dictionary<TextureModel, Pic> _pics = new(ReferenceEqualityComparer.Instance);
    private readonly ConcurrentQueue<(TextureModel Of, int Width, int Height, byte[] Pixels, bool Colour)> _read = new();

    private RoomPlan? _plan;
    private bool _planNew;
    private List<Placed> _things = new();
    private List<SparkLine> _sparks = new();
    private GizmoPaint _tools = new();
    private Glint? _flash;
    private long _stamp;
    private (Vector3, Vector3, float, int, int, long) _told;
    private int _same, _samples, _shadeAt;
    private bool _shadesNew = true;
    private long _movedAt;
    private Buffer? _sparkBuffer, _lineBuffer, _cornerBuffer;
    private int _sparkRoom, _lineRoom, _cornerRoom;

    /// <summary>The picture gets finer with more of them.</summary>
    public bool Settling { get; private set; } = true;
    /// <summary>Pictures are still being read.</summary>
    public bool Reading => _pics.Values.Any(p => p.Asked && p.View == null);
    /// <summary>What was drawn last, for tests.</summary>
    public string Told => $"{_things.Count} things, {_shapes.Count} shapes, {_pics.Count} pictures, {_samples} of {Enough} samples";

    // ---------- the shaders, compiled once for all views ----------

    private static readonly (string Name, string Of)[] Names =
    {
        ("ThingV", "car"), ("ShadeV", "car"), ("ThingP", "car"), ("FaceV", "car"), ("RougherP", "car"), ("FillP", "car"), ("SparkV", "car"), ("SparkP", "car"),
        ("LineV", "world"), ("SolidV", "world"), ("FlatP", "world"),
        ("WholeV", "finish"), ("HalfP", "finish"), ("CornerP", "finish"), ("SoftP", "finish"), ("JoinP", "finish"), ("DownP", "finish"), ("UpP", "finish"), ("ShowP", "finish"), ("CopyP", "finish"), ("SteadyP", "finish"),
    };
    private static readonly Lazy<Dictionary<string, byte[]>> Codes = new(() => Names.AsParallel().WithDegreeOfParallelism(4).Select(n =>
    {
        using var code = WorldRenderer.Compile(n.Of switch { "car" => CarShaders.Source, "world" => WorldShaders.Source, _ => WorldShaders.Finish }, n.Name, n.Name.EndsWith('V') ? "vs_5_0" : "ps_5_0");
        return (n.Name, Bytes: code.Bytecode.Data);
    }).ToDictionary(c => c.Name, c => c.Bytes));

    /// <summary>Compiles the shaders ahead, off the window's thread.</summary>
    public static Task PrepareAsync() => Task.Run(() => _ = Codes.Value);

    public CarRenderer(SwapChainPanel panel)
    {
        _panel = panel;
        try { _device = new Device(DriverType.Hardware, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_1, FeatureLevel.Level_11_0); }
        catch (SharpDX.SharpDXException) { _device = new Device(DriverType.Warp, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_0); }
        _gpu = _device.ImmediateContext;
        foreach (var (name, code) in Codes.Value)
            if (name.EndsWith('V')) _vs[name] = new VertexShader(_device, code);
            else _ps[name] = new PixelShader(_device, code);
        InputElement At(string name, int index, Format format, int offset, bool each = false) => new(name, index, format, offset, 0, each ? InputClassification.PerInstanceData : InputClassification.PerVertexData, each ? 1 : 0);
        void Layout(string name, params InputElement[] of) => _layouts[name] = new InputLayout(_device, Codes.Value[name], of);
        Layout("ThingV", At("POSITION", 0, Format.R32G32B32_Float, 0), At("NORMAL", 0, Format.R32G32B32_Float, 12), At("TEXCOORD", 0, Format.R32G32_Float, 24), At("COLOR", 0, Format.R8G8B8A8_UNorm, 32));
        Layout("ShadeV", At("POSITION", 0, Format.R32G32B32_Float, 0));
        foreach (var name in new[] { "SparkV", "LineV" })
            Layout(name, At("POSITION", 0, Format.R32G32B32_Float, 0, true), At("WIDTH", 0, Format.R32_Float, 12, true), At("POSITION", 1, Format.R32G32B32_Float, 16, true), At("COLOR", 0, Format.R8G8B8A8_UNorm, 28, true));
        Layout("SolidV", At("POSITION", 0, Format.R32G32B32_Float, 0), At("COLOR", 0, Format.R8G8B8A8_UNorm, 12));

        Buffer Constants<T>() => new(_device, (Marshal.SizeOf<T>() + 15) / 16 * 16, ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        (_scene, _thing, _face, _frame, _step) = (Constants<SceneData>(), Constants<ThingData>(), Constants<FaceData>(), Constants<WorldRenderer.FrameData>(), Constants<StepData>());

        SamplerState Sampler(Filter filter, TextureAddressMode mode, Comparison compare = Comparison.Never) => new(_device, new SamplerStateDescription
        {
            Filter = filter, MaximumAnisotropy = 8, AddressU = mode, AddressV = mode, AddressW = mode, ComparisonFunction = compare, MaximumLod = float.MaxValue
        });
        _smooth = Sampler(Filter.Anisotropic, TextureAddressMode.Wrap);
        _edge = Sampler(Filter.MinMagMipLinear, TextureAddressMode.Clamp);
        _compare = Sampler(Filter.ComparisonMinMagLinearMipPoint, TextureAddressMode.Clamp, Comparison.GreaterEqual);

        // what is mirrored turns its triangles the other way round
        RasterizerState Raster(CullMode cull, bool turned = false, int bias = 0, float slope = 0) => new(_device, new RasterizerStateDescription
        {
            FillMode = FillMode.Solid, CullMode = cull, IsFrontCounterClockwise = !turned, IsDepthClipEnabled = true, IsMultisampleEnabled = true, DepthBias = bias, SlopeScaledDepthBias = slope
        });
        (_both, _back, _bothTurned, _backTurned) = (Raster(CullMode.None), Raster(CullMode.Back), Raster(CullMode.None, true), Raster(CullMode.Back, true));
        (_pushed, _shade) = (Raster(CullMode.None, false, 200, 1), Raster(CullMode.None, false, 0, -1.5f));

        DepthStencilState Depth(bool test, bool write) => new(_device, new DepthStencilStateDescription { IsDepthEnabled = test, DepthWriteMask = write ? DepthWriteMask.All : DepthWriteMask.Zero, DepthComparison = Comparison.GreaterEqual });
        (_writes, _reads, _none) = (Depth(true, true), Depth(true, false), Depth(false, false));

        BlendState Blend(BlendOption to, BlendOption from = BlendOption.One, bool both = false)
        {
            var d = new BlendStateDescription { IndependentBlendEnable = true };
            d.RenderTarget[0] = new RenderTargetBlendDescription(true, from, to, BlendOperation.Add, from == BlendOption.BlendFactor ? from : BlendOption.One, to, BlendOperation.Add, ColorWriteMaskFlags.All);
            d.RenderTarget[1] = new RenderTargetBlendDescription(false, BlendOption.One, BlendOption.Zero, BlendOperation.Add, BlendOption.One, BlendOption.Zero, BlendOperation.Add, both ? ColorWriteMaskFlags.All : 0);
            return new BlendState(_device, d);
        }
        (_off, _over, _mean) = (Blend(BlendOption.Zero, BlendOption.One, true), Blend(BlendOption.InverseSourceAlpha), Blend(BlendOption.InverseBlendFactor, BlendOption.BlendFactor));
        _overTools = MakeTools();

        ShaderResourceView Dot(uint colour)
        {
            using var dot = new Texture2D(_device, new Texture2DDescription { Width = 1, Height = 1, MipLevels = 1, ArraySize = 1, Format = Format.R8G8B8A8_UNorm, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource }, new SharpDX.DataRectangle((IntPtr)(&colour), 4));
            return new ShaderResourceView(_device, dot);
        }
        (_white, _flat, _clear) = (Dot(0xFFFFFFFF), Dot(0xFFFF8080), Dot(0));

        _shades = new Texture2D(_device, new Texture2DDescription
        {
            Width = ShadeSize, Height = ShadeSize, MipLevels = 1, ArraySize = 4, Format = Format.R32_Typeless, SampleDescription = new(1, 0), Usage = ResourceUsage.Default, BindFlags = BindFlags.DepthStencil | BindFlags.ShaderResource
        });
        for (int k = 0; k < 4; k++)
            _shadeInto[k] = new DepthStencilView(_device, _shades, new DepthStencilViewDescription { Format = Format.D32_Float, Dimension = DepthStencilViewDimension.Texture2DArray, Texture2DArray = new() { ArraySize = 1, FirstArraySlice = k } });
        _shadeView = new ShaderResourceView(_device, _shades, new ShaderResourceViewDescription { Format = Format.R32_Float, Dimension = ShaderResourceViewDimension.Texture2DArray, Texture2DArray = new() { ArraySize = 4, MipLevels = 1 } });
        // the exposure stays as it is: a white car is brighter than a black one
        _meter = new Sheet(_device, 1, 1, Format.R32_Float);
        _gpu.ClearRenderTargetView(_meter.Into, new RawColor4(Exposure, 0, 0, 0));
    }

    private readonly BlendState _overTools;
    private BlendState MakeTools()
    {
        var d = new BlendStateDescription();
        d.RenderTarget[0] = new RenderTargetBlendDescription(true, BlendOption.SourceAlpha, BlendOption.InverseSourceAlpha, BlendOperation.Add, BlendOption.One, BlendOption.InverseSourceAlpha, BlendOperation.Add, ColorWriteMaskFlags.All);
        return new BlendState(_device, d);
    }

    // ---------- what it is given ----------

    /// <summary>The room, whose pictures for the mirrors are taken with the next frame.</summary>
    public void Show(RoomPlan plan) => (_plan, _planNew, _stamp, _shadesNew) = (plan, true, _stamp + 1, true);

    /// <summary>The car, and what is with it. Any of it may be other things with each frame.</summary>
    public void Show(List<Placed> things, List<SparkLine> sparks, GizmoPaint tools, Glint? flash) =>
        (_things, _sparks, _tools, _flash, _stamp, _shadesNew) = (things, sparks, tools, flash, _stamp + 1, true);

    private Shape? ShapeOf(HelixToolkit.SharpDX.Core.MeshGeometry3D mesh)
    {
        if (_shapes.TryGetValue(mesh, out var known)) { if (known != null) known.Used = true; return known; }
        var (p, n, t, idx) = (mesh.Positions, mesh.Normals, mesh.TextureCoordinates, mesh.TriangleIndices);
        if (p == null || idx == null || p.Count == 0 || idx.Count < 3) return _shapes[mesh] = null;
        if (n?.Count != p.Count) n = mesh.CalculateNormals();
        bool uv = t?.Count == p.Count;
        bool tinted = mesh.Colors?.Count == p.Count;
        var corners = new float[p.Count * Corner / 4];
        var (min, max) = (new Vector3(float.MaxValue), new Vector3(float.MinValue));
        for (int i = 0, at = 0; i < p.Count; i++, at += Corner / 4)
        {
            var (a, b) = (p[i], n![i]);
            (corners[at], corners[at + 1], corners[at + 2], corners[at + 3], corners[at + 4], corners[at + 5]) = (a.X, a.Y, a.Z, b.X, b.Y, b.Z);
            if (uv) (corners[at + 6], corners[at + 7]) = (t![i].X, t[i].Y);
            corners[at + 8] = BitConverter.UInt32BitsToSingle(tinted ? (uint)mesh.Colors![i].ToRgba() : 0xFFFFFFFF);
            var v = new Vector3(a.X, a.Y, a.Z);
            (min, max) = (Vector3.Min(min, v), Vector3.Max(max, v));
        }
        var indices = idx.ToArray();
        return _shapes[mesh] = new Shape
        {
            Corners = Buffer.Create(_device, BindFlags.VertexBuffer, corners, corners.Length * 4, ResourceUsage.Immutable), Indices = Buffer.Create(_device, BindFlags.IndexBuffer, indices, indices.Length * 4, ResourceUsage.Immutable),
            Count = indices.Length, Middle = (min + max) / 2, Used = true, Tinted = tinted
        };
    }

    private Pic PicOf(TextureModel of, bool colour)
    {
        if (!_pics.TryGetValue(of, out var pic))
        {
            pic = _pics[of] = new Pic { Asked = true };
            TextureInfo? info = null;
            try { info = of.Load(); } catch (Exception ex) { App.Log($"rendered view: a picture: {ex.Message}"); }
            if (info?.Color4Array is { Length: > 0 } floats && floats.Length == info.Width * info.Height) Put(pic, info.Width, info.Height, MemoryMarshal.AsBytes<SharpDX.Color4>(floats.Select(c => new SharpDX.Color4(MathF.Pow(Math.Max(c.Red, 0), 2.2f), MathF.Pow(Math.Max(c.Green, 0), 2.2f), MathF.Pow(Math.Max(c.Blue, 0), 2.2f), c.Alpha)).ToArray()), Format.R32G32B32A32_Float, false);
            else if (info?.TextureRaw is { Length: > 0 } raw && raw.Length == info.Width * info.Height * 4 && info.PixelFormat == Format.B8G8R8A8_UNorm) Take((of, info.Width, info.Height, raw, colour));
            else if (info?.Texture is MemoryStream stream)
            {
                // also of one that was closed after it was read
                var bytes = stream.ToArray();
                Task.Run(() =>
                {
                    try { var (w, h, pixels) = Decode(bytes); _read.Enqueue((of, w, h, pixels, colour)); }
                    catch (Exception ex) { App.Log($"rendered view: a picture: {ex.Message}"); pic.Asked = false; }
                });
            }
            else pic.Asked = false;
        }
        pic.Used = true;
        return pic;
    }

    private static (int, int, byte[]) Decode(byte[] file)
    {
        using var wic = new SharpDX.WIC.ImagingFactory();
        using var stream = new SharpDX.WIC.WICStream(wic, new MemoryStream(file));
        using var decoder = new SharpDX.WIC.BitmapDecoder(wic, stream, SharpDX.WIC.DecodeOptions.CacheOnDemand);
        using var frame = decoder.GetFrame(0);
        using var converted = new SharpDX.WIC.FormatConverter(wic);
        converted.Initialize(frame, SharpDX.WIC.PixelFormat.Format32bppBGRA);
        var (w, h) = (converted.Size.Width, converted.Size.Height);
        var pixels = new byte[w * h * 4];
        converted.CopyPixels(pixels, w * 4);
        return (w, h, pixels);
    }

    private void Take((TextureModel Of, int Width, int Height, byte[] Pixels, bool Colour) read)
    {
        if (!_pics.TryGetValue(read.Of, out var pic)) return;
        for (int i = 3; i < read.Pixels.Length && !pic.Holes; i += 4) pic.Holes = read.Pixels[i] < 40;
        Put(pic, read.Width, read.Height, read.Pixels, read.Colour ? Format.B8G8R8A8_UNorm_SRgb : Format.B8G8R8A8_UNorm, true);
    }

    private void Put(Pic pic, int width, int height, ReadOnlySpan<byte> pixels, Format format, bool mips)
    {
        fixed (byte* p = pixels)
        {
            var d = new Texture2DDescription
            {
                Width = width, Height = height, MipLevels = mips ? 0 : 1, ArraySize = 1, Format = format, SampleDescription = new(1, 0), Usage = ResourceUsage.Default,
                BindFlags = BindFlags.ShaderResource | (mips ? BindFlags.RenderTarget : 0), OptionFlags = mips ? ResourceOptionFlags.GenerateMipMaps : 0
            };
            using var made = new Texture2D(_device, d);
            _gpu.UpdateSubresource(new SharpDX.DataBox((IntPtr)p, pixels.Length / height, 0), made, 0);
            pic.View = new ShaderResourceView(_device, made);
            if (mips) _gpu.GenerateMips(pic.View);
        }
        pic.Asked = false;
    }

    // ---------- a frame ----------

    private bool Fit()
    {
        int w = (int)Math.Round(_panel.ActualWidth * _panel.CompositionScaleX), h = (int)Math.Round(_panel.ActualHeight * _panel.CompositionScaleY);
        if (w < 8 || h < 8) return false;
        if (_chain != null && w == _width && h == _height) return true;
        (_width, _height) = (w, h);
        DropStages();
        _gpu.OutputMerger.ResetTargets();
        _gpu.Flush();
        if (_chain == null)
        {
            var d = new SwapChainDescription1
            {
                Width = w, Height = h, Format = Format.B8G8R8A8_UNorm, SampleDescription = new(1, 0), Usage = Usage.RenderTargetOutput, BufferCount = 2, Scaling = Scaling.Stretch, SwapEffect = SwapEffect.FlipSequential, AlphaMode = AlphaMode.Ignore
            };
            using var dxgi = _device.QueryInterface<SharpDX.DXGI.Device1>();
            dxgi.MaximumFrameLatency = 1;
            using var adapter = dxgi.Adapter;
            using var factory = adapter.GetParent<Factory2>();
            _chain = new SwapChain1(factory, _device, ref d);
            Marshal.ThrowExceptionForHR(_panel.As<WorldRenderer.ISwapChainPanelNative>().SetSwapChain(_chain.NativePointer));
        }
        else _chain.ResizeBuffers(2, w, h, Format.B8G8R8A8_UNorm, SwapChainFlags.None);
        using (var two = _chain.QueryInterface<SwapChain2>()) two.MatrixTransform = new RawMatrix3x2(1 / _panel.CompositionScaleX, 0, 0, 1 / _panel.CompositionScaleY, 0, 0);
        _stage = new Stage(_device, w, h, 4, true);
        int mw = Math.Max(1, w / 2), mh = Math.Max(1, h / 2);
        _mirror = new Stage(_device, mw, mh, 4, false);
        for (int i = 0; i < 2; i++) _steady[i] = new Sheet(_device, w, h, Format.R16G16B16A16_Float);
        (_hasSteady, _rested) = (false, false);
        (_below, _belowMore) = (new Sheet(_device, mw, mh, Format.R11G11B10_Float), new Sheet(_device, mw, mh, Format.R8G8B8A8_UNorm));
        (Texture2D, ShaderResourceView) Mips(Format format)
        {
            var t = new Texture2D(_device, new Texture2DDescription { Width = mw, Height = mh, MipLevels = 6, ArraySize = 1, Format = format, SampleDescription = new(1, 0), Usage = ResourceUsage.Default, BindFlags = BindFlags.ShaderResource | BindFlags.RenderTarget, OptionFlags = ResourceOptionFlags.GenerateMipMaps });
            return (t, new ShaderResourceView(_device, t));
        }
        (_belowMips, _belowView) = Mips(Format.R11G11B10_Float);
        (_belowMoreMips, _belowMoreView) = Mips(Format.R8G8B8A8_UNorm);
        _told = default;
        return true;
    }

    private void DropStages()
    {
        foreach (var x in new IDisposable?[] { _stage, _mirror, _below, _belowMore, _belowMips, _belowMoreMips, _belowView, _belowMoreView, _steady[0], _steady[1] }) x?.Dispose();
        (_steady[0], _steady[1]) = (null, null);
        (_stage, _mirror, _below, _belowMore, _belowMips, _belowMoreMips, _belowView, _belowMoreView) = (null, null, null, null, null, null, null, null);
    }

    private static Matrix4x4 Look(Vector3 right, Vector3 up, Vector3 ahead, Vector3 eye, float wide, float high, float near, Vector2 within = default)
    {
        // the depth runs backwards, from 1 at the eye
        var turn = new Matrix4x4(right.X * wide + ahead.X * within.X, up.X * high + ahead.X * within.Y, 0, ahead.X, right.Y * wide + ahead.Y * within.X, up.Y * high + ahead.Y * within.Y, 0, ahead.Y,
            right.Z * wide + ahead.Z * within.X, up.Z * high + ahead.Z * within.Y, 0, ahead.Z, 0, 0, near, 0);
        return Matrix4x4.CreateTranslation(-eye) * turn;
    }

    private static float Spread(int i, int b) { float f = 1, r = 0; for (; i > 0; i /= b) r += (f /= b) * (i % b); return r; }

    /// <summary>Draws what is shown from there, when it isn't all as it was and fine already.</summary>
    /// <param name="lens">what is seen from top to bottom, in radians</param>
    /// <param name="onto">where a copy is written as a PNG</param>
    public void Draw(Vector3 eye, Vector3 ahead, Vector3 up, float lens, string? onto = null)
    {
        if (_plan == null || !Fit()) return;
        while (_read.TryDequeue(out var read)) { Take(read); _stamp++; }
        var told = (eye, ahead, lens, _width, _height, _stamp);
        if (told == _told) _same++;
        else (_told, _same, _samples, _movedAt) = (told, 0, 0, System.Diagnostics.Stopwatch.GetTimestamp());
        Settling = _samples < Enough;
        if (!Settling && onto == null) return;

        var right = Vector3.Normalize(Vector3.Cross(ahead, up));
        up = Vector3.Cross(right, ahead);
        foreach (var s in _shapes.Values) if (s != null) s.Used = false;
        foreach (var p in _pics.Values) p.Used = false;
        // a mouse that drags stops for a moment now and then: the finer picture coming and going with that would flicker
        bool rests = _same >= 2 && !Reading && System.Diagnostics.Stopwatch.GetElapsedTime(_movedAt).TotalSeconds > 0.2;
        int k = rests && Settling ? ++_samples : 0;

        var d = new SceneData { RoomMin = _plan.Min, RoomMax = _plan.Max, From = new Vector3(0, 1.1f, 0), Keep = new Vector4(0, 0, 0, 1), KeepX = new Vector4(0, 0, 0, 1), KeepZ = new Vector4(0, 0, 0, 1), LampColour = new Vector4(LampPower, 1), Turn = k };
        Spots(ref d);
        Lamps(ref d, k);
        if (_planNew) { Around(d); _planNew = false; }

        float high = 1 / MathF.Tan(lens / 2), wide = high * _height / _width;
        var within = rests ? new Vector2((Spread(k, 2) * 2 - 1) / _width, (Spread(k, 3) * 2 - 1) / _height) : Vector2.Zero;
        (d.Around, d.Tubes, d.Eye) = (1, 1, eye);

        // from beyond a wall, or the ceiling, what hangs on it isn't in the way
        var hi = _plan.Max;
        const float hung = 0.8f;
        if (MathF.Abs(eye.X) > hi.X - 0.15f) d.KeepX = new Vector4(-MathF.Sign(eye.X), 0, 0, hi.X - hung);
        if (MathF.Abs(eye.Z) > hi.Z - 0.15f) d.KeepZ = new Vector4(0, 0, -MathF.Sign(eye.Z), hi.Z - hung);
        var all = eye.Y > _plan.Tubes.Y - 0.1f ? new Vector4(0, -1, 0, _plan.Tubes.Y - 0.1f) : new Vector4(0, 0, 0, 1);

        // the floor's mirror: the room as it is under the floor
        var turned = Matrix4x4.CreateScale(1, -1, 1);
        bool above = eye.Y > 0.01f;
        if (above)
        {
            d.View = turned * Look(right, up, ahead, eye, wide, high, Near, within);
            (d.Eye, d.InMirror, d.Keep, d.Pixel) = (eye with { Y = -eye.Y }, 1, new Vector4(0, 1, 0, 0.002f), new Vector2(1f / _mirror!.Width, 1f / _mirror.Height));
            _mirror.Start(_gpu);
            Set(d);
            All(true, true, eye);
            _gpu.OutputMerger.ResetTargets();
            _gpu.ResolveSubresource(_mirror.Light.Texture, 0, _belowMips, 0, Format.R11G11B10_Float);
            _gpu.ResolveSubresource(_mirror.More.Texture, 0, _belowMoreMips, 0, Format.R8G8B8A8_UNorm);
            _gpu.GenerateMips(_belowView);
            _gpu.GenerateMips(_belowMoreView);
        }

        d.View = Look(right, up, ahead, eye, wide, high, Near, within);
        (d.Eye, d.InMirror, d.Keep, d.Pixel, d.Mirrored) = (eye, 0, all, new Vector2(1f / _width, 1f / _height), above ? 1 : 0);
        _stage!.Start(_gpu);
        Set(d);
        All(false, false, eye);

        // as the map's finishing wants it
        var f = new WorldRenderer.FrameData { View = Look(right, up, ahead, Vector3.Zero, wide, high, Near), Eye = eye, Pixel = new Vector2(2f / _width, 2f / _height), PerPixel = 2 / high / _height, Exposure = Exposure, Indoors = 1, Turn = k };
        Matrix4x4.Invert(f.View, out f.Back);
        f.Before = Matrix4x4.CreateTranslation(eye - _eyeBefore) * _viewBefore;
        (_eyeBefore, _viewBefore) = (eye, f.View);
        _gpu.UpdateSubresource(ref f, _frame);
        Gather(rests);
        Tools(ref f);
        Finish(onto);

        Sweep(_shapes, s => s is { Used: false });
        Sweep(_pics, p => !p.Used && !p.Asked);
        _shadesNew = false;
        Settling = _samples < Enough;
    }

    private static void Sweep<K, T>(Dictionary<K, T> of, Func<T, bool> gone) where K : notnull where T : class?, IDisposable?
    {
        foreach (var (key, thing) in of.Where(x => gone(x.Value)).ToList()) { thing?.Dispose(); of.Remove(key); }
    }

    private static readonly Vector3 LampPower = new Vector3(1, 0.985f, 0.96f) * 8.5f;

    private void Spots(ref SceneData d)
    {
        int n = 0;
        void Put(ref SceneData d, Glint g)
        {
            if (n == 8) return;
            (d.SpotAt[n * 4], d.SpotAt[n * 4 + 1], d.SpotAt[n * 4 + 2], d.SpotAt[n * 4 + 3]) = (g.At.X, g.At.Y, g.At.Z, g.Reach);
            (d.SpotColour[n * 4], d.SpotColour[n * 4 + 1], d.SpotColour[n * 4 + 2]) = (g.Colour.X, g.Colour.Y, g.Colour.Z);
            n++;
        }
        if (_flash is { } flash) Put(ref d, flash);
        foreach (var g in _plan!.Glints) Put(ref d, g);
    }

    /// <summary>The four lamps that stand for the tubes, each over its quarter of them, and their shadows.</summary>
    private void Lamps(ref SceneData d, int k)
    {
        var tubes = _plan!.Tubes;
        // about the car, not the whole room: that is where shadows are looked at
        var (min, max) = (new Vector3(-1, 0, -2), new Vector3(1, 1.4f, 2));
        foreach (var t in _things)
            if (ShapeOf(t.Mesh) is { } s) { var m = Vector3.Transform(s.Middle, t.At); (min, max) = (Vector3.Min(min, m), Vector3.Max(max, m)); }
        var middle = (min + max) / 2;
        float reach = Math.Min((max - min).Length() / 2 + 1.2f, Math.Max(tubes.X, tubes.Z) + 6);
        var at = stackalloc Vector4[4];
        var views = stackalloc Matrix4x4[4];
        for (int i = 0; i < 4; i++)
        {
            var side = new Vector2(i % 2 * 2 - 1, i / 2 * 2 - 1);
            var off = k > 0 ? new Vector2(Spread(k + i * 7, 5) * 2 - 1, Spread(k + i * 7, 7) * 2 - 1) : Vector2.Zero;
            var lamp = new Vector3((side.X + off.X) * tubes.X / 2, tubes.Y - 0.05f, (side.Y + off.Y) * tubes.Z / 2);
            var ahead = Vector3.Normalize(middle - lamp);
            var right = Vector3.Normalize(Vector3.Cross(ahead, Vector3.UnitZ));
            float half = Math.Min(reach / Math.Max(Vector3.Distance(middle, lamp) * 0.75f, 0.5f), 3);
            views[i] = Look(right, Vector3.Cross(right, ahead), ahead, lamp, 1 / half, 1 / half, 0.5f);
            at[i] = new Vector4(lamp, 2 * half / ShadeSize);
        }
        (d.Lamp0, d.Lamp1, d.Lamp2, d.Lamp3) = (at[0], at[1], at[2], at[3]);
        (d.LampView0, d.LampView1, d.LampView2, d.LampView3) = (views[0], views[1], views[2], views[3]);
        // a car that only shakes keeps its shadow for a few frames: one of the four is drawn anew with each
        // after a rest they are of lamps a little aside, which a moving view would show as other shadows
        if (k == 0 && !_shadesNew && !_shadesAside) return;
        bool turns = k == 0 && _shadesDrawn && !_shadesAside && _same == 0 && _things.Count == _shadesOf;
        _shadeAt = (_shadeAt + 1) % 4;
        _gpu.PixelShader.SetShaderResource(6, null);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
        _gpu.InputAssembler.InputLayout = _layouts["ShadeV"];
        _gpu.VertexShader.Set(_vs["ShadeV"]);
        _gpu.PixelShader.Set(null);
        _gpu.VertexShader.SetConstantBuffer(0, _scene);
        _gpu.VertexShader.SetConstantBuffer(1, _thing);
        _gpu.Rasterizer.State = _shade;
        _gpu.OutputMerger.DepthStencilState = _writes;
        _gpu.Rasterizer.SetViewport(0, 0, ShadeSize, ShadeSize);
        var own = d;
        for (int i = 0; i < 4; i++)
        {
            if (turns && i != _shadeAt) continue;
            _gpu.OutputMerger.SetTargets(_shadeInto[i]);
            _gpu.ClearDepthStencilView(_shadeInto[i], DepthStencilClearFlags.Depth, 0, 0);
            own.View = views[i];
            _gpu.UpdateSubresource(ref own, _scene);
            foreach (var list in new[] { _things, _plan.Things })
                foreach (var t in list)
                {
                    if ((t.Look.Flags & (LookFlags.Glass | LookFlags.Laid | LookFlags.Unlit | LookFlags.Tube | LookFlags.Floor)) != 0 || ShapeOf(t.Mesh) is not { } s) continue;
                    // what is up under the ceiling would shade the lamps themselves
                    if (list == _plan.Things && Vector3.Transform(s.Middle, t.At).Y > 2) continue;
                    var one = new ThingData { Place = t.At };
                    _gpu.UpdateSubresource(ref one, _thing);
                    _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(s.Corners, Corner, 0));
                    _gpu.InputAssembler.SetIndexBuffer(s.Indices, Format.R32_UInt, 0);
                    _gpu.DrawIndexed(s.Count, 0, 0);
                }
        }
        _gpu.OutputMerger.ResetTargets();
        (_shadesDrawn, _shadesAside, _shadesOf) = (true, k > 0, _things.Count);
    }

    private bool _shadesDrawn, _shadesAside;
    private int _shadesOf;

    private void Set(in SceneData d)
    {
        var copy = d;
        _gpu.UpdateSubresource(ref copy, _scene);
        _gpu.VertexShader.SetConstantBuffer(0, _scene);
        _gpu.VertexShader.SetConstantBuffer(1, _thing);
        _gpu.PixelShader.SetConstantBuffer(0, _scene);
        _gpu.PixelShader.SetConstantBuffer(1, _thing);
        _gpu.PixelShader.SetSampler(0, _smooth);
        _gpu.PixelShader.SetSampler(1, _compare);
        _gpu.PixelShader.SetSampler(2, _edge);
        _gpu.PixelShader.SetShaderResources(2, _roomView, _fillView, d.Mirrored > 0 ? _belowView : null, d.Mirrored > 0 ? _belowMoreView : null, _shadeView);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
    }

    /// <summary>Draws the room, the car in it, and what is seen through, the furthest first.</summary>
    /// <param name="turned">it is seen in a mirror</param>
    /// <param name="below">it is the floor's mirror, which the floor isn't in</param>
    private void All(bool turned, bool below, Vector3 eye)
    {
        _gpu.InputAssembler.InputLayout = _layouts["ThingV"];
        _gpu.VertexShader.Set(_vs["ThingV"]);
        _gpu.PixelShader.Set(_ps["ThingP"]);
        const LookFlags through = LookFlags.Glass | LookFlags.Laid;
        _gpu.OutputMerger.BlendState = _off;
        _gpu.OutputMerger.DepthStencilState = _writes;
        foreach (var t in _plan!.Things) if ((t.Look.Flags & through) == 0 && !(below && (t.Look.Flags & LookFlags.Floor) != 0)) One(t, turned);
        foreach (var t in _things) if ((t.Look.Flags & through) == 0) One(t, turned);
        _gpu.OutputMerger.BlendState = _over;
        _gpu.OutputMerger.DepthStencilState = _reads;
        foreach (var t in _things) if ((t.Look.Flags & (through | LookFlags.Unlit)) == LookFlags.Laid) One(t, turned, true);
        float Far(Placed t) => ShapeOf(t.Mesh) is { } s ? Vector3.DistanceSquared(Vector3.Transform(s.Middle, t.At), eye) : 0;
        foreach (var t in _plan.Things.Concat(_things).Where(t => (t.Look.Flags & LookFlags.Glass) != 0 || (t.Look.Flags & (LookFlags.Laid | LookFlags.Unlit)) == (LookFlags.Laid | LookFlags.Unlit)).OrderByDescending(Far)) One(t, turned);
        if (_sparks.Count > 0)
        {
            _gpu.InputAssembler.InputLayout = _layouts["SparkV"];
            _gpu.VertexShader.Set(_vs["SparkV"]);
            _gpu.PixelShader.Set(_ps["SparkP"]);
            _gpu.OutputMerger.BlendState = _off;
            _gpu.Rasterizer.State = _both;
            Fill(ref _sparkBuffer, ref _sparkRoom, _sparks, 32);
            _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(_sparkBuffer, 32, 0));
            _gpu.DrawInstanced(6, _sparks.Count, 0, 0);
        }
    }

    private void One(in Placed t, bool turned, bool pushed = false)
    {
        if (ShapeOf(t.Mesh) is not { } s) return;
        var look = t.Look;
        var flags = look.Flags;
        Pic? pic = look.Picture == null ? null : PicOf(look.Picture, true), bump = look.Bump == null ? null : PicOf(look.Bump, false);
        if (pic?.View != null) flags |= LookFlags.Picture | (pic.Holes && (flags & (LookFlags.Glass | LookFlags.Laid)) == 0 ? LookFlags.Cut : 0);
        // a flame whose picture isn't there yet would be a white square
        else if ((flags & (LookFlags.Unlit | LookFlags.Laid)) == (LookFlags.Unlit | LookFlags.Laid)) return;
        if (bump?.View != null) flags |= LookFlags.Bumped;
        if (s.Tinted) flags |= LookFlags.Tinted;
        var d = new ThingData { Place = t.At, Colour = look.Colour, Glow = look.Glow, Rough = look.Rough, Metal = look.Metal, Coat = look.Coat, Bumps = 1, Flags = (uint)flags };
        _gpu.UpdateSubresource(ref d, _thing);
        _gpu.PixelShader.SetShaderResources(0, pic?.View ?? _white, bump?.View ?? _flat);
        bool both = (flags & LookFlags.BothSides) != 0;
        _gpu.Rasterizer.State = pushed ? _pushed : t.At.GetDeterminant() < 0 != turned ? both ? _bothTurned : _backTurned : both ? _both : _back;
        _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(s.Corners, Corner, 0));
        _gpu.InputAssembler.SetIndexBuffer(s.Indices, Format.R32_UInt, 0);
        _gpu.DrawIndexed(s.Count, 0, 0);
    }

    // ---------- the room all around, for mirrors ----------

    /// <summary>Right and up on each face of a cube, and where it looks (Direct3D's order).</summary>
    private static readonly (Vector3 Right, Vector3 Up, Vector3 Ahead)[] Faces =
    {
        (-Vector3.UnitZ, Vector3.UnitY, Vector3.UnitX), (Vector3.UnitZ, Vector3.UnitY, -Vector3.UnitX), (Vector3.UnitX, -Vector3.UnitZ, Vector3.UnitY),
        (Vector3.UnitX, Vector3.UnitZ, -Vector3.UnitY), (Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ), (-Vector3.UnitX, Vector3.UnitY, -Vector3.UnitZ),
    };

    /// <summary>Takes the room's pictures without the car: twice without the tubes, for the light that its walls hand on, then as mirrors see it.</summary>
    private void Around(SceneData d)
    {
        foreach (var x in new IDisposable?[] { _room, _roomView, _fill, _fillView }) x?.Dispose();
        (_roomView, _fillView) = (null, null);
        const int size = CubeSize * 2;
        Texture2D Cube(int across, int levels, bool own) => new(_device, new Texture2DDescription
        {
            Width = across, Height = across, MipLevels = levels, ArraySize = 6, Format = Format.R11G11B10_Float, SampleDescription = new(1, 0), Usage = ResourceUsage.Default,
            BindFlags = BindFlags.ShaderResource | BindFlags.RenderTarget, OptionFlags = ResourceOptionFlags.TextureCube | (own ? ResourceOptionFlags.GenerateMipMaps : 0)
        });
        using var raw = Cube(size, 0, true);
        using var rawView = new ShaderResourceView(_device, raw);
        using var deep = new Texture2D(_device, new Texture2DDescription { Width = size, Height = size, MipLevels = 1, ArraySize = 1, Format = Format.D32_Float, SampleDescription = new(1, 0), Usage = ResourceUsage.Default, BindFlags = BindFlags.DepthStencil });
        using var depth = new DepthStencilView(_device, deep);
        RenderTargetView Into(Texture2D of, int face, int level) => new(_device, of, new RenderTargetViewDescription { Format = Format.R11G11B10_Float, Dimension = RenderTargetViewDimension.Texture2DArray, Texture2DArray = new() { ArraySize = 1, FirstArraySlice = face, MipSlice = level } });
        var had = (_things, _sparks);
        (_things, _sparks) = (new(), new());

        void Take(float tubes)
        {
            (d.Eye, d.Tubes, d.Around, d.Pixel, d.Turn) = (d.From, tubes, _fillView == null ? 0 : 1, new Vector2(1f / size), 0);
            for (int i = 0; i < 6; i++)
            {
                var (right, up, ahead) = Faces[i];
                d.View = Look(right, up, ahead, d.From, 1, 1, Near);
                using var into = Into(raw, i, 0);
                _gpu.OutputMerger.SetTargets(depth, into);
                _gpu.Rasterizer.SetViewport(0, 0, size, size);
                _gpu.ClearRenderTargetView(into, new RawColor4(0, 0, 0, 1));
                _gpu.ClearDepthStencilView(depth, DepthStencilClearFlags.Depth, 0, 0);
                Set(d);
                All(true, false, d.From);
            }
            _gpu.OutputMerger.ResetTargets();
            _gpu.GenerateMips(rawView);
        }
        void Make(string shader, Texture2D into, int across, int levels)
        {
            _gpu.InputAssembler.InputLayout = null;
            _gpu.VertexShader.Set(_vs["FaceV"]);
            _gpu.PixelShader.Set(_ps[shader]);
            _gpu.PixelShader.SetConstantBuffer(2, _face);
            _gpu.PixelShader.SetSampler(2, _edge);
            _gpu.OutputMerger.BlendState = _off;
            _gpu.OutputMerger.DepthStencilState = _none;
            _gpu.Rasterizer.State = _both;
            for (int level = 0; level < levels; level++)
                for (int i = 0; i < 6; i++)
                {
                    var (right, up, ahead) = Faces[i];
                    var f = new FaceData { Ahead = ahead, Right = right, Up = up, Rough = level / (CubeLevels - 1f), Levels = levels, Size = size };
                    _gpu.UpdateSubresource(ref f, _face);
                    using var target = Into(into, i, level);
                    _gpu.PixelShader.SetShaderResource(7, null);
                    _gpu.OutputMerger.SetTargets(target);
                    _gpu.PixelShader.SetShaderResource(7, rawView);
                    _gpu.Rasterizer.SetViewport(0, 0, across >> level, across >> level);
                    _gpu.Draw(3, 0);
                }
            _gpu.PixelShader.SetShaderResource(7, null);
            _gpu.OutputMerger.ResetTargets();
        }

        // until it is made, something stands in for it: a mirror in a mirror shows little
        _room = Cube(CubeSize, CubeLevels, false);
        for (int i = 0; i < 6; i++) for (int level = 0; level < CubeLevels; level++) { using var v = Into(_room, i, level); _gpu.ClearRenderTargetView(v, new RawColor4(0.02f, 0.02f, 0.025f, 1)); }
        for (int round = 0; round < 2; round++)
        {
            Take(0);
            _fillView?.Dispose();
            _fill?.Dispose();
            _fill = Cube(16, 1, false);
            Make("FillP", _fill, 16, 1);
            _fillView = new ShaderResourceView(_device, _fill);
            _roomView ??= new ShaderResourceView(_device, _room);
        }
        Take(1);
        _gpu.PixelShader.SetShaderResource(2, null);
        Make("RougherP", _room, CubeSize, CubeLevels);
        (_things, _sparks) = had;
    }

    // ---------- the finishing, as the map's ----------

    private void Whole(string shader, RenderTargetView[] into, int width, int height, StepData step, (int At, ShaderResourceView? View)[] read, float part = 1)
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
        _gpu.InputAssembler.InputLayout = null;
        _gpu.VertexShader.Set(_vs["WholeV"]);
        _gpu.PixelShader.Set(_ps[shader]);
        _gpu.OutputMerger.DepthStencilState = _none;
        _gpu.Rasterizer.State = _both;
        _gpu.OutputMerger.SetBlendState(part < 1 ? _mean : _off, new RawColor4(part, part, part, part));
        _gpu.Draw(3, 0);
    }

    private void Whole(string shader, Sheet into, StepData step, params (int, ShaderResourceView?)[] read) => Whole(shader, new[] { into.Into }, into.Width, into.Height, step, read);

    /// <summary>The picture of a moving view, and the one before it.</summary>
    private readonly Sheet?[] _steady = new Sheet?[2];
    private bool _hasSteady, _rested;
    private Vector3 _eyeBefore;
    private Matrix4x4 _viewBefore = Matrix4x4.Identity;

    private void Gather(bool rests)
    {
        var s = _stage!;
        var half = new Vector2(1f / s.Away!.Width, 1f / s.Away.Height);
        Whole("HalfP", new[] { s.Away.Into, s.Faced!.Into }, s.Away.Width, s.Away.Height, default, new[] { (1, s.More.View), (2, (ShaderResourceView?)s.Deep) });
        Whole("CornerP", s.Corners!, new() { Texel = half }, (3, s.Away.View), (4, s.Faced.View));
        Whole("SoftP", s.Between!, new() { Texel = half with { Y = 0 } }, (3, s.Away.View), (5, s.Corners!.View));
        Whole("SoftP", s.Corners!, new() { Texel = half with { X = 0 } }, (3, s.Away.View), (5, s.Between!.View));
        Whole("JoinP", rests ? s.Still! : s.Moved, new() { Texel = half, Amount = 1 }, (0, s.Light.View), (1, s.More.View), (2, s.Deep), (3, s.Away.View), (5, s.Corners!.View));
        if (!rests)
        {
            // the first after a rest goes on from the finer picture
            var had = _rested ? s.Mean! : _steady[0]!;
            Whole("SteadyP", _steady[1]!, new() { Texel = new(1f / s.Width, 1f / s.Height), Amount = _hasSteady ? 0.15f : 1 }, (2, s.Deep), (6, s.Moved.View), (7, had.View));
            (_steady[0], _steady[1]) = (_steady[1], _steady[0]);
            (_hasSteady, _rested) = (true, false);
        }
        else if (_samples >= Enough / 2) _rested = true;
        if (rests && _samples > 0) Whole("CopyP", new[] { s.Mean!.Into }, s.Width, s.Height, default, new[] { (6, s.Still!.View) }, 1f / _samples);
    }

    /// <summary>The page's tools over the picture: lines and solids that nothing hides.</summary>
    private void Tools(ref WorldRenderer.FrameData f)
    {
        _toolsUsed = _tools.Lines.Count > 0 || _tools.Corners.Count > 0;
        if (!_toolsUsed) return;
        f.Turn = 0;
        _gpu.UpdateSubresource(ref f, _frame);
        _stage!.StartOver(_gpu);
        _gpu.VertexShader.SetConstantBuffer(0, _frame);
        _gpu.OutputMerger.BlendState = _overTools;
        _gpu.OutputMerger.DepthStencilState = _none;
        _gpu.Rasterizer.State = _both;
        _gpu.PixelShader.Set(_ps["FlatP"]);
        if (_tools.Lines.Count > 0)
        {
            _gpu.InputAssembler.InputLayout = _layouts["LineV"];
            _gpu.VertexShader.Set(_vs["LineV"]);
            Fill(ref _lineBuffer, ref _lineRoom, _tools.Lines, 32);
            _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(_lineBuffer, 32, 0));
            _gpu.DrawInstanced(6, _tools.Lines.Count, 0, 0);
        }
        if (_tools.Corners.Count > 0)
        {
            _gpu.InputAssembler.InputLayout = _layouts["SolidV"];
            _gpu.VertexShader.Set(_vs["SolidV"]);
            Fill(ref _cornerBuffer, ref _cornerRoom, _tools.Corners, 16);
            _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(_cornerBuffer, 16, 0));
            _gpu.Draw(_tools.Corners.Count, 0);
        }
        _stage.JoinOver(_gpu);
    }

    private bool _toolsUsed;

    private void Fill<T>(ref Buffer? buffer, ref int room, List<T> things, int stride) where T : unmanaged
    {
        if (buffer == null || room < things.Count)
        {
            buffer?.Dispose();
            room = Math.Max(256, things.Count * 3 / 2);
            buffer = new Buffer(_device, room * stride, ResourceUsage.Dynamic, BindFlags.VertexBuffer, CpuAccessFlags.Write, ResourceOptionFlags.None, 0);
        }
        var box = _gpu.MapSubresource(buffer, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
        CollectionsMarshal.AsSpan(things).CopyTo(new Span<T>((void*)box.DataPointer, things.Count));
        _gpu.UnmapSubresource(buffer, 0);
    }

    private void Finish(string? onto)
    {
        var s = _stage!;
        // the first pictures of a camera at rest are too few to show
        float t = Math.Clamp((_samples - 3) / (Enough * 0.35f), 0, 1), rested = t * t * (3 - 2 * t);
        Whole("DownP", s.Down[0], new() { Texel = new(0.5f / s.Down[0].Width, 0.5f / s.Down[0].Height), Amount = 1, Mix = 1 - rested }, (6, _steady[0]!.View), (7, s.Mean!.View));
        for (int k = 1; k < s.Down.Length; k++) Whole("DownP", s.Down[k], new() { Texel = new(1f / s.Down[k - 1].Width, 1f / s.Down[k - 1].Height) }, (6, s.Down[k - 1].View));
        for (int k = s.Down.Length - 2; k >= 0; k--)
            Whole("UpP", new[] { s.Down[k].Into }, s.Down[k].Width, s.Down[k].Height, new() { Texel = new(1f / s.Down[k + 1].Width, 1f / s.Down[k + 1].Height) }, new[] { (6, s.Down[k + 1].View) }, 0.6f);
        using var back = _chain!.GetBackBuffer<Texture2D>(0);
        using (var into = new RenderTargetView(_device, back))
            Whole("ShowP", new[] { into }, s.Width, s.Height, new() { Amount = 0.05f, Mix = rested }, new[] { (6, _steady[0]!.View), (7, s.Mean!.View), (8, s.Down[0].View), (9, _toolsUsed ? s.Over!.View : _clear), (10, _meter.View) });
        _gpu.OutputMerger.ResetTargets();
        if (onto != null) WorldRenderer.Save(_device, _gpu, back, onto);
        _chain.Present(0, PresentFlags.None);
    }

    public void Dispose()
    {
        try { _panel.As<WorldRenderer.ISwapChainPanelNative>().SetSwapChain(IntPtr.Zero); } catch (Exception ex) { App.Log($"rendered view: {ex.Message}"); }
        _gpu.ClearState();
        DropStages();
        foreach (var s in _shapes.Values) s?.Dispose();
        foreach (var p in _pics.Values) p.Dispose();
        foreach (var x in new IDisposable?[] { _chain, _scene, _thing, _face, _frame, _step, _smooth, _edge, _compare, _both, _back, _bothTurned, _backTurned, _pushed, _shade, _writes, _reads, _none, _off, _over, _mean, _overTools,
            _white, _flat, _clear, _shadeView, _shades, _meter, _roomView, _room, _fillView, _fill, _sparkBuffer, _lineBuffer, _cornerBuffer }.Concat(_shadeInto).Concat(_vs.Values).Concat(_ps.Values).Concat(_layouts.Values)) x?.Dispose();
        _gpu.Flush();
        _gpu.Dispose();
        _device.Dispose();
    }
}
