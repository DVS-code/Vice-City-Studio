using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace GTA6TechStudio.Services.Neon;

/// <summary>A picture or a sound the user adds to a message.</summary>
/// <param name="Data">the file as it was</param>
/// <param name="Jpeg">what Claude gets; empty for a sound</param>
/// <param name="Sound">the sound's file</param>
public sealed record NeonPicture(string Name, byte[] Data, byte[] Jpeg, string? Sound = null);

/// <summary>Pictures for Claude: any kind Windows can read, made small enough to send.</summary>
public static class NeonPictures
{
    public const int Most = 10;
    private const long MostBytes = 40_000_000;
    public static readonly string[] Kinds = { ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff" };

    public static bool IsOne(string path) => Kinds.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase);

    private const long MostSound = 500_000_000;

    public static NeonPicture FromSound(string path)
    {
        var size = new FileInfo(path).Length;
        if (size > MostSound) throw new NeonToolException($"{Path.GetFileName(path)} is too large ({NeonFiles.Size(size)}).");
        return new(Path.GetFileName(path), Array.Empty<byte>(), Array.Empty<byte>(), path);
    }

    public static async Task<NeonPicture> FromFileAsync(string path)
    {
        var size = new FileInfo(path).Length;
        if (size > MostBytes) throw new NeonToolException($"{Path.GetFileName(path)} is too large ({NeonFiles.Size(size)}).");
        var data = await File.ReadAllBytesAsync(path);
        return new(Path.GetFileName(path), data, await JpegAsync(data, Path.GetFileName(path)));
    }

    /// <summary>A picture from the clipboard, such as a screenshot: kept as a .png.</summary>
    public static async Task<NeonPicture> FromStreamAsync(IRandomAccessStream stream)
    {
        var name = $"Pasted {DateTime.Now:yyyy-MM-dd HH-mm-ss}.png";
        var (pixels, wide, high) = await PixelsAsync(stream, 8192, name);
        var png = await EncodeAsync(BitmapEncoder.PngEncoderId, BitmapAlphaMode.Premultiplied, pixels, wide, high);
        return new(name, png, await JpegAsync(png, name));
    }

    /// <summary>At most 1568 pixels a side. What is see-through lies on grey, so black and white drawings both show.</summary>
    public static async Task<byte[]> JpegAsync(byte[] data, string name)
    {
        using var from = new InMemoryRandomAccessStream();
        await from.WriteAsync(data.AsBuffer());
        from.Seek(0);
        var (pixels, wide, high) = await PixelsAsync(from, 1568, name);
        for (int i = 0; i < pixels.Length; i += 4)
        {
            int grey = (255 - pixels[i + 3]) / 2;
            if (grey == 0) continue;
            for (int c = 0; c < 3; c++) pixels[i + c] = (byte)Math.Min(255, pixels[i + c] + grey);
        }
        return await EncodeAsync(BitmapEncoder.JpegEncoderId, BitmapAlphaMode.Ignore, pixels, wide, high);
    }

    private static async Task<(byte[] Pixels, uint Wide, uint High)> PixelsAsync(IRandomAccessStream stream, int most, string name)
    {
        try
        {
            var d = await BitmapDecoder.CreateAsync(stream);
            if ((long)d.PixelWidth * d.PixelHeight > 300_000_000) throw new NeonToolException($"{name} is too large ({d.PixelWidth} x {d.PixelHeight}).");
            double smaller = Math.Min(1, (double)most / Math.Max(d.PixelWidth, d.PixelHeight));
            // the scaling is done before the picture is turned upright
            var t = new BitmapTransform { ScaledWidth = (uint)Math.Max(1, Math.Round(d.PixelWidth * smaller)), ScaledHeight = (uint)Math.Max(1, Math.Round(d.PixelHeight * smaller)), InterpolationMode = BitmapInterpolationMode.Fant };
            var got = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, t, ExifOrientationMode.RespectExifOrientation, ColorManagementMode.ColorManageToSRgb);
            bool turned = d.OrientedPixelWidth != d.PixelWidth;
            return (got.DetachPixelData(), turned ? t.ScaledHeight : t.ScaledWidth, turned ? t.ScaledWidth : t.ScaledHeight);
        }
        catch (Exception ex) when (ex is not NeonToolException)
        {
            App.Log($"neon: picture: {ex.Message}");
            throw new NeonToolException($"{name} can't be read as a picture.");
        }
    }

    private static async Task<byte[]> EncodeAsync(Guid kind, BitmapAlphaMode alpha, byte[] pixels, uint wide, uint high)
    {
        using var memory = new InMemoryRandomAccessStream();
        var e = await BitmapEncoder.CreateAsync(kind, memory);
        e.SetPixelData(BitmapPixelFormat.Bgra8, alpha, wide, high, 96, 96, pixels);
        await e.FlushAsync();
        var bytes = new byte[memory.Size];
        memory.Seek(0);
        await memory.AsStreamForRead().ReadExactlyAsync(bytes);
        return bytes;
    }

    private static async Task<string> KeepSoundAsync(string from)
    {
        if (NeonFiles.InSounds(from)) return from;
        Directory.CreateDirectory(NeonFiles.Sounds);
        for (int i = 1; ; i++)
        {
            var to = Path.Combine(NeonFiles.Sounds, $"{Path.GetFileNameWithoutExtension(from)}{(i == 1 ? "" : $" ({i})")}{Path.GetExtension(from)}");
            if (!File.Exists(to)) { await Task.Run(() => File.Copy(from, to)); return to; }
            if (new FileInfo(to).Length == new FileInfo(from).Length && await Task.Run(() => Same(from, to))) return to;
        }
    }

    private static bool Same(string a, string b)
    {
        using var x = File.OpenRead(a);
        using var y = File.OpenRead(b);
        return System.Security.Cryptography.SHA256.HashData(x).AsSpan().SequenceEqual(System.Security.Cryptography.SHA256.HashData(y));
    }

    /// <summary>Saves it where Neon may read it, so that it can go on a car too.</summary>
    public static async Task<string> KeepAsync(NeonPicture p)
    {
        if (p.Sound != null) return await KeepSoundAsync(p.Sound);
        Directory.CreateDirectory(NeonFiles.Pictures);
        var stem = Path.GetFileNameWithoutExtension(p.Name);
        for (int i = 1; ; i++)
        {
            var to = Path.Combine(NeonFiles.Pictures, (i == 1 ? stem : $"{stem} ({i})") + Path.GetExtension(p.Name));
            if (!File.Exists(to)) { await File.WriteAllBytesAsync(to, p.Data); return to; }
            if (new FileInfo(to).Length == p.Data.Length && (await File.ReadAllBytesAsync(to)).AsSpan().SequenceEqual(p.Data)) return to;
        }
    }
}
