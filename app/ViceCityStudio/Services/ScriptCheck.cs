using System.Text.RegularExpressions;

namespace GTA6TechStudio.Services;

/// <summary>What is wrong with a Lua script, as far as that can be told without running it in the game.</summary>
public static class ScriptCheck
{
    private const string Exe = "vcs_luacheck.exe";
    private static readonly Lazy<HashSet<string>> Known = new(() =>
    {
        var guide = Path.Combine(AppContext.BaseDirectory, "docs", "09-scripts.md");
        return File.Exists(guide) ? Regex.Matches(File.ReadAllText(guide), @"\b(game|player|vehicle|ped|entity|object|camera|model|fx)\.[a-z_]+").Select(m => m.Value).ToHashSet() : new();
    });

    /// <summary>The mistakes, one on each line, or null when none was found.</summary>
    public static async Task<string?> RunAsync(string text, string name)
    {
        var wrong = new List<string>();
        if (ToolRunner.Exists(Exe))
        {
            var file = Path.Combine(Path.GetTempPath(), $"vcs-{Guid.NewGuid():N}.lua");
            try
            {
                await File.WriteAllTextAsync(file, text, new System.Text.UTF8Encoding(false));
                var result = await ToolRunner.RunAsync(Exe, new[] { file, name });
                if (result.ExitCode == 1) wrong.Add(Regex.Replace(result.StdOut.Trim(), @"^.*?:(\d+): ", "Line $1: "));
            }
            finally { File.Delete(file); }
        }
        // names the scripts don't have: they fail only once the game runs the line
        if (Known.Value.Count > 0)
        {
            var lines = text.Split('\n');
            for (int i = 0; i < lines.Length; i++)
                foreach (Match m in Regex.Matches(Regex.Replace(lines[i], "\"[^\"]*\"|'[^']*'|--.*", "\"\""), @"(?<![\w.])(game|player|vehicle|ped|entity|object|camera|model|fx)\.[A-Za-z_]+(?=\s*\()"))
                    if (!Known.Value.Contains(m.Value)) wrong.Add($"Line {i + 1}: there is no {m.Value}");
        }
        return wrong.Count == 0 ? null : string.Join("\n", wrong.Take(8));
    }
}
