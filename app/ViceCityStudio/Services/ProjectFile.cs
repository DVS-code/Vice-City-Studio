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
}
