using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace GTA6TechStudio.Services;

/// <summary>Small pictures of the game's garments in their colours, for the lists they are chosen from. Drawn once and kept.</summary>
public static class GarmentPictures
{
    /// <summary>What one start of the backend draws: enough for a list's height, soon enough to be seen filling.</summary>
    private const int Batch = 24;

    private static readonly Dictionary<string, TaskCompletionSource<string?>> Wanted = new();
    private static readonly List<(string File, string Model, List<string?> Colours)> Waiting = new();
    private static bool _drawing;

    /// <summary>The picture of a garment in a look, drawn if there is none yet; null when it can't be drawn. For the UI thread.</summary>
    public static Task<string?> GetAsync(string model, GarmentLook look)
    {
        var colours = look.Colours is { Count: > 0 } all ? all : new List<string?> { look.Colour };
        var mark = Convert.ToHexString(SHA1.HashData(Encoding.UTF8.GetBytes(string.Join(",", colours))))[..10].ToLowerInvariant();
        var file = Path.Combine(App.Settings.WorkFolder, "garment-pictures", $"{model}-{mark}.png");
        if (Wanted.TryGetValue(file, out var known)) return known.Task;
        var made = Wanted[file] = new();
        if (File.Exists(file)) made.SetResult(file);
        else
        {
            // the last asked for first: it is what is in view now
            Waiting.Insert(0, (file, model, colours));
            _ = DrawAsync();
        }
        return made.Task;
    }

    private static async Task DrawAsync()
    {
        if (_drawing) return;
        _drawing = true;
        try
        {
            await Task.Delay(80);
            while (Waiting.Count > 0)
            {
                var now = Waiting.Take(Batch).ToList();
                Waiting.RemoveRange(0, now.Count);
                var plan = Path.Combine(App.Settings.WorkFolder, "garment-pictures", $"plan-{Guid.NewGuid():N}.json");
                try
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(plan)!);
                    await File.WriteAllTextAsync(plan, JsonSerializer.Serialize(now.Select(n => new { model = n.Model, colours = n.Colours, @out = n.File })));
                    await Outfits.RunAsync("Drawing garments", null, "garment-pictures", "--plan", plan);
                }
                catch (Exception ex) when (ex is ToolException or IOException) { /* the list shows without them */ }
                finally { try { File.Delete(plan); } catch (IOException) { } }
                foreach (var n in now) Wanted[n.File].TrySetResult(File.Exists(n.File) ? n.File : null);
            }
        }
        finally { _drawing = false; }
    }
}
