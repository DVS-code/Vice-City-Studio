using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;

namespace GTA6TechStudio.Services;

/// <summary>Pictures for the game's textures: a texture keeps its size, so a new picture is scaled to it.</summary>
public static class Pictures
{
    public static readonly string[] Types = { ".png", ".jpg", ".jpeg", ".bmp", ".webp", ".tif", ".tiff", ".gif" };

    public static async Task<(uint Width, uint Height)> SizeAsync(string file)
    {
        using var s = File.OpenRead(file).AsRandomAccessStream();
        var d = await BitmapDecoder.CreateAsync(s);
        return (d.PixelWidth, d.PixelHeight);
    }

    /// <summary>Writes any picture as a PNG of the given size.</summary>
    public static async Task FitAsync(string from, string to, uint width, uint height)
    {
        using var s = File.OpenRead(from).AsRandomAccessStream();
        var d = await BitmapDecoder.CreateAsync(s);
        var t = new BitmapTransform { ScaledWidth = width, ScaledHeight = height, InterpolationMode = BitmapInterpolationMode.Fant };
        var px = await d.GetPixelDataAsync(BitmapPixelFormat.Rgba8, BitmapAlphaMode.Straight, t, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.ColorManageToSRgb);
        using var mem = new InMemoryRandomAccessStream();
        var e = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, mem);
        e.SetPixelData(BitmapPixelFormat.Rgba8, BitmapAlphaMode.Straight, width, height, 96, 96, px.DetachPixelData());
        await e.FlushAsync();
        Directory.CreateDirectory(Path.GetDirectoryName(to)!);
        using var o = File.Create(to);
        mem.Seek(0);
        await mem.AsStreamForRead().CopyToAsync(o);
    }

    /// <summary>
    /// A solid material's texture without its alpha channel, which holds something else there (paint masks, gloss) and would
    /// make the viewport draw the surface see-through. One with fully clear spots stays as it is: it cuts out a grille or a badge.
    /// </summary>
    public static byte[] Solid(byte[] png)
    {
        // the colour type in a PNG's header: 4 and 6 have alpha
        if (png.Length < 33 || png[0] != 0x89 || png[25] is not (4 or 6)) return png;
        return Task.Run(async () =>
        {
            using var s = new MemoryStream(png).AsRandomAccessStream();
            var d = await BitmapDecoder.CreateAsync(s);
            var data = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            var px = data.DetachPixelData();
            byte least = 255;
            for (int i = 3; i < px.Length; i += 4) least = Math.Min(least, px[i]);
            if (least is 0 or 255) return png;
            for (int i = 3; i < px.Length; i += 4) px[i] = 255;
            using var mem = new InMemoryRandomAccessStream();
            var e = await BitmapEncoder.CreateAsync(BitmapEncoder.BmpEncoderId, mem);
            e.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, d.PixelWidth, d.PixelHeight, 96, 96, px);
            await e.FlushAsync();
            var o = new byte[mem.Size];
            mem.Seek(0);
            await mem.AsStreamForRead().ReadExactlyAsync(o);
            return o;
        }).GetAwaiter().GetResult();
    }

    /// <summary>A picture file's pixels: BGRA, straight alpha.</summary>
    public static async Task<(int Width, int Height, byte[] Px)> PixelsAsync(byte[] file)
    {
        using var s = new MemoryStream(file).AsRandomAccessStream();
        var d = await BitmapDecoder.CreateAsync(s);
        var data = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        return ((int)d.PixelWidth, (int)d.PixelHeight, data.DetachPixelData());
    }

    /// <summary>BGRA pixels with straight alpha as a PNG.</summary>
    public static async Task<byte[]> PngAsync(int width, int height, byte[] px)
    {
        using var mem = new InMemoryRandomAccessStream();
        var e = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, mem);
        e.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, (uint)width, (uint)height, 96, 96, px);
        await e.FlushAsync();
        var o = new byte[mem.Size];
        mem.Seek(0);
        await mem.AsStreamForRead().ReadExactlyAsync(o);
        return o;
    }

    /// <summary>Lets the user pick a picture; null when they don't.</summary>
    public static async Task<string?> PickAsync()
    {
        var picker = new Windows.Storage.Pickers.FileOpenPicker { ViewMode = Windows.Storage.Pickers.PickerViewMode.Thumbnail };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.MainWindowHandle);
        foreach (var t in Types) picker.FileTypeFilter.Add(t);
        return (await picker.PickSingleFileAsync())?.Path;
    }
}
