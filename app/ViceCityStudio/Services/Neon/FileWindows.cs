using Windows.Storage;
using Windows.Storage.Pickers;

namespace GTA6TechStudio.Services;

/// <summary>Windows' file windows, which Neon can't use: a file it named beforehand is taken instead. Everyone else gets the window.</summary>
public static class FileWindows
{
    /// <summary>The file or folder Neon named for the next window.</summary>
    internal static string? Next { get; set; }

    /// <summary>Whether Neon is at work: only then does what it named count.</summary>
    internal static bool Working { get; set; }

    /// <summary>Until when a window is taken to come from a click of Neon's.</summary>
    internal static DateTime NeonUntil { get; set; }

    /// <summary>What a window asked for that nobody had named a file for.</summary>
    internal static string? Missed { get; set; }

    private static bool Neon(Func<string> what, out string? path)
    {
        path = null;
        if (!Working || Next == null && DateTime.UtcNow > NeonUntil) return false;
        (path, Next) = (Next, null);
        if (path == null) Missed = what();
        return true;
    }

    public static async Task<StorageFile?> AskFileAsync(this FileOpenPicker picker)
    {
        if (!Neon(() => $"a file to open ({string.Join(" ", picker.FileTypeFilter)})", out var path)) return await picker.PickSingleFileAsync();
        return path != null && File.Exists(path) ? await StorageFile.GetFileFromPathAsync(path) : null;
    }

    // going through FileTypeChoices hangs the app
    public static async Task<StorageFile?> AskFileAsync(this FileSavePicker picker)
    {
        if (!Neon(() => $"where to save a file, such as {picker.SuggestedFileName}", out var path)) return await picker.PickSaveFileAsync();
        if (path == null) return null;
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        // the window makes the file too
        if (!File.Exists(path)) await File.WriteAllBytesAsync(path, Array.Empty<byte>());
        return await StorageFile.GetFileFromPathAsync(path);
    }

    public static async Task<StorageFolder?> AskFolderAsync(this FolderPicker picker)
    {
        if (!Neon(() => "a folder", out var path)) return await picker.PickSingleFolderAsync();
        return path != null && Directory.Exists(path) ? await StorageFolder.GetFolderFromPathAsync(path) : null;
    }
}
