using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using D2D = SharpDX.Direct2D1;
using DW = SharpDX.DirectWrite;
using SDX = SharpDX;
using WIC = SharpDX.WIC;

namespace GTA6TechStudio.Services;

/// <summary>What is changed of a vehicle's license plates. What is null stays as each of the vehicle's versions has it.</summary>
/// <param name="Style">the game's part (8 hex digits)</param>
/// <param name="Text">up to eight letters, numbers and spaces</param>
/// <param name="Front">whether there is one at the front</param>
/// <param name="Picture">an own picture all over it; the text is as on the style</param>
/// <param name="Bare">nothing of the game's is written on the own picture</param>
/// <param name="NoFrame">without the game's frame round it</param>
/// <param name="Long">52 by 11 cm, as in Europe</param>
public sealed record PlateLook(string? Style = null, string? Text = null, bool? Front = null, PlatePicture? Picture = null, bool Bare = false, bool NoFrame = false, bool Long = false)
{
    public static readonly PlateLook Stock = new();
    [JsonIgnore] public bool IsStock => this == Stock;
    [JsonIgnore] public uint? Part => Style == null ? null : uint.Parse(Style, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
}

/// <summary>An own picture for a plate.</summary>
/// <param name="File">its name in the work folder, where it is kept once it is picked</param>
/// <param name="Title">its name as the user picked it</param>
/// <param name="Stretch">it fills the plate whatever its shape, else it is seen whole on white</param>
/// <param name="Texture">the game's unused picture it goes into, and its store and size</param>
/// <param name="Long">it is for a long plate: seen whole, it is laid out for that shape</param>
public sealed record PlatePicture(string File, string Title, bool Stretch, string Texture, string Store, int Width, int Height, bool Long = false)
{
    /// <summary>Its name in a mod: after the texture, so that other mods see which is taken.</summary>
    [JsonIgnore] public string InMod => $"{Plates.Sources}{Texture}{Path.GetExtension(File)}";
}

/// <summary>A plate style as the app shows it: the game has no names for them.</summary>
/// <param name="Part">the size cars have, and <paramref name="Small"/> the one motorcycles have, or 0</param>
/// <param name="Line">the small words on it</param>
/// <param name="Paper">its colour, and <paramref name="Ink"/> that of the text</param>
/// <param name="Band">the colour of the strip the small words are on, or null</param>
/// <param name="LineInk">the colour of the small words</param>
/// <param name="Mark">the colour of the picture in its middle, or null</param>
public sealed record PlateDesign(uint Part, uint Small, string Group, string Name, string Line, string Paper, string Ink, string? Band, string LineInk, string? Mark);

/// <summary>The license plates of a vehicle's recipes: what they can be, how they are shown here, and what a mod changes of them.</summary>
public static class Plates
{
    /// <summary>What the text is drawn in: eight places, one a character.</summary>
    public const int Length = 8;
    /// <summary>A plate's size in metres.</summary>
    public const float Width = 0.305f, Height = 0.152f;
    /// <summary>A long one's: the game's own, with its bone made wider and lower.</summary>
    public const float LongWidth = 0.52f, LongHeight = 0.11f;

    /// <summary>The style most vehicles have, and what holds it.</summary>
    private const uint Usual = 0xF6F10845, UsualMount = 0x00D34C67;

    private const string Items = "B411FA7E", Puts = "61E1E572", Text = "3ACBCE85";
    /// <summary>The game's fixed text an own one is made after, and the part that puts it on.</summary>
    private const string TextOf = "147053D3", TextPart = "CFFF0415";

    /// <summary>The kinds (types) of a style, of what it names its pictures with, and of the set of them; the set's fields for the picture and the embossing.</summary>
    private const string StyleKind = "0CAEF606", NameKind = "27118382", SetKind = "AF8B78F0", SetOf = "A89914E5", PictureAt = "48D0CECA/5D97C6EC", ReliefAt = "48D0CECA/AA94CF1F";
    /// <summary>The embossing of the plate with nothing but a text: the small words of the others would stand out of an own picture.</summary>
    private const string PlainRelief = "f42fc7f9930acb02";

    /// <summary>Where a mod keeps its plates' own pictures.</summary>
    public const string Sources = "vcs-sources/plate/";

    // ---- the styles ----

    private static IReadOnlyList<PlateDesign>? _designs;

    /// <summary>The styles by what is on them (data/license-plates.txt): a line each, with its fields between tabs.</summary>
    public static IReadOnlyList<PlateDesign> Designs => _designs ??= File.ReadLines(Path.Combine(AppContext.BaseDirectory, "data", "license-plates.txt"))
        .Where(l => l.Length > 0 && l[0] != '#').Select(l => l.Split('\t')).Select(f => new PlateDesign(Id(f[0]), Id(f[1]), f[2], f[3], Or(f[4]) ?? "", f[5], f[6], Or(f[7]), f[8], Or(f[9]))).ToList();

    private static uint Id(string s) => s == "-" ? 0 : uint.Parse(s, NumberStyles.HexNumber, CultureInfo.InvariantCulture);

    private static string? Or(string s) => s.Length == 0 || s == "-" ? null : s;

    /// <summary>Whether the game writes no text on a style: the dealers' signs.</summary>
    public static bool IsBare(uint? part) => DesignOf(part)?.Group == "Dealers";

    public static PlateDesign? DesignOf(uint? part) => part == null ? null : Designs.FirstOrDefault(d => d.Part == part || d.Small == part);

    /// <summary>Whether a style is of the size motorcycles have.</summary>
    public static bool IsSmall(uint? part) => part is { } p && p != 0 && Designs.Any(d => d.Small == p);

    /// <summary>What a car has without any change: its first version's style and text, and whether some have one at the front.</summary>
    public static (uint? Style, string? Text, bool Front, int Versions) StockOf(VehicleData data, string vehicle)
    {
        var id = Vehicles.Joaat(vehicle);
        var recipes = data.Recipes.Where(r => r.Vehicle == id).ToList();
        uint? style = recipes.SelectMany(r => r.Parts).Where(data.Plates.Styles.ContainsKey).GroupBy(p => p).OrderByDescending(g => g.Count()).Select(g => (uint?)g.Key).FirstOrDefault();
        var first = recipes.FirstOrDefault(r => r.Parts.Any(p => p == style)) ?? recipes.FirstOrDefault();
        var text = first?.Parts.Where(data.Plates.Texts.ContainsKey).Select(p => data.Plates.Texts[p]).FirstOrDefault();
        return (style, text, recipes.Any(r => r.Parts.Any(data.Plates.Fronts.Contains)), recipes.Count);
    }

    // ---- the text ----

    /// <summary>The characters a plate has: the game leaves others blank.</summary>
    public static string Allowed(string typed) => new(typed.ToUpperInvariant().Where(c => c is >= 'A' and <= 'Z' or >= '0' and <= '9' or ' ').Take(Length).ToArray());

    /// <summary>A text in its eight places: a shorter one in the middle.</summary>
    public static string Placed(string text)
    {
        text = text.Length > Length ? text[..Length] : text;
        return new string(' ', (Length - text.Length) / 2) + text + new string(' ', Length - text.Length - (Length - text.Length) / 2);
    }

    // ---- in a mod ----

    private static bool Made(DataChanges.Copy c) => c.In == Items && (c.Values.ContainsKey(Text) || c.Of == TextPart || c.Of.EndsWith(":" + StyleKind) || c.Of.EndsWith(":" + NameKind) || c.Of.EndsWith(":" + SetKind));

    /// <summary>Whether a copy in the vehicles' shared data is a plate's: other editors leave it.</summary>
    public static bool Owns(DataChanges.Copy c) => Made(c);

    /// <summary>
    /// Puts a vehicle's plates into a mod, in place of what it had of them: into every version the game builds of the vehicle. <paramref name="changes"/>
    /// are saved after that.
    /// </summary>
    /// <param name="rear">the vehicle's model has a place for one at the rear, and <paramref name="front"/> at the front: without it the game crashes</param>
    public static async Task WriteAsync(string folder, VehicleChanges changes, string vehicle, PlateLook? look, bool rear, bool front)
    {
        var common = DataChanges.Read(folder, VehicleData.Common);
        // what the mod had of them: its parts are in the recipes' lists
        var mine = common.Copies.Where(Made).Select(c => Convert.ToUInt32(c.As, 16)).ToHashSet();
        bool had = common.Copies.RemoveAll(Made) > 0;
        var id = Vehicles.Joaat(vehicle);
        var to = changes.Of(id);
        look ??= PlateLook.Stock;
        if (look.IsStock && !had && !to.Lists.Keys.Any(k => k.EndsWith("/" + Kit))) return;
        var data = await VehicleData.GetAsync();
        uint? text = null;
        if (look.Text != null && rear)
        {
            var own = Placed(Allowed(look.Text));
            var (name, part) = (Vehicles.Joaat($"vcs_plate_{own}".ToLowerInvariant()), Vehicles.Joaat($"vcs_plate_part_{own}".ToLowerInvariant()));
            common.Copies.Add(new(Items, TextOf, $"{name:X8}", new(StringComparer.Ordinal) { [Text] = BytesOf(own) }, new(StringComparer.Ordinal)));
            common.Copies.Add(new(Items, TextPart, $"{part:X8}", new(StringComparer.Ordinal), new(StringComparer.Ordinal) { [Puts] = new[] { DataChanges.Hash(name) } }));
            text = part;
        }
        uint? style = look.Part;
        if (look.Picture is { } picture && rear)
        {
            uint now = look.Part ?? StockOf(data, vehicle).Style ?? Usual;
            // a dealers' sign has no letters: the picture goes on one of those then, of the same size
            if (look.Bare && Designs.FirstOrDefault(d => IsBare(d.Part)) is { } sign) now = IsSmall(now) ? sign.Small : sign.Part;
            var of = data.Plates.Styles.GetValueOrDefault(now);
            if (of is not { PicturesAs: { } named, Pictures: { } set }) of = data.Plates.Styles[Usual];
            (named, set) = (of.PicturesAs!.Value, of.Pictures!.Value);
            uint Name(string what) => Vehicles.Joaat($"vcs_plate_{what}_{picture.Texture}_{of.Part:x8}".ToLowerInvariant());
            var none = () => new SortedDictionary<string, string[]>(StringComparer.Ordinal);
            // the lowest byte first, as the game keeps it
            var texture = string.Concat(Enumerable.Range(0, 8).Select(i => picture.Texture.Substring(14 - 2 * i, 2))).ToLowerInvariant();
            common.Copies.Add(new(Items, $"{set:X8}:{SetKind}", $"{Name("set"):X8}", new(StringComparer.Ordinal) { [PictureAt] = texture, [ReliefAt] = PlainRelief }, none()));
            common.Copies.Add(new(Items, $"{named:X8}:{NameKind}", $"{Name("name"):X8}", new(StringComparer.Ordinal) { [SetOf] = DataChanges.Hash(Name("set")) }, none()));
            common.Copies.Add(new(Items, $"{of.Part:X8}:{StyleKind}", $"{Name("style"):X8}", new(StringComparer.Ordinal),
                new(StringComparer.Ordinal) { [Puts] = DataChanges.Hashes(of.On.Select(o => o == named ? Name("name") : o)) }));
            style = Name("style");
        }
        foreach (var r in data.Recipes.Where(r => r.Vehicle == id))
        {
            var at = $"{Items}[{r.Name:X8}]/{Kit}";
            var now = to.Lists.TryGetValue(at, out var l) ? l.Now.Select(h => Convert.ToUInt32(h[2..], 16)).ToArray() : r.Parts;
            var others = now.Where(p => !mine.Contains(p)).ToArray();
            // as in the game already: what is there stays in its order
            if (look.IsStock && others.Length == now.Length && now.Where(data.Plates.Any).SequenceEqual(r.Parts.Where(data.Plates.Any))) continue;
            var parts = Apply(data, r.Parts, others, look, style, text, rear, front);
            to.Lists.Remove(at);
            if (!parts.AsSpan().SequenceEqual(r.Parts)) to.Lists[at] = (DataChanges.Hashes(r.Parts), DataChanges.Hashes(parts));
        }
        common.Write(folder, VehicleData.Common);
    }

    private const string Kit = "E89B8540";

    /// <summary>The sixteen bytes of a text as the XML shows them: its characters, and what the game's own end with.</summary>
    private static string BytesOf(string text) => Convert.ToHexString(Encoding.ASCII.GetBytes(text)).ToLowerInvariant() + "0000000000000088";

    /// <summary>A recipe's parts with the plates changed.</summary>
    /// <param name="stock">as the game has them, and <paramref name="now"/> as the mod has them: what other editors changed of the rest stays</param>
    internal static uint[] Apply(VehicleData data, uint[] stock, uint[] now, PlateLook look, uint? style, uint? text, bool rear, bool front)
    {
        var plates = data.Plates;
        var rest = now.Where(p => !plates.Any(p)).ToList();
        // in the game's own order where nothing else is changed
        var parts = rest.SequenceEqual(stock.Where(p => !plates.Any(p))) ? stock.ToList() : rest.Concat(stock.Where(plates.Any)).ToList();
        void Put(uint? part, Func<uint, bool> of)
        {
            if (part is not { } p) return;
            int i = parts.FindIndex(x => of(x));
            if (i < 0) parts.Add(p);
            else
            {
                parts[i] = p;
                for (int k = parts.Count - 1; k > i; k--) if (of(parts[k])) parts.RemoveAt(k);
            }
        }
        bool any = parts.Any(plates.Styles.ContainsKey);
        // one for a version without a plate, where one is asked for
        if (rear && (style != null || look.Text != null || !any && look.Front == true)) Put(style ?? (any ? null : Usual), plates.Styles.ContainsKey);
        if (parts.Any(plates.Styles.ContainsKey) && !parts.Any(plates.Mounts.Contains) && !any) parts.Add(UsualMount);
        if (text != null)
        {
            parts.RemoveAll(plates.Controls.Contains);
            Put(text, plates.Texts.ContainsKey);
        }
        if (look.Front == false) parts.RemoveAll(plates.Fronts.Contains);
        else if (look.Front == true && front && !parts.Any(plates.Fronts.Contains)) parts.AddRange(plates.Fronts.Take(1));
        // 240 of the game's own versions have a plate without one
        if (look.NoFrame) parts.RemoveAll(plates.Mounts.Contains);
        return parts.ToArray();
    }

    // ---- own pictures ----

    private static string Dir => Path.Combine(App.Settings.WorkFolder, "vehicles", "plates");
    private static string KeptIn => Path.Combine(Dir, "pictures");
    private static string LaidOf(PlatePicture p) => Path.Combine(KeptIn, $"{Path.GetFileNameWithoutExtension(p.File)}-{(p.Stretch ? "full" : p.Long ? "long" : "whole")}.png");

    /// <summary>The game's unused pictures that the plates of the saved mods have.</summary>
    /// <param name="but">a mod whose own don't count</param>
    public static IEnumerable<string> Taken(string? but = null)
    {
        try
        {
            return Directory.EnumerateDirectories(App.Settings.ProjectsFolder).Where(m => but == null || !Path.GetFileName(m).Equals(but, StringComparison.OrdinalIgnoreCase))
                .Select(m => Path.Combine(m, Sources.Replace('/', Path.DirectorySeparatorChar))).Where(Directory.Exists).SelectMany(Directory.EnumerateFiles).Select(f => Path.GetFileNameWithoutExtension(f)!).ToList();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return Array.Empty<string>(); }
    }

    /// <summary>Takes a picture for a plate: it is kept in the work folder, and gets a texture of its own.</summary>
    /// <param name="was">the one before, whose place it takes</param>
    public static async Task<PlatePicture> PickedAsync(string file, PlatePicture? was, string? mod)
    {
        await Pictures.SizeAsync(file);   // throws when it is none
        var name = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(await File.ReadAllBytesAsync(file)))[..16].ToLowerInvariant() + Path.GetExtension(file).ToLowerInvariant();
        Directory.CreateDirectory(KeptIn);
        File.Copy(file, Path.Combine(KeptIn, name), true);
        var title = Path.GetFileName(file);
        if (was != null) return was with { File = name, Title = title };
        var (texture, store) = StoreTexture.New(StoreTexture.Vehicles);
        return new(name, title, false, texture, store, 1024, 512);
    }

    /// <summary>The file of a picture: the work folder's, else the mod's.</summary>
    private static string? SourceOf(PlatePicture p, string? mod)
    {
        var kept = Path.Combine(KeptIn, p.File);
        if (File.Exists(kept)) return kept;
        var own = mod == null ? null : Path.Combine(mod, p.InMod.Replace('/', Path.DirectorySeparatorChar));
        return File.Exists(own) ? own : null;
    }

    /// <summary>Makes a picture ready to be shown (<see cref="Picture"/>).</summary>
    /// <returns>false: it is gone</returns>
    public static async Task<bool> ReadyAsync(PlatePicture p, string? mod)
    {
        if (File.Exists(LaidOf(p))) return true;
        if (SourceOf(p, mod) is not { } from) return false;
        var png = await LaidAsync(from, p, 1024, 512);
        Directory.CreateDirectory(KeptIn);
        await File.WriteAllBytesAsync(LaidOf(p), png);
        return true;
    }

    /// <summary>A picture laid on a plate of so many pixels, white where it has nothing.</summary>
    private static async Task<byte[]> LaidAsync(string from, PlatePicture p, int width, int height)
    {
        // the picture has one shape, and the bone of a long plate pulls it apart: laid out for how it looks there
        var px = await StickerPictures.LayAsync(from, width, height, p.Long ? LongWidth / LongHeight : 2, p.Stretch, false);
        for (int i = 0; i < px.Length; i += 4)
        {
            int a = px[i + 3];
            for (int k = 0; k < 3; k++) px[i + k] = (byte)((px[i + k] * a + 255 * (255 - a)) / 255);
            px[i + 3] = 255;
        }
        return await Pictures.PngAsync(width, height, px);
    }

    /// <summary>Puts the picture into a mod: what the game reads, and the file it was made of.</summary>
    /// <param name="saved">the mod as it was saved before, or null</param>
    public static async Task PutPictureAsync(string folder, PlatePicture p, string? saved)
    {
        var from = SourceOf(p, saved) ?? throw new ToolException($"The license plate's picture {p.Title} is gone. Pick it again on the License plates tab.");
        var texture = StoreTexture.FileIn(folder, p.Store, p.Texture);
        var own = Path.Combine(folder, p.InMod.Replace('/', Path.DirectorySeparatorChar));
        Directory.CreateDirectory(Path.GetDirectoryName(texture)!);
        Directory.CreateDirectory(Path.GetDirectoryName(own)!);
        await File.WriteAllBytesAsync(texture, await LaidAsync(from, p, p.Width, p.Height));
        File.Copy(from, own, true);
    }

    // ---- how they are shown here ----

    private static readonly Dictionary<string, byte[]> Drawn = new();

    /// <summary>
    /// A plate as the app shows it: the colours, the small words and the text. The game's own drawings on them aren't in any of its files that can be read,
    /// so this is a likeness.
    /// </summary>
    /// <returns>BGRA pixels, twice as wide as high</returns>
    public static byte[] Picture(uint? part, string? text, int width, PlatePicture? own = null) => Picture(part, text, width, own, false);

    private static byte[] Picture(uint? part, string? text, int width, PlatePicture? own, bool png)
    {
        var over = own != null && File.Exists(LaidOf(own)) ? LaidOf(own) : null;
        var design = DesignOf(part) ?? new PlateDesign(0, 0, "", "", "", "E4E6E8", "202428", null, "202428", null);
        var key = $"{design.Part:X8} {text} {width} {png} {over}";
        lock (Drawn) if (Drawn.TryGetValue(key, out var known)) return known;
        var drawn = Draw(design, text ?? "", width, width / 2, over, png);
        lock (Drawn)
        {
            if (Drawn.Count > 600) Drawn.Clear();
            return Drawn[key] = drawn;
        }
    }

    private static SDX.Mathematics.Interop.RawColor4 Colour(string hex) => new(Convert.ToByte(hex[..2], 16) / 255f, Convert.ToByte(hex.Substring(2, 2), 16) / 255f, Convert.ToByte(hex.Substring(4, 2), 16) / 255f, 1);

    private static byte[] Draw(PlateDesign design, string text, int w, int h, string? over, bool png)
    {
        using var wic = new WIC.ImagingFactory();
        using var d2d = new D2D.Factory();
        using var dw = new DW.Factory();
        using var bitmap = new WIC.Bitmap(wic, w, h, WIC.PixelFormat.Format32bppPBGRA, WIC.BitmapCreateCacheOption.CacheOnLoad);
        using (var target = new D2D.WicRenderTarget(d2d, bitmap, new D2D.RenderTargetProperties()))
        {
            target.BeginDraw();
            target.TextAntialiasMode = D2D.TextAntialiasMode.Grayscale;
            target.Clear(Colour(design.Paper));
            float k = h / 256f;
            using var ink = new D2D.SolidColorBrush(target, Colour(design.Ink));
            using var small = new D2D.SolidColorBrush(target, Colour(design.LineInk));
            if (over != null)
            {
                using var decoder = new WIC.BitmapDecoder(wic, over, WIC.DecodeOptions.CacheOnLoad);
                using var page = decoder.GetFrame(0);
                using var converted = new WIC.FormatConverter(wic);
                converted.Initialize(page, WIC.PixelFormat.Format32bppPBGRA);
                using var picture = D2D.Bitmap.FromWicBitmap(target, converted);
                target.DrawBitmap(picture, new SDX.Mathematics.Interop.RawRectangleF(0, 0, w, h), 1, D2D.BitmapInterpolationMode.Linear);
                design = design with { Band = null, Mark = null, Line = "" };
            }
            var line = design.Line;
            // one that is all words has them where the text is, which the game puts under them
            bool words = design.Ink == design.Paper;
            var strip = new SDX.Mathematics.Interop.RawRectangleF(0, words ? 0 : h - 56 * k, w, h);
            if (design.Band != null)
            {
                using var band = new D2D.SolidColorBrush(target, Colour(design.Band));
                target.FillRectangle(strip, band);
            }
            if (design.Mark != null)
            {
                using var mark = new D2D.SolidColorBrush(target, Colour(design.Mark));
                target.FillEllipse(new D2D.Ellipse(new(w / 2f, 122 * k), 40 * k, 40 * k), mark);
            }
            if (line.Length > 0)
            {
                using var format = new DW.TextFormat(dw, "Bahnschrift", DW.FontWeight.SemiBold, DW.FontStyle.Normal, words ? 480f / Math.Max(line.Length, 6) * 1.6f * k : Math.Clamp(34 * 20f / Math.Max(line.Length, 1), 15, 34) * k)
                {
                    TextAlignment = DW.TextAlignment.Center, ParagraphAlignment = DW.ParagraphAlignment.Center, WordWrapping = DW.WordWrapping.NoWrap
                };
                target.DrawText(line, format, strip, small);
            }
            // a place each, as in the game
            using var letters = new DW.TextFormat(dw, "Bahnschrift", DW.FontWeight.Normal, DW.FontStyle.Normal, 138 * k)
            {
                TextAlignment = DW.TextAlignment.Center, ParagraphAlignment = DW.ParagraphAlignment.Center, WordWrapping = DW.WordWrapping.NoWrap
            };
            float left = 0.073f * w, step = (0.927f - 0.073f) * w / Length, middle = (0.288f + 0.696f) / 2 * h;
            for (int i = 0; i < Math.Min(text.Length, Length); i++)
            {
                if (text[i] == ' ') continue;
                target.Transform = new SDX.Mathematics.Interop.RawMatrix3x2(0.72f, 0, 0, 1, left + step * (i + 0.5f), middle);
                target.DrawText(text[i].ToString(), letters, new(-step, -90 * k, step, 90 * k), ink);
            }
            target.Transform = new SDX.Mathematics.Interop.RawMatrix3x2(1, 0, 0, 1, 0, 0);
            target.DrawRoundedRectangle(new D2D.RoundedRectangle { Rect = new(3 * k, 3 * k, w - 3 * k, h - 3 * k), RadiusX = 14 * k, RadiusY = 14 * k }, ink, 2 * k);
            target.EndDraw();
        }
        if (!png)
        {
            var px = new byte[4 * w * h];
            bitmap.CopyPixels(px, 4 * w);
            return px;
        }
        using var mem = new MemoryStream();
        using (var stream = new WIC.WICStream(wic, mem))
        using (var encoder = new WIC.PngBitmapEncoder(wic, stream))
        using (var frame = new WIC.BitmapFrameEncode(encoder))
        {
            frame.Initialize();
            frame.SetSize(w, h);
            var format = WIC.PixelFormat.Format32bppBGRA;
            frame.SetPixelFormat(ref format);
            frame.WriteSource(bitmap);
            frame.Commit();
            encoder.Commit();
        }
        return mem.ToArray();
    }

    /// <summary>A plate as a model, its middle at the origin, looking along -z with +y up: the file it is in.</summary>
    public static string Model(uint? part, string? text, PlatePicture? own)
    {
        var png = Picture(part, text, 512, own, true);
        var file = Path.Combine(Dir, CarWheels.KeyOf($"{part:X8} {text} {Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(png))}") + ".glb");
        if (File.Exists(file)) return file;
        // seen from the front (-z) its left is at +x
        float x = Width / 2, y = Height / 2, z = -0.004f;
        var points = new[] { x, y, z, -x, y, z, -x, -y, z, x, -y, z };
        var normals = Enumerable.Repeat(new[] { 0f, 0f, -1f }, 4).SelectMany(n => n).ToArray();
        var uv = new[] { 0f, 0, 1, 0, 1, 1, 0, 1 };
        var data = new MemoryStream();
        using (var w = new BinaryWriter(data, Encoding.UTF8, true))
        {
            foreach (var v in points.Concat(normals).Concat(uv)) w.Write(v);
            foreach (var i in new ushort[] { 0, 2, 1, 0, 3, 2 }) w.Write(i);
            w.Write(png);
            while (data.Length % 4 != 0) w.Write((byte)0);
        }
        object View(int at, int length) => new { buffer = 0, byteOffset = at, byteLength = length };
        object Accessor(int view, int type, int count, string kind, float[]? min = null, float[]? max = null) => min == null
            ? new { bufferView = view, componentType = type, count, type = kind } : new { bufferView = view, componentType = type, count, type = kind, min, max };
        var json = JsonSerializer.SerializeToUtf8Bytes(new
        {
            asset = new { version = "2.0" }, scene = 0, scenes = new[] { new { nodes = new[] { 0 } } }, nodes = new[] { new { name = "plate", mesh = 0 } },
            meshes = new[] { new { name = "plate", primitives = new[] { new { attributes = new { POSITION = 0, NORMAL = 1, TEXCOORD_0 = 2 }, indices = 3, material = 0 } } } },
            materials = new[] { new { name = "plate", doubleSided = true, pbrMetallicRoughness = new { baseColorTexture = new { index = 0 }, metallicFactor = 0, roughnessFactor = 0.6 } } },
            textures = new[] { new { source = 0 } }, images = new[] { new { bufferView = 4, mimeType = "image/png" } },
            accessors = new[] { Accessor(0, 5126, 4, "VEC3", new[] { -x, -y, z }, new[] { x, y, z }), Accessor(1, 5126, 4, "VEC3"), Accessor(2, 5126, 4, "VEC2"), Accessor(3, 5123, 6, "SCALAR") },
            bufferViews = new[] { View(0, 48), View(48, 48), View(96, 32), View(128, 12), View(140, png.Length) },
            buffers = new[] { new { byteLength = data.Length } }
        });
        int room = (json.Length + 3) & ~3;
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        var temp = file + ".part";
        using (var w = new BinaryWriter(File.Create(temp)))
        {
            w.Write(0x46546C67u);
            w.Write(2u);
            w.Write((uint)(12 + 8 + room + 8 + data.Length));
            w.Write((uint)room);
            w.Write(0x4E4F534Au);
            w.Write(json);
            for (int i = json.Length; i < room; i++) w.Write((byte)0x20);
            w.Write((uint)data.Length);
            w.Write(0x004E4942u);
            w.Write(data.ToArray());
        }
        File.Move(temp, file, true);
        return file;
    }
}
