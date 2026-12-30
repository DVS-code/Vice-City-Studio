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
    internal interface ISwapChainPanelNative { [PreserveSig] int SetSwapChain(IntPtr swapChain); }

    [StructLayout(LayoutKind.Sequential)]
    internal struct FrameData
    {
        public Matrix4x4 View; public Vector3 Eye; public float Fog; public Vector2 Pixel; public float PerPixel, Time;
        public Matrix4x4 Back;
        public Vector3 Sun; public float Night;
        public Vector3 SunLight; public float Exposure;
        public Vector3 Zenith; public float Lamps;
        public Vector3 Horizon; public float Indoors;
        public Vector3 SkyFill; public float LampCount;
        public Vector3 GroundFill; public float Turn;
        public Matrix4x4 SunAt0, SunAt1, SunAt2, SunAt3; public Vector4 SunTexel, SunInfo;
        public Matrix4x4 SkyAt; public Vector3 SkyWay; public float SkyOn;
        public Vector3 RoomFill; public float SkyTexel;
        public Matrix4x4 Before; public float Mirrors; public Vector3 Spare;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct DrawData { public Vector4 Tint; public float Cut; public Vector3 Spare; }

    /// <summary>What a frame of the world depends on: while it stays the same, each picture makes the last one finer.</summary>
    private readonly record struct Told(Vector3 Eye, float Yaw, float Pitch, int Width, int Height, long Stamp, SkyLight Light, int Shown, int Lamps);

    /// <summary>How many pictures a camera at rest is given before nothing is drawn any more: fewer where each takes long.</summary>
    private int Enough => TookResting > 50 ? 16 : 48;

    public Device Device { get; }
    private readonly DeviceContext _gpu;
    private readonly SwapChainPanel _panel;
    private SwapChain1? _chain;
    private Stage? _stage;
    private int _width, _height;
    private Told _told;
    private int _same, _samples;
    private FrameData _whole;
    /// <summary>A shadow was drawn anew with this frame.</summary>
    private bool _casted;
    // what the picture that smooth surfaces mirror was drawn from
    private bool _drawn;
    private Vector3 _drawnEye;
    private Matrix4x4 _drawnView;
    /// <summary>For tests: the lamps there are, those that light the view, and those of them with shadows.</summary>
    public string LampsTold => $"{Lamps.Count} lamps, {_lampsShown.Count} shown, {_lampsShown.Count(l => l.Slot >= 0)} with shadows, fill {_roomFill}";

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
    private readonly BlendState _off, _over, _add, _leaves, _glass, _laid;
    private readonly System.Diagnostics.Stopwatch _clock = System.Diagnostics.Stopwatch.StartNew();

    public int Calls { get; private set; }
    public int Placed { get; private set; }
    public float Fog { get; set; } = 0.00016f;
    /// <summary>The light of the time of day.</summary>
    public SkyLight Light { get; set; } = SkyLight.At(14);
    /// <summary>Whether models cast shadows in the sun (or the moon).</summary>
    public bool Shadows { get; set; } = true;
    /// <summary>The eye is in a building: it gets used to how bright it is there.</summary>
    public bool Indoors { get; set; }
    /// <summary>The picture gets finer with more of them: draw again though nothing has changed.</summary>
    public bool Settling { get; private set; }
    /// <summary>What textures may take on the graphics card: less on a small one.</summary>
    public long TextureRoom { get; }
    /// <summary>The street lights are drawn at night whether or not their layer is on, once they have been read.</summary>
    public bool HasLights => _lamps != null;

    public WorldRenderer(SwapChainPanel panel)
    {
        _panel = panel;
        try { Device = new Device(DriverType.Hardware, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_1, FeatureLevel.Level_11_0); }
        catch (SharpDX.SharpDXException) { Device = new Device(DriverType.Warp, DeviceCreationFlags.BgraSupport, FeatureLevel.Level_11_0); }
        using (var many = Device.QueryInterfaceOrNull<Multithread>()) many?.SetMultithreadProtected(true);
        _gpu = Device.ImmediateContext;
        using (var dxgi = Device.QueryInterface<SharpDX.DXGI.Device>())
        using (var card = dxgi.Adapter) TextureRoom = Math.Clamp((long)card.Description.DedicatedVideoMemory * 3 / 10, 600_000_000, 2_200_000_000);
        _frame = new Buffer(Device, Marshal.SizeOf<FrameData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        _draw = new Buffer(Device, Marshal.SizeOf<DrawData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);

        var place = Enumerable.Range(0, 4).Select(i => new InputElement("PLACE", i, Format.R32G32B32A32_Float, i * 16, 1, InputClassification.PerInstanceData, 1));
        // the second layer's numbers come from the vertex too, or are 0 where it has none
        InputElement[] Corner(bool wide) => new[]
        {
            new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("NORMAL", 0, Format.R16G16_SNorm, 12, 0),
            new InputElement("TEXCOORD", 0, Format.R32G32_Float, 16, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 24, 0),
            new InputElement("TEXCOORD", 1, Format.R32G32_Float, wide ? 28 : 0, wide ? 0 : 2), new InputElement("COLOR", 1, Format.R8G8B8A8_UNorm, wide ? 36 : 8, wide ? 0 : 2)
        }.Concat(place).ToArray();
        foreach (var name in new[] { "ModelV", "ShadowV" })
        {
            using var code = Compile(WorldShaders.Source, name, "vs_5_0");
            _vs[name] = new VertexShader(Device, code);
            _layouts[name] = new InputLayout(Device, code, Corner(false));
            _layouts[name + "+"] = new InputLayout(Device, code, Corner(true));
        }
        _nothing = Buffer.Create(Device, BindFlags.VertexBuffer, new byte[16], 16, ResourceUsage.Immutable);
        Vertex("SeaV");
        Vertex("SkyV");
        InputElement One(string name, int index, Format format, int at) => new(name, index, format, at, 0, InputClassification.PerInstanceData, 1);
        Vertex("RoadV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("POSITION", 1, Format.R32G32B32_Float, 12), One("KIND", 0, Format.R32_UInt, 24));
        Vertex("LampV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("KIND", 0, Format.R32_UInt, 12));
        Vertex("LineV", One("POSITION", 0, Format.R32G32B32_Float, 0), One("WIDTH", 0, Format.R32_Float, 12), One("POSITION", 1, Format.R32G32B32_Float, 16), One("COLOR", 0, Format.R8G8B8A8_UNorm, 28));
        Vertex("PieceV", new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 12, 0));
        Vertex("SolidV", new InputElement("POSITION", 0, Format.R32G32B32_Float, 0, 0), new InputElement("COLOR", 0, Format.R8G8B8A8_UNorm, 12, 0));
        foreach (var name in new[] { "PickedP", "FlatP", "LampP", "PieceP", "ShadowP" }) Pixel(WorldShaders.Source, name);
        MakeFinish();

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
        _add = Blend(true, BlendOption.One, BlendOption.One, false);
        _leaves = Blend(false, BlendOption.One, BlendOption.Zero);
        // both come with their light already as much as they cover
        _glass = Blend(true, BlendOption.One, BlendOption.InverseSourceAlpha, false);
        _laid = _glass;

        _plain = new[] { Dot(0xFFFFFFFF, false), Dot(0xFFB4B4B4, true), Dot(0xFFFF8080, false), Dot(0xFF009900, false), Dot(0, false) };
        MakeLight();
    }

    /// <summary>What stands in for a picture: white where a material has none; grey, flat, and neither metal nor smooth until it is read; black.</summary>
    private readonly ShaderResourceView[] _plain;

    private ShaderResourceView Dot(uint colour, bool srgb)
    {
        using var dot = new Texture2D(Device, new Texture2DDescription
        {
            Width = 1, Height = 1, MipLevels = 1, ArraySize = 1, Format = srgb ? Format.R8G8B8A8_UNorm_SRgb : Format.R8G8B8A8_UNorm, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource
        }, new SharpDX.DataRectangle(Pin(colour), 4));
        return new ShaderResourceView(Device, dot);
    }

    private static readonly uint[] Pinned = GC.AllocateArray<uint>(1, true);
    private static IntPtr Pin(uint colour) { Pinned[0] = colour; return Marshal.UnsafeAddrOfPinnedArrayElement(Pinned, 0); }

    /// <param name="both">whether the way it faces is written too, not only its light</param>
    private BlendState Blend(bool on, BlendOption from, BlendOption to, bool both = true)
    {
        var d = new BlendStateDescription { IndependentBlendEnable = true };
        d.RenderTarget[0] = new RenderTargetBlendDescription(on, from, to, BlendOperation.Add, BlendOption.One, on ? BlendOption.InverseSourceAlpha : BlendOption.Zero, BlendOperation.Add, ColorWriteMaskFlags.All);
        d.RenderTarget[1] = new RenderTargetBlendDescription(false, BlendOption.One, BlendOption.Zero, BlendOperation.Add, BlendOption.One, BlendOption.Zero, BlendOperation.Add, both ? ColorWriteMaskFlags.All : 0);
        return new BlendState(Device, d);
    }

    internal static CompilationResult Compile(string source, string entry, string profile, int samples = 4)
    {
        var made = ShaderBytecode.Compile(source, entry, profile, ShaderFlags.OptimizationLevel3 | ShaderFlags.PackMatrixRowMajor, EffectFlags.None,
            new[] { new SharpDX.Direct3D.ShaderMacro("SAMPLES", samples) }, null, "world");
        if (made.Bytecode == null) throw new InvalidOperationException(made.Message);
        return made;
    }

    private void Vertex(string name, params InputElement[] layout)
    {
        using var code = Compile(WorldShaders.Source, name, "vs_5_0");
        _vs[name] = new VertexShader(Device, code);
        if (layout.Length > 0) _layouts[name] = new InputLayout(Device, code, layout);
    }

    private void Pixel(string source, string name)
    {
        using var code = Compile(source, name, "ps_5_0");
        _ps[name] = new PixelShader(Device, code);
    }

    /// <summary>A shader that depends on how many samples a pixel has: those of a small picture may be more than the view's.</summary>
    private PixelShader Pixel(string source, string name, int samples)
    {
        if (_ps.TryGetValue(name + samples, out var known)) return known;
        using var code = Compile(source, name, "ps_5_0", samples);
        return _ps[name + samples] = new PixelShader(Device, code);
    }

    // ---------- what it is given ----------

    public void SetRoads(byte[] bytes) => (_roads, _roadCount) = (Fixed(bytes), bytes.Length / 28);
    public void SetLights(byte[] bytes)
    {
        (_lamps, _lampCount) = (Fixed(bytes), bytes.Length / 16);
        _street = MemoryMarshal.Cast<byte, StreetLamp>(bytes).ToArray();
    }

    /// <summary>Bytes that don't change, as a vertex buffer. Any thread.</summary>
    public Buffer? Fixed(byte[] bytes) => bytes.Length == 0 ? null : Buffer.Create(Device, BindFlags.VertexBuffer, bytes, bytes.Length, ResourceUsage.Immutable);

    /// <summary>A picture as the backend hands it out (openvi-formats, live.rs). Any thread.</summary>
    public ShaderResourceView? Texture(ReadOnlySpan<byte> bytes, bool colour)
    {
        if (bytes.Length < 16) return null;
        var head = MemoryMarshal.Cast<byte, int>(bytes[..16]);
        int width = head[1], height = head[2], at = 16;
        var format = head[0] switch
        {
            71 => colour ? Format.BC1_UNorm_SRgb : Format.BC1_UNorm, 77 => colour ? Format.BC3_UNorm_SRgb : Format.BC3_UNorm, 80 => Format.BC4_UNorm, 83 => Format.BC5_UNorm,
            98 => colour ? Format.BC7_UNorm_SRgb : Format.BC7_UNorm, _ => Format.Unknown
        };
        if (format == Format.Unknown) return null;
        int block = head[0] is 71 or 80 ? 8 : 16;
        var mips = new List<SharpDX.DataRectangle>();
        fixed (byte* p = bytes)
        {
            for (int k = 0; k < head[3]; k++)
            {
                int across = (width >> k) / 4, size = across * ((height >> k) / 4) * block;
                if (size == 0 || at + size > bytes.Length) break;
                mips.Add(new((IntPtr)(p + at), across * block));
                at += size;
            }
            if (mips.Count == 0) return null;
            using var made = new Texture2D(Device, new Texture2DDescription
            {
                Width = width, Height = height, MipLevels = mips.Count, ArraySize = 1, Format = format, SampleDescription = new(1, 0), Usage = ResourceUsage.Immutable, BindFlags = BindFlags.ShaderResource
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
        Release(ref _stage);
        _drawn = false;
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

        // on a very large window two samples do: a camera at rest makes every edge smooth anyway
        _stage = new Stage(Device, w, h, (long)w * h > 5_000_000 ? 2 : 4, true);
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

    private void Use(string vertex, PixelShader? pixel)
    {
        _gpu.InputAssembler.InputLayout = _layouts.GetValueOrDefault(vertex);
        _narrow = _layouts.GetValueOrDefault(vertex);
        _wide = _layouts.GetValueOrDefault(vertex + "+");
        _gpu.VertexShader.Set(_vs[vertex]);
        _gpu.PixelShader.Set(pixel);
    }

    private InputLayout? _narrow, _wide;

    private void States(BlendState blend, DepthStencilState depth, RasterizerState raster)
    {
        _gpu.OutputMerger.BlendState = blend;
        _gpu.OutputMerger.DepthStencilState = depth;
        _gpu.Rasterizer.State = raster;
    }

    /// <summary>Draws a frame of what the scene shows. Nothing of the world is drawn anew when it would be the same.</summary>
    /// <param name="onto">for pictures of the view: where a copy is written as a PNG</param>
    public void Draw(FlyCamera camera, WorldScene scene, IReadOnlyCollection<(WorldModel Model, Matrix4x4 Place)> picked, GizmoPaint tools, string? onto = null)
    {
        if (!Fit()) return;
        var layers = scene.Layers;
        camera.SetView((float)_panel.ActualWidth, (float)_panel.ActualHeight);
        bool lit = (layers.Lights || Light.Night > 0.5f) && _lamps != null;
        Lap(-1);
        ChooseLamps(camera.Position);
        Lap(0);
        var told = new Told(camera.Position, camera.Yaw, camera.Pitch, _width, _height, scene.Stamp, Light, (layers.Sea ? 1 : 0) | (lit ? 2 : 0) | (Shadows ? 4 : 0) | (Indoors ? 8 : 0), _lampsTold);
        if (told == _told) _same++;
        else (_told, _same, _samples) = (told, 0, 0);
        if (_samples < Enough) World(camera, scene, lit);
        // the tools stay still while the picture gets finer; and a small picture may have been drawn in between
        _gpu.UpdateSubresource(ref _whole, _frame);
        Settling = _samples < Enough;
        Over(scene, picked, tools);
        Show(onto);
        Lap(6);
    }

#if DEBUG
    /// <summary>For tests: milliseconds of the processor for the lamps, what is in sight, lamps' shadows, the sun's, the models, gathering, showing.</summary>
    public readonly double[] Laps = new double[7];
    private long _lap;
#endif
    [System.Diagnostics.Conditional("DEBUG")]
    private void Lap(int of)
    {
#if DEBUG
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        if (of >= 0) Laps[of] += (now - _lap) * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
        _lap = now;
#endif
    }

    /// <summary>Draws the world: its first picture as it moves, the next ones gathered into one with soft shadows and smooth edges.</summary>
    private void World(FlyCamera camera, WorldScene scene, bool lit)
    {
        Begin();
        (Calls, _casted) = (0, false);
        var stage = _stage!;
        var models = scene.InSight(camera);
        Lap(1);
        var light = Light;
        // shadows of the sun, or of the moon while it is up
        bool shadows = Shadows && light.Sun.Y > 0.02f && scene.Shown.Count > 0;
        ShadeLamps(scene);
        Lap(2);
        bool rests = _same >= 2 && _lampsLeft == 0 && !scene.Loading;
        int k = rests ? ++_samples : 0;
        // at rest: another place within the pixel, within the sun, and of the sky
        static float Spread(int i, int b) { float f = 1, r = 0; for (; i > 0; i /= b) r += (f /= b) * (i % b); return r; }
        var within = rests ? new Vector2(Spread(k, 2) - 0.5f, Spread(k, 3) - 0.5f) : Vector2.Zero;
        var sun = rests && shadows ? Beside(light.Sun, 0.007f * MathF.Sqrt(Spread(k, 5)), Spread(k, 7) * MathF.Tau) : light.Sun;
        // sky from its rim to straight above, all of it alike
        float up = Math.Clamp(Spread(k, 2), 0.04f, 0.98f), round = k * 2.399963f;
        var way = new Vector3(MathF.Sqrt(1 - up * up) * MathF.Cos(round), up, MathF.Sqrt(1 - up * up) * MathF.Sin(round));

        var view = camera.RelativeView * FlyCamera.Projection((float)_width / _height) * Matrix4x4.CreateTranslation(2 * within.X / _width, 2 * within.Y / _height, 0);
        Matrix4x4.Invert(view, out var toEye);
        var f = new FrameData
        {
            View = view, Eye = camera.Position, Fog = Fog, Pixel = new Vector2(2f / _width, 2f / _height),
            PerPixel = 2 * FlyCamera.TanHalf / _height, Time = (float)_clock.Elapsed.TotalSeconds, Back = toEye,
            Sun = sun, Night = light.Night, SunLight = light.SunLight * (1 + 0.3f * (1 - light.Night)), Exposure = light.Exposure,
            // as a screen shows it, a deep blue would turn to violet
            Zenith = light.Zenith * new Vector3(0.9f, 1.25f, 1), Lamps = 1 + light.Night * 2,
            Horizon = light.Horizon, SkyFill = light.SkyFill, GroundFill = light.GroundFill, Indoors = Indoors ? 1 : 0, LampCount = _lampsShown.Count, Turn = k,
            SkyWay = way, SkyOn = rests && Shadows ? 1 : 0, RoomFill = _roomFill
        };
        if (_drawn && (Level == 0 || rests)) (f.Mirrors, f.Before) = (1, Matrix4x4.CreateTranslation(camera.Position - _drawnEye) * _drawnView);
        if (shadows) SunMaps(ref f, scene, camera.Position, sun, rests);
        if (f.SkyOn > 0) SkyMap(ref f, scene, camera.Position, way);
        SetLamps(camera.Position);
        Lap(3);
        _gpu.UpdateSubresource(ref f, _frame);
        _whole = f;
        (_whole.View, _whole.Turn) = (camera.RelativeView * FlyCamera.Projection((float)_width / _height), 0);
        Matrix4x4.Invert(_whole.View, out _whole.Back);

        stage.Start(_gpu);
        Set();
        _gpu.PixelShader.SetShaderResource(20, stage.Moved.View);
        _gpu.PixelShader.SetShaderResource(21, stage.Away!.View);
        Use("SkyV", Pixel(WorldShaders.Source, "SkyP", stage.Samples));
        States(_off, _none, _solid);
        _gpu.Draw(3, 0);
        Calls++;

        // where everything stands, in one buffer
        int count = 0;
        foreach (var m in models) count += m.Places.Count;
        Placed = count;
        Stand(models, count);
        var model = Pixel(WorldShaders.Source, "ModelP", stage.Samples);
        if (count > 0)
        {
            Use("ModelV", model);
            States(_off, _writes, _solid);
            Models(models, PartKind.Opaque);
            States(_leaves, _writes, _solid);
            Models(models, PartKind.Cut);
            // what is painted on a wall is a little in front of it
            States(_laid, _reads, _pushed);
            Models(models, PartKind.Laid);
        }
        if (scene.Layers.Sea)
        {
            Use("SeaV", Pixel(WorldShaders.Source, "SeaP", stage.Samples));
            States(_glass, _writes, _solid);
            _gpu.Draw(6, 0);
            Calls++;
        }
        if (count > 0)
        {
            Use("ModelV", model);
            States(_glass, _reads, _solid);
            Models(models, PartKind.Glass);
        }
        if (lit) Instanced("LampV", "LampP", _lamps!, 16, _lampCount, _add, _reads);
        for (int at = 20; at < 22; at++) _gpu.PixelShader.SetShaderResource(at, null);
        Lap(4);
        Gather(rests);
        Lap(5);
        if (!rests) (_drawn, _drawnEye, _drawnView) = (true, camera.Position, _whole.View);
        End(!rests);
    }

    /// <summary>A way beside another one, so far off, turned about it.</summary>
    private static Vector3 Beside(Vector3 way, float off, float turn)
    {
        var a = Vector3.Normalize(Vector3.Cross(way, MathF.Abs(way.Y) > 0.9f ? Vector3.UnitX : Vector3.UnitY));
        return Vector3.Normalize(way + (a * MathF.Cos(turn) + Vector3.Cross(way, a) * MathF.Sin(turn)) * off);
    }

    /// <summary>What all shaders of the world read.</summary>
    private void Set()
    {
        _gpu.VertexShader.SetConstantBuffer(0, _frame);
        _gpu.VertexShader.SetConstantBuffer(1, _draw);
        _gpu.PixelShader.SetConstantBuffer(0, _frame);
        _gpu.PixelShader.SetConstantBuffer(1, _draw);
        _gpu.PixelShader.SetSampler(0, _sampler);
        _gpu.PixelShader.SetSampler(1, _compare);
        _gpu.PixelShader.SetSampler(2, _edge);
        _gpu.PixelShader.SetShaderResource(16, _sunView);
        _gpu.PixelShader.SetShaderResource(17, _skyView);
        _gpu.PixelShader.SetShaderResource(18, _shinersView);
        _gpu.PixelShader.SetShaderResource(19, _shadesView);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
    }

    /// <summary>Puts where the models stand into the buffer the card reads.</summary>
    private void Stand(IReadOnlyCollection<WorldModel> models, int count)
    {
        if (count == 0) return;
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
        _gpu.UnmapSubresource(_places, 0);
    }

    /// <summary>What lies over the world: what is selected, the layers and the tools, in a picture of their own.</summary>
    private void Over(WorldScene scene, IReadOnlyCollection<(WorldModel Model, Matrix4x4 Place)> picked, GizmoPaint tools)
    {
        var (layers, stage) = (scene.Layers, _stage!);
        _overUsed = picked.Count > 0 || layers.Pieces.Count > 0 || layers.Roads && _roads != null || tools.Lines.Count > 0 || tools.Corners.Count > 0;
        if (!_overUsed) return;
        stage.StartOver(_gpu);
        Set();
        if (picked.Count > 0)
        {
            Room(ref _pickedPlaces, ref _pickedRoom, picked.Count, 64);
            var box = _gpu.MapSubresource(_pickedPlaces, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
            int at = 0;
            foreach (var (_, place) in picked) ((Matrix4x4*)box.DataPointer)[at++] = place;
            _gpu.UnmapSubresource(_pickedPlaces, 0);
            Use("ModelV", _ps["PickedP"]);
            at = 0;
            foreach (var (model, _) in picked)
            {
                States(_over, _reads, _pushed);
                Tint(new Vector4(1, 0.55f, 0.05f, 0.28f));
                Whole(model, at);
                States(_over, _reads, _wire);
                Tint(new Vector4(1, 0.65f, 0.1f, 0.12f));
                Whole(model, at);
                at++;
            }
        }
        if (layers.Pieces.Count > 0)
        {
            Use("PieceV", _ps["PieceP"]);
            foreach (bool wire in new[] { false, true })
            {
                States(_over, _reads, wire ? _wire : _pushed);
                Tint(wire ? new Vector4(0.15f, 0.15f, 0.15f, 0.55f) : new Vector4(1, 1, 1, 0.5f));
                foreach (var (corners, n, _) in layers.Pieces)
                {
                    _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(corners, 16, 0));
                    _gpu.Draw(n, 0);
                }
            }
        }
        if (layers.Roads && _roads != null) Instanced("RoadV", "FlatP", _roads, 28, _roadCount, _over, _reads);

        Fill(ref _lines, ref _linesRoom, tools.Lines, Marshal.SizeOf<ToolLine>());
        Fill(ref _corners, ref _cornersRoom, tools.Corners, Marshal.SizeOf<ToolCorner>());
        if (tools.Lines.Count > 0) Instanced("LineV", "FlatP", _lines!, Marshal.SizeOf<ToolLine>(), tools.Lines.Count, _over, _none);
        if (tools.Corners.Count > 0)
        {
            Use("SolidV", _ps["FlatP"]);
            States(_over, _none, _solid);
            _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(_corners, Marshal.SizeOf<ToolCorner>(), 0));
            _gpu.Draw(tools.Corners.Count, 0);
        }
        stage.JoinOver(_gpu);
    }

    private bool _overUsed;
    private Buffer? _pickedPlaces;
    private int _pickedRoom;
    private readonly Buffer _nothing;
    private StreetLamp[] _street = Array.Empty<StreetLamp>();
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
        Use(vertex, _ps[pixel]);
        States(blend, depth, _solid);
        _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(things, stride, 0));
        _gpu.DrawInstanced(6, count, 0, 0);
        Calls++;
    }

    private void Bind(WorldModel m, Buffer places)
    {
        _gpu.InputAssembler.InputLayout = m.Stride == WorldModel.Wide ? _wide : _narrow;
        _gpu.InputAssembler.SetVertexBuffers(0, new VertexBufferBinding(m.Vertices, m.Stride, 0), new VertexBufferBinding(places, 64, 0), new VertexBufferBinding(_nothing, 0, 0));
        _gpu.InputAssembler.SetIndexBuffer(m.Indices, m.IndexFormat, 0);
    }

    private readonly ShaderResourceView[] _bound = new ShaderResourceView[14];

    private void Models(IReadOnlyCollection<WorldModel> models, PartKind kind)
    {
        foreach (var m in models)
        {
            if (m.Places.Count == 0) continue;
            bool bound = false;
            foreach (var p in m.Parts)
            {
                // paint whose picture isn't there yet would be a grey patch
                if (p.Kind != kind || kind == PartKind.Laid && p.Textures[0] is { View: null, Failed: false }) continue;
                if (!bound) { Bind(m, _places!); bound = true; }
                Pictures(p);
                _gpu.PixelShader.SetConstantBuffer(2, p.Look);
                _gpu.DrawIndexedInstanced(p.IndexCount, m.Places.Count, p.IndexStart, 0, m.First);
                Calls++;
            }
        }
    }

    private void Pictures(WorldPart p)
    {
        // the ground's are more than seven
        bool ground = p.Textures[12] != null || p.Textures[7] != null || p.Textures[13] != null;
        int most = ground ? 14 : p.Textures[4] != null ? 7 : 4;
        for (int k = 0; k < most; k++)
        {
            var t = p.Textures[k];
            // until it is read: grey, flat, or neither metal nor smooth
            _bound[k] = t == null ? _plain[k is 1 or 5 && !ground || ground && k < 12 && k % 3 == 1 ? 2 : 0]
                : t.View ?? _plain[t.Colour ? k == 3 && !ground ? 4 : 1 : (ground ? k % 3 == 1 : k is 1 or 5) ? 2 : ground && k == 12 ? 4 : 3];
        }
        _gpu.PixelShader.SetShaderResources(0, most, _bound);
    }

    private void Whole(WorldModel m, int place)
    {
        if (m.IsNothing) return;
        Bind(m, _pickedPlaces!);
        foreach (var p in m.Parts) _gpu.DrawIndexedInstanced(p.IndexCount, 1, p.IndexStart, 0, place);
    }

    private void Save(Texture2D back, string file) => Save(Device, _gpu, back, file);

    internal static void Save(Device Device, DeviceContext _gpu, Texture2D back, string file)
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
#if DEBUG
        // many frames for a test: the size, then the pixels
        if (file.EndsWith(".raw")) { File.WriteAllBytes(file, BitConverter.GetBytes(d.Width).Concat(BitConverter.GetBytes(d.Height)).Concat(pixels).ToArray()); return; }
#endif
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
        Release(ref _stage);
        Release(ref _pictureStage);
        Release(ref _pictureWhole);
        DropLight();
        DropFinish();
        foreach (var x in new IDisposable?[] { _chain, _places, _lines, _corners, _roads, _lamps, _frame, _draw, _sampler, _solid, _wire, _pushed, _writes, _reads, _none, _off, _over, _add, _leaves, _glass, _nothing, _pickedPlaces }.Concat(_plain)) x?.Dispose();
        foreach (var x in _vs.Values) x.Dispose();
        foreach (var x in _ps.Values) x.Dispose();
        foreach (var x in _layouts.Values) x.Dispose();
        _gpu.Flush();
        _gpu.Dispose();
        Device.Dispose();
    }
}
