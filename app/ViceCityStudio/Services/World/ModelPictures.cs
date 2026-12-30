using System.Text.Json;
using SharpDX.Direct3D11;
using Windows.Graphics.Imaging;

namespace GTA6TechStudio.Services.World;

/// <summary>
/// Small pictures of the map's models by name, for a list to choose from: drawn by the map's renderer when they are asked
/// for, and kept in the work folder. Two at a time, in the order they are asked for; one that isn't wanted any more
/// before its turn comes isn't made. For the page's thread.
/// </summary>
public sealed class ModelPictures : IDisposable
{
    private const int AtOnce = 2;

    private sealed record Wish(string Name, CancellationToken Until, TaskCompletionSource<string?> Done);

    private readonly WorldClient _client;
    private readonly WorldRenderer _renderer;
    private readonly string _folder;
    private readonly LinkedList<Wish> _wishes = new();
    private int _making;
    private bool _gone;

    /// <summary>How many were drawn, and not found in the work folder.</summary>
    public int Made { get; private set; }

    public ModelPictures(WorldClient client, WorldRenderer renderer)
    {
        (_client, _renderer) = (client, renderer);
        // another version of the game has other models; the number at the end goes up when they are drawn another way
        var levels = new FileInfo(Path.Combine(App.Settings.GameFolder, "levels.rpf"));
        var all = Path.Combine(App.Settings.WorkFolder, "model-pictures");
        _folder = Path.Combine(all, $"{levels.Length}_{new DateTimeOffset(levels.LastWriteTimeUtc).ToUnixTimeSeconds()}_2");
        if (Directory.Exists(_folder)) return;
        Directory.CreateDirectory(_folder);
        foreach (var old in Directory.EnumerateDirectories(all).Where(d => d != _folder).ToList())
            try { Directory.Delete(old, true); }
            catch (IOException ex) { App.Log($"map pictures: {ex.Message}"); }
    }

    /// <summary>
    /// The file of a model's picture; null when there is nothing to draw. Cancelled when <paramref name="until"/> is before
    /// its turn.
    /// </summary>
    public Task<string?> FileAsync(string name, CancellationToken until)
    {
        var file = FileOf(name);
        if (File.Exists(file)) return Task.FromResult(new FileInfo(file).Length > 0 ? file : null);
        var wish = new Wish(name, until, new(TaskCreationOptions.RunContinuationsAsynchronously));
        _wishes.AddLast(wish);
        Next();
        return wish.Done.Task;
    }

    private string FileOf(string name) => Path.Combine(_folder, $"{Vehicles.Joaat(name):x8}.png");

    private void Next()
    {
        while (_making < AtOnce && _wishes.First is { } first)
        {
            _wishes.RemoveFirst();
            if (_gone || first.Value.Until.IsCancellationRequested) first.Value.Done.TrySetCanceled();
            else _ = GrantAsync(first.Value);
        }
    }

    private async Task GrantAsync(Wish wish)
    {
        _making++;
        try
        {
            var file = FileOf(wish.Name);
            var pixels = await DrawAsync(wish.Name);
            await Task.Run(() => WriteAsync(file, pixels));
            Made++;
            wish.Done.TrySetResult(pixels == null ? null : file);
        }
        catch (Exception ex) when (ex is ToolException or IOException or SharpDX.SharpDXException or OperationCanceledException)
        {
            if (!_gone) App.Log($"map picture of {wish.Name}: {ex.Message}");
            wish.Done.TrySetCanceled();
        }
        finally
        {
            _making--;
            Next();
        }
    }

    private async Task<byte[]?> DrawAsync(string name)
    {
        var told = JsonSerializer.Deserialize<JsonElement>(await _client.AskAsync("model-key", new { name }));
        ulong key = told.GetProperty("key").GetUInt64();
        var answer = await _client.AskAsync("models", new { keys = new[] { key }, far = new[] { false } });
        var textures = new Dictionary<(ulong, bool), WorldTexture>();
        WorldTexture TextureOf(ulong k, bool colour) => textures.TryGetValue((k, colour), out var t) ? t : textures[(k, colour)] = new WorldTexture { Key = k, Colour = colour };
        if (_gone) throw new OperationCanceledException();
        var model = (await Task.Run(() => WorldModel.ReadAll(_renderer.Device, answer, new[] { key }, TextureOf)))[0];
        try
        {
            if (model.IsNothing) return null;
            var list = textures.Values.ToList();
            if (list.Count > 0)
            {
                var pictures = await _client.AskAsync("textures", new { keys = list.Select(t => t.Key.ToString("x16")).ToArray(), sides = list.Select(_ => 256).ToArray() });
                if (_gone) throw new OperationCanceledException();
                await Task.Run(() =>
                {
                    int at = 0;
                    foreach (var t in list)
                    {
                        int size = at + 4 <= pictures.Length ? BitConverter.ToInt32(pictures, at) : 0;
                        if (size > 0) t.View = _renderer.Texture(pictures.AsSpan(at + 4, size), t.Colour);
                        at = (at + 4 + size + 3) & ~3;
                    }
                });
            }
            if (_gone) throw new OperationCanceledException();
            using var copy = _renderer.Picture(model);
            while (true)
            {
                await Task.Delay(8);
                if (_gone) throw new OperationCanceledException();
                if (_renderer.PictureRead(copy) is { } pixels) return pixels;
            }
        }
        finally
        {
            model.Dispose();
            foreach (var t in textures.Values) t.View?.Dispose();
        }
    }

    /// <summary>Written aside first, so that one cut short isn't taken for whole; an empty file for a model with nothing to draw.</summary>
    private static async Task WriteAsync(string file, byte[]? pixels)
    {
        var aside = file + ".tmp";
        await using (var s = new FileStream(aside, FileMode.Create, FileAccess.ReadWrite))
            if (pixels != null)
            {
                using var ras = s.AsRandomAccessStream();
                var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, ras);
                encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, WorldRenderer.PictureSide, WorldRenderer.PictureSide, 96, 96, pixels);
                await encoder.FlushAsync();
            }
        File.Move(aside, file, true);
    }

    public void Dispose()
    {
        _gone = true;
        foreach (var w in _wishes) w.Done.TrySetCanceled();
        _wishes.Clear();
    }
}
