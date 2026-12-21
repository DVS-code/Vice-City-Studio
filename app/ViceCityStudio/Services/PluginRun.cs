using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace GTA6TechStudio.Services;

/// <summary>
/// One run of a plugin. The plugin is a program of its own: it gets its task as one JSON document on standard input and
/// answers with lines on standard output, JSON objects with a "type" or plain text for the log (docs/17-making-plugins.md).
/// The run goes on when its page is left.
/// </summary>
public sealed class PluginRun
{
    private const int LogLimit = 200_000;
    private static readonly ConcurrentDictionary<string, PluginRun> Last = new();

    private readonly StringBuilder _log = new();
    private readonly CancellationTokenSource _stop = new();
    private readonly string _mod = EditMod.Name;
    private string _lastError = "";
    private string? _failed;

    public Plugin Plugin { get; }
    public PluginAction Action { get; }
    public bool Running { get; private set; } = true;
    /// <summary>0 to 1; null while the plugin doesn't say how far it is.</summary>
    public double? Progress { get; private set; }
    /// <summary>What it is doing; at the end, what it did.</summary>
    public string Text { get; private set; } = "Starting…";
    /// <summary>Null when it went well.</summary>
    public string? Error { get; private set; }
    public bool Stopped { get; private set; }
    /// <summary>A 3D model it made.</summary>
    public string? Model { get; private set; }
    /// <summary>The folder with what it made, for "files".</summary>
    public string? Files { get; private set; }
    /// <summary>The mod it changed; null when it changed none.</summary>
    public string? Mod { get; private set; }

    public string Log { get { lock (_log) return _log.ToString(); } }

    /// <summary>Raised on any thread.</summary>
    public event Action? Changed;

    private PluginRun(Plugin plugin, PluginAction action)
    {
        Plugin = plugin;
        Action = action;
    }

    /// <summary>The plugin's last run since the app was started.</summary>
    public static PluginRun? Of(string plugin) => Last.GetValueOrDefault(plugin);

    public static void StopAll()
    {
        foreach (var r in Last.Values) r.Stop();
    }

    public void Stop()
    {
        if (Running) _stop.Cancel();
    }

    /// <summary>Starts an action with the values of its form.</summary>
    public static PluginRun Start(Plugin plugin, PluginAction action, JsonObject inputs)
    {
        if (!plugin.Enabled) throw new ToolException($"{plugin.Name} is turned off.");
        if (Of(plugin.Id) is { Running: true }) throw new ToolException($"{plugin.Name} is still running.");
        if (action.Output == "mod" && !App.Settings.GameFolderValid) throw new ToolException("Set up the game first (Game Setup).");
        var run = new PluginRun(plugin, action);
        Last[plugin.Id] = run;
        _ = run.RunAsync(inputs);
        return run;
    }

    private void Say(string line)
    {
        lock (_log)
        {
            _log.Append(line).Append('\n');
            if (_log.Length > LogLimit)
            {
                // the oldest lines go, whole ones
                int cut = _log.Length - LogLimit * 3 / 4;
                while (cut < _log.Length && _log[cut - 1] != '\n') cut++;
                _log.Remove(0, cut);
            }
        }
        Changed?.Invoke();
    }

    private async Task RunAsync(JsonObject inputs)
    {
        var s = App.Settings;
        var home = Path.Combine(s.WorkFolder, "plugins", Plugin.Id);
        var output = Path.Combine(home, "out");
        var work = Path.Combine(home, "work");
        var data = Path.Combine(AppSettings.DataFolder, "plugins", Plugin.Id);
        try
        {
            await Task.Run(() =>
            {
                if (Directory.Exists(output)) Directory.Delete(output, true);   // of the run before
                foreach (var d in new[] { output, work, data }) Directory.CreateDirectory(d);
            });
            var task = new JsonObject
            {
                ["api"] = Plugins.Api,
                ["app"] = typeof(App).Assembly.GetName().Version?.ToString(3),
                ["action"] = Action.Id,
                ["inputs"] = inputs,
                ["paths"] = new JsonObject
                {
                    ["game"] = s.GameFolderValid ? s.GameFolder : null,
                    ["gameExe"] = s.GameFolderValid ? s.GameExe : null,
                    ["plugin"] = Plugin.Folder,
                    ["out"] = output,
                    ["work"] = work,
                    ["data"] = data,
                    ["vicerpf"] = ToolRunner.ToolPath(Vicerpf.Exe)
                }
            };
            App.Log($"plugin {Plugin.Id} {Plugin.Version}: {Action.Id}");
            await RunProgramAsync(task.ToJsonString());
            if (Action.Output == "mod") await TakeModAsync(output);
            else if (Action.Output == "files" && Directory.EnumerateFileSystemEntries(output).Any()) Files = output;
        }
        catch (OperationCanceledException)
        {
            Stopped = true;
            Error = "Stopped";
        }
        catch (Exception ex)
        {
            Error = ex.Message;
            App.Log($"plugin {Plugin.Id}: {ex.Message}");
        }
        finally
        {
            Running = false;
            Changed?.Invoke();
        }
    }

    private async Task RunProgramAsync(string task)
    {
        var start = new ProcessStartInfo
        {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Plugin.Folder,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardInputEncoding = new UTF8Encoding(false), StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
        };
        var program = Plugins.ProgramOf(Plugin);
        switch (Plugins.RunnerOf(Plugin))
        {
            case "python":
                start.FileName = SaveTool.FindPython() ?? throw new ToolException("Python was not found.");
                start.ArgumentList.Add(Path.Combine(Plugins.SdkFolder, "run.py"));
                start.ArgumentList.Add(program);
                start.Environment["PYTHONUTF8"] = "1";
                start.Environment["PYTHONUNBUFFERED"] = "1";
                start.Environment["PYTHONDONTWRITEBYTECODE"] = "1";
                break;
            case "dotnet":
                // this program once more, as a host (Program.cs)
                start.FileName = Environment.ProcessPath!;
                start.ArgumentList.Add(Program.PluginSwitch);
                start.ArgumentList.Add(program);
                break;
            default:
                start.FileName = program;
                break;
        }
        foreach (var a in Plugin.Run.Skip(Plugins.RunnerOf(Plugin) == null ? 1 : 2)) start.ArgumentList.Add(a);

        using var p = new Process { StartInfo = start };
        p.OutputDataReceived += (_, e) => { if (e.Data != null) Take(e.Data); };
        p.ErrorDataReceived += (_, e) =>
        {
            if (e.Data == null) return;
            if (!string.IsNullOrWhiteSpace(e.Data)) _lastError = e.Data.Trim();
            Say(e.Data);
        };
        _stop.Token.ThrowIfCancellationRequested();
        try { p.Start(); }
        catch (System.ComponentModel.Win32Exception ex) { throw new ToolException($"{Path.GetFileName(start.FileName)} did not start: {ex.Message}"); }
        await using var kill = _stop.Token.Register(() => { try { p.Kill(entireProcessTree: true); } catch { } });
        p.BeginOutputReadLine();
        p.BeginErrorReadLine();
        try
        {
            await p.StandardInput.WriteAsync(task);
            p.StandardInput.Close();
        }
        catch (IOException) { }   // a plugin that doesn't read its task may be gone already
        await p.WaitForExitAsync();
        _stop.Token.ThrowIfCancellationRequested();
        if (_failed != null) throw new ToolException(_failed);
        if (p.ExitCode != 0) throw new ToolException(_lastError.Length > 0 ? _lastError : $"It ended with an error (code {p.ExitCode}).");
        if (!_done) Text = "";
    }

    private bool _done;

    /// <summary>One line of the plugin's output.</summary>
    private void Take(string line)
    {
        JsonObject? o = null;
        if (line.StartsWith('{')) try { o = JsonNode.Parse(line) as JsonObject; } catch (JsonException) { }
        switch (o.At("type").S())
        {
            case "progress":
                Progress = o.At("value").Num() is { } v ? Math.Clamp(v, 0, 1) : null;
                if (o.At("text").S() is { Length: > 0 } text) Text = text;
                Changed?.Invoke();
                break;
            case "log": Say(o.At("text").S()); break;
            case "error":
                _failed = o.At("text").S() is { Length: > 0 } why ? why : "It ended with an error.";
                Say(_failed);
                break;
            case "done":
                _done = true;
                Text = o.At("text").S();
                if (o.At("model").S() is { Length: > 0 } model)
                {
                    var full = Path.GetFullPath(Path.Combine(Plugin.Folder, model));
                    if (File.Exists(full)) Model = full; else Say($"There is no model {full}");
                }
                Changed?.Invoke();
                break;
            default: Say(line); break;
        }
    }

    /// <summary>Checks what the plugin wrote, then puts it into the mod.</summary>
    private async Task TakeModAsync(string output)
    {
        var files = await Task.Run(() => ModFilesIn(output, App.Settings.GameFolder));
        if (files.Count == 0)
        {
            if (Text.Length == 0) Text = "Nothing was changed";
            return;
        }
        var said = Text;
        Text = "Checking the files…";
        Progress = null;
        Changed?.Invoke();
        if (await ModInstaller.PackageAsync(output, _mod, Say) is { } wrong)
        {
            App.Log(wrong);
            throw new ToolException("The game would not take what the plugin made. The log says why.");
        }
        _stop.Token.ThrowIfCancellationRequested();
        await EditMod.AddAsync(_mod, output, files);
        Mod = _mod;
        Text = said;
    }

    /// <summary>The files in a folder laid out like the game; throws when one has no place there.</summary>
    private static List<string> ModFilesIn(string folder, string game)
    {
        var list = new List<string>();
        foreach (var f in Directory.EnumerateFiles(folder, "*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint }))
        {
            var path = Path.GetRelativePath(folder, f);
            int slash = path.IndexOf(Path.DirectorySeparatorChar);
            if (slash < 0) continue;   // not a file of the game: notes of the plugin
            var top = Path.Combine(game, path[..slash]);
            if (!File.Exists(top) && !Directory.Exists(top)) throw new ToolException($"The plugin wrote {path}, but the game has no {path[..slash]}.");
            list.Add(path);
        }
        return list;
    }
}
