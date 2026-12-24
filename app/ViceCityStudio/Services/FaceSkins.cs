using System.Text.Json;
using System.Text.Json.Serialization;

namespace GTA6TechStudio.Services;

/// <summary>A picture of a loose texture store (`data/ttdb/**/*.ttpf`), by its name: 16 hex digits.</summary>
public sealed record StorePicture(string Name, string Store, int Width, int Height, string Format);

/// <summary>
/// One head of a character and the face picture the game paints it with (backend face-skins, skin.rs). Only a
/// <see cref="Linked"/> head's picture is known to be the one the game uses; <see cref="SharedBy"/> lists every head
/// that wears that same picture, so a change shows on all of them.
/// </summary>
public sealed record FaceHead(string Part, bool Default, bool Linked, StorePicture? Albedo, StorePicture? Normal, List<string> SharedBy, string? Note)
{
    public string Title => Default ? $"{Part} (worn)" : Part;
}

/// <summary>
/// A picture put on a face: its centre (0 to 1 across and down the face picture), its width (a share of the face
/// picture's width), how far it is turned (degrees, clockwise) and how strongly it shows (0 to 1).
/// </summary>
public sealed class FaceMark
{
    public string File { get; set; } = "";
    public double X { get; set; } = 0.5;
    public double Y { get; set; } = 0.5;
    public double Size { get; set; } = 0.12;
    public double Turn { get; set; }
    public double Opacity { get; set; } = 0.9;
    [JsonIgnore] public string Title => Path.GetFileNameWithoutExtension(File);
}

/// <summary>A face picture changed: a picture of the user's in its place (<see cref="Base"/>), or the game's, with marks on it.</summary>
public sealed class FaceEdit
{
    public string Character { get; set; } = "";
    public string Part { get; set; } = "";
    public string Store { get; set; } = "";
    public string Name { get; set; } = "";
    public int Width { get; set; }
    public int Height { get; set; }
    public string? Base { get; set; }
    public List<FaceMark> Marks { get; set; } = new();
    [JsonIgnore] public bool Empty => Base == null && Marks.Count == 0;
    /// <summary>Where the picture goes in the mod, as the Texture Editor puts a store's pictures.</summary>
    public string Target(string modFolder) => Path.Combine(modFolder, Store.Replace('/', Path.DirectorySeparatorChar), Name + ".png");
}

/// <summary>
/// The skins of a mod (item 18): face pictures with tattoos or other pictures on them, or replaced whole. Kept in the
/// mod's project folder `skins` (skins.json and the pictures used); saving writes each face as the store picture the
/// game reads (<see cref="FaceEdit.Target"/>), which `vicerpf mod pack` puts into the texture store.
/// </summary>
public sealed class FaceSkins
{
    public const string Folder = "skins";
    private const string FileName = "skins.json";
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true, PropertyNameCaseInsensitive = true, PropertyNamingPolicy = JsonNamingPolicy.CamelCase };

    public List<FaceEdit> Edits { get; private set; } = new();
    public bool Unsaved { get; set; }
    private readonly HashSet<string> _dropped = new(StringComparer.OrdinalIgnoreCase);

    public static async Task<List<FaceHead>> HeadsAsync(string character)
    {
        var args = new List<string> { "face-skins", "--game", App.Settings.GameFolder, "--work", App.Settings.WorkFolder, character };
        var node = ToolRunner.ParseJson(await ToolRunner.RunAsync("gta6ts-core.exe", args), $"Reading the faces of {character}");
        return node["heads"].Deserialize<List<FaceHead>>(new JsonSerializerOptions { PropertyNameCaseInsensitive = true }) ?? new();
    }

    public void Load(string modFolder)
    {
        Edits = new();
        _dropped.Clear();
        Unsaved = false;
        var file = Path.Combine(modFolder, Folder, FileName);
        if (!File.Exists(file)) return;
        try { Edits = JsonSerializer.Deserialize<List<FaceEdit>>(File.ReadAllText(file), Json) ?? new(); }
        catch (JsonException ex) { App.Log($"skins: {file}: {ex.Message}"); }
        // the pictures are kept beside it, by name
        foreach (var e in Edits)
        {
            if (e.Base != null) e.Base = Path.Combine(modFolder, Folder, e.Base);
            foreach (var m in e.Marks) m.File = Path.Combine(modFolder, Folder, m.File);
        }
    }

    public FaceEdit? Of(StorePicture picture) =>
        Edits.FirstOrDefault(e => e.Name.Equals(picture.Name, StringComparison.OrdinalIgnoreCase) && e.Store.Equals(picture.Store, StringComparison.OrdinalIgnoreCase));

    /// <summary>The edit of a head's face, made when there is none.</summary>
    public FaceEdit Edit(string character, FaceHead head)
    {
        var picture = head.Albedo ?? throw new ToolException("This head has no face picture.");
        if (Of(picture) is { } have) return have;
        var e = new FaceEdit { Character = character, Part = head.Part, Store = picture.Store, Name = picture.Name, Width = picture.Width, Height = picture.Height };
        Edits.Add(e);
        return e;
    }

    /// <summary>Puts the face back as the game has it.</summary>
    public void Drop(FaceEdit e)
    {
        Edits.Remove(e);
        _dropped.Add($"{e.Store}/{e.Name}");
        Unsaved = true;
    }

    /// <summary>The game's face picture, as a PNG of the work folder.</summary>
    public static async Task<string> StockAsync(FaceEdit e) =>
        await GameFiles.StoreTextureAsync(e.Store, e.Name) ?? throw new ToolException($"{e.Name} can't be read from {e.Store}.");

    /// <summary>A picture of the user's, copied into the work folder so that it stays as it was picked.</summary>
    public static string Keep(string file)
    {
        var folder = Path.Combine(App.Settings.WorkFolder, "files", Folder);
        Directory.CreateDirectory(folder);
        var to = Path.Combine(folder, $"{Path.GetFileNameWithoutExtension(file)}-{Guid.NewGuid():N}{Path.GetExtension(file)}");
        File.Copy(file, to);
        return to;
    }

    /// <summary>The face as it will be: the base picture at the face picture's size, the marks over it in order.</summary>
    public static async Task<byte[]> ComposeAsync(FaceEdit e)
    {
        string basePng = e.Base == null ? await StockAsync(e) : await FittedAsync(e.Base, e.Width, e.Height);
        var (w, h, px) = await Pictures.PixelsAsync(await File.ReadAllBytesAsync(basePng));
        if (w != e.Width || h != e.Height) throw new ToolException($"The face picture is {w}×{h}, not {e.Width}×{e.Height}.");
        var stock = e.Base == null ? null : (await Pictures.PixelsAsync(await File.ReadAllBytesAsync(await StockAsync(e)))).Px;
        if (stock != null)
            // the game's alpha stays: it may mean something other than see-through
            for (int i = 3; i < px.Length; i += 4) px[i] = stock[i];
        foreach (var mark in e.Marks)
        {
            var (mw, mh, mpx) = await Pictures.PixelsAsync(await File.ReadAllBytesAsync(mark.File));
            Stamp(px, w, h, mark, mw, mh, mpx);
        }
        return await Pictures.PngAsync(w, h, px);
    }

    private static async Task<string> FittedAsync(string file, int width, int height)
    {
        var to = Path.Combine(App.Settings.WorkFolder, "files", Folder, $"fit-{Path.GetFileNameWithoutExtension(file)}-{width}x{height}.png");
        if (!File.Exists(to) || File.GetLastWriteTimeUtc(to) < File.GetLastWriteTimeUtc(file)) await Pictures.FitAsync(file, to, (uint)width, (uint)height);
        return to;
    }

    /// <summary>Blends a mark into BGRA pixels with straight alpha (the colours only: the face's alpha stays).</summary>
    internal static void Stamp(byte[] px, int w, int h, FaceMark mark, int mw, int mh, byte[] mpx)
    {
        if (mw == 0 || mh == 0) return;
        double outW = Math.Max(1, mark.Size * w), outH = outW * mh / mw;
        double cx = mark.X * w, cy = mark.Y * h, turn = mark.Turn * Math.PI / 180, cos = Math.Cos(turn), sin = Math.Sin(turn);
        double hx = (Math.Abs(outW * cos) + Math.Abs(outH * sin)) / 2, hy = (Math.Abs(outW * sin) + Math.Abs(outH * cos)) / 2;
        int x0 = Math.Max(0, (int)Math.Floor(cx - hx)), x1 = Math.Min(w - 1, (int)Math.Ceiling(cx + hx));
        int y0 = Math.Max(0, (int)Math.Floor(cy - hy)), y1 = Math.Min(h - 1, (int)Math.Ceiling(cy + hy));
        double strength = Math.Clamp(mark.Opacity, 0, 1);
        for (int y = y0; y <= y1; y++)
            for (int x = x0; x <= x1; x++)
            {
                double dx = x + 0.5 - cx, dy = y + 0.5 - cy;
                // back into the mark's own frame
                double u = (dx * cos + dy * sin) / outW + 0.5, v = (-dx * sin + dy * cos) / outH + 0.5;
                if (u < 0 || u >= 1 || v < 0 || v >= 1) continue;
                Sample(mpx, mw, mh, u * mw - 0.5, v * mh - 0.5, out var b, out var g, out var r, out var a);
                double k = a / 255 * strength;
                if (k <= 0) continue;
                int at = (y * w + x) * 4;
                px[at] = (byte)Math.Round(px[at] * (1 - k) + b * k);
                px[at + 1] = (byte)Math.Round(px[at + 1] * (1 - k) + g * k);
                px[at + 2] = (byte)Math.Round(px[at + 2] * (1 - k) + r * k);
            }
    }

    /// <summary>Bilinear sample of BGRA pixels (straight alpha, colours weighted by alpha so clear edges don't darken).</summary>
    private static void Sample(byte[] px, int w, int h, double x, double y, out double b, out double g, out double r, out double a)
    {
        int ix = (int)Math.Floor(x), iy = (int)Math.Floor(y);
        double fx = x - ix, fy = y - iy;
        b = g = r = a = 0;
        for (int j = 0; j < 2; j++)
            for (int i = 0; i < 2; i++)
            {
                int sx = Math.Clamp(ix + i, 0, w - 1), sy = Math.Clamp(iy + j, 0, h - 1);
                double wgt = (i == 0 ? 1 - fx : fx) * (j == 0 ? 1 - fy : fy);
                int at = (sy * w + sx) * 4;
                double pa = px[at + 3] * wgt;
                b += px[at] * pa; g += px[at + 1] * pa; r += px[at + 2] * pa; a += pa;
            }
        if (a > 0) { b /= a; g /= a; r /= a; }
    }

    /// <summary>Deletes a picture of the mod and the folders it leaves empty (a store folder with nothing in it).</summary>
    private static void Delete(string file, string modFolder)
    {
        if (!File.Exists(file)) return;
        File.Delete(file);
        var root = Path.GetFullPath(modFolder).TrimEnd(Path.DirectorySeparatorChar);
        for (var dir = Path.GetDirectoryName(Path.GetFullPath(file));
             dir != null && dir.Length > root.Length && dir.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) && !Directory.EnumerateFileSystemEntries(dir).Any();
             dir = Path.GetDirectoryName(dir))
            Directory.Delete(dir);
    }

    /// <summary>Writes each face into the mod and the project beside it; faces put back lose their picture.</summary>
    public async Task SaveAsync(string modFolder)
    {
        // what is changed while this is written stays unsaved
        Unsaved = false;
        try { await WriteAsync(modFolder); }
        catch { Unsaved = true; throw; }
    }

    private async Task WriteAsync(string modFolder)
    {
        var folder = Path.Combine(modFolder, Folder);
        foreach (var key in _dropped)
        {
            var slash = key.LastIndexOf('/');
            var e = new FaceEdit { Store = key[..slash], Name = key[(slash + 1)..] };
            if (Of(new StorePicture(e.Name, e.Store, 0, 0, "")) == null) Delete(e.Target(modFolder), modFolder);
        }
        _dropped.Clear();
        Edits.RemoveAll(e => e.Empty && Remove(e));
        bool Remove(FaceEdit e) { Delete(e.Target(modFolder), modFolder); return true; }
        if (Edits.Count == 0)
        {
            if (Directory.Exists(folder)) Directory.Delete(folder, true);
            return;
        }
        Directory.CreateDirectory(folder);
        // the pictures used go into the project, by name
        string Own(string file)
        {
            if (Path.GetDirectoryName(Path.GetFullPath(file))!.Equals(Path.GetFullPath(folder), StringComparison.OrdinalIgnoreCase)) return file;
            var to = Path.Combine(folder, Path.GetFileName(file));
            File.Copy(file, to, true);
            return to;
        }
        // a face that is begun meanwhile waits for the next time
        var edits = Edits.ToList();
        foreach (var e in edits)
        {
            if (e.Base != null) e.Base = Own(e.Base);
            foreach (var m in e.Marks) m.File = Own(m.File);
            var target = e.Target(modFolder);
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            await File.WriteAllBytesAsync(target, await ComposeAsync(e));
        }
        var saved = edits.Select(e => new FaceEdit
        {
            Character = e.Character, Part = e.Part, Store = e.Store, Name = e.Name, Width = e.Width, Height = e.Height,
            Base = e.Base == null ? null : Path.GetFileName(e.Base),
            Marks = e.Marks.Select(m => new FaceMark { File = Path.GetFileName(m.File), X = m.X, Y = m.Y, Size = m.Size, Turn = m.Turn, Opacity = m.Opacity }).ToList(),
        }).ToList();
        await ProjectFile.WriteAsync(Path.Combine(folder, FileName), JsonSerializer.Serialize(saved, Json));
        // pictures no face uses any more
        var used = Edits.SelectMany(e => e.Marks.Select(m => m.File).Append(e.Base)).OfType<string>().Select(Path.GetFileName).ToHashSet(StringComparer.OrdinalIgnoreCase);
        foreach (var f in Directory.EnumerateFiles(folder))
            if (!Path.GetFileName(f).Equals(FileName, StringComparison.OrdinalIgnoreCase) && !used.Contains(Path.GetFileName(f))) File.Delete(f);
    }
}
