namespace GTA6TechStudio.Services;

/// <summary>Build beside the project so a failed build or cross-volume copy leaves the last save intact.</summary>
internal static class ProjectFolder
{
    public static async Task ReplaceAsync(string target, bool keepFiles, Func<string, Task> build)
    {
        target = Path.TrimEndingDirectorySeparator(Path.GetFullPath(target));
        // part of a save that is built beside the project already
        if (Stages.ContainsKey(target)) { await build(target); return; }
        string stage = target + ".saving-" + Guid.NewGuid().ToString("N");
        string backup = stage + ".previous";
        Directory.CreateDirectory(stage);
        Stages[stage] = 0;
        try
        {
            if (keepFiles && Directory.Exists(target))
                await Task.Run(() => Copy(target, stage));
            await build(stage);
            if (Directory.Exists(target)) Directory.Move(target, backup);
            try { Directory.Move(stage, target); }
            catch
            {
                if (Directory.Exists(backup)) Directory.Move(backup, target);
                throw;
            }
            Clean(backup);
        }
        finally
        {
            Stages.TryRemove(stage, out _);
            Clean(stage);
        }
    }

    /// <summary>The folders projects are being built in.</summary>
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, byte> Stages = new(StringComparer.OrdinalIgnoreCase);

    private static void Copy(string from, string to)
    {
        foreach (var entry in new DirectoryInfo(from).EnumerateFileSystemInfos())
        {
            // a file that OneDrive keeps has a reparse point too, and is no link
            if (entry.LinkTarget != null)
                throw new IOException($"Cannot stage a linked project file: {entry.FullName}");
            string dest = Path.Combine(to, entry.Name);
            if (entry is DirectoryInfo)
            {
                Directory.CreateDirectory(dest);
                Copy(entry.FullName, dest);
            }
            else File.Copy(entry.FullName, dest);
        }
    }

    private static void Clean(string path)
    {
        try { if (Directory.Exists(path)) Directory.Delete(path, true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { App.Log($"Project cleanup {path}: {ex.Message}"); }
    }
}
