using System.Diagnostics;
using System.Globalization;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>
/// The GTA VI Save Tool's engine (tools\savetool, copied from the save tool's project by tools/sync_savetool.py),
/// run by Python as a local server and called over its JSON API. The Save Editor page is this app's own; reading,
/// checking and writing saves is the save tool's code, unchanged.
/// </summary>
public static class SaveTool
{
    private static Process? _server;
    private static string? _url;
    private static readonly object Gate = new();
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromMinutes(10) };

    public static string Folder => Path.Combine(ToolRunner.ToolsFolder, "savetool");

    public static bool Running => _server is { HasExited: false } && _url != null;

    /// <summary>Starts the engine once per app run and waits until it answers.</summary>
    public static Task StartAsync() => Task.Run(EnsureServer);

    private static string EnsureServer()
    {
        lock (Gate)
        {
            if (_server is { HasExited: false } && _url != null) return _url;
            var host = Path.Combine(Folder, "techstudio_host.py");
            if (!File.Exists(host))
                throw new ToolException($"The save engine is missing from {Folder}. Run tools\\sync_savetool.py and rebuild the app.");
            var python = FindPython() ?? throw new ToolException(
                "Python 3 was not found. The save editor runs on Python 3.10 or newer with the cryptography, psutil, lz4 and certifi packages.");
            var start = new ProcessStartInfo(python)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8,
                WorkingDirectory = Folder
            };
            foreach (var a in new[] { host, "--port", FreePort().ToString(), "--parent-pid", Environment.ProcessId.ToString() })
                start.ArgumentList.Add(a);
            start.Environment["PYTHONUTF8"] = "1";
            start.Environment["PYTHONUNBUFFERED"] = "1";
            start.Environment["PYTHONDONTWRITEBYTECODE"] = "1";
            var p = new Process { StartInfo = start, EnableRaisingEvents = true };
            var said = new StringBuilder();
            string? url = null;
            var ready = new ManualResetEventSlim();
            p.OutputDataReceived += (_, e) =>
            {
                if (e.Data == null) return;
                lock (said) if (said.Length < 20000) said.AppendLine(e.Data);
                var at = e.Data.IndexOf("http://127.0.0.1:", StringComparison.Ordinal);
                if (at >= 0 && url == null)
                {
                    url = e.Data[at..].Trim();
                    ready.Set();
                }
            };
            p.ErrorDataReceived += (_, e) =>
            {
                if (e.Data != null) lock (said) if (said.Length < 20000) said.AppendLine(e.Data);
            };
            p.Exited += (_, _) => ready.Set();
            if (!p.Start()) throw new ToolException("The save engine did not start.");
            p.BeginOutputReadLine();
            p.BeginErrorReadLine();
            ready.Wait(TimeSpan.FromSeconds(30));
            if (url == null)
            {
                try { if (!p.HasExited) p.Kill(true); } catch { }
                string log;
                lock (said) log = said.ToString().Trim();
                throw new ToolException($"The save engine did not start.\n{log}");
            }
            App.Log($"save engine: {python} {host} at {url}");
            _server = p;
            _url = url;
            return url;
        }
    }

    /// <summary>Stops the engine (the app calls this when it closes; the engine also stops by itself then).</summary>
    public static void Stop()
    {
        // one that is still starting holds this for up to 30 seconds, and ends by itself when the app has
        if (!Monitor.TryEnter(Gate, 500)) return;
        try
        {
            try { if (_server is { HasExited: false }) _server.Kill(true); } catch { }
            _server = null;
            _url = null;
        }
        finally { Monitor.Exit(Gate); }
    }

    public static Task<JsonNode?> GetAsync(string path) => SendAsync(HttpMethod.Get, path, null);

    /// <summary>Posts a JSON body; <paramref name="body"/> is an anonymous object or a JsonNode.</summary>
    public static Task<JsonNode?> PostAsync(string path, object? body = null) =>
        SendAsync(HttpMethod.Post, path, JsonSerializer.Serialize(body ?? new { }));

    private static Task<JsonNode?> SendAsync(HttpMethod method, string path, string? body) => Task.Run(async () =>
    {
        var url = _url;
        if (url == null || !Running) throw new ToolException("The save engine has stopped. Press Restart. Your saves are still on this PC.");
        using var request = new HttpRequestMessage(method, url.TrimEnd('/') + path);
        if (body != null)
        {
            request.Headers.Add("X-GTA6", "1");
            request.Content = new StringContent(body, Encoding.UTF8, "application/json");
        }
        HttpResponseMessage reply;
        try { reply = await Http.SendAsync(request); }
        catch (HttpRequestException ex) { throw new ToolException($"The save engine did not answer: {ex.Message}"); }
        using (reply)
        {
            var text = await reply.Content.ReadAsStringAsync();
            JsonNode? json;
            try { json = JsonNode.Parse(text); }
            catch (JsonException) { throw new ToolException("The save engine sent a bad reply."); }
            if (!reply.IsSuccessStatusCode) throw new ToolException(json.At("error").S() is { Length: > 0 } e ? e : reply.ReasonPhrase ?? "Error");
            return json;
        }
    });

    private static int FreePort()
    {
        var l = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
        l.Start();
        var port = ((System.Net.IPEndPoint)l.LocalEndpoint).Port;
        l.Stop();
        return port;
    }

    /// <summary>The Python that comes with the installed app, else python.exe on PATH (not the Store stub), else the newest in the per-user Python folders.</summary>
    internal static string? FindPython()
    {
        var bundled = Path.Combine(ToolRunner.ToolsFolder, "python", "python.exe");
        if (File.Exists(bundled)) return bundled;
        foreach (var dir in (Environment.GetEnvironmentVariable("PATH") ?? "").Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            var p = Path.Combine(dir.Trim(), "python.exe");
            if (File.Exists(p) && !p.Contains("WindowsApps", StringComparison.OrdinalIgnoreCase)) return p;
        }
        var local = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "Python");
        if (Directory.Exists(local))
            // Python313 before Python39
            return Directory.GetDirectories(local, "Python3*").OrderByDescending(d => int.TryParse(new string(Path.GetFileName(d)["Python3".Length..].TakeWhile(char.IsAsciiDigit).ToArray()), out var n) ? n : 0)
                .Select(d => Path.Combine(d, "python.exe")).FirstOrDefault(File.Exists);
        return null;
    }
}

/// <summary>Reading the engine's replies without a class for each: a missing value reads as empty, zero or false.</summary>
public static class JsonRead
{
    public static JsonNode? At(this JsonNode? n, string key) => n is JsonObject o && o.TryGetPropertyValue(key, out var v) ? v : null;
    public static JsonNode? At(this JsonNode? n, int index) => n is JsonArray a && index < a.Count ? a[index] : null;
    public static IEnumerable<JsonNode?> Each(this JsonNode? n) => n as JsonArray ?? Enumerable.Empty<JsonNode?>();
    public static int Count(this JsonNode? n) => (n as JsonArray)?.Count ?? 0;
    public static IEnumerable<KeyValuePair<string, JsonNode?>> Pairs(this JsonNode? n) => n as JsonObject ?? Enumerable.Empty<KeyValuePair<string, JsonNode?>>();

    public static string S(this JsonNode? n) => n switch
    {
        null => "",
        JsonValue v when v.TryGetValue<string>(out var s) => s,
        _ => n.ToJsonString()
    };

    public static double? Num(this JsonNode? n) =>
        n is JsonValue v && v.GetValueKind() == JsonValueKind.Number && double.TryParse(v.ToJsonString(), NumberStyles.Float, CultureInfo.InvariantCulture, out var d) ? d : null;

    public static long I(this JsonNode? n) => (long)(n.Num() ?? 0);

    public static bool B(this JsonNode? n) => n is JsonValue v && v.GetValueKind() switch
    {
        JsonValueKind.True => true,
        JsonValueKind.Number => n.Num() != 0,
        JsonValueKind.String => n.S().Length > 0,
        _ => false
    } || n is JsonObject;

    /// <summary>The lines of an edit's log, without the per-row money detail.</summary>
    public static string Log(this JsonNode? reply, string none = "Nothing changed.")
    {
        var lines = reply.At("log").Each().Select(x => x.S()).Where(x => !System.Text.RegularExpressions.Regex.IsMatch(x, @" row \d+:")).ToList();
        return lines.Count == 0 ? none : string.Join("\n", lines);
    }
}
