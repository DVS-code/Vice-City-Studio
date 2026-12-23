using System.Numerics;
using HelixToolkit.SharpDX.Core;
using HelixToolkit.WinUI;
using SDX = SharpDX;
using Color = Windows.UI.Color;

namespace GTA6TechStudio.Services;

/// <summary>
/// The light of a photo studio for the 3D views that should look like the game rather than like an editor: physically based
/// materials, lit by soft boxes (a cube map made here, no file) and a key light that casts shadows, with contact shadows.
/// </summary>
public static class Studio
{
    private const int Size = 128, SourceSize = 24, IrradianceSize = 16;

    // ---- the room the light comes from ----

    /// <summary>The light from direction <paramref name="d"/> (y up), linear: a big soft box overhead, one at each side, a dim room.</summary>
    private static Vector3 Sky(Vector3 d)
    {
        static float Box(float v, float edge, float soft) => 1 - Math.Clamp((MathF.Abs(v) - edge) / soft, 0, 1);
        float up = d.Y * 0.5f + 0.5f;
        var light = Vector3.Lerp(new Vector3(0.10f, 0.095f, 0.09f), new Vector3(0.34f, 0.36f, 0.40f), up);
        if (d.Y > 0.05f)
        {
            float x = d.X / d.Y, z = d.Z / d.Y;
            light += new Vector3(3.0f, 2.95f, 2.85f) * Box(x, 0.55f, 0.25f) * Box(z, 1.3f, 0.4f);
        }
        // tall boxes to the left and the right, a little in front of and behind the subject
        float side = MathF.Abs(d.X);
        if (side > 0.2f)
        {
            float y = d.Y / side, z = d.Z / side;
            var tint = d.X > 0 ? new Vector3(1.5f, 1.42f, 1.30f) : new Vector3(1.05f, 1.15f, 1.35f);
            light += tint * Box(y - 0.25f, 0.45f, 0.25f) * (Box(z - 0.8f, 0.22f, 0.15f) + Box(z + 0.8f, 0.22f, 0.15f));
        }
        return light;
    }

    /// <summary>The direction of a cube face's texel (the faces in Direct3D's order: +x, -x, +y, -y, +z, -z).</summary>
    private static Vector3 Direction(int face, int x, int y, int size)
    {
        float u = (x + 0.5f) / size * 2 - 1, v = 1 - (y + 0.5f) / size * 2;
        return Vector3.Normalize(face switch
        {
            0 => new(1, v, -u), 1 => new(-1, v, u), 2 => new(u, 1, -v), 3 => new(u, -1, v), 4 => new(u, v, 1), _ => new(-u, v, -1)
        });
    }

    private static readonly Lazy<(Vector3 Way, Vector3 Light, float Solid)[]> Source = new(() =>
    {
        var all = new List<(Vector3, Vector3, float)>();
        for (int f = 0; f < 6; f++)
            for (int y = 0; y < SourceSize; y++)
                for (int x = 0; x < SourceSize; x++)
                {
                    float u = (x + 0.5f) / SourceSize * 2 - 1, v = (y + 0.5f) / SourceSize * 2 - 1;
                    var d = Direction(f, x, y, SourceSize);
                    all.Add((d, Sky(d), MathF.Pow(1 + u * u + v * v, -1.5f)));
                }
        return all.ToArray();
    });

    /// <summary>The room's light about <paramref name="n"/>, spread by a lobe of the given power.</summary>
    private static Vector3 Gather(Vector3 n, float power)
    {
        var sum = Vector3.Zero;
        float weights = 0;
        foreach (var (way, light, solid) in Source.Value)
        {
            float c = Vector3.Dot(n, way);
            if (c <= 0) continue;
            float w = MathF.Pow(c, power) * solid;
            sum += light * w;
            weights += w;
        }
        return weights > 0 ? sum / weights : sum;
    }

    /// <summary>A cube map as a .dds file of half floats, each level of it rougher than the last.</summary>
    private static byte[] Cube(int size, int levels, Func<Vector3, int, Vector3> light)
    {
        using var file = new MemoryStream();
        using var w = new BinaryWriter(file);
        w.Write(0x20534444); w.Write(124);
        w.Write(0x1 | 0x2 | 0x4 | 0x8 | 0x1000 | 0x20000);   // caps, height, width, pitch, pixel format, mip count
        w.Write(size); w.Write(size); w.Write(size * 8); w.Write(0); w.Write(levels);
        for (int i = 0; i < 11; i++) w.Write(0);
        w.Write(32); w.Write(0x4); w.Write(0x30315844);       // "DX10"
        for (int i = 0; i < 5; i++) w.Write(0);
        w.Write(0x1000 | 0x8 | 0x400000); w.Write(0xFE00);    // texture, complex, mipmaps; a cube with all its faces
        for (int i = 0; i < 3; i++) w.Write(0);
        w.Write(10); w.Write(3); w.Write(4); w.Write(1); w.Write(0);   // R16G16B16A16_FLOAT, 2D, cube, one
        var faces = new byte[6][];
        Parallel.For(0, 6, face =>
        {
            using var m = new MemoryStream();
            using var f = new BinaryWriter(m);
            for (int level = 0; level < levels; level++)
            {
                int s = Math.Max(1, size >> level);
                for (int y = 0; y < s; y++)
                    for (int x = 0; x < s; x++)
                    {
                        var c = light(Direction(face, x, y, s), level);
                        f.Write((Half)c.X); f.Write((Half)c.Y); f.Write((Half)c.Z); f.Write((Half)1f);
                    }
            }
            faces[face] = m.ToArray();
        });
        foreach (var f in faces) w.Write(f);
        return file.ToArray();
    }

    private static readonly Lazy<byte[]> Reflections = new(() => Cube(Size, 8, (d, level) =>
        // the lobe of each level's roughness (level / 7)
        level == 0 ? Sky(d) : Gather(d, 2 / MathF.Pow(level / 7f, 4) is var p && p > 600 ? 600 : Math.Max(p, 1))));
    private static readonly Lazy<byte[]> Ambient = new(() => Cube(IrradianceSize, 1, (d, _) => Gather(d, 1)));

    private static TextureModel Texture(byte[] dds) => new(new MemoryStream(dds), autoCloseStream: false);

    /// <summary>Makes the maps ahead, off the UI thread.</summary>
    public static Task PrepareAsync() => Task.Run(() => { _ = Reflections.Value; _ = Ambient.Value; _ = PeopleReflections.Value; _ = PeopleAmbient.Value; });

    // ---- people ----

    // The viewport writes light times colour to the screen as it is. The dyno's lights are set to look right with that; skin and
    // cloth show it as hard, dark shadows. So the light on people is made for the screen: soft, and from where they look.

    /// <summary>The light on a surface that faces <paramref name="d"/>, as bright as the screen shows it. People face +z.</summary>
    private static Vector3 Soft(Vector3 d)
    {
        float up = d.Y * 0.5f + 0.5f, front = d.Z * 0.5f + 0.5f;
        // as the game's people are lit under an overcast sky (13:00, 2026-12-22): bright all round, a little less from below
        return Vector3.Lerp(new Vector3(0.70f, 0.685f, 0.67f), new Vector3(0.74f, 0.745f, 0.755f), up) + new Vector3(0.10f, 0.097f, 0.092f) * front;
    }

    /// <summary>What shiny things mirror of that room: a soft box over the camera, one to the side and a strip behind.</summary>
    private static Vector3 SoftSky(Vector3 d)
    {
        static float Lobe(Vector3 d, Vector3 at, float power) => MathF.Pow(Math.Max(0, Vector3.Dot(d, Vector3.Normalize(at))), power);
        return Soft(d) * 0.45f + new Vector3(0.7f, 0.69f, 0.66f) * Lobe(d, new(0.5f, 0.75f, 0.8f), 8) + new Vector3(0.35f, 0.38f, 0.44f) * Lobe(d, new(-0.9f, 0.4f, 0.3f), 8)
            + new Vector3(0.6f, 0.62f, 0.68f) * Lobe(d, new(-0.5f, 0.5f, -1), 10);
    }

    private static readonly Lazy<byte[]> PeopleReflections = new(() => Cube(Size, 8, (d, level) => Vector3.Lerp(SoftSky(d), Soft(d), MathF.Pow(level / 7f, 1.5f))));
    private static readonly Lazy<byte[]> PeopleAmbient = new(() => Cube(IrradianceSize, 1, (d, _) => Soft(d)));

    /// <summary>Lights a view for people, about a spot of them.</summary>
    public static Rig LightPeople(Viewport3DX viewport, float reach, SDX.Vector3 centre)
    {
        var rig = Light(viewport, reach, centre);
        rig.Room.Texture = Texture(PeopleReflections.Value);
        var way = new SDX.Vector3(-0.55f, -0.85f, -0.85f);
        way.Normalize();
        rig.Key.Direction = way;
        rig.Key.Color = Color.FromArgb(255, 50, 48, 45);
        rig.Shadow.Intensity = 0.2;
        var back = new SDX.Vector3(0.6f, -0.45f, 1f);
        back.Normalize();
        viewport.Items.Add(new DirectionalLight3D { Direction = back, Color = Color.FromArgb(255, 44, 46, 52) });   // parts hair and shoulders from the background
        // the sky, which a crop catches on its top
        viewport.Items.Add(new DirectionalLight3D { Direction = new SDX.Vector3(0.05f, -1, -0.12f), Color = Color.FromArgb(255, 50, 51, 54) });
        viewport.SSAOIntensity = 0.35;
        Smooth(viewport);
        Aim(rig, centre, reach);
        return rig;
    }

    /// <summary>Draws a view with four samples a pixel: a strand of hair is thinner than one, and smoothed afterwards only, it is a row of dots.
    /// The view has no setting for it, only what draws it, which is made after the view is on the page.</summary>
    private static void Smooth(Viewport3DX viewport)
    {
        void Set(object? _, object __)
        {
            if (viewport.RenderHost is not { } host) return;
            viewport.LayoutUpdated -= Set;
            host.MSAA = MSAALevel.Four;
        }
        viewport.LayoutUpdated += Set;
    }

    // ---- the view ----

    /// <summary>The lights of a studio view, which <see cref="Light"/> put into it.</summary>
    public sealed record Rig(DirectionalLight3D Key, ShadowMap3D Shadow, EnvironmentMap3D Room);

    /// <summary>
    /// Takes the editor's lights out of a view (<see cref="SceneViewport.Create"/>) and lights it as a studio.
    /// <paramref name="reach"/>: how much of the scene about <paramref name="centre"/> gets shadows, in metres.
    /// </summary>
    public static Rig Light(Viewport3DX viewport, float reach, SDX.Vector3 centre = default, float key = 1.6f)
    {
        foreach (var old in viewport.Items.OfType<Light3D>().ToList()) viewport.Items.Remove(old);
        var way = new SDX.Vector3(-0.55f, -1.15f, 0.62f);
        way.Normalize();
        var room = new EnvironmentMap3D { Texture = Texture(Reflections.Value), SkipRendering = true };
        var sun = new DirectionalLight3D { Direction = way, Color = Bright(key, 1f, 0.965f, 0.91f) };
        var shadow = new ShadowMap3D { Resolution = new Windows.Foundation.Size(2048, 2048), AutoCoverCompleteScene = false, Intensity = 0.75, Bias = 0.0015 };
        var rig = new Rig(sun, shadow, room);
        Aim(rig, centre, reach);
        foreach (var item in new Element3D[] { room, shadow, sun }) viewport.Items.Add(item);
        viewport.EnableSSAO = true;
        viewport.SSAOQuality = SSAOQuality.High;
        viewport.SSAOSamplingRadius = reach * 0.06;
        viewport.SSAOIntensity = 1.1;
        viewport.FXAALevel = FXAALevel.High;
        return rig;
    }

    /// <summary>Points the shadows at another part of the scene.</summary>
    public static void Aim(Rig rig, SDX.Vector3 centre, float reach)
    {
        var way = rig.Key.Direction;
        rig.Shadow.LightCamera = new OrthographicCamera
        {
            Position = centre - way * reach * 3, LookDirection = way, UpDirection = new SDX.Vector3(0, 0, 1), Width = reach * 2,
            NearPlaneDistance = reach * 0.5, FarPlaneDistance = reach * 6,
        };
    }

    private static Color Bright(float by, float r, float g, float b)
    {
        byte C(float v) => (byte)Math.Clamp(v * Math.Min(by, 1.6f) / 1.6f * 255, 0, 255);
        return Color.FromArgb(255, C(r), C(g), C(b));
    }

    // ---- materials ----

    /// <summary>A physically based material in the studio's light. The colour is linear.</summary>
    public static PBRMaterial Material(SDX.Color4 colour, float roughness, float metal = 0, float coat = 0) => new()
    {
        AlbedoColor = colour, RoughnessFactor = roughness, MetallicFactor = metal, AmbientOcclusionFactor = 1, ReflectanceFactor = 0.5,
        ClearCoatStrength = coat, ClearCoatRoughness = 0.06, RenderEnvironmentMap = true, RenderShadowMap = true,
        RenderIrradianceMap = true, IrradianceMap = Texture(Ambient.Value),
    };

    public static PBRMaterial Glow(SDX.Color4 colour)
    {
        var m = Material(new SDX.Color4(0, 0, 0, 1), 1);
        m.EmissiveColor = colour;
        return m;
    }

    /// <summary>A material in the light of <see cref="LightPeople"/>. The colour is the screen's.</summary>
    public static PBRMaterial ForPeople(SDX.Color4 colour, float roughness, float metal = 0)
    {
        var made = Material(colour, roughness, metal);
        made.IrradianceMap = Texture(PeopleAmbient.Value);
        return made;
    }

    private const float Sheen = 0.1f;

    // Measured on the game's faces at 13:00 under clouds beside this view (2026-12-22), as the screen shows them. The game's exposure lifts skin
    // and takes some of its colour out, where white cloth is at its limit already; and hair of any colour has the sky on it.
    private static readonly SDX.Color4 Lifted = new(1.22f, 1.26f, 1.27f, 1);

    /// <summary>
    /// Drawn hair in the light of <see cref="LightPeople"/>: matt, as a strand seen from its edge gets a blinding highlight from the physical
    /// material. <paramref name="tone"/>: its middling colour, for the light from all around. <paramref name="sky"/>: how much of the sky it has on it all
    /// over (<see cref="PersonView"/> puts more on top).
    /// </summary>
    public static PhongMaterial Hair(SDX.Color4 tone, bool coloured, float sky) => new()
    {
        DiffuseColor = tone, VertexColorBlendingFactor = coloured ? 1 : 0, AmbientColor = new SDX.Color4(0, 0, 0, 1),
        // the sheen: broad, and tinted as light that went into the strand is
        SpecularColor = new SDX.Color4(Sheen + tone.Red * Sheen * 5, Sheen + tone.Green * Sheen * 5, Sheen + tone.Blue * Sheen * 5, 1), SpecularShininess = 14,
        EmissiveColor = new SDX.Color4(tone.Red * 0.58f + sky, tone.Green * 0.58f + sky * 0.96f, tone.Blue * 0.58f + sky * 0.88f, 1), RenderShadowMap = true,
    };

    /// <summary>A person's material as their file describes it, roughness and metal too. <paramref name="all"/>: one colour for all of it.</summary>
    public static PBRMaterial Own(ViewMaterial m, bool coloured, SDX.Color4? all = null)
    {
        static float On(float v) => SceneBuilder.LinearToScreen(v);
        // the mesh's own colours have the factor in them
        var colour = all ?? (coloured ? new SDX.Color4(1, 1, 1, 1) : new SDX.Color4(On(m.Factor.Red), On(m.Factor.Green), On(m.Factor.Blue), m.Factor.Alpha));
        // a gold one has its colour beside the picture
        if (m.Silver && Math.Abs(colour.Red - colour.Blue) < 0.05f) colour = new SDX.Color4(colour.Red * 1.7f, colour.Green * 1.7f, colour.Blue * 1.7f, colour.Alpha);
        if (m.Skin) colour = new SDX.Color4(colour.Red * Lifted.Red, colour.Green * Lifted.Green, colour.Blue * Lifted.Blue, colour.Alpha);
        var made = ForPeople(colour, m.Roughness, m.Metal);
        made.VertexColorBlendingFactor = coloured ? 1 : 0;
        made.ReflectanceFactor = 0.3;
        if (m.BaseColorImage != null) { made.AlbedoMap = Texture(m.BaseColorImage); made.RenderAlbedoMap = true; }
        if (m.NormalImage != null) { made.NormalMap = Texture(m.NormalImage); made.RenderNormalMap = true; }
        if (m.RoughImage != null) { made.RoughnessMetallicMap = Texture(m.RoughImage); made.RenderRoughnessMetallicMap = true; }
        return made;
    }

    /// <summary>A model's own material (its colour and pictures) in the studio's light.</summary>
    public static PBRMaterial Material(ViewMaterial m, float roughness, float metal = 0, float coat = 0, bool coloured = false)
    {
        var made = Material(m.BaseColorImage == null && m.Factor == new SDX.Color4(1, 1, 1, 1) ? new SDX.Color4(0.6f, 0.6f, 0.6f, 1) : m.Factor, roughness, metal, coat);
        made.VertexColorBlendingFactor = coloured ? 1 : 0;
        if (m.BaseColorImage != null) { made.AlbedoMap = Texture(m.BaseColorImage); made.RenderAlbedoMap = true; }
        if (m.NormalImage != null) { made.NormalMap = Texture(m.NormalImage); made.RenderNormalMap = true; }
        return made;
    }
}
