using System.Globalization;

namespace GTA6TechStudio.Services;

/// <summary>A kind of lamp on vehicles. <paramref name="Models"/> are the game's lamp models (veh_proxy_...) of the kind; <paramref name="Color"/> is what most of them shine in, for showing.</summary>
public sealed record LampKind(string Id, string Name, string Glyph, string Tip, float[] Color, params string[] Models);

/// <summary>A number of a kind of lamp, as a factor of what each lamp has in the game.</summary>
public sealed record LampSetting(string Key, string Name, string Tip, double Min, double Max, string[] Fields);

/// <summary>What is changed on a kind of lamp: a colour (0 to 1) for all its lamps, and factors by their <see cref="LampSetting.Key"/>.</summary>
public sealed record LampLook(float[]? Color, IReadOnlyDictionary<string, double> Factors)
{
    public static readonly LampLook Stock = new(null, new Dictionary<string, double>());
    public bool IsStock => Color == null && Factors.Count == 0;
    public double Of(string key) => Factors.TryGetValue(key, out var v) ? v : 1;

    public LampLook With(string key, double? factor)
    {
        var f = new Dictionary<string, double>(Factors);
        if (factor is { } v && v != 1) f[key] = v; else f.Remove(key);
        return this with { Factors = f };
    }

    public bool Same(LampLook o) => (Color == null ? o.Color == null : o.Color != null && Color.SequenceEqual(o.Color)) && Factors.Count == o.Factors.Count && Factors.All(f => o.Of(f.Key) == f.Value);
}

/// <summary>
/// The lamps of all vehicles. Each lamp points at a light in am_lights_proxy.ztyp, which many vehicles share; the colour there also colours the lamp's glass.
/// </summary>
public sealed class CarLights
{
    public const string Entry = "levels.rpf/levels/americas/props/lighting/am_lights_proxy_metadata.rpf/am_lights_proxy.ztyp";

    // the names of these fields are known by their hashes only
    private const string NameField = "_0xD3C717FC", LightType = "_0xF54B227B", ColorField = "_0x5BDC13E3";
    private const string Inner = "_0x455C3938", Outer = "_0xF8D9E344";

    public static readonly LampKind[] Kinds =
    {
        new("headlight", "Headlights", "\uE754", "", new[] { 1f, 0.87f, 0.72f }, "headlight", "headlight_misc"),
        new("drl", "Daytime lights", "\uE706", "The strips that are always on", new[] { 0.85f, 0.94f, 1f }, "drl"),
        new("fog", "Fog lights", "\uE81E", "", new[] { 1f, 0.80f, 0.50f }, "foglight"),
        new("extra", "Light bars", "\uE781", "Light bars and work lamps on roofs, bumpers and truck beds", new[] { 0.95f, 0.93f, 0.90f }, "auxlight", "front_lightbars", "lights_roof", "lights_truckbed"),
        new("tail", "Tail lights", "\uE754", "Most cars have red glass here: it lets only the red of a colour through", new[] { 1f, 0.03f, 0.02f }, "taillight"),
        new("brake", "Brake lights", "\uE71A", "Most cars have red glass here: it lets only the red of a colour through", new[] { 1f, 0.01f, 0.01f }, "brakelight"),
        new("indicator", "Indicators", "\uE8AB", "", new[] { 1f, 0.28f, 0f }, "indicator"),
        new("reverse", "Reversing lights", "\uE7A7", "", new[] { 0.9f, 0.92f, 0.95f }, "reversinglight"),
        new("plate", "Number plate", "\uE8EC", "", new[] { 1f, 0.85f, 0.7f }, "platelight"),
        new("marker", "Side markers", "\uE707", "", new[] { 1f, 0.24f, 0f }, "marker"),
        new("neon", "Neon", "\uE945", "The tubes under tuned cars", new[] { 0.75f, 0.1f, 1f }, "neon"),
        new("wheel", "Wheel lights", "\uEA3A", "", new[] { 0.4f, 0.8f, 1f }, "wheellight"),
        new("siren", "Police and rescue", "\uE7BA", "", new[] { 1f, 1f, 1f }, "siren"),
        new("search", "Searchlights", "\uE721", "", new[] { 1f, 0.99f, 0.92f }, "searchlight"),
        new("taxi", "Taxi signs", "\uE804", "", new[] { 1f, 0.9f, 0.8f }, "taxi"),
        new("cabin", "Cabin", "\uE80F", "Roof, door and footwell lamps inside", new[] { 1f, 0.8f, 0.62f }, "interiorlight", "doorlight", "footwell", "interior_misc"),
        new("dash", "Dashboard", "\uEC4A", "", new[] { 0.6f, 0.85f, 1f }, "dashglow", "screenglow"),
        new("boat", "Boats and planes", "\uE709", "Navigation lamps and boat spotlights", new[] { 1f, 0.8f, 0.5f }, "navigation", "lightmods_boat")
    };

    public static readonly LampSetting[] Settings =
    {
        new("power", "Brightness", "", 0, 10, new[] { "intensity" }),
        new("reach", "Reach", "How far the light goes", 0.1, 5, new[] { "_0xCC6806E8" }),
        new("width", "Beam width", "", 0.2, 2, new[] { Inner, Outer })
    };

    public static LampKind Kind(string id) => Kinds.First(k => k.Id == id);

    private GameFile _file = null!;
    private Text _stock = null!;
    private Dictionary<string, LampLook> _read = new();

    /// <summary>What is changed, by the kind of lamp.</summary>
    public Dictionary<string, LampLook> Looks { get; private set; } = new();
    public LampLook LookOf(string kind) => Looks.GetValueOrDefault(kind) ?? LampLook.Stock;
    public bool IsChanged(string kind) => Looks.ContainsKey(kind);

    // ---- steps ----

    private readonly List<(Dictionary<string, LampLook> Looks, string? Merge)> _steps = new() { (new(), null) };
    private int _at, _saved;
    public bool Changed => _at != _saved;
    public bool CanUndo => _at > 0;
    public bool CanRedo => _at < _steps.Count - 1;

    /// <param name="merge">steps of the same name that follow each other are one, as while a slider is moved</param>
    public void Set(IEnumerable<(string Kind, LampLook Look)> looks, string? merge = null)
    {
        var next = new Dictionary<string, LampLook>(Looks);
        foreach (var (kind, look) in looks)
            if (look.IsStock) next.Remove(kind); else next[kind] = look;
        if (next.Count == Looks.Count && next.All(n => Looks.TryGetValue(n.Key, out var l) && l.Same(n.Value))) return;
        _steps.RemoveRange(_at + 1, _steps.Count - _at - 1);
        if (_saved > _at) _saved = -1;
        if (merge != null && _steps[_at].Merge == merge && _at != _saved) _steps[_at] = (next, merge);
        else { _steps.Add((next, merge)); _at++; }
        Looks = next;
    }

    public void Set(string kind, LampLook look, string? merge = null) => Set(new[] { (kind, look) }, merge);
    public void Undo() { if (CanUndo) Looks = _steps[--_at].Looks; }
    public void Redo() { if (CanRedo) Looks = _steps[++_at].Looks; }

    // ---- the file ----

    /// <summary>The lines of the file, and where its lamps have what can be changed.</summary>
    private sealed class Text
    {
        public string[] Lines = null!;
        public string Break = "\n";
        public readonly List<Lamp> Lamps = new();
    }

    private sealed class Lamp
    {
        public string Kind = "";
        /// <summary>The line of the colour's red; green and blue follow.</summary>
        public int Color = -1;
        public readonly Dictionary<string, int> Fields = new();
    }

    private static Text ReadText(string path)
    {
        var kinds = Kinds.SelectMany(k => k.Models.Select(m => ($"0x{Vehicles.Joaat("veh_proxy_" + m):X8}", k.Id))).ToDictionary(k => k.Item1, k => k.Id);
        var fields = Settings.SelectMany(s => s.Fields).ToHashSet();
        var all = File.ReadAllText(path);
        var t = new Text { Break = all.Contains("\r\n") ? "\r\n" : "\n" };
        t.Lines = all.Split(t.Break);
        string kind = "";
        Lamp? lamp = null;
        for (int i = 0; i < t.Lines.Length; i++)
        {
            var l = t.Lines[i].AsSpan().Trim();
            if (l.Length < 3 || l[0] != '<') continue;
            if (l.StartsWith("<Item type=")) { if (l.Contains(LightType, StringComparison.Ordinal)) t.Lamps.Add(lamp = new Lamp { Kind = kind }); continue; }
            int end = l.IndexOfAny('>', ' ');
            if (l[1] == '/' || end < 0) continue;
            var name = l[1..end];
            if (name.SequenceEqual(NameField)) { kind = kinds.GetValueOrDefault(Value(t.Lines[i])) ?? ""; lamp = null; }
            else if (lamp == null) continue;
            else if (name.SequenceEqual(ColorField)) lamp.Color = i + 1;
            else if (fields.Contains(name.ToString())) lamp.Fields.TryAdd(name.ToString(), i);
        }
        t.Lamps.RemoveAll(l => l.Kind.Length == 0 || l.Color < 0);
        return t;
    }

    private static string Value(string line)
    {
        int a = line.IndexOf('>') + 1, b = line.LastIndexOf('<');
        return b > a ? line[a..b].Trim() : "";
    }

    private static double Number(string line) => double.TryParse(Value(line), NumberStyles.Float, CultureInfo.InvariantCulture, out var v) ? v : 0;

    private static void Put(string[] lines, int at, string value)
    {
        var l = lines[at];
        lines[at] = l[..(l.IndexOf('>') + 1)] + value + l[l.LastIndexOf('<')..];
    }

    public static async Task<CarLights> OpenAsync()
    {
        var c = new CarLights { _file = await GameFiles.OpenAsync(Entry) };
        await Task.Run(c.Read);
        return c;
    }

    private void Read()
    {
        _stock = ReadText(_file.Stock);
        if (_stock.Lamps.Count == 0) throw new ToolException("The game's vehicle lamps were not found. A game update may have changed them.");
        var at = _file.In(EditMod.Folder);
        if (!File.Exists(at)) return;
        var now = ReadText(at);
        if (now.Lamps.Count != _stock.Lamps.Count) return; // edited beyond what this page knows
        foreach (var kind in _stock.Lamps.Zip(now.Lamps).GroupBy(p => p.First.Kind))
        {
            var look = LampLook.Stock;
            float[] Color(Text t, Lamp l) => Enumerable.Range(0, 3).Select(i => (float)(Number(t.Lines[l.Color + i]) / 255)).ToArray();
            if (kind.Any(p => !Color(_stock, p.First).SequenceEqual(Color(now, p.Second)))) look = look with { Color = Color(now, kind.First().Second) };
            foreach (var s in Settings)
            {
                // an angle that went up to the widest there is says nothing about the factor
                var factors = kind.Select(p => (Was: Number(_stock.Lines[p.First.Fields[s.Fields[^1]]]), Is: Number(now.Lines[p.Second.Fields[s.Fields[^1]]])))
                    .Where(v => v.Was > 0 && (s.Key != "width" || v.Is < Widest)).Select(v => Math.Round(v.Is / v.Was, 2)).Order().ToList();
                if (factors.Count > 0) look = look.With(s.Key, factors[factors.Count / 2]);
            }
            if (!look.IsStock) _read[kind.Key] = look;
        }
        Looks = new(_read);
        _steps[0] = (Looks, null);
    }

    private const double Widest = 89;

    public async Task SaveAsync()
    {
        // what is changed while this is written stays unsaved
        var looks = Looks;
        await Task.Run(() =>
        {
            var at = _file.In(EditMod.Folder);
            var now = File.Exists(at) ? ReadText(at) : null;
            if (now != null && now.Lamps.Count != _stock.Lamps.Count) now = null;
            var lines = (string[])(now ?? _stock).Lines.Clone();
            for (int i = 0; i < _stock.Lamps.Count; i++)
            {
                var (was, put) = (_stock.Lamps[i], (now ?? _stock).Lamps[i]);
                var look = LookOf(was.Kind);
                // what was edited elsewhere stays, unless the kind is changed here
                if (now != null && look.Same(_read.GetValueOrDefault(was.Kind) ?? LampLook.Stock)) continue;
                for (int c = 0; c < 3; c++) Put(lines, put.Color + c, look.Color == null ? Value(_stock.Lines[was.Color + c]) : ((int)(look.Color[c] * 255 + 0.5f)).ToString());
                foreach (var s in Settings)
                    foreach (var f in s.Fields)
                    {
                        var line = _stock.Lines[was.Fields[f]];
                        double v = Number(line) * look.Of(s.Key);
                        if (s.Key == "width") v = Math.Min(v, Math.Max(Widest, Number(line)));
                        Put(lines, put.Fields[f], look.Of(s.Key) == 1 ? Value(line) : v.ToString("0.######", CultureInfo.InvariantCulture));
                    }
            }
            if (lines.SequenceEqual(_stock.Lines)) { if (File.Exists(at)) File.Delete(at); return; }
            Directory.CreateDirectory(Path.GetDirectoryName(at)!);
            File.WriteAllText(at, string.Join(_stock.Break, lines));
        });
        _saved = ReferenceEquals(looks, Looks) ? _at : -1;
        _read = new(looks);
    }
}
