namespace GTA6TechStudio.Services;

/// <summary>The files a mod's changes are kept in.</summary>
internal static class ProjectFile
{
    /// <summary>Writes a file whole or not at all: one cut short would be read as no changes, and the next save would lose them.</summary>
    public static async Task WriteAsync(string file, string text)
    {
        await File.WriteAllTextAsync(file + ".new", text);
        File.Move(file + ".new", file, true);
    }

    public static void Write(string file, string text)
    {
        File.WriteAllText(file + ".new", text);
        File.Move(file + ".new", file, true);
    }

    private static readonly HashSet<string> Told = new();

    /// <summary>A mod's file that can't be read counts as none, and the next save writes over it: it is kept in the app's own folder first, and said once.</summary>
    public static void Damaged(string file, Exception ex)
    {
        App.Log($"{file}: {ex.Message}");
        try
        {
            var bytes = File.ReadAllBytes(file);
            var hash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes))[..12];
            lock (Told) if (!Told.Add(file + hash)) return;
            var kept = Path.Combine(AppSettings.DataFolder, "damaged", $"{new DirectoryInfo(Path.GetDirectoryName(file)!).Name}-{hash}-{Path.GetFileName(file)}");
            Directory.CreateDirectory(Path.GetDirectoryName(kept)!);
            File.WriteAllBytes(kept, bytes);
            App.MainWindow?.DispatcherQueue.TryEnqueue(async () =>
            {
                // one dialog at a time: another one may be open
                try { await App.ShowMessageAsync("A file of this mod is damaged", $"{file} can't be read, so what it held isn't shown. A copy is in {kept}"); }
                catch (Exception e) { App.Log($"damaged file: {e.Message}"); }
            });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { App.Log($"damaged file: {e.Message}"); }
    }
}
