using System.IO.Compression;
using System.Text;
using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services.Neon;

/// <summary>A report about a problem for Discord's support channel: what Neon wrote, the chat and the logs in a .zip, without what is private.</summary>
public static class NeonReport
{
    public const string Support = "https://discord.com/channels/1582252925399343116/1582268260613623828";

    /// <summary>Takes out the key, the Windows user's name and folders, the PC's name, addresses of mail and keys of other sites.</summary>
    public static string Clean(string text, string? key)
    {
        if (key is { Length: > 8 }) text = text.Replace(key, "(key)");
        text = Regex.Replace(text, @"sk-[A-Za-z0-9_-]{16,}", "(key)");
        text = Regex.Replace(text, @"(?i)(bearer|api[_-]?key|token|password|secret)([""']?\s*[:=]\s*[""']?|\s+)[A-Za-z0-9._\-+/=]{12,}", "$1$2(hidden)");
        text = Regex.Replace(text, @"[\w.+-]+@[\w-]+(\.[\w-]+)+", "(mail)");
        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        foreach (var form in new[] { profile, profile.Replace('\\', '/'), profile.Replace("\\", "\\\\") }.Where(f => f.Length > 3))
            text = text.Replace(form, "%USERPROFILE%", StringComparison.OrdinalIgnoreCase);
        // other spellings of a folder of users, and names of other people's
        text = Regex.Replace(text, @"(?i)([a-z]:(?:\\\\|\\|/)users(?:\\\\|\\|/))(?!public\b)[^\\/""'\r\n:*?<>|]+", "$1(user)");
        foreach (var name in new[] { Environment.UserName, Environment.MachineName }.Where(n => n.Length > 2))
            text = Regex.Replace(text, $@"(?<![\w]){Regex.Escape(name)}(?![\w])", "(user)", RegexOptions.IgnoreCase);
        return text;
    }

    /// <summary>The end of a log, also one that a program is writing.</summary>
    internal static string Tail(string file, int most)
    {
        try
        {
            using var s = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            if (s.Length > most) s.Seek(-most, SeekOrigin.End);
            return new StreamReader(s, Encoding.UTF8).ReadToEnd().Replace("\0", "");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return $"(not read: {ex.Message})"; }
    }

    /// <param name="body">what Neon wrote: what happened, the steps, what was expected</param>
    /// <returns>the .zip</returns>
    public static async Task<string> MakeAsync(string title, string body, string chat, IReadOnlyList<byte[]> pictures, string? key)
    {
        var s = App.Settings;
        var log = Tail(App.LogPath, 1_500_000);
        var facts = new StringBuilder()
            .AppendLine($"- Vice City Studio {typeof(App).Assembly.GetName().Version?.ToString(3)}")
            .AppendLine($"- {(log.Split('\n').LastOrDefault(l => l.Contains(" graphics: ")) is { } g ? g[(g.IndexOf("graphics: ", StringComparison.Ordinal))..].Trim() : $"Windows {Environment.OSVersion.Version}")}")
            .AppendLine($"- Runs the game with: {s.Host}{(s.ModsFolderError is { } e ? $" ({e})" : "")}")
            .AppendLine($"- Game folder: {(s.GameFolderValid ? "found" : "not set up")}; mod loader: {(s.ModsFolderError == null && Vicerpf.LoaderInstalled ? "installed" : "not installed")}; installs: {(s.FullCopies ? "full copies" : "small")}")
            .AppendLine($"- Open mod: {EditMod.Name}");
        string mods;
        try { mods = s.ModsFolderError == null ? string.Join("\n", (await Vicerpf.ModListAsync()).Combined.Split('\n').Where(l => !l.Contains("\"conflict\""))) : ""; }
        catch (Exception ex) { mods = ex.Message; }
        string check;
        try { check = await NeonCheck.RunAsync(null); }
        catch (Exception ex) { check = ex.ToString(); }
        var made = new Dictionary<string, string>
        {
            ["check-up.txt"] = check,
            ["report.md"] = $"# {title}\n\n{body.Trim()}\n\n## This PC\n\n{facts}\n## Installed mods\n\n```\n{mods.Trim()}\n```\n",
            ["chat.txt"] = chat,
            ["app.log"] = log
        };
        if (s.ModsFolderError == null && File.Exists(Vicerpf.LoaderLog)) made["vicerpf_mods.log"] = Tail(Vicerpf.LoaderLog, 1_500_000);
        Directory.CreateDirectory(NeonFiles.Reports);
        var name = Regex.Replace(Clean(title, key), "[^A-Za-z0-9 _-]", "").Trim();
        var file = Path.Combine(NeonFiles.Reports, $"{DateTime.Now:yyyy-MM-dd HH-mm} {(name.Length == 0 ? "report" : name.Length > 60 ? name[..60].Trim() : name)}.zip");
        for (int i = 2; File.Exists(file); i++) file = Regex.Replace(file, @"( \(\d+\))?\.zip$", $" ({i}).zip");
        await Task.Run(() =>
        {
            using var zip = ZipFile.Open(file, ZipArchiveMode.Create);
            foreach (var (n, text) in made)
            {
                using var w = new StreamWriter(zip.CreateEntry(n, CompressionLevel.Optimal).Open(), new UTF8Encoding(false));
                w.Write(Clean(text, key));
            }
            for (int i = 0; i < pictures.Count; i++)
            {
                using var w = zip.CreateEntry($"pictures/{i + 1}.jpg", CompressionLevel.NoCompression).Open();
                w.Write(pictures[i]);
            }
        });
        return file;
    }
}
