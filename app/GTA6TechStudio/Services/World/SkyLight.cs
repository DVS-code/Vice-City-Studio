using System.Numerics;

namespace GTA6TechStudio.Services.World;

/// <summary>
/// The light of the map view at a time of day: where the sun is over Vice City (about 25.8° north, in summer, on summer
/// time: highest at 13:00, down at about 20:00) and the colours of the sky, the haze and the light that go with its height. All colours are linear; the view is y up, x east and
/// -z north (<see cref="FlyCamera.ToGame"/>).
/// </summary>
public readonly record struct SkyLight(Vector3 Sun, Vector3 SunLight, Vector3 Zenith, Vector3 Horizon, Vector3 SkyFill, Vector3 GroundFill, float Exposure, float Night)
{
    private const float Latitude = 25.8f, Declination = 18f;

    /// <summary>The sun at <paramref name="hours"/> (0 to 24, by the clock): the way to it.</summary>
    public static Vector3 SunAt(float hours)
    {
        float h = (hours - 13) * 15 * MathF.PI / 180, phi = Latitude * MathF.PI / 180, d = Declination * MathF.PI / 180;
        float east = -MathF.Cos(d) * MathF.Sin(h);
        float north = MathF.Sin(d) * MathF.Cos(phi) - MathF.Cos(d) * MathF.Cos(h) * MathF.Sin(phi);
        float up = MathF.Sin(d) * MathF.Sin(phi) + MathF.Cos(d) * MathF.Cos(h) * MathF.Cos(phi);
        return Vector3.Normalize(new Vector3(east, up, -north));
    }

    // what the light is like with the sun that many degrees high
    private static readonly (float Height, Vector3 Sun, Vector3 Zenith, Vector3 Horizon, Vector3 Sky, Vector3 Ground, float Exposure)[] Keys =
    {
        (-14, new(0.045f, 0.06f, 0.10f), new(0.004f, 0.006f, 0.016f), new(0.03f, 0.03f, 0.045f), new(0.018f, 0.022f, 0.04f), new(0.008f, 0.008f, 0.01f), 1.4f),
        (-5, new(0.07f, 0.07f, 0.11f), new(0.02f, 0.03f, 0.08f), new(0.20f, 0.12f, 0.13f), new(0.06f, 0.055f, 0.085f), new(0.018f, 0.016f, 0.018f), 1.4f),
        (1, new(1.0f, 0.42f, 0.15f), new(0.10f, 0.13f, 0.32f), new(0.95f, 0.48f, 0.26f), new(0.20f, 0.19f, 0.27f), new(0.08f, 0.06f, 0.05f), 1.1f),
        (8, new(1.6f, 0.98f, 0.55f), new(0.14f, 0.26f, 0.60f), new(0.80f, 0.64f, 0.50f), new(0.27f, 0.29f, 0.37f), new(0.13f, 0.11f, 0.09f), 0.95f),
        (25, new(1.85f, 1.65f, 1.38f), new(0.13f, 0.30f, 0.74f), new(0.52f, 0.65f, 0.84f), new(0.27f, 0.33f, 0.44f), new(0.17f, 0.15f, 0.13f), 0.9f),
        (90, new(1.95f, 1.82f, 1.60f), new(0.11f, 0.28f, 0.76f), new(0.50f, 0.64f, 0.86f), new(0.28f, 0.34f, 0.46f), new(0.18f, 0.16f, 0.14f), 0.88f),
    };

    /// <summary>The light at <paramref name="hours"/>.</summary>
    public static SkyLight At(float hours)
    {
        var sun = SunAt(hours);
        float height = MathF.Asin(Math.Clamp(sun.Y, -1, 1)) * 180 / MathF.PI;
        int i = 0;
        while (i < Keys.Length - 2 && height > Keys[i + 1].Height) i++;
        var (a, b) = (Keys[i], Keys[i + 1]);
        float t = Math.Clamp((height - a.Height) / (b.Height - a.Height), 0, 1);
        t = t * t * (3 - 2 * t);
        // at night the moon lights the city, from above where the sun is not
        var way = height > -2 ? sun : Vector3.Normalize(new Vector3(-sun.X * 0.6f, 0.75f, -sun.Z * 0.6f));
        if (height is > -6 and <= -2) way = Vector3.Normalize(Vector3.Lerp(Vector3.Normalize(new Vector3(-sun.X * 0.6f, 0.75f, -sun.Z * 0.6f)), sun with { Y = 0.05f }, (height + 6) / 4));
        float night = Math.Clamp((2 - height) / 8, 0, 1);
        return new SkyLight(way, Vector3.Lerp(a.Sun, b.Sun, t), Vector3.Lerp(a.Zenith, b.Zenith, t), Vector3.Lerp(a.Horizon, b.Horizon, t),
            Vector3.Lerp(a.Sky, b.Sky, t), Vector3.Lerp(a.Ground, b.Ground, t), a.Exposure + (b.Exposure - a.Exposure) * t, night);
    }

    /// <summary>"14:30".</summary>
    public static string Clock(float hours)
    {
        int minutes = (int)MathF.Round(hours * 60) % (24 * 60);
        return $"{minutes / 60:00}:{minutes % 60:00}";
    }
}
