using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>The result of one run of a command-line tool.</summary>
public sealed record ToolResult(int ExitCode, string StdOut, string StdErr)
{
    public bool Ok => ExitCode == 0;

    /// <summary>Everything the tool printed, for a log panel.</summary>
    public string Combined => string.IsNullOrWhiteSpace(StdErr) ? StdOut : $"{StdOut}\n{StdErr}".Trim();
}

/// <summary>Runs the bundled tools (gta6ts-core, vicerpf) as child processes.</summary>
public static class ToolRunner
{
    public static string ToolsFolder => Path.Combine(AppContext.BaseDirectory, "tools");

    public static string ToolPath(string exe) => Path.Combine(ToolsFolder, exe);

    public static bool Exists(string exe) => File.Exists(ToolPath(exe));

    /// <summary>
    /// Runs <paramref name="exe"/> (from the tools folder) with <paramref name="args"/>, each passed as its own
    /// argument. <paramref name="onStdErrLine"/> sees stderr lines as they come (progress).
    /// </summary>
    public static async Task<ToolResult> RunAsync(
        string exe,
        IEnumerable<string> args,
        string? workingDirectory = null,
        Action<string>? onStdErrLine = null,
        Action<string>? onStdOutLine = null,
        CancellationToken cancel = default)
    {
        var path = ToolPath(exe);
        if (!File.Exists(path))
            return new ToolResult(-1, "", $"{exe} is missing from {ToolsFolder}. Build it (see README) and rebuild the app.");

        if (exe == "gta6ts-core.exe")
        {
            var list = args as IReadOnlyList<string> ?? args.ToList();
            args = list;
            // what the game is being read ahead for is not built twice at once
            await GameIndex.BeforeAsync(list, onStdErrLine);
        }

        var start = new ProcessStartInfo(path)
        {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            CreateNoWindow = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
            WorkingDirectory = workingDirectory ?? ToolsFolder
        };
        foreach (var arg in args) start.ArgumentList.Add(arg);

        using var process = new Process { StartInfo = start, EnableRaisingEvents = true };
        var stdout = new StringBuilder();
        var stderr = new StringBuilder();
        process.OutputDataReceived += (_, e) =>
        {
            if (e.Data == null) return;
            lock (stdout) stdout.AppendLine(e.Data);
            onStdOutLine?.Invoke(e.Data);
        };
        process.ErrorDataReceived += (_, e) =>
        {
            if (e.Data == null) return;
            lock (stderr) stderr.AppendLine(e.Data);
            onStdErrLine?.Invoke(e.Data);
        };

#if DEBUG
        // where the time goes that someone waits (VCS_TEST runs only)
        var clock = Stopwatch.StartNew();
        using var told = new Told(() =>
        {
            if (Environment.GetEnvironmentVariable("VCS_TEST") != null) App.Log($"took {clock.ElapsedMilliseconds,6} ms: {Path.GetFileNameWithoutExtension(exe)} {string.Join(" ", args.Take(7).Select(a => a.Length > 60 ? "…" + a[^50..] : a))}");
        });
#endif
        process.Start();
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        try
        {
            await process.WaitForExitAsync(cancel);
        }
        catch (OperationCanceledException)
        {
            try { process.Kill(entireProcessTree: true); } catch { }
            throw;
        }
        // Let the async readers drain.
        process.WaitForExit();
        return new ToolResult(process.ExitCode, stdout.ToString().Trim(), stderr.ToString().Trim());
    }

#if DEBUG
    private sealed class Told(Action end) : IDisposable { public void Dispose() => end(); }
#endif

    /// <summary>Parses one JSON document; a tool's {"error": ...} becomes an exception with its message.</summary>
    public static JsonNode ParseJson(ToolResult result, string what)
    {
        JsonNode? node = null;
        try
        {
            if (!string.IsNullOrWhiteSpace(result.StdOut)) node = JsonNode.Parse(LastJsonLine(result.StdOut));
        }
        catch (JsonException)
        {
        }
        if (node is JsonObject obj && obj["error"] is JsonNode error)
            throw new ToolException($"{what}: {error.GetValue<string>()}");
        if (node == null || !result.Ok)
            throw new ToolException($"{what} failed (exit {result.ExitCode}).\n{result.Combined}");
        return node;
    }

    /// <summary>A JSON-lines stream (vicerpf --json lists) as objects; lines that are not JSON are skipped.</summary>
    public static IEnumerable<JsonObject> ParseJsonLines(string text)
    {
        foreach (var raw in text.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0 || line[0] != '{') continue;
            JsonObject? obj = null;
            try { obj = JsonNode.Parse(line) as JsonObject; } catch (JsonException) { }
            if (obj != null) yield return obj;
        }
    }

    private static string LastJsonLine(string text)
    {
        // gta6ts-core prints one document; take the last line that starts a JSON value.
        var lines = text.Split('\n');
        for (int i = lines.Length - 1; i >= 0; i--)
        {
            var line = lines[i].Trim();
            if (line.StartsWith('{') || line.StartsWith('[')) return line;
        }
        return text;
    }
}

public sealed class ToolException(string message) : Exception(message);
