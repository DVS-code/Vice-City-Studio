using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>The four parts of the day a setting can differ in.</summary>
public enum DayPart { Night, Sunrise, Day, Sunset }

/// <summary>
/// One thing of the light that can be changed. Each was tried in the game on its own: the weather files hold over a thousand
/// values, and most of the old ones (timecycle light_dir_col, ambient, desaturation in the cycles) are overruled by the game's modules.
/// </summary>
/// <param name="Vars">the game's values it sets; a colour's are without _r, _g, _b</param>
/// <param name="Stock">where the game has it, near enough for the slider</param>
/// <param name="Final">laid over everything, interiors too (the picture), rather than over the weather only</param>
public sealed record LightSetting(string Key, string Group, string Name, string Tip, string[] Vars, double Stock, double Min, double Max, bool Final = false, bool Curve = false, bool IsColor = false)
{
    /// <summary>Values that go along with it, where nothing else sets them.</summary>
    public (string Var, double Value)[] Along { get; init; } = Array.Empty<(string, double)>();
    /// <summary>Other values that follow its own.</summary>
    public (string Var, Func<double, double> Of)[] Follow { get; init; } = Array.Empty<(string, Func<double, double>)>();
    /// <summary>From what the slider shows to what the game reads, and back.</summary>
    public Func<double, double> Out { get; init; } = v => v;
    public Func<double, double> In { get; init; } = v => v;
    /// <summary>A colour of light (linear, its brightest channel 1), or else a tint of the picture (its channels 1 on average).</summary>
    public bool IsLight { get; init; }
    public float[] StockColor { get; init; } = { 1, 1, 1 };
}

/// <summary>What is changed of one weather: for each setting its value in the four parts of the day, or null where the game's stays.</summary>
public sealed class Look : Dictionary<string, float[]?[]>
{
    public float[]? At(string key, DayPart part) => TryGetValue(key, out var v) ? v[(int)part] : null;

    public void Set(string key, DayPart part, float[]? value)
    {
        if (!TryGetValue(key, out var v)) { if (value == null) return; this[key] = v = new float[4][]; }
        v[(int)part] = value;
        if (v.All(x => x == null)) Remove(key);
    }

    public Look Copy()
    {
        var c = new Look();
        foreach (var (k, v) in this) c[k] = (float[]?[])v.Clone();
        return c;
    }

    /// <summary>This look with another one over it.</summary>
    public Look With(Look? over)
    {
        var c = Copy();
        if (over != null)
            foreach (var (k, v) in over)
                for (int i = 0; i < 4; i++) if (v[i] != null) c.Set(k, (DayPart)i, v[i]);
        return c;
    }
}

/// <summary>A kind of weather: the game has several entries of each, by season, in weather.xml.</summary>
public sealed record WeatherKind(string Id, string Name, string Glyph);

/// <summary>What a weather is made of: one of the game's own pieces for its clouds, air, rain, thunder and wind.</summary>
public sealed record WeatherPiece(string Tag, string Name, string Glyph, (string Value, string Name)[] Choices);

/// <summary>
/// The light of the game's weathers, in a mod. A changed weather gets a module of its own (tc_mods_weather_modifcations.xml) that
/// weather.xml attaches to it, so the game's own values stay as they are.
/// </summary>
public sealed class LightingMod
{
    public const string WeatherEntry = "common.rpf/data/levels/americas/weather.xml";
    public const string ModulesEntry = "common.rpf/data/timecycle/tc_mods_weather_modifcations.xml";
    private const string Ours = "VCSL_";
    private const string NoMisc = "W_MOD_misc_None";
    /// <summary>The look that all weathers share.</summary>
    public const string Every = "Every";

    public static readonly WeatherKind[] Kinds =
    {
        new(Every, "Every weather", "\uE909"),
        new("Sunny", "Sunny", "\uE706"), new("Clear", "Clear", "\uE706"), new("HighPressure", "Cloudless", "\uE706"),
        new("ScatteredClouds", "Scattered clouds", "\uE753"), new("Clouds", "Cloudy", "\uE753"), new("Mixed", "Mixed clouds", "\uE753"), new("Overcast", "Overcast", "\uE753"),
        new("Hazey", "Haze", "\uE81E"), new("Mist", "Mist", "\uE81E"), new("Foggy", "Fog", "\uE81E"),
        new("Drizzle", "Drizzle", "\uEB42"), new("Shower", "Showers", "\uEB42"), new("Rain", "Rain", "\uEB42"), new("HeavyRain", "Heavy rain", "\uEB42"),
        new("Thunder", "Thunder", "\uE945"), new("ThunderLightning", "Thunder and lightning", "\uE945"), new("Thunderstorm", "Thunderstorm", "\uE945"),
        new("TropicalStorm", "Tropical storm", "\uE945"), new("Hurricane", "Hurricane", "\uE945")
    };

    public static readonly WeatherPiece[] Pieces =
    {
        new("DataName", "Clouds", "\uE753", new[]
        {
            ("CLOUDSCAPE_CLOUDLESS", "None"), ("CLOUDSCAPE_CLEAR", "Few"), ("CLOUDSCAPE_SCATTERED_CLOUDS", "Scattered"), ("CLOUDSCAPE_MIXED", "Mixed"), ("CLOUDSCAPE_MIXED_HEAVY", "Mixed, heavy"),
            ("CLOUDSCAPE_THINLAYER", "Thin cover"), ("CLOUDSCAPE_THICKLAYER", "Thick cover"), ("CLOUDSCAPE_TROPICAL_STORM", "Tropical storm"), ("CLOUDSCAPE_HURRICANE", "Hurricane")
        }),
        new("ModAtmosphere", "Air", "\uE81E", new[]
        {
            ("W_MOD_atmos_Hipr", "Crisp"), ("W_MOD_atmos_Clear", "Clear"), ("W_MOD_atmos_Hazy", "Hazy"), ("W_MOD_atmos_VHazy", "Very hazy"), ("W_MOD_atmos_dust", "Dusty"), ("W_MOD_atmos_Smoggy", "Smog"),
            ("W_MOD_atmos_PatchyMist", "Patches of mist"), ("W_MOD_atmos_Misty", "Mist"), ("W_MOD_atmos_SeaFog", "Sea fog"), ("W_MOD_atmos_foggy", "Fog"), ("W_MOD_atmos_Vfoggy", "Thick fog")
        }),
        new("ModPrecipitation", "Rain", "\uEB42", new[]
        {
            ("W_MOD_precip_0", "None"), ("W_MOD_precip_40_drizzle", "A little drizzle"), ("W_MOD_precip_100_drizzle", "Drizzle"), ("W_MOD_precip_40_rain", "A little rain"), ("W_MOD_precip_100_rain", "Rain"), ("W_MOD_precip_100_HeavyRain", "Heavy rain")
        }),
        new("ModMisc", "Thunder", "\uE945", new[]
        {
            (NoMisc, "None"), ("W_MOD_misc_thunderLow", "Distant"), ("W_MOD_misc_thunderHigh", "Thunder"), ("W_MOD_misc_thunderLightningMid", "With lightning"), ("W_MOD_misc_thunderLightningStorm", "Storm")
        }),
        new("ModWind", "Wind", "\uEBE6", new[]
        {
            ("W_MOD_wind_calmLight", "Calm"), ("W_MOD_wind_light", "Light"), ("W_MOD_wind_mid", "Fresh"), ("W_MOD_wind_strong", "Strong"), ("W_MOD_wind_storm", "Storm"), ("W_MOD_wind_hurricane", "Hurricane")
        })
    };

    private const string Grade = "postfx_color_grading_";
    private static readonly (string, double)[] Graded = { (Grade + "enabled", 1) };
    private static LightSetting N(string key, string group, string name, string tip, string[] vars, double stock, double min, double max, bool final = false, bool curve = false) => new(key, group, name, tip, vars, stock, min, max, final, curve);
    private static LightSetting C(string key, string group, string name, string tip, string var, bool light, bool final = false) => new(key, group, name, tip, new[] { var }, 1, 0, 1, final, false, true) { IsLight = light };

    public static readonly LightSetting[] Settings =
    {
        C("sunColor", "Sun and moon", "Light colour", "The colour of the sunlight, and of the moonlight at night", "light_dir_col", true),
        N("sun", "Sun and moon", "Sunlight", "How bright the sun shines on things", new[] { "light_dir_sun_mult" }, 1, 0, 5),
        N("moon", "Sun and moon", "Moonlight", "How bright the moon shines on things", new[] { "light_dir_moon_mult" }, 1, 0, 30, curve: true),
        N("nightSky", "Sun and moon", "Bright night", "Lights up the night sky and everything under it", new[] { "sky_scattering_moon_illuminance" }, 0.3, 0, 30, curve: true),

        C("skyTint", "Sky", "Sky tint", "Tints the whole sky", "sky_scattering_sky_col", true),
        C("air", "Sky", "Air colour", "The colour the air scatters: what makes the sky blue", "sky_new_ray_scattering_col", true) with { StockColor = new[] { 0.45f, 0.67f, 1f } },
        C("cloudTint", "Sky", "Cloud tint", "The colour of the light on the clouds", "sky_scattering_sun_col", true),
        N("clouds", "Sky", "Cloud brightness", "How bright the light on the clouds is", new[] { "local_atmosphere_direct_light_intensity" }, 1, 0, 6),
        N("wisps", "Sky", "Wispy clouds", "Thin clouds high up", new[] { "local_atmosphere_cloud_cirrus_density_y" }, 0.3, 0, 1) with { Follow = new (string, Func<double, double>)[] { ("local_atmosphere_cloud_cirrus_density_x", v => Math.Max(0, v * 2 - 1)) } },
        N("veil", "Sky", "Milky layer", "An even, thin layer of cloud high up", new[] { "local_atmosphere_cloud_cirrostratus_density" }, 0.2, 0, 1),
        N("stars", "Sky", "Stars", "How bright the stars are", new[] { "sky_stars_dense_intensity_mult", "sky_stars_sparse_intensity_mult", "sky_stars_constellations_intensity_mult", "sky_stars_cloud_intensity_mult" }, 1, 0, 3000, curve: true),

        N("fog", "Haze and fog", "Fog", "How thick the fog is", new[] { "local_atmosphere_fog_density" }, 0, 0, 100) with
            { Out = v => 0.2 * Math.Pow(v / 100, 3), In = v => 100 * Math.Cbrt(v / 0.2), Along = new[] { ("local_atmosphere_fog_height", 60.0), ("local_atmosphere_fog_falloff", 300.0) } },
        N("fogHeight", "Haze and fog", "Fog height", "How high up the fog reaches, in metres", new[] { "local_atmosphere_fog_height" }, 60, 0, 600),
        N("haze", "Haze and fog", "Distance haze", "How much far things fade into the sky", new[] { "sky_new_intensity_aerial" }, 1, 0, 6),

        N("glow", "City at night", "City glow", "Light over the city, on the sky and the streets", new[] { "local_atmosphere_light_pollution_emissive_intensity" }, 0, 0, 50, curve: true),
        C("glowColor", "City at night", "Glow colour", "The colour of the city glow", "local_atmosphere_light_pollution_emissive_color", true),
        N("windows", "City at night", "Lit windows", "How bright lit windows are", new[] { "window_emissive_intensity_multiplier" }, 1, 0, 300, curve: true),
        N("streets", "City at night", "Far street lights", "How much distant street lights light up the city", new[] { "indirect_light_pollution_multiplier" }, 32, 0, 600, curve: true),
        C("streetColor", "City at night", "Street light colour", "The colour of the distant street lights", "indirect_light_pollution_color", true),

        N("exposure", "Picture", "Exposure", "Brightens or darkens the whole picture, in stops", new[] { "postfx_exposure_tweak" }, 0, -3, 3, true),
        N("contrast", "Picture", "Contrast", "", new[] { Grade + "global_contrast_a" }, 1, 0.5, 2, true) with { Along = Graded },
        N("gamma", "Picture", "Midtones", "Lifts or lowers what is neither dark nor bright", new[] { Grade + "global_gamma_a" }, 1, 0.5, 2, true) with { Along = Graded },
        N("saturation", "Picture", "Saturation", "0 is black and white", new[] { Grade + "global_saturation_a" }, 1, 0, 2, true) with { Along = Graded },
        C("tint", "Picture", "Tint", "Tints the whole picture", Grade + "global_gain", false, true) with { Along = Graded },
        C("shadows", "Picture", "Shadow tint", "Tints the dark parts", Grade + "shadows_gain", false, true) with { Along = Graded },
        C("highlights", "Picture", "Highlight tint", "Tints the bright parts", Grade + "highlights_gain", false, true) with { Along = Graded },
        N("blueNight", "Picture", "Blue night", "Turns what is dark blue, as eyes see it", new[] { "postfx_scotopic_weight_scale" }, 0, 0, 100, true) with
            { Out = v => 0.3 + 0.017 * v, In = v => (v - 0.3) / 0.017, Follow = new (string, Func<double, double>)[] { ("postfx_scotopic_weight_bias", v => -0.15 + 0.0065 * v), ("postfx_scotopic_blue_shift_intensity", v => 0.7 + 0.003 * v) } },

        N("bloom", "Lens", "Bloom", "A soft glow around bright things", new[] { "postfx_intensity_bloom" }, 0.15, 0, 1, true),
        N("vignette", "Lens", "Vignette", "Darkens the edges", new[] { "postfx_vignette_intensity" }, 0.3, 0, 1, true),
        N("vignetteSize", "Lens", "Vignette size", "Smaller reaches further into the picture", new[] { "postfx_vignette_outer_radius" }, 2, 0.6, 2.5, true),
        N("grain", "Lens", "Film grain", "", new[] { "postfx_noise" }, 0, 0, 1, true),
        C("top", "Lens", "Top filter", "Tints the top of the picture, like a filter on the lens", "postfx_grad_top_col", true, true),
        C("middle", "Lens", "Middle filter", "Tints the middle of the picture", "postfx_grad_middle_col", true, true),
        C("bottom", "Lens", "Bottom filter", "Tints the bottom of the picture", "postfx_grad_bottom_col", true, true),
    };

    public static LightSetting Setting(string key) => Settings.First(s => s.Key == key);

    // ---- what is changed ----

    /// <summary>The changed looks, by weather.</summary>
    public Dictionary<string, Look> Looks { get; private set; } = new();

    /// <summary>The pieces that are swapped, by weather and then by tag.</summary>
    public Dictionary<string, Dictionary<string, string>> Swaps { get; private set; } = new();

    public bool Changed => _at != _saved;
    public bool CanUndo => _at > 0;
    public bool CanRedo => _at < _steps.Count - 1;

    private readonly List<(Dictionary<string, Look> Looks, Dictionary<string, Dictionary<string, string>> Swaps, string? Merge)> _steps = new();
    private int _at, _saved;
    private long _when;

    /// <summary>The look of a weather with the shared one under it.</summary>
    public Look LookOf(string kind)
    {
        var all = Looks.GetValueOrDefault(Every) ?? new Look();
        return kind == Every ? all.Copy() : all.With(Looks.GetValueOrDefault(kind));
    }

    public bool IsChanged(string kind) => Looks.ContainsKey(kind) || Swaps.ContainsKey(kind);

    /// <summary>The game's own piece of a weather (of its first entry).</summary>
    public string StockPiece(string kind, string tag) => _stock.FirstOrDefault(i => i.Kind == kind)?.Values.GetValueOrDefault(tag) ?? "";
    public string Piece(string kind, string tag) => Swaps.GetValueOrDefault(kind)?.GetValueOrDefault(tag) ?? StockPiece(kind, tag);

    public void Set(string kind, string key, IEnumerable<DayPart> parts, float[]? value, string? merge = null)
    {
        if (!Looks.TryGetValue(kind, out var look)) Looks[kind] = look = new Look();
        foreach (var p in parts) look.Set(key, p, value);
        if (look.Count == 0) Looks.Remove(kind);
        Done(merge);
    }

    public void SetLook(string kind, Look look)
    {
        if (look.Count == 0) Looks.Remove(kind); else Looks[kind] = look;
        Done(null);
    }

    public void Swap(string kind, string tag, string? value)
    {
        if (value == StockPiece(kind, tag)) value = null;
        if (!Swaps.TryGetValue(kind, out var s)) Swaps[kind] = s = new();
        if (value == null) s.Remove(tag); else s[tag] = value;
        if (s.Count == 0) Swaps.Remove(kind);
        Done(null);
    }

    /// <summary>Everything of a weather as the game has it.</summary>
    public void Reset(string kind)
    {
        Looks.Remove(kind);
        Swaps.Remove(kind);
        Done(null);
    }

    private void Done(string? merge)
    {
        _steps.RemoveRange(_at + 1, _steps.Count - _at - 1);
        // a slider's drag is one step
        bool same = merge != null && _at > 0 && _at != _saved && _steps[_at].Merge == merge && Environment.TickCount64 - _when < 1200;
        _when = Environment.TickCount64;
        if (same) _steps[_at] = Now(merge);
        else { _steps.Add(Now(merge)); _at++; if (_saved > _at - 1) _saved = -1; }
    }

    private (Dictionary<string, Look>, Dictionary<string, Dictionary<string, string>>, string?) Now(string? merge) =>
        (Looks.ToDictionary(p => p.Key, p => p.Value.Copy()), Swaps.ToDictionary(p => p.Key, p => new Dictionary<string, string>(p.Value)), merge);

    public void Undo() { if (CanUndo) Go(_at - 1); }
    public void Redo() { if (CanRedo) Go(_at + 1); }

    private void Go(int at)
    {
        _at = at;
        _when = 0;
        var s = _steps[at];
        (Looks, Swaps, _) = (s.Looks.ToDictionary(p => p.Key, p => p.Value.Copy()), s.Swaps.ToDictionary(p => p.Key, p => new Dictionary<string, string>(p.Value)), 0);
    }

    // ---- the files ----

    private sealed record Item(string Name, string Kind, Dictionary<string, string> Values);

    private GameFile _weather = null!, _modules = null!;
    private List<Item> _stock = new();
    private readonly Dictionary<string, Dictionary<string, string>> _swapsRead = new();

    public static async Task<LightingMod> OpenAsync()
    {
        var files = await Task.WhenAll(GameFiles.OpenAsync(WeatherEntry), GameFiles.OpenAsync(ModulesEntry));
        var m = new LightingMod { _weather = files[0], _modules = files[1] };
        await Task.Run(m.Read);
        return m;
    }

    private static string Text(GameFile f) => File.ReadAllText(File.Exists(f.In(EditMod.Folder)) ? f.In(EditMod.Folder) : f.Stock);

    private static readonly Regex ItemPart = new(@"<Item>\s*<Name>([^<]+)</Name>(?:(?!</Item>).)*</Item>", RegexOptions.Singleline);
    private static readonly Regex ModulePart = new(@"[ \t]*<modifier\s+name=""(" + Ours + @"[^""]*)""(?:(?!</modifier>).)*</modifier>\r?\n?", RegexOptions.Singleline);

    /// <summary>The weathers of weather.xml that have a kind and pieces.</summary>
    private static IEnumerable<(Match At, Item Item)> Items(string text)
    {
        foreach (Match m in ItemPart.Matches(text))
        {
            if (Regex.Match(m.Value, @"<WeatherAppDataName>\s*([^<\s]+)") is not { Success: true } kind) continue;
            var values = Pieces.ToDictionary(p => p.Tag, p => Regex.Match(m.Value, $@"<{p.Tag}>\s*([^<\s]*)").Groups[1].Value);
            values["ModMisc"] = Misc(values["ModMisc"]);
            yield return (m, new(m.Groups[1].Value.Trim(), kind.Groups[1].Value, values));
        }
    }

    /// <summary>The game's own module under one of ours.</summary>
    private static string Misc(string name) => !name.StartsWith(Ours) ? name : name.IndexOf("__", StringComparison.Ordinal) is var i and > 0 ? name[(i + 2)..] : NoMisc;

    private void Read()
    {
        _stock = Items(File.ReadAllText(_weather.Stock)).Select(i => i.Item).ToList();
        var now = Items(Text(_weather)).Select(i => i.Item).ToList();
        foreach (var kind in Kinds)
            foreach (var p in Pieces)
            {
                var other = now.Where(i => i.Kind == kind.Id).Zip(_stock.Where(i => i.Kind == kind.Id)).FirstOrDefault(z => z.First.Values[p.Tag] != z.Second.Values[p.Tag]);
                if (other.First == null) continue;
                (Swaps.TryGetValue(kind.Id, out var s) ? s : Swaps[kind.Id] = new())[p.Tag] = other.First.Values[p.Tag];
            }
        foreach (var (k, v) in Swaps) _swapsRead[k] = new(v);

        foreach (Match m in ModulePart.Matches(Text(_modules)))
        {
            // VCSL_<kind>_<parts of the day>, with the values of one or more settings
            if (Regex.Match(m.Groups[1].Value, $"^{Ours}([A-Za-z]+)_([0-9]+)[ab]$") is not { Success: true } name) continue;
            var kind = name.Groups[1].Value;
            int mask = int.Parse(name.Groups[2].Value);
            var vars = new Dictionary<string, double[]>();
            foreach (Match v in Regex.Matches(m.Value, @"<(\w+)>([-0-9. ]+)</\1>"))
                vars[v.Groups[1].Value] = v.Groups[2].Value.Split(' ', StringSplitOptions.RemoveEmptyEntries).Select(x => double.Parse(x, CultureInfo.InvariantCulture)).ToArray();
            if (!Looks.TryGetValue(kind, out var look)) Looks[kind] = look = new Look();
            foreach (var s in Settings)
                for (int part = 0; part < 4; part++)
                {
                    if ((mask & 1 << part) == 0) continue;
                    int key = KeyOf[part];
                    if (s.IsColor)
                    {
                        if (!vars.TryGetValue(s.Vars[0] + "_r", out var r)) continue;
                        look.Set(s.Key, (DayPart)part, ColorIn(s, r[key], vars[s.Vars[0] + "_g"][key], vars[s.Vars[0] + "_b"][key]));
                    }
                    else if (vars.TryGetValue(s.Vars[0], out var v))
                    {
                        // a value that only went along with another setting isn't one of its own
                        if (Settings.Any(o => o != s && vars.ContainsKey(o.Vars[0]) && o.Along.Any(a => a.Var == s.Vars[0] && Math.Abs(a.Value - v[key]) < 1e-4))) continue;
                        look.Set(s.Key, (DayPart)part, new[] { (float)Math.Clamp(s.In(v[key]), s.Min, s.Max) });
                    }
                }
        }
        // each weather's module holds the shared look as well
        if (Looks.GetValueOrDefault(Every) is { } every)
            foreach (var (kind, look) in Looks.Where(l => l.Key != Every).ToList())
            {
                foreach (var (k, v) in every)
                    for (int i = 0; i < 4; i++)
                        if (v[i] is { } shared && look.At(k, (DayPart)i) is { } own && shared.Zip(own).All(z => Math.Abs(z.First - z.Second) <= 0.002f * Math.Max(1, Math.Abs(z.First)))) look.Set(k, (DayPart)i, null);
                if (look.Count == 0) Looks.Remove(kind);
            }
        foreach (var k in Looks.Where(l => l.Value.Count == 0).Select(l => l.Key).ToList()) Looks.Remove(k);
        _steps.Clear();
        _steps.Add(Now(null));
        _at = _saved = 0;
    }

    public async Task SaveAsync()
    {
        // what is changed while this is written stays unsaved
        var (step, swaps) = (_steps[_at].Looks, _steps[_at].Swaps);
        await Task.Run(() =>
        {
            Write(_weather, WriteWeathers(Text(_weather)));
            Write(_modules, WriteModules(Text(_modules)));
        });
        _saved = ReferenceEquals(_steps[_at].Looks, step) ? _at : -1;
        _swapsRead.Clear();
        foreach (var (k, v) in swaps) _swapsRead[k] = new(v);
    }

    /// <summary>A file that is as the game has it doesn't go into the mod.</summary>
    private static void Write(GameFile file, string text)
    {
        var at = file.In(EditMod.Folder);
        if (text == File.ReadAllText(file.Stock)) { if (File.Exists(at)) File.Delete(at); return; }
        Directory.CreateDirectory(Path.GetDirectoryName(at)!);
        var mark = new byte[3];
        using (var s = File.OpenRead(file.Stock)) _ = s.Read(mark);
        File.WriteAllText(at, text, new UTF8Encoding(mark is [0xEF, 0xBB, 0xBF]));
    }

    private string WriteWeathers(string text)
    {
        var stock = _stock.ToLookup(i => i.Name);
        var o = new StringBuilder();
        int from = 0;
        foreach (var (at, item) in Items(text))
        {
            var t = at.Value;
            foreach (var p in Pieces)
            {
                var want = Swaps.GetValueOrDefault(item.Kind)?.GetValueOrDefault(p.Tag);
                // what was edited elsewhere stays, unless it is changed here
                var value = want == _swapsRead.GetValueOrDefault(item.Kind)?.GetValueOrDefault(p.Tag) ? item.Values[p.Tag] : want ?? stock[item.Name].FirstOrDefault()?.Values[p.Tag] ?? item.Values[p.Tag];
                if (p.Tag == "ModMisc" && LookOf(item.Kind).Count > 0) value = Ours + item.Kind + (value == NoMisc ? "" : "__" + value);
                t = Regex.Replace(t, $@"(<{p.Tag}>\s*)[^<\s]*", m => m.Groups[1].Value + value);
            }
            o.Append(text, from, at.Index - from).Append(t);
            from = at.Index + at.Length;
        }
        return o.Append(text, from, text.Length - from).ToString();
    }

    /// <summary>When each of a module's values holds, by the sun: 0 is midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset.</summary>
    private const string Keys = "0.000000 0.200000 0.250000 0.320000 0.680000 0.750000 0.800000 1.000000";
    private static readonly DayPart[] KeyParts = { DayPart.Night, DayPart.Night, DayPart.Sunrise, DayPart.Day, DayPart.Day, DayPart.Sunset, DayPart.Night, DayPart.Night };
    private static readonly int[] KeyOf = { 0, 2, 3, 5 };

    private string WriteModules(string text)
    {
        text = ModulePart.Replace(text, "");
        var known = Regex.Matches(text, @"<modifier\s+name=""([^""]+)""").Select(m => m.Groups[1].Value).ToHashSet();
        var nl = text.Contains("\r\n") ? "\r\n" : "\n";
        var o = new StringBuilder();
        void Module(string name, string group, int index, IEnumerable<string> subs, string? axis)
        {
            o.Append($"  <modifier\n    name=\"{name}\"\n    description=\"\"\n    groupApplyTag=\"{group}\"\n    localApplyIndex=\"{index}\"\n    userFlags=\"0\"\n");
            if (axis != null) o.Append("    numAxes=\"1\"\n    numKeyframes=\"8\"\n");
            o.Append("  >\n");
            if (subs.Any()) o.Append("    <submodifiers>\n").AppendJoin("", subs.Select(s => $"      <item>{s}</item>\n")).Append("    </submodifiers>\n");
            if (axis != null) o.Append($"    <axis controlValue=\"season_adjusted_time\">\n      <keyframe_t_value>{Keys}</keyframe_t_value>\n{axis}    </axis>\n");
            o.Append("  </modifier>\n");
        }
        foreach (var kind in Kinds)
        {
            var look = LookOf(kind.Id);
            if (look.Count == 0) continue;
            var parts = new List<string>();
            foreach (var group in Values(look).GroupBy(v => (v.Value.Final, Mask: Enumerable.Range(0, 4).Sum(i => v.Value.At[i] == null ? 0 : 1 << i))).OrderBy(g => g.Key))
            {
                // where a part of the day isn't changed, the module has no strength
                var axis = "";
                if (group.Key.Mask != 15) axis = $"      <keyframe_alpha_value>{string.Join(' ', KeyParts.Select(p => (group.Key.Mask & 1 << (int)p) != 0 ? "1.000000" : "0.000000"))}</keyframe_alpha_value>\n";
                foreach (var (name, v) in group)
                    axis += $"      <{name}>{string.Join(' ', KeyParts.Select(p => (v.At[(int)p] ?? v.At.First(x => x != null)!.Value).ToString("F6", CultureInfo.InvariantCulture)))}</{name}>\n";
                parts.Add($"{Ours}{kind.Id}_{group.Key.Mask}{(group.Key.Final ? 'b' : 'a')}");
                Module(parts[^1], group.Key.Final ? "final" : "Box", 200, Array.Empty<string>(), axis);
            }
            if (kind.Id == Every) continue; // only kept to be read again
            foreach (var misc in _stock.Where(i => i.Kind == kind.Id).Select(i => i.Values["ModMisc"]).Append(Piece(kind.Id, "ModMisc")).Distinct())
                Module(Ours + kind.Id + (misc == NoMisc ? "" : "__" + misc), "Box", 20, (known.Contains(misc) && misc != NoMisc ? new[] { misc } : Array.Empty<string>()).Concat(parts), null);
        }
        return o.Length == 0 ? text : text.Replace("</timecycle_modifier_data>", o.ToString().Replace("\n", nl) + "</timecycle_modifier_data>");
    }

    /// <summary>The game's values a look sets, for the four parts of the day.</summary>
    private static Dictionary<string, (double?[] At, bool Final)> Values(Look look)
    {
        var all = new Dictionary<string, (double?[] At, bool Final)>();
        foreach (var along in new[] { true, false })
            foreach (var s in Settings)
                for (int i = 0; i < 4; i++)
                {
                    if (look.At(s.Key, (DayPart)i) is not { } v) continue;
                    void Put(string name, double value)
                    {
                        if (!all.TryGetValue(name, out var t)) all[name] = t = (new double?[4], s.Final);
                        t.At[i] = value;
                    }
                    if (along) { foreach (var (name, value) in s.Along) Put(name, value); continue; }
                    if (s.IsColor)
                    {
                        var (r, g, b) = ColorOut(s, v);
                        Put(s.Vars[0] + "_r", r); Put(s.Vars[0] + "_g", g); Put(s.Vars[0] + "_b", b);
                        continue;
                    }
                    foreach (var name in s.Vars) Put(name, s.Out(v[0]));
                    foreach (var (name, of) in s.Follow) Put(name, of(v[0]));
                }
        return all;
    }

    // ---- colours: kept as the picker shows them, at full brightness ----

    private static (double, double, double) ColorOut(LightSetting s, float[] c)
    {
        if (s.IsLight) return (Math.Pow(c[0], 2.2), Math.Pow(c[1], 2.2), Math.Pow(c[2], 2.2));
        double mean = Math.Max(0.05, (c[0] + c[1] + c[2]) / 3.0);
        return (c[0] / mean, c[1] / mean, c[2] / mean);
    }

    private static float[] ColorIn(LightSetting s, double r, double g, double b)
    {
        if (s.IsLight) return Bright((float)Math.Pow(Math.Max(0, r), 1 / 2.2), (float)Math.Pow(Math.Max(0, g), 1 / 2.2), (float)Math.Pow(Math.Max(0, b), 1 / 2.2));
        return Bright((float)r, (float)g, (float)b);
    }

    /// <summary>A colour with its brightest channel at 1: how bright it is, is another setting.</summary>
    public static float[] Bright(float r, float g, float b)
    {
        var top = Math.Max(0.001f, Math.Max(r, Math.Max(g, b)));
        return new[] { Math.Clamp(r / top, 0, 1), Math.Clamp(g / top, 0, 1), Math.Clamp(b / top, 0, 1) };
    }
}
