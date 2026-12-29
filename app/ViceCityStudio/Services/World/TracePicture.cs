using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Graphics.Imaging;

namespace GTA6TechStudio.Services.World;

/// <summary>Writes a picture of the ray tracer as a .png.</summary>
public static class TracePicture
{
    public static async Task SaveAsync(string path, byte[] picture, int width, int height)
    {
        using var memory = new Windows.Storage.Streams.InMemoryRandomAccessStream();
        var png = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, memory);
        png.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, (uint)width, (uint)height, 96, 96, picture);
        await png.FlushAsync();
        var bytes = new byte[memory.Size];
        await memory.ReadAsync(bytes.AsBuffer(), (uint)memory.Size, Windows.Storage.Streams.InputStreamOptions.None);
        await File.WriteAllBytesAsync(path, bytes);
    }
}
