using System.Numerics;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml.Controls;
using SharpDX.D3DCompiler;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using SharpDX.Mathematics.Interop;
using WinRT;
using Buffer = SharpDX.Direct3D11.Buffer;
using Device = SharpDX.Direct3D11.Device;

namespace GTA6TechStudio.Services.World;

/// <summary>What a frame shows besides the models.</summary>
public sealed class WorldLayers
{
    public bool Roads, Lights, Sea = true;
    /// <summary>The collision and navigation pieces in view: corners of 16 bytes, three a triangle.</summary>
    public readonly List<(Buffer Corners, int Count, bool Navigation)> Pieces = new();
}

[StructLayout(LayoutKind.Sequential)]
public readonly record struct ToolLine(Vector3 From, float Width, Vector3 To, uint Colour);

[StructLayout(LayoutKind.Sequential)]
public readonly record struct ToolCorner(Vector3 At, uint Colour);

/// <summary>
/// Draws the world with Direct3D 11 into a SwapChainPanel. The viewport of the other pages (Helix) makes an element of every
/// model; here ten thousand are drawn, so models are drawn in groups and everything else in single calls.
/// </summary>
public sealed unsafe partial class WorldRenderer : IDisposable
{
    [ComImport, Guid("63aad0b8-7c24-40ff-85a8-640d944cc325"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ISwapChainPanelNative { [PreserveSig] int SetSwapChain(IntPtr swapChain); }

    [StructLayout(LayoutKind.Sequential)]
    private struct FrameData
    {
        public Matrix4x4 View; public Vector3 Eye; public float Fog; public Vector2 Pixel; public float PerPixel, Time;
        public Matrix4x4 Back;
        public Vector3 Sun; public float Night;
        public Vector3 SunLight; public float Exposure;
        public Vector3 Zenith; public float Lamps;
        public Vector3 Horizon; public float Spare1;
        public Vector3 SkyFill; public float Spare2;
        public Vector3 GroundFill; public float Spare3;
        public Matrix4x4 Shadow; public Vector4 ShadowInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct DrawData { public Vector4 Tint; public float Cut, Lit; public Vector2 Spare; }

    private const int Samples = 4;
    /// <summary>The sun's map: its side in texels, and how far around the eye it reaches (metres; it is twice this across).</summary>
    private const int SunSize = 4096;
    private const float SunReach = 320;

    public Device Device { get; }
    private readonly DeviceContext _gpu;
    private readonly SwapChainPanel _panel;
    private SwapChain1? _chain;
    private RenderTargetView? _colour;
    private Texture2D? _colourTexture, _depthTexture;
    private DepthStencilView? _depth;
    private int _width, _height;

    private readonly Buffer _frame, _draw;
    private Buffer? _places;
    private int _placesRoom;
    private Buffer? _lines, _corners;
    private Buffer? _roads, _lamps;
    private int _roadCount, _lampCount;

    private readonly Dictionary<string, VertexShader> _vs = new();
    private readonly Dictionary<string, PixelShader> _ps = new();
    private readonly Dictionary<string, InputLayout> _layouts = new();
    private readonly SamplerState _sampler;
    private readonly RasterizerState _solid, _wire, _pushed;
    private readonly DepthStencilState _writes, _reads, _none;
    private readonly BlendState _off, _over, _add;
    private readonly ShaderResourceView _white;
    private readonly Texture2D _sunTexture;
    private readonly DepthStencilView _sunDepth;
    private readonly ShaderResourceView _sunView;
    private readonly SamplerState _compare;
    private readonly RasterizerState _sunRaster;
    private readonly DepthStencilState _sunWrites;
    private readonly System.Diagnostics.Stopwatch _clock = System.Diagnostics.Stopwatch.StartNew();

    public int Calls { get; private set; }
    public int Placed { get; private set; }
    public float Fog { get; set; } = 0.00016f;
    /// <summary>The light of the time of day.</summary>
    public SkyLight Light { get; set; } = SkyLight.At(14);
    /// <summary>Whether models cast shadows in the sun (or the moon).</summary>
    public bool Shadows { get; set; } = true;
    /// <summary>The street lights are drawn at night whether or not their layer is on, once they have been read.</summary>
    public bool HasLights => _lamps != null;

    public WorldRenderer(SwapChainPanel panel)
    {
        _panel = panel;
        try { Device = new Device(DriverType.Hardware, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_1, FeatureLevel.Level_11_0); }
        catch (SharpDX.SharpDXException) { Device = new Device(DriverType.Warp, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_0); }
        using (var many = Device.QueryInterfaceOrNull<Multithread>()) many?.SetMultithreadProtected(true);
        _gpu = Device.ImmediateContext;
        _frame = new Buffer(Device, Marshal.SizeOf<FrameData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        _draw = new Buffer(Device, Marshal.SizeOf<DrawData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);

        var place = Enumerable.Range(0, 4).Select(i => new InputElement("PLACE", i, Format.R32G32B32A32_Float, i * 16, 1, InputClassification.PerInstanceData, 1));
        Vertex("ModelV", new[]
        {
            new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("NORMAL", 0, Format.R8G8B8A8_SNorm, 12, 0),
            new InputElement("TEXCOORD", 0, Format.R32G32_Float, 16, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 24, 0)
        }.Concat(place).ToArray());
        Vertex("ShadowV", new[]
        {
            new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("NORMAL", 0, Format.R8G8B8A8_SNorm, 12, 0),
            new InputElement("TEXCOORD", 0, Format.R32G32_Float, 16, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 24, 0)
        }.Concat(place).ToArray());
        Vertex("SeaV");
        Vertex("SkyV");
        InputElement One(string name, int index, Format format, int at) => new(name, index, format, at, 0, InputClassification.PerInstanceData, 1);
        Vertex("RoadV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("POSITION", 1, Format.R32G32B32_Float, 12), One("KIND", 0, Format.R32_UInt, 24));
        Vertex("LampV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("KIND", 0, Format.R32_UInt, 12));
        Vertex("LineV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("WIDTH", 0, Format.R32_Float, 12), One("POSITION", 1, Format.R32G32B32_Float, 16), One("COLOR", 0, Format.R8G8B8A8_UNorm, 28));
        Vertex("PieceV", new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 12, 0));
        Vertex("SolidV", new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 12, 0));
        foreach (var name in new[] { "ModelP", "PickedP", "SeaP", "FlatP", "LampP", "PieceP", "SkyP", "ShadowP" })
        {
            using var code = Compile(name, "ps_5_0");
            _ps[name] = new PixelShader(Device, code);
        }

        _sampler = new SamplerState(Device, new SamplerStateDescription
        {
            Filter = Filter.Anisotropic, MaximumAnisotropy = 8, AddressU = TextureAddressMode.Wrap, AddressV = TextureAddressMode.Wrap, AddressW = TextureAddressMode.Wrap,
            ComparisonFunction = Comparison.Never, MaximumLod = float.MaxValue
        });
        RasterizerState Raster(FillMode fill, int bias) => new(Device, new RasterizerStateDescription
        {
            FillMode = fill, CullMode = CullMode.None, IsFrontCounterClockwise = true, IsDepthClipEnabled = true, IsMultisampleEnabled = true, DepthBias = bias
        });
        _solid = Raster(FillMode.Solid, 0);
        _wire = Raster(FillMode.Wireframe, 16);
        _pushed = Raster(FillMode.Solid, 8);
        // the depth runs backwards (1 at the eye, 0 far off): that keeps it exact at kilometres
        DepthStencilState Depth(bool test, bool write) => new(Device, new DepthStencilStateDescription
        {
            IsDepthEnabled = test, DepthWriteMask = write ? DepthWriteMask.All : DepthWriteMask.Zero, DepthComparison = Comparison.GreaterEqual
        });
        _writes = Depth(true, true);
        _reads = Depth(true, false);
        _none = Depth(false, false);
        _off = Blend(false, BlendOption.One, BlendOption.Zero);
        _over = Blend(true, BlendOption.SourceAlpha, BlendOption.InverseSourceAlpha);
        _add = Blend(true, BlendOption.One, BlendOption.One);

        using var dot = new Texture2D(Device, new Texture2DDescription
        {
            Width = 1, Height = 1, MipLevels = 1, ArraySize = 1, Format = Format.R8G8B8A8_UNorm, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource
        }, new SharpDX.DataRectangle(Pin(0xFFB4B4B4), 4));
        _white = new ShaderResourceView(Device, dot);

        _sunTexture = new Texture2D(Device, new Texture2DDescription
        {
            Width = SunSize, Height = SunSize, MipLevels = 1, ArraySize = 1, Format = Format.R32_Typeless, SampleDescription = new(1, 0), Usage = ResourceUsage.Default,
            BindFlags = BindFlags.DepthStencil | BindFlags.ShaderResource
        });
        _sunDepth = new DepthStencilView(Device, _sunTexture, new DepthStencilViewDescription { Format = Format.D32_Float, Dimension = DepthStencilViewDimension.Texture2D });
        _sunView = new ShaderResourceView(Device, _sunTexture, new ShaderResourceViewDescription { Format = Format.R32_Float, Dimension = SharpDX.Direct3D.ShaderResourceViewDimension.Texture2D, Texture2D = { MipLevels = 1 } });
        _compare = new SamplerState(Device, new SamplerStateDescription
        {
            Filter = Filter.ComparisonMinMagLinearMipPoint, AddressU = TextureAddressMode.Border, AddressV = TextureAddressMode.Border, AddressW = TextureAddressMode.Border,
            BorderColor = new RawColor4(1, 1, 1, 1), ComparisonFunction = Comparison.LessEqual, MaximumLod = 0
        });
        _sunRaster = new RasterizerState(Device, new RasterizerStateDescription
        {
            FillMode = FillMode.Solid, CullMode = CullMode.None, IsDepthClipEnabled = false, DepthBias = 400, SlopeScaledDepthBias = 2.5f, DepthBiasClamp = 0.0001f
        });
        _sunWrites = new DepthStencilState(Device, new DepthStencilStateDescription { IsDepthEnabled = true, DepthWriteMask = DepthWriteMask.All, DepthComparison = Comparison.Less });
    }

    /// <summary>
    /// The sun's map, relative to the eye: square, <see cref="SunReach"/> about a point ahead of the eye, looking along the
    /// light. Its middle keeps to whole texels as the eye moves, so the shadows' edges don't crawl.
    /// </summary>
    private static Matrix4x4 SunMatrix(FlyCamera camera, Vector3 sun)
    {
        const float Depth = 4000;
        var ahead = new Vector3(camera.Forward.X, 0, camera.Forward.Z);
        ahead = ahead.LengthSquared() > 1e-6f ? Vector3.Normalize(ahead) * SunReach * 0.45f : Vector3.Zero;
        var up = MathF.Abs(sun.Y) > 0.99f ? Vector3.UnitZ : Vector3.UnitY;
        var turn = Matrix4x4.CreateLookAt(Vector3.Zero, -sun, up);
        var middle = Vector3.Transform(camera.Position + ahead, turn);
        float texel = 2 * SunReach / SunSize;
        middle = new Vector3(MathF.Round(middle.X / texel) * texel, MathF.Round(middle.Y / texel) * texel, middle.Z);
        Matrix4x4.Invert(turn, out var back);
        var centre = Vector3.Transform(middle, back) - camera.Position;
        return Matrix4x4.CreateLookAt(centre + sun * (Depth / 2), centre, up) * Matrix4x4.CreateOrthographic(2 * SunReach, 2 * SunReach, 0, Depth);
    }

    private static readonly uint[] Pinned = GC.AllocateArray<uint>(1, true);
    private static IntPtr Pin(uint colour) { Pinned[0] = colour; return Marshal.UnsafeAddrOfPinnedArrayElement(Pinned, 0); }

    private BlendState Blend(bool on, BlendOption from, BlendOption to)
    {
        var d = new BlendStateDescription();
        d.RenderTarget[0] = new RenderTargetBlendDescription(on, from, to, BlendOperation.Add, BlendOption.Zero, BlendOption.One, BlendOperation.Add, ColorWriteMaskFlags.All);
        return new BlendState(Device, d);
    }

    private static CompilationResult Compile(string entry, string profile)
    {
        var made = ShaderBytecode.Compile(WorldShaders.Source, entry, profile, ShaderFlags.OptimizationLevel3 | ShaderFlags.PackMatrixRowMajor, EffectFlags.None, "world");
        if (made.Bytecode == null) throw new InvalidOperationException(made.Message);
        return made;
    }

    private void Vertex(string name, params InputElement[] layout)
    {
        using var code = Compile(name, "vs_5_0");
        _vs[name] = new VertexShader(Device, code);
        if (layout.Length > 0) _layouts[name] = new InputLayout(Device, code, layout);
    }

    // ---------- what it is given ----------

    public void SetRoads(byte[] bytes) => (_roads, _roadCount) = (Fixed(bytes), bytes.Length / 28);
    public void SetLights(byte[] bytes) => (_lamps, _lampCount) = (Fixed(bytes), bytes.Length / 16);

    /// <summary>Bytes that don't change, as a vertex buffer. Any thread.</summary>
    public Buffer? Fixed(byte[] bytes) => bytes.Length == 0 ? null : Buffer.Create(Device, BindFlags.VertexBuffer, bytes, bytes.Length, ResourceUsage.Immutable);

    /// <summary>A baked texture (openvi-formats, bake.rs and blocks.rs). Any thread.</summary>
    public ShaderResourceView? Texture(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < 12 || bytes[1] > 2) return null;
        var format = bytes[0] switch { 0 => Format.BC1_UNorm_SRgb, 1 => Format.BC3_UNorm_SRgb, 2 => Format.BC7_UNorm_SRgb, _ => Format.Unknown };
        if (format == Format.Unknown) return null;
        int side = 128 << bytes[1], block = bytes[0] == 0 ? 8 : 16, at = 4;
        var mips = new List<SharpDX.DataRectangle>();
        fixed (byte* p = bytes)
        {
            for (int s = side; s >= 16; s /= 2)
            {
                int size = s / 4 * (s / 4) * block;
                if (at + size > bytes.Length) break;
                mips.Add(new((IntPtr)(p + at), s / 4 * block));
                at += size;
            }
            if (mips.Count == 0) return null;
            using var made = new Texture2D(Device, new Texture2DDescription
            {
                Width = side, Height = side, MipLevels = mips.Count, ArraySize = 1, Format = format, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource
            }, mips.ToArray());
            return new ShaderResourceView(Device, made);
        }
    }

    // ---------- the picture ----------

    /// <summary>Fits the picture to the panel; false while there is nothing to draw on.</summary>
    private bool Fit()
    {
        int w = (int)Math.Round(_panel.ActualWidth * _panel.CompositionScaleX), h = (int)Math.Round(_panel.ActualHeight * _panel.CompositionScaleY);
        if (w < 8 || h < 8) return false;
        if (_chain != null && w == _width && h == _height) return true;
        _width = w;
        _height = h;
        Release(ref _colour);
        Release(ref _colourTexture);
        Release(ref _depth);
        Release(ref _depthTexture);
        _gpu.OutputMerger.ResetTargets();
        _gpu.Flush();
        if (_chain == null)
        {
            var d = new SwapChainDescription1
            {
                Width = w, Height = h, Format = Format.B8G8R8A8_UNorm, SampleDescription = new(1, 0), Usage = Usage.RenderTargetOutput, BufferCount = 2, Scaling = Scaling.Stretch,
                SwapEffect = SwapEffect.FlipSequential, AlphaMode = AlphaMode.Ignore
            };
            using var dxgi = Device.QueryInterface<SharpDX.DXGI.Device1>();
            dxgi.MaximumFrameLatency = 1;
            using var adapter = dxgi.Adapter;
            using var factory = adapter.GetParent<Factory2>();
            _chain = new SwapChain1(factory, Device, ref d);
            Marshal.ThrowExceptionForHR(_panel.As<ISwapChainPanelNative>().SetSwapChain(_chain.NativePointer));
        }
        else _chain.ResizeBuffers(2, w, h, Format.B8G8R8A8_UNorm, SwapChainFlags.None);
        using (var two = _chain.QueryInterface<SwapChain2>()) two.MatrixTransform = new RawMatrix3x2(1 / _panel.CompositionScaleX, 0, 0, 1 / _panel.CompositionScaleY, 0, 0);

        _colourTexture = new Texture2D(Device, new Texture2DDescription
        {
            Width = w, Height = h, MipLevels = 1, ArraySize = 1, Format = Format.B8G8R8A8_Typeless, SampleDescription = new(Samples, 0), Usage = ResourceUsage.Default, BindFlags = BindFlags.RenderTarget
        });
        _colour = new RenderTargetView(Device, _colourTexture, new RenderTargetViewDescription { Format = Format.B8G8R8A8_UNorm_SRgb, Dimension = RenderTargetViewDimension.Texture2DMultisampled });
        _depthTexture = new Texture2D(Device, new Texture2DDescription
        {
            Width = w, Height = h, MipLevels = 1, ArraySize = 1, Format = Format.D32_Float, SampleDescription = new(Samples, 0), Usage = ResourceUsage.Default, BindFlags = BindFlags.DepthStencil
        });
        _depth = new DepthStencilView(Device, _depthTexture);
        return true;
    }

    private static void Release<T>(ref T? thing) where T : class, IDisposable
    {
        thing?.Dispose();
        thing = null;
    }

    private void Tint(Vector4 tint, float cut = 0)
    {
        var d = new DrawData { Tint = tint, Cut = cut };
        _gpu.UpdateSubresource(ref d, _draw);
    }

    private void Use(string vertex, string pixel)
    {
        _gpu.InputAssembler.InputLayout = _layouts.GetValueOrDefault(vertex);
        _gpu.VertexShader.Set(_vs[vertex]);
        _gpu.PixelShader.Set(_ps[pixel]);
    }

    private void States(BlendState blend, DepthStencilState depth, RasterizerState raster)
    {
        _gpu.OutputMerger.BlendState = blend;
        _gpu.OutputMerger.DepthStencilState = depth;
        _gpu.Rasterizer.State = raster;
    }

    /// <summary>Draws a frame. Every model of <paramref name="models"/> is drawn at its <see cref="WorldModel.Places"/>.</summary>
    /// <param name="onto">for pictures of the view: where a copy is written as a PNG</param>
    public void Draw(FlyCamera camera, IReadOnlyCollection<WorldModel> models, IReadOnlyCollection<(WorldModel Model, Matrix4x4 Place)> picked, WorldLayers layers, GizmoPaint tools, string? onto = null)
    {
        if (!Fit()) return;
        Calls = 0;
        float aspect = (float)_width / _height;
        camera.SetView((float)_panel.ActualWidth, (float)_panel.ActualHeight);
        var view = camera.RelativeView * FlyCamera.Projection(aspect);
        Matrix4x4.Invert(view, out var toEye);
        var light = Light;
        // shadows of the sun, or of the moon while it is up
        bool shadows = Shadows && light.Sun.Y > 0.02f && models.Count > 0;
        var f = new FrameData
        {
            View = view, Eye = camera.Position, Fog = Fog, Pixel = new Vector2(2f / _width, 2f / _height),
            PerPixel = 2 * FlyCamera.TanHalf / _height, Time = (float)_clock.Elapsed.TotalSeconds, Back = toEye,
            Sun = light.Sun, Night = light.Night, SunLight = light.SunLight, Exposure = light.Exposure, Zenith = light.Zenith, Lamps = 1 + light.Night * 2,
            Horizon = light.Horizon, SkyFill = light.SkyFill, GroundFill = light.GroundFill,
            Shadow = shadows ? SunMatrix(camera, light.Sun) : Matrix4x4.Identity, ShadowInfo = new Vector4(shadows ? 1 : 0, 1f / SunSize, 0.00002f, 0),
        };
        _gpu.UpdateSubresource(ref f, _frame);
        _gpu.OutputMerger.SetTargets(_depth, _colour);
        _gpu.Rasterizer.SetViewport(0, 0, _width, _height);
        _gpu.ClearRenderTargetView(_colour, new RawColor4(0.46f, 0.60f, 0.76f, 1));
        _gpu.ClearDepthStencilView(_depth, DepthStencilClearFlags.Depth, 0, 0);
        _gpu.VertexShader.SetConstantBuffer(0, _frame);
        _gpu.VertexShader.SetConstantBuffer(1, _draw);
        _gpu.PixelShader.SetConstantBuffer(0, _frame);
        _gpu.PixelShader.SetConstantBuffer(1, _draw);
        _gpu.PixelShader.SetSampler(0, _sampler);
        _gpu.PixelShader.SetSampler(1, _compare);
        _gpu.PixelShader.SetShaderResource(1, null);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
        Use("SkyV", "SkyP");
        States(_off, _none, _solid);
        _gpu.Draw(3, 0);
        Calls++;

        // where everything stands, in one buffer
        int count = picked.Count;
        foreach (var m in models) count += m.Places.Count;
        Placed = count - picked.Count;
        if (count > 0)
        {
            Room(ref _places, ref _placesRoom, count, 64);
            var box = _gpu.MapSubresource(_places, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
            var to = new Span<Matrix4x4>((void*)box.DataPointer, count);
            int at = 0;
            foreach (var m in models)
            {
                m.First = at;
                CollectionsMarshal.AsSpan(m.Places).CopyTo(to[at..]);
                at += m.Places.Count;
            }
            foreach (var (_, place) in picked) to[at++] = place;
            _gpu.UnmapSubresource(_places, 0);

            if (shadows)
            {
                // the sun's map first: what the sun sees of the opaque and cut-out parts
                _gpu.OutputMerger.SetTargets(_sunDepth, (RenderTargetView?)null);
                _gpu.Rasterizer.SetViewport(0, 0, SunSize, SunSize);
                _gpu.ClearDepthStencilView(_sunDepth, DepthStencilClearFlags.Depth, 1, 0);
                Use("ShadowV", "ShadowP");
                States(_off, _sunWrites, _sunRaster);
                Tint(Vector4.One);
                Models(models, PartKind.Opaque);
                Tint(Vector4.One, 0.4f);
                Models(models, PartKind.Cut);
                _gpu.OutputMerger.SetTargets(_depth, _colour);
                _gpu.Rasterizer.SetViewport(0, 0, _width, _height);
                _gpu.PixelShader.SetShaderResource(1, _sunView);
            }
            Use("ModelV", "ModelP");
            States(_off, _writes, _solid);
            Tint(Vector4.One);
            Models(models, PartKind.Opaque);
            Tint(Vector4.One, 0.4f);
            Models(models, PartKind.Cut);
        }
        if (layers.Sea)
        {
            Use("SeaV", "SeaP");
            States(_over, _writes, _solid);
            _gpu.Draw(6, 0);
            Calls++;
        }
        if (count > 0)
        {
            Use("ModelV", "ModelP");
            States(_over, _reads, _solid);
            Tint(Vector4.One, -1);
            Models(models, PartKind.Glass);
            if (picked.Count > 0)
            {
                Use("ModelV", "PickedP");
                int first = count - picked.Count;
                foreach (var (model, _) in picked)
                {
                    States(_over, _reads, _pushed);
                    Tint(new Vector4(1, 0.55f, 0.05f, 0.28f));
                    Whole(model, first);
                    States(_over, _reads, _wire);
                    Tint(new Vector4(1, 0.65f, 0.1f, 0.12f));
                    Whole(model, first);
                    first++;
                }
            }
        }
        if (layers.Pieces.Count > 0)
        {
            Use("PieceV", "PieceP");
            foreach (bool wire in new[] { false, true })
            {
                States(_over, _reads, wire ? _wire : _pushed);
                Tint(wire ? new Vector4(0.15f, 0.15f, 0.15f, 0.55f) : new Vector4(1, 1, 1, 0.5f));
                foreach (var (corners, n, _) in layers.Pieces)
                {
                    _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(corners, 16, 0));
                    _gpu.Draw(n, 0);
                    Calls++;
                }
            }
        }
        if (layers.Roads && _roads != null) Instanced("RoadV", "FlatP", _roads, 28, _roadCount, _over, _reads);
        if ((layers.Lights || light.Night > 0.5f) && _lamps != null) Instanced("LampV", "LampP", _lamps, 16, _lampCount, _add, _reads);

        Fill(ref _lines, ref _linesRoom, tools.Lines, Marshal.SizeOf<ToolLine>());
        Fill(ref _corners, ref _cornersRoom, tools.Corners, Marshal.SizeOf<ToolCorner>());
        if (tools.Lines.Count > 0) Instanced("LineV", "FlatP", _lines!, Marshal.SizeOf<ToolLine>(), tools.Lines.Count, _over, _none);
        if (tools.Corners.Count > 0)
        {
            Use("SolidV", "FlatP");
            States(_over, _none, _solid);
            _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(_corners, Marshal.SizeOf<ToolCorner>(), 0));
            _gpu.Draw(tools.Corners.Count, 0);
        }

        using (var back = _chain!.GetBackBuffer<Texture2D>(0))
        {
            _gpu.ResolveSubresource(_colourTexture, 0, back, 0, Format.B8G8R8A8_UNorm);
            if (onto != null) Save(back, onto);
        }
        _chain.Present(0, PresentFlags.None);
    }

    private int _linesRoom, _cornersRoom;

    private void Room(ref Buffer? buffer, ref int room, int count, int stride)
    {
        if (buffer != null && room >= count) return;
        Release(ref buffer);
        room = Math.Max(256, count * 3 / 2);
        buffer = new Buffer(Device, room * stride, ResourceUsage.Dynamic, BindFlags.VertexBuffer, CpuAccessFlags.Write, ResourceOptionFlags.None, 0);
    }

    private void Fill<T>(ref Buffer? buffer, ref int room, List<T> things, int stride) where T : unmanaged
    {
        if (things.Count == 0) return;
        Room(ref buffer, ref room, things.Count, stride);
        var box = _gpu.MapSubresource(buffer, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
        CollectionsMarshal.AsSpan(things).CopyTo(new Span<T>((void*)box.DataPointer, things.Count));
        _gpu.UnmapSubresource(buffer, 0);
    }

    private void Instanced(string vertex, string pixel, Buffer things, int stride, int count, BlendState blend, DepthStencilState depth)
    {
        Use(vertex, pixel);
        States(blend, depth, _solid);
        _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(things, stride, 0));
        _gpu.DrawInstanced(6, count, 0, 0);
        Calls++;
    }

    private void Bind(WorldModel m)
    {
        _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(m.Vertices, WorldModel.Stride, 0), new VertexBufferBinding(_places, 64, 0));
        _gpu.InputAssembler.SetIndexBuffer(m.Indices, Format.R32_UInt, 0);
    }

    private void Models(IReadOnlyCollection<WorldModel> models, PartKind kind)
    {
        ShaderResourceView? last = null;
        foreach (var m in models)
        {
            if (m.Places.Count == 0) continue;
            bool bound = false;
            foreach (var p in m.Parts)
            {
                if (p.Kind != kind) continue;
                if (!bound) { Bind(m); bound = true; }
                var view = p.Texture?.View ?? _white;
                if (!ReferenceEquals(view, last)) _gpu.PixelShader.SetShaderResource(0, last = view);
                _gpu.DrawIndexedInstanced(p.IndexCount, m.Places.Count, p.IndexStart, p.VertexStart, m.First);
                Calls++;
            }
        }
    }

    private void Whole(WorldModel m, int place)
    {
        if (m.IsNothing) return;
        Bind(m);
        foreach (var p in m.Parts) _gpu.DrawIndexedInstanced(p.IndexCount, 1, p.IndexStart, p.VertexStart, place);
    }

    private void Save(Texture2D back, string file)
    {
        var d = back.Description;
        d.Usage = ResourceUsage.Staging;
        d.BindFlags = BindFlags.None;
        d.CpuAccessFlags = CpuAccessFlags.Read;
        d.OptionFlags = ResourceOptionFlags.None;
        using var copy = new Texture2D(Device, d);
        _gpu.CopyResource(back, copy);
        var box = _gpu.MapSubresource(copy, 0, MapMode.Read, SharpDX.Direct3D11.MapFlags.None);
        var pixels = new byte[d.Width * d.Height * 4];
        for (int y = 0; y < d.Height; y++) Marshal.Copy(box.DataPointer + y * box.RowPitch, pixels, y * d.Width * 4, d.Width * 4);
        _gpu.UnmapSubresource(copy, 0);
        for (int i = 3; i < pixels.Length; i += 4) pixels[i] = 255;
        using var s = new FileStream(file, FileMode.Create, FileAccess.ReadWrite);
        using var ras = s.AsRandomAccessStream();
        var encoder = Windows.Graphics.Imaging.BitmapEncoder.CreateAsync(Windows.Graphics.Imaging.BitmapEncoder.PngEncoderId, ras).AsTask().GetAwaiter().GetResult();
        encoder.SetPixelData(Windows.Graphics.Imaging.BitmapPixelFormat.Bgra8, Windows.Graphics.Imaging.BitmapAlphaMode.Ignore, (uint)d.Width, (uint)d.Height, 96, 96, pixels);
        encoder.FlushAsync().AsTask().GetAwaiter().GetResult();
    }

    public void Dispose()
    {
        try { _panel.As<ISwapChainPanelNative>().SetSwapChain(IntPtr.Zero); } catch (Exception ex) { App.Log($"map: {ex.Message}"); }
        _gpu.ClearState();
        Release(ref _colour);
        Release(ref _colourTexture);
        Release(ref _depth);
        Release(ref _depthTexture);
        DropPictureTargets();
        foreach (var x in new IDisposable?[] { _chain, _places, _lines, _corners, _roads, _lamps, _frame, _draw, _sampler, _solid, _wire, _pushed, _writes, _reads, _none, _off, _over, _add, _white, _sunView, _sunDepth, _sunTexture, _compare, _sunRaster, _sunWrites }) x?.Dispose();
        foreach (var x in _vs.Values) x.Dispose();
        foreach (var x in _ps.Values) x.Dispose();
        foreach (var x in _layouts.Values) x.Dispose();
        _gpu.Flush();
        _gpu.Dispose();
        Device.Dispose();
    }
}
