using System.Numerics;
using System.Runtime.InteropServices;
using SharpDX.Direct3D;
using SharpDX.Direct3D11;
using SharpDX.DXGI;
using SharpDX.Mathematics.Interop;
using Buffer = SharpDX.Direct3D11.Buffer;

namespace GTA6TechStudio.Services.World;

/// <summary>A lamp of a building's inside, in the view's space; its colour is the light a metre away.</summary>
public readonly record struct RoomLamp(Vector3 At, Vector3 Along, Vector3 Colour, float Range, bool Cone, float Inner, float Outer);

/// <summary>
/// Shadows, and the light of lamps. The sun has four maps, each reaching farther than the last; they stay as they are while the eye stays near
/// their middle and nothing there changes. So do those of the lamps, which are drawn a few at a time.
/// </summary>
public sealed unsafe partial class WorldRenderer
{
    private const int SunSize = 2048, SkySize = 2048, ShadeSize = 256;
    /// <summary>How far the sun's maps reach to each side, in metres.</summary>
    private static readonly float[] SunReach = { 14, 48, 170, 640 };
    /// <summary>The most lamps that light the view at once, and how many of their shadows are drawn with one frame.</summary>
    private const int MostLamps = 20, ShadesAtOnce = 2;
    /// <summary>What is nearer to a lamp than this keeps none of its light in: it is what holds it.</summary>
    private const float RoomNear = 0.2f, StreetNear = 0.8f;

    [StructLayout(LayoutKind.Sequential)]
    private struct CastData { public Matrix4x4 Onto; public Vector3 Eye; public float Spare; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Shiner { public Vector3 At; public float Range; public Vector3 Colour; public float Cone; public Vector3 Along; public float Inner; public float Outer, Shade, Within, Spare; }

    /// <summary>As the backend hands them out: a place in the game's space and a colour.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private readonly struct StreetLamp { public readonly Vector3 At; public readonly uint Colour; }

    private sealed class SunMap { public Vector3 Middle; public Vector3 Sun; public long Stamp; public DateTime Made; }

    /// <summary>The shadows of a lamp: where it was when they were drawn, and what stood about it.</summary>
    private sealed class ShadeSlot { public Vector3 At; public int Told; public bool Used, Drawn; }

    private readonly SunMap[] _sunMaps = { new(), new(), new(), new() };
    private Texture2D _sunTexture = null!, _skyTexture = null!, _shadesTexture = null!;
    private readonly DepthStencilView[] _sunDepths = new DepthStencilView[4], _shadeDepths = new DepthStencilView[MostLamps * 6];
    private DepthStencilView _skyDepth = null!;
    private ShaderResourceView _sunView = null!, _skyView = null!, _shadesView = null!, _shinersView = null!;
    private SamplerState _compare = null!;
    private RasterizerState _castRaster = null!, _shadeRaster = null!;
    private DepthStencilState _castWrites = null!;
    private Buffer _cast = null!, _shiners = null!;
    private Buffer? _castPlaces;
    private int _castRoom;

    private readonly ShadeSlot[] _shades = Enumerable.Range(0, MostLamps).Select(_ => new ShadeSlot()).ToArray();
    private readonly List<(RoomLamp Lamp, bool Within, int Slot)> _lampsShown = new();
    private int _lampsTold, _lampsLeft;
    private Vector3 _roomFill;
    private StreetLamp[]? _streetOf;
    private StreetLamp[] _streetNear = Array.Empty<StreetLamp>();
    private Vector3 _streetFrom;
    private long _shadesStamp;

    /// <summary>The lamps of the interiors in view.</summary>
    public IReadOnlyList<RoomLamp> Lamps { get; set; } = Array.Empty<RoomLamp>();

    private void MakeLight()
    {
        Texture2D Map(int size, int many, Format format, bool cube) => new(Device, new Texture2DDescription
        {
            Width = size, Height = size, MipLevels = 1, ArraySize = many, Format = format, SampleDescription = new(1, 0), Usage = ResourceUsage.Default,
            BindFlags = BindFlags.DepthStencil | BindFlags.ShaderResource, OptionFlags = cube ? ResourceOptionFlags.TextureCube : ResourceOptionFlags.None
        });
        DepthStencilView Slice(Texture2D of, Format format, int at) => new(Device, of, new DepthStencilViewDescription
        {
            Format = format, Dimension = DepthStencilViewDimension.Texture2DArray, Texture2DArray = { ArraySize = 1, FirstArraySlice = at, MipSlice = 0 }
        });
        _sunTexture = Map(SunSize, 4, Format.R32_Typeless, false);
        for (int k = 0; k < 4; k++) _sunDepths[k] = Slice(_sunTexture, Format.D32_Float, k);
        _sunView = new ShaderResourceView(Device, _sunTexture, new ShaderResourceViewDescription
        {
            Format = Format.R32_Float, Dimension = ShaderResourceViewDimension.Texture2DArray, Texture2DArray = { ArraySize = 4, MipLevels = 1 }
        });
        _skyTexture = Map(SkySize, 1, Format.R32_Typeless, false);
        _skyDepth = Slice(_skyTexture, Format.D32_Float, 0);
        _skyView = new ShaderResourceView(Device, _skyTexture, new ShaderResourceViewDescription { Format = Format.R32_Float, Dimension = ShaderResourceViewDimension.Texture2D, Texture2D = { MipLevels = 1 } });
        _shadesTexture = Map(ShadeSize, MostLamps * 6, Format.R16_Typeless, true);
        for (int k = 0; k < _shadeDepths.Length; k++) _shadeDepths[k] = Slice(_shadesTexture, Format.D16_UNorm, k);
        _shadesView = new ShaderResourceView(Device, _shadesTexture, new ShaderResourceViewDescription
        {
            Format = Format.R16_UNorm, Dimension = ShaderResourceViewDimension.TextureCubeArray, TextureCubeArray = { CubeCount = MostLamps, MipLevels = 1 }
        });
        _compare = new SamplerState(Device, new SamplerStateDescription
        {
            Filter = Filter.ComparisonMinMagLinearMipPoint, AddressU = TextureAddressMode.Border, AddressV = TextureAddressMode.Border, AddressW = TextureAddressMode.Border,
            BorderColor = new RawColor4(1, 1, 1, 1), ComparisonFunction = Comparison.LessEqual, MaximumLod = 0
        });
        RasterizerState Raster(bool clip, int bias, float slope, float most) => new(Device, new RasterizerStateDescription
        {
            FillMode = FillMode.Solid, CullMode = CullMode.None, IsDepthClipEnabled = clip, DepthBias = bias, SlopeScaledDepthBias = slope, DepthBiasClamp = most
        });
        _castRaster = Raster(false, 100, 1.5f, 0.00003f);
        _shadeRaster = Raster(true, 2, 1.5f, 0.002f);
        _castWrites = new DepthStencilState(Device, new DepthStencilStateDescription { IsDepthEnabled = true, DepthWriteMask = DepthWriteMask.All, DepthComparison = Comparison.Less });
        _cast = new Buffer(Device, Marshal.SizeOf<CastData>(), ResourceUsage.Default, BindFlags.ConstantBuffer, CpuAccessFlags.None, ResourceOptionFlags.None, 0);
        int size = Marshal.SizeOf<Shiner>();
        _shiners = new Buffer(Device, size * MostLamps, ResourceUsage.Dynamic, BindFlags.ShaderResource, CpuAccessFlags.Write, ResourceOptionFlags.BufferStructured, size);
        _shinersView = new ShaderResourceView(Device, _shiners);
    }

    private void DropLight()
    {
        foreach (var x in new IDisposable?[] { _sunView, _sunTexture, _skyView, _skyDepth, _skyTexture, _shadesView, _shadesTexture, _shinersView, _shiners, _compare, _castRaster, _shadeRaster, _castWrites, _cast, _castPlaces }
            .Concat(_sunDepths).Concat(_shadeDepths)) x?.Dispose();
    }

    // ---------- drawing a map ----------

    /// <summary>Draws into a map what of `things` it may see; the map has been cleared.</summary>
    private void Cast(DepthStencilView onto, int size, in Matrix4x4 matrix, Vector3 eye, RasterizerState raster, List<Drawn> things)
    {
        _gpu.ClearDepthStencilView(onto, DepthStencilClearFlags.Depth, 1, 0);
        _casted = true;
        if (things.Count == 0) return;
        _casting.Clear();
        foreach (ref readonly var d in CollectionsMarshal.AsSpan(things))
        {
            if (d.Model.Casts.Count == 0) _casting.Add(d.Model);
            d.Model.Casts.Add(d.Place);
        }
        Room(ref _castPlaces, ref _castRoom, things.Count, 64);
        var box = _gpu.MapSubresource(_castPlaces, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
        var to = new Span<Matrix4x4>((void*)box.DataPointer, things.Count);
        int at = 0;
        foreach (var m in _casting)
        {
            m.FirstCast = at;
            CollectionsMarshal.AsSpan(m.Casts).CopyTo(to[at..]);
            at += m.Casts.Count;
        }
        _gpu.UnmapSubresource(_castPlaces, 0);

        // no map is read while one of them is drawn
        for (int k = 16; k < 20; k++) _gpu.PixelShader.SetShaderResource(k, null);
        _gpu.OutputMerger.SetTargets(onto, (RenderTargetView?)null);
        _gpu.Rasterizer.SetViewport(0, 0, size, size);
        var data = new CastData { Onto = matrix, Eye = eye };
        _gpu.UpdateSubresource(ref data, _cast);
        _gpu.VertexShader.SetConstantBuffer(3, _cast);
        _gpu.PixelShader.SetSampler(0, _sampler);
        _gpu.InputAssembler.PrimitiveTopology = PrimitiveTopology.TriangleList;
        States(_off, _castWrites, raster);
        Use("ShadowV", (PixelShader?)null);
        foreach (var m in _casting)
        {
            if (m.Solid == 0) continue;
            Bind(m, _castPlaces!);
            _gpu.DrawIndexedInstanced(m.Solid, m.Casts.Count, 0, 0, m.FirstCast);
            Calls++;
        }
        _gpu.PixelShader.Set(_ps["ShadowP"]);
        foreach (var m in _casting)
        {
            bool bound = false;
            foreach (var p in m.Parts)
            {
                if (p.Kind != PartKind.Cut) continue;
                if (!bound) { Bind(m, _castPlaces!); bound = true; }
                _gpu.PixelShader.SetShaderResource(0, p.Textures[0]?.View ?? _plain[0]);
                _gpu.DrawIndexedInstanced(p.IndexCount, m.Casts.Count, p.IndexStart, 0, m.FirstCast);
                Calls++;
            }
            m.Casts.Clear();
        }
    }

    private readonly List<WorldModel> _casting = new();
    private readonly List<Drawn> _some = new(), _near = new();

    // ---------- the sun and the sky ----------

    /// <summary>Straight along `way` onto a square about `middle`, for what is relative to it.</summary>
    private static Matrix4x4 Straight(Vector3 way, float reach, float deep)
    {
        var up = MathF.Abs(way.Y) > 0.99f ? Vector3.UnitZ : Vector3.UnitY;
        return Matrix4x4.CreateLookAt(way * (deep / 2), Vector3.Zero, up) * Matrix4x4.CreateOrthographic(2 * reach, 2 * reach, 0, deep);
    }

    private void Within(IReadOnlyList<Drawn> all, Vector3 middle, in Matrix4x4 onto, float reach, float texel)
    {
        _some.Clear();
        for (int i = 0; i < all.Count; i++)
        {
            var d = all[i];
            if (d.Radius < texel * 1.6f) continue;
            var p = Vector3.Transform(d.Centre - middle, onto);
            float edge = 1 + d.Radius / reach;
            if (MathF.Abs(p.X) < edge && MathF.Abs(p.Y) < edge) _some.Add(d);
        }
    }

    private void SunMaps(ref FrameData f, WorldScene scene, Vector3 eye, Vector3 sun, bool rests)
    {
        var now = DateTime.UtcNow;
        Span<Matrix4x4> at = stackalloc Matrix4x4[4];
        for (int k = 0; k < 4; k++)
        {
            var map = _sunMaps[k];
            float reach = SunReach[k], texel = 2 * reach / SunSize;
            // those farther out need not follow at once what is loaded or changed while the camera moves
            // at rest the sun is elsewhere within itself with each picture: the two finest maps follow it by turns
            bool stale = map.Sun != sun && (!rests || _samples % 2 == k || Vector3.Dot(map.Sun, sun) < 0.9999f) || Vector3.Distance(map.Middle, eye) > reach * 0.12f || map.Stamp != scene.Stamp && (rests || (now - map.Made).TotalSeconds > 0.12 * k);
            if (stale) (map.Middle, map.Sun, map.Stamp, map.Made) = (eye, sun, scene.Stamp, now);
            var onto = Straight(map.Sun, reach, 4000);
            if (stale)
            {
                Within(scene.Shown, eye, onto, reach, texel);
                Cast(_sunDepths[k], SunSize, onto, eye, _castRaster, _some);
            }
            at[k] = Matrix4x4.CreateTranslation(eye - map.Middle) * onto;
            f.SunTexel[k] = texel;
        }
        (f.SunAt0, f.SunAt1, f.SunAt2, f.SunAt3) = (at[0], at[1], at[2], at[3]);
        f.SunInfo = new Vector4(1, 1f / SunSize, 0.000015f, 0);
    }

    /// <summary>What stands between here and one way of the sky: pictures of many ways add up to how much of the sky each place sees.</summary>
    private void SkyMap(ref FrameData f, WorldScene scene, Vector3 eye, Vector3 way)
    {
        float reach = Indoors ? 26 : 80;
        var onto = Straight(way, reach, 600);
        f.SkyTexel = 2 * reach / SkySize;
        Within(scene.Shown, eye, onto, reach, f.SkyTexel);
        Cast(_skyDepth, SkySize, onto, eye, _castRaster, _some);
        f.SkyAt = onto;
    }

    // ---------- lamps ----------

    /// <summary>The lamps that matter most from here: of the rooms, and at night of the streets.</summary>
    private void ChooseLamps(Vector3 eye)
    {
        _lampsShown.Clear();
        static float Much(Vector3 c) => c.X * 0.2126f + c.Y * 0.7152f + c.Z * 0.0722f;
        var all = Lamps.Select(l => (Lamp: l, Within: true)).ToList();
        if (Light.Night > 0.3f && !Indoors)
        {
            // of all the city's only those about here are looked through each time
            if (_streetOf != _street || Vector3.DistanceSquared(_streetFrom, eye) > 40 * 40)
            {
                (_streetOf, _streetFrom) = (_street, eye);
                _streetNear = _street.Where(l => Vector3.DistanceSquared(FlyCamera.FromGame(l.At), eye) < 112 * 112).ToArray();
            }
            foreach (var l in _streetNear)
            {
                var at = FlyCamera.FromGame(l.At);
                if (Vector3.DistanceSquared(at, eye) > 70 * 70) continue;
                static float Linear(uint v) => MathF.Pow((v & 255) / 255f, 2.2f);
                all.Add((new RoomLamp(at, -Vector3.UnitY, new Vector3(Linear(l.Colour >> 16), Linear(l.Colour >> 8), Linear(l.Colour)) * 70 * Light.Night, 26, false, 0, 0), false));
            }
        }
        var told = new HashCode();
        foreach (var (lamp, within) in all.OrderByDescending(l => Much(l.Lamp.Colour) / (9 + Vector3.DistanceSquared(l.Lamp.At, eye))).Take(MostLamps))
        {
            _lampsShown.Add((lamp, within, -1));
            told.Add(lamp);
        }
        // light that went from wall to wall: what a room of some 150 square metres of wall gives back of its lamps
        var fill = new Vector3(1, 0.95f, 0.88f) * (0.01f + 0.12f * Much(Light.SkyFill));
        foreach (var (lamp, within, _) in _lampsShown)
            if (within) fill += lamp.Colour * 0.22f / (9 + Vector3.DistanceSquared(lamp.At, eye));
        _roomFill = fill;
        told.Add(fill);
        _lampsTold = told.ToHashCode();
    }

    /// <summary>Draws the shadows of those lamps that have none yet, or about which something changed.</summary>
    private void ShadeLamps(WorldScene scene)
    {
        _lampsLeft = 0;
        if (!Shadows) return;
        foreach (var s in _shades) s.Used = false;
        bool changed = _shadesStamp != scene.Stamp;
        _shadesStamp = scene.Stamp;
        int done = 0;
        // those that have a place keep it
        for (int i = 0; i < _lampsShown.Count; i++)
        {
            int slot = Array.FindIndex(_shades, s => s.Drawn && !s.Used && s.At == _lampsShown[i].Lamp.At);
            if (slot < 0) continue;
            _shades[slot].Used = true;
            _lampsShown[i] = _lampsShown[i] with { Slot = slot };
        }
        for (int i = 0; i < _lampsShown.Count; i++)
        {
            var (lamp, within, slot) = _lampsShown[i];
            if (slot >= 0 && !changed) continue;
            _near.Clear();
            var about = new HashCode();
            foreach (var d in scene.Shown)
            {
                float away = Vector3.Distance(d.Centre, lamp.At);
                if (away > lamp.Range + d.Radius || d.Radius < 0.04f) continue;
                _near.Add(d);
                about.Add(d.Model.Key);
                about.Add(d.Place);
            }
            int told = about.ToHashCode();
            if (slot >= 0 && _shades[slot].Told == told) continue;
            if (done == ShadesAtOnce) { _lampsLeft++; if (slot >= 0) _shades[slot].Told = 0; continue; }
            if (slot < 0) slot = Array.FindIndex(_shades, s => !s.Used);
            if (slot < 0) continue;
            var to = _shades[slot];
            (to.At, to.Told, to.Used, to.Drawn) = (lamp.At, told, true, true);
            _lampsShown[i] = (lamp, within, slot);
            done++;
            ShadeLamp(slot, lamp, within ? RoomNear : StreetNear);
        }
    }

    // the sides of a cube as the card numbers them: right, up, ahead
    private static readonly (Vector3 Right, Vector3 Up, Vector3 Ahead)[] Sides =
    {
        (-Vector3.UnitZ, Vector3.UnitY, Vector3.UnitX), (Vector3.UnitZ, Vector3.UnitY, -Vector3.UnitX), (Vector3.UnitX, -Vector3.UnitZ, Vector3.UnitY),
        (Vector3.UnitX, Vector3.UnitZ, -Vector3.UnitY), (Vector3.UnitX, Vector3.UnitY, Vector3.UnitZ), (-Vector3.UnitX, Vector3.UnitY, -Vector3.UnitZ)
    };

    private void ShadeLamp(int slot, RoomLamp lamp, float near)
    {
        float far = lamp.Range, a = far / (far - near), b = -far * near / (far - near);
        for (int k = 0; k < 6; k++)
        {
            var (r, u, f) = Sides[k];
            var onto = new Matrix4x4(r.X, u.X, a * f.X, f.X, r.Y, u.Y, a * f.Y, f.Y, r.Z, u.Z, a * f.Z, f.Z, 0, 0, b, 0);
            _some.Clear();
            foreach (var d in _near)
            {
                var p = d.Centre - lamp.At;
                float ahead = Vector3.Dot(p, f), wide = d.Radius * 1.4143f;
                // the shade and the bulb a lamp is in don't keep its light in
                if (d.Radius < 0.45f && p.Length() < d.Radius + 0.02f) continue;
                if (ahead > -d.Radius && MathF.Abs(Vector3.Dot(p, r)) - ahead < wide && MathF.Abs(Vector3.Dot(p, u)) - ahead < wide) _some.Add(d);
            }
            Cast(_shadeDepths[slot * 6 + k], ShadeSize, onto, lamp.At, _shadeRaster, _some);
        }
    }

    private void SetLamps(Vector3 eye)
    {
        if (_lampsShown.Count == 0) return;
        var box = _gpu.MapSubresource(_shiners, 0, MapMode.WriteDiscard, SharpDX.Direct3D11.MapFlags.None);
        var to = (Shiner*)box.DataPointer;
        foreach (var (l, within, slot) in _lampsShown)
            *to++ = new Shiner { At = l.At - eye, Range = l.Range, Colour = l.Colour, Cone = l.Cone ? 1 : 0, Along = l.Along, Inner = l.Inner, Outer = l.Outer, Shade = slot, Within = within ? 1 : 0, Spare = within ? RoomNear : StreetNear };
        _gpu.UnmapSubresource(_shiners, 0);
    }
}
